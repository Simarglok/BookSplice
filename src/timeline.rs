//! Edit only the trailing moov produced by our muxer. AAC-LC packets stay in
//! mdat, including each encoder's priming and padding. An edit per input
//! maps the audible interval to the movie clock (one tick per sample).
use super::Result;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    ops::Range,
    path::Path,
};
fn invalid() -> &'static str {
    crate::tr!(
        "Не поддерживается структура временной шкалы MP4",
        "Unsupported MP4 timeline"
    )
}
type Span = Range<usize>;
fn u32at(b: &[u8], n: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(n..n + 4)?.try_into().ok()?))
}
fn number(b: &[u8], n: usize, wide: bool) -> Option<u64> {
    if wide {
        Some(u64::from_be_bytes(b.get(n..n + 8)?.try_into().ok()?))
    } else {
        Some(u32at(b, n)? as u64)
    }
}
fn child(b: &[u8], parent: Span, name: &[u8; 4]) -> Option<Span> {
    let mut i = parent.start + 8;
    while i + 8 <= parent.end {
        let n = u32at(b, i)? as usize;
        if n < 8 || i + n > parent.end {
            return None;
        }
        if b.get(i + 4..i + 8)? == name {
            return Some(i..i + n);
        }
        i += n;
    }
    None
}
fn movie(f: &mut File, last: bool) -> Option<(u64, Vec<u8>)> {
    let len = f.metadata().ok()?.len();
    let mut off = 0u64;
    while off < len {
        f.seek(SeekFrom::Start(off)).ok()?;
        let mut header = [0; 8];
        f.read_exact(&mut header).ok()?;
        let mut size = u32at(&header, 0)? as u64;
        if size == 1 {
            let mut large = [0; 8];
            f.read_exact(&mut large).ok()?;
            size = u64::from_be_bytes(large)
        }
        if size < 8 || off.checked_add(size)? > len {
            return None;
        }
        if &header[4..] == b"moov" {
            if size > 128 * 1024 * 1024 || (last && off + size != len) || u32at(&header, 0)? == 1 {
                return None;
            }
            let mut b = vec![0; size as usize];
            b[..8].copy_from_slice(&header);
            f.read_exact(&mut b[8..]).ok()?;
            return Some((off, b));
        }
        off += size;
    }
    None
}
#[derive(Clone, Debug)]
pub struct Part {
    pub packets: u32,
    pub spans: Vec<(u64, u64)>,
    pub frames: u64,
}
struct Boxes {
    mv: Span,
    tr: Span,
    tk: Span,
    ed: Span,
    el: Span,
    md: Span,
    hd: Span,
    minf: Span,
    stbl: Span,
    ts: Span,
    packets: u32,
}
impl Boxes {
    fn parse(b: &[u8], rate: u32) -> Option<Self> {
        let mv = child(b, 0..b.len(), b"mvhd")?;
        let tr = child(b, 0..b.len(), b"trak")?;
        let tk = child(b, tr.clone(), b"tkhd")?;
        let ed = child(b, tr.clone(), b"edts")?;
        let el = child(b, ed.clone(), b"elst")?;
        let md = child(b, tr.clone(), b"mdia")?;
        let hd = child(b, md.clone(), b"mdhd")?;
        let handler = child(b, md.clone(), b"hdlr")?;
        if b.get(handler.start + 16..handler.start + 20)? != b"soun" || timescale(b, &hd)? != rate {
            return None;
        }
        let minf = child(b, md.clone(), b"minf")?;
        let stbl = child(b, minf.clone(), b"stbl")?;
        let ts = child(b, stbl.clone(), b"stts")?;
        let sz = child(b, stbl.clone(), b"stsz")?;
        let packets = u32at(b, sz.start + 16)?;
        Some(Self {
            mv,
            tr,
            tk,
            ed,
            el,
            md,
            hd,
            minf,
            stbl,
            ts,
            packets,
        })
    }
}
fn timescale(b: &[u8], s: &Span) -> Option<u32> {
    u32at(
        &b[s.clone()],
        if *b.get(s.start + 8)? == 1 { 28 } else { 20 },
    )
}
pub fn inspect(p: &Path, rate: u32) -> Option<Part> {
    let (_, b) = movie(&mut File::open(p).ok()?, false)?;
    let a = Boxes::parse(&b, rate)?;
    let el = &b[a.el];
    let wide = *el.get(8)? == 1;
    let count = u32at(el, 12)? as usize;
    let scale = timescale(&b, &a.mv)? as u64;
    if count == 0 || count > 100000 || el[8] > 1 {
        return None;
    }
    let capacity = a.packets as u64 * 1024;
    let mut end = 0;
    let mut frames = 0;
    let mut spans = vec![];
    for i in 0..count {
        let offset = 16 + i * (if wide { 20 } else { 12 });
        if u32at(el, offset + if wide { 16 } else { 8 })? != 65536 {
            return None;
        }
        let start = number(el, offset + if wide { 8 } else { 4 }, wide)?;
        let length = number(el, offset, wide)?
            .checked_mul(rate as u64)?
            .checked_add(scale / 2)?
            .checked_div(scale)?;
        if length == 0
            || start < end
            || start - end > 16384
            || start.checked_add(length)? > capacity
        {
            return None;
        }
        end = start + length;
        frames += length;
        spans.push((start, length));
    }
    if capacity - end > 16384 {
        return None;
    }
    let ts = &b[a.ts];
    let n = u32at(ts, 12)? as usize;
    if n == 0
        || n > 2
        || u32at(ts, 20)? != 1024
        || (n == 2 && (u32at(ts, 24)? != 1 || u32at(ts, 28)? > 1024))
    {
        return None;
    }
    if u32at(ts, 16)?.checked_add(if n == 2 { 1 } else { 0 })? != a.packets {
        return None;
    }
    Some(Part {
        packets: a.packets,
        spans,
        frames,
    })
}
fn duration(b: &mut [u8], span: Span, track: bool, n: u64) -> Result<()> {
    let t = &mut b[span];
    let wide = *t.get(8).ok_or(invalid())? == 1;
    let pos = if wide { 32 } else { 24 } + if track { 4 } else { 0 };
    let bytes = n.to_be_bytes();
    let v = if wide {
        &bytes[..]
    } else {
        if n > u32::MAX as u64 {
            return Err(invalid().into());
        }
        &bytes[4..]
    };
    t.get_mut(pos..pos + v.len())
        .ok_or(invalid())?
        .copy_from_slice(v);
    Ok(())
}
fn replace(b: &mut Vec<u8>, r: Span, new: Vec<u8>, parents: &[Span]) {
    let delta = new.len() as isize - r.len() as isize;
    for s in parents {
        let n = (s.len() as isize + delta) as u32;
        b[s.start..s.start + 4].copy_from_slice(&n.to_be_bytes())
    }
    b.splice(r, new);
}
pub fn apply(p: &Path, rate: u32, parts: &[Part]) -> Result<()> {
    let mut f = File::options()
        .read(true)
        .write(true)
        .open(p)
        .map_err(super::err)?;
    let (off, mut b) = movie(&mut f, true).ok_or(invalid())?;
    let a = Boxes::parse(&b, rate).ok_or(invalid())?;
    if timescale(&b, &a.mv) != Some(rate)
        || a.packets as u64 != parts.iter().map(|x| x.packets as u64).sum::<u64>()
        || a.el.end > a.ts.start
    {
        return Err(invalid().into());
    }
    let mut edits = Vec::new();
    let mut pos = 0u64;
    let mut total = 0u64;
    let count = parts.iter().map(|p| p.spans.len()).sum::<usize>();
    if count > 100000 {
        return Err(invalid().into());
    }
    edits.extend((16 + count as u32 * 20).to_be_bytes());
    edits.extend(b"elst\x01\0\0\0");
    edits.extend((count as u32).to_be_bytes());
    for part in parts {
        for &(start, length) in &part.spans {
            edits.extend(length.to_be_bytes());
            edits.extend((pos + start).to_be_bytes());
            edits.extend(65536u32.to_be_bytes());
        }
        pos += part.packets as u64 * 1024;
        total += part.frames;
    }
    duration(&mut b, a.mv, false, total)?;
    duration(&mut b, a.tk, true, total)?;
    duration(&mut b, a.hd, false, pos)?;
    let mut ts = b"\0\0\0\x18stts\0\0\0\0\0\0\0\x01".to_vec();
    ts.extend(a.packets.to_be_bytes());
    ts.extend(1024u32.to_be_bytes());
    let root = 0..b.len();
    replace(
        &mut b,
        a.ts,
        ts,
        &[root, a.tr.clone(), a.md, a.minf, a.stbl],
    );
    let size = b.len();
    let tr = child(&b, 0..size, b"trak").ok_or(invalid())?;
    replace(&mut b, a.el, edits, &[0..size, tr, a.ed]);
    f.seek(SeekFrom::Start(off)).map_err(super::err)?;
    f.write_all(&b).map_err(super::err)?;
    f.set_len(off + b.len() as u64).map_err(super::err)
}
