//! Tags FFmpeg's M4B writer has no place for (series, ISBN and so on), and new
//! tags or a cover for a finished M4B. Only the tag list inside moov changes.
//! Audio and chapter samples stay as they are; if moov comes before them, the
//! chunk offsets move by the change in its size.
use super::{check, err, Result, Stop};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    ops::Range,
    path::Path,
};

/// Book details beyond the title, the credits and the cover.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub series: String,
    pub series_index: String,
    pub language: String,
    pub publisher: String,
    pub date: String,
    pub isbn: String,
    pub asin: String,
    pub copyright: String,
    pub description: String,
}

#[derive(Clone, Copy)]
pub enum Key {
    Plain(&'static [u8; 4]),
    // "----" items of com.apple.iTunes, matched without regard to case.
    Free(&'static str),
}
pub struct Edit {
    pub key: Key,
    // None removes the item.
    pub value: Option<Vec<u8>>,
}
impl Edit {
    pub fn text(key: Key, v: &str) -> Self {
        let v = v.trim();
        Self {
            key,
            value: (!v.is_empty()).then(|| v.as_bytes().to_vec()),
        }
    }
}

fn invalid() -> String {
    crate::tr!(
        "Не поддерживается структура этого MP4. Соберите книгу заново.",
        "Unsupported MP4 structure. Build the book again instead."
    )
    .into()
}
fn u32at(b: &[u8], n: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(n..n + 4)?.try_into().ok()?))
}
fn atom(name: &[u8; 4], body: &[&[u8]]) -> Vec<u8> {
    let n = 8 + body.iter().map(|b| b.len()).sum::<usize>();
    let mut out = (n as u32).to_be_bytes().to_vec();
    out.extend(name);
    body.iter().for_each(|b| out.extend(*b));
    out
}
// Boxes in a range and where they end; a zero terminator may follow them.
type Boxes = (Vec<([u8; 4], Range<usize>)>, usize);
fn boxes(b: &[u8], r: Range<usize>) -> Option<Boxes> {
    let (mut out, mut i) = (vec![], r.start);
    while i + 8 <= r.end {
        let n = u32at(b, i)? as usize;
        if n == 0 {
            break;
        }
        if n < 8 || n > r.end - i {
            return None;
        }
        out.push((b[i + 4..i + 8].try_into().ok()?, i..i + n));
        i += n;
    }
    Some((out, i))
}
fn free_name(b: &[u8]) -> Option<String> {
    let (list, _) = boxes(b, 8..b.len())?;
    let name = list.into_iter().find(|x| &x.0 == b"name")?.1;
    Some(String::from_utf8_lossy(b.get(name.start + 12..name.end)?).into_owned())
}
fn matches(key: Key, kind: &[u8; 4], item: &[u8]) -> bool {
    match key {
        Key::Plain(k) => k == kind,
        Key::Free(k) => {
            kind == b"----" && free_name(item).is_some_and(|n| n.eq_ignore_ascii_case(k))
        }
    }
}
fn item(key: Key, v: &[u8]) -> Vec<u8> {
    let kind: u32 = match key {
        Key::Plain(b"covr") if v.starts_with(b"\x89PNG") => 14,
        Key::Plain(b"covr") => 13,
        _ => 1,
    };
    let data = atom(b"data", &[&kind.to_be_bytes(), &[0; 4], v]);
    match key {
        Key::Plain(k) => atom(k, &[&data]),
        Key::Free(k) => atom(
            b"----",
            &[
                &atom(b"mean", &[&[0; 4], b"com.apple.iTunes"]),
                &atom(b"name", &[&[0; 4], k.as_bytes()]),
                &data,
            ],
        ),
    }
}
// The body of `ilst` with the edits. A changed item keeps its place.
fn list(old: &[u8], edits: &[Edit]) -> Option<Vec<u8>> {
    let mut out = vec![];
    let mut done = vec![false; edits.len()];
    let (items, _) = boxes(old, 0..old.len())?;
    for (kind, r) in items {
        let raw = &old[r];
        match edits.iter().position(|e| matches(e.key, &kind, raw)) {
            None => out.extend(raw),
            Some(i) => {
                if let Some(v) = edits[i].value.as_ref().filter(|_| !done[i]) {
                    out.extend(item(edits[i].key, v));
                }
                done[i] = true;
            }
        }
    }
    for (e, done) in edits.iter().zip(done) {
        if let Some(v) = e.value.as_ref().filter(|_| !done) {
            out.extend(item(e.key, v));
        }
    }
    Some(out)
}
// Replaces the child box `name`, or adds it after the others.
fn put(
    b: &[u8],
    head: usize,
    name: &[u8; 4],
    new: impl Fn(Option<&[u8]>) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    let (list, end) = boxes(b, head..b.len())?;
    let r = list
        .into_iter()
        .find(|x| &x.0 == name)
        .map_or(end..end, |x| x.1);
    let child = new((!r.is_empty()).then(|| &b[r.clone()]))?;
    let mut out = b[..r.start].to_vec();
    out.extend(child);
    out.extend(&b[r.end..]);
    let n = u32::try_from(out.len()).ok()?;
    out[..4].copy_from_slice(&n.to_be_bytes());
    Some(out)
}
fn edit(moov: &[u8], edits: &[Edit]) -> Option<Vec<u8>> {
    let empty = atom(
        b"meta",
        &[&[0; 4], &atom(b"hdlr", &[&[0; 8], b"mdirappl", &[0; 9]])],
    );
    put(moov, 8, b"udta", |udta| {
        put(udta.unwrap_or(&atom(b"udta", &[])), 8, b"meta", |meta| {
            let meta = meta.unwrap_or(&empty);
            // QuickTime writes this box without version and flags.
            let head = if meta.get(12..16) == Some(b"hdlr") {
                8
            } else {
                12
            };
            put(meta, head, b"ilst", |ilst| {
                Some(atom(
                    b"ilst",
                    &[&list(ilst.map_or(&[], |b| &b[8..]), edits)?],
                ))
            })
        })
    })
}
// Moves the chunk offsets of everything stored after `from`.
fn shift(moov: &mut [u8], from: u64, delta: i64) -> Option<()> {
    let mut tables = vec![];
    for (kind, r) in boxes(moov, 8..moov.len())?.0 {
        if &kind != b"trak" {
            continue;
        }
        let mut r = r;
        for name in [b"mdia", b"minf", b"stbl"] {
            r = boxes(moov, r.start + 8..r.end)?
                .0
                .into_iter()
                .find(|x| &x.0 == name)?
                .1;
        }
        tables.extend(
            boxes(moov, r.start + 8..r.end)?
                .0
                .into_iter()
                .filter(|x| matches!(&x.0, b"stco" | b"co64")),
        );
    }
    for (kind, r) in tables {
        let wide = if &kind == b"co64" { 8 } else { 4 };
        let count = u32at(moov, r.start + 12)? as usize;
        let body = moov.get_mut(r.start + 16..r.end)?;
        if count > body.len() / wide {
            return None;
        }
        for x in body.chunks_exact_mut(wide).take(count) {
            let old = x.iter().fold(0u64, |n, b| n << 8 | *b as u64);
            if old < from {
                continue;
            }
            let new = old.checked_add_signed(delta)?;
            if wide == 4 {
                x.copy_from_slice(&u32::try_from(new).ok()?.to_be_bytes())
            } else {
                x.copy_from_slice(&new.to_be_bytes())
            }
        }
    }
    Some(())
}
// Where moov is, its bytes, and the length of the file.
fn movie(f: &mut File) -> Option<(u64, Vec<u8>, u64)> {
    let len = f.metadata().ok()?.len();
    let (mut off, mut found, mut first) = (0u64, None, true);
    while off + 8 <= len {
        f.seek(SeekFrom::Start(off)).ok()?;
        let mut head = [0; 16];
        let got = (len - off).min(16) as usize;
        f.read_exact(&mut head[..got]).ok()?;
        let size = match u32at(&head, 0)? as u64 {
            0 => len - off,
            1 => u64::from_be_bytes(head[8..].try_into().ok()?),
            n => n,
        };
        let kind = &head[4..8];
        if size < 8 || size > len - off || (first && kind != b"ftyp") || kind == b"moof" {
            return None;
        }
        first = false;
        if kind == b"moov" {
            if found.is_some() || size > 128 << 20 || u32at(&head, 0)? < 8 {
                return None;
            }
            let mut b = vec![0; size as usize];
            f.seek(SeekFrom::Start(off)).ok()?;
            f.read_exact(&mut b).ok()?;
            found = Some((off, b));
        }
        off += size;
    }
    let (at, b) = found.filter(|_| off == len)?;
    Some((at, b, len))
}
/// Edits a file of our own whose moov is the last box, as FFmpeg writes it.
pub fn apply(p: &Path, edits: &[Edit]) -> Result<()> {
    let mut f = File::options()
        .read(true)
        .write(true)
        .open(p)
        .map_err(err)?;
    let (at, old, len) = movie(&mut f).ok_or_else(invalid)?;
    if at + old.len() as u64 != len {
        return Err(invalid());
    }
    let new = edit(&old, edits).ok_or_else(invalid)?;
    f.seek(SeekFrom::Start(at)).map_err(err)?;
    f.write_all(&new).map_err(err)?;
    f.set_len(at + new.len() as u64).map_err(err)
}
/// Writes `src` with the edits to `out`. `src` is only read.
pub fn copy(
    src: &Path,
    out: &Path,
    edits: &[Edit],
    stop: &Stop,
    progress: impl Fn(f32),
) -> Result<()> {
    let mut f = File::open(src).map_err(err)?;
    let (at, old, len) = movie(&mut f).ok_or_else(invalid)?;
    let mut new = edit(&old, edits).ok_or_else(invalid)?;
    let end = at + old.len() as u64;
    let delta = new.len() as i64 - old.len() as i64;
    shift(&mut new, end, delta).ok_or_else(invalid)?;
    let mut w = File::create(out).map_err(err)?;
    let mut buf = vec![0; 4 << 20];
    let mut pump = |f: &mut File, w: &mut File, from: u64, to: u64| -> Result<()> {
        f.seek(SeekFrom::Start(from)).map_err(err)?;
        let mut pos = from;
        while pos < to {
            check(stop)?;
            let n = (to - pos).min(buf.len() as u64) as usize;
            f.read_exact(&mut buf[..n]).map_err(err)?;
            w.write_all(&buf[..n]).map_err(err)?;
            pos += n as u64;
            progress(pos as f32 / len as f32);
        }
        Ok(())
    };
    pump(&mut f, &mut w, 0, at)?;
    w.write_all(&new).map_err(err)?;
    pump(&mut f, &mut w, end, len)?;
    w.sync_all().map_err(err)
}
