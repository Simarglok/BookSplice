//! Tags FFmpeg's M4B writer has no place for (series, ISBN and so on), and new
//! tags or a cover for a finished M4B. Only the tag list inside moov changes.
//! Audio and chapter samples stay as they are; if moov comes before them, the
//! chunk offsets move by the change in its size. New chapter titles go into a
//! small mdat of their own at the end, and the chapter track points there.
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
fn child(b: &[u8], r: &Range<usize>, name: &[u8; 4]) -> Option<Range<usize>> {
    let mut list = boxes(b, r.start + 8..r.end)?.0.into_iter();
    Some(list.find(|x| &x.0 == name)?.1)
}
// The boxes of the text track that names the chapters: trak, mdia, minf, stbl.
fn text_track(moov: &[u8]) -> Option<[Range<usize>; 4]> {
    let traks: Vec<_> = boxes(moov, 8..moov.len())?
        .0
        .into_iter()
        .filter(|x| &x.0 == b"trak")
        .map(|x| x.1)
        .collect();
    let named: Vec<u32> = traks
        .iter()
        .filter_map(|t| child(moov, &child(moov, t, b"tref")?, b"chap"))
        .flat_map(|r| (r.start + 8..r.end).step_by(4))
        .filter_map(|i| u32at(moov, i))
        .collect();
    traks.into_iter().find_map(|t| {
        let head = child(moov, &t, b"tkhd")?.start;
        let wide = *moov.get(head + 8)? == 1;
        let id = u32at(moov, head + if wide { 28 } else { 20 })?;
        let mdia = child(moov, &t, b"mdia")?;
        let kind = child(moov, &mdia, b"hdlr")?.start + 16;
        if !named.contains(&id) || !matches!(moov.get(kind..kind + 4)?, b"text" | b"sbtl") {
            return None;
        }
        let minf = child(moov, &mdia, b"minf")?;
        let stbl = child(moov, &minf, b"stbl")?;
        Some([t, mdia, minf, stbl])
    })
}
// Place and size of every sample of a track.
fn samples(moov: &[u8], stbl: &Range<usize>) -> Option<Vec<(u64, usize)>> {
    let sizes = child(moov, stbl, b"stsz")?;
    let (one, count) = (
        u32at(moov, sizes.start + 12)? as usize,
        u32at(moov, sizes.start + 16)? as usize,
    );
    if count > 20_000 {
        return None;
    }
    let runs = child(moov, stbl, b"stsc")?;
    let runs: Vec<(u32, u32)> = (0..u32at(moov, runs.start + 12)? as usize)
        .map(|i| {
            let at = runs.start + 16 + i * 12;
            Some((u32at(moov, at)?, u32at(moov, at + 4)?))
        })
        .collect::<Option<_>>()?;
    let (table, wide) = match child(moov, stbl, b"stco") {
        Some(t) => (t, false),
        None => (child(moov, stbl, b"co64")?, true),
    };
    let mut out = vec![];
    for chunk in 0..u32at(moov, table.start + 12)? as usize {
        let mut at = if wide {
            let i = table.start + 16 + chunk * 8;
            (u32at(moov, i)? as u64) << 32 | u32at(moov, i + 4)? as u64
        } else {
            u32at(moov, table.start + 16 + chunk * 4)? as u64
        };
        let held = runs.iter().rev().find(|x| x.0 as usize <= chunk + 1)?.1;
        for _ in 0..held {
            if out.len() == count {
                break;
            }
            let size = match one {
                0 => u32at(moov, sizes.start + 20 + out.len() * 4)? as usize,
                n => n,
            };
            out.push((at, size));
            at += size as u64;
        }
    }
    (out.len() == count).then_some(out)
}
fn sample(title: &str) -> Vec<u8> {
    let mut end = title.len().min(60_000);
    while !title.is_char_boundary(end) {
        end -= 1
    }
    let mut out = (end as u16).to_be_bytes().to_vec();
    out.extend(&title.as_bytes()[..end]);
    // The text is UTF-8.
    out.extend(atom(b"encd", &[&256u32.to_be_bytes()]));
    out
}
// New titles in the chapter track and in Nero's list, if there is one. Gives
// the new moov and the text samples; `aim` sets where they will be.
fn rename(f: &mut File, moov: &[u8], titles: &[String]) -> Option<(Vec<u8>, Vec<u8>)> {
    let Some([trak, mdia, minf, stbl]) = text_track(moov) else {
        // Some files have only Nero's list, and it must list these chapters.
        let r = child(moov, &(0..moov.len()), b"udta")?;
        nero(&moov[child(moov, &r, b"chpl")?], titles)?;
        return Some((nero_list(moov, titles)??, vec![]));
    };
    let old = samples(moov, &stbl)?;
    // A sample without text only fills the time before the first chapter.
    let mut empty = vec![];
    for (at, size) in &old {
        let mut head = [0; 2];
        if *size >= 2 {
            f.seek(SeekFrom::Start(*at)).ok()?;
            f.read_exact(&mut head).ok()?;
        }
        empty.push(head == [0; 2]);
    }
    let all = old.len() == titles.len();
    if !all && empty.iter().filter(|e| !**e).count() != titles.len() {
        return None;
    }
    let mut names = titles.iter();
    let new: Vec<Vec<u8>> = empty
        .iter()
        .map(|e| {
            sample(if *e && !all {
                ""
            } else {
                names.next().map_or("", |s| s.as_str())
            })
        })
        .collect();
    let count = (new.len() as u32).to_be_bytes();
    let mut table = atom(b"stbl", &[]);
    for (kind, r) in boxes(moov, stbl.start + 8..stbl.end)?.0 {
        match &kind {
            b"stsz" => {
                let sizes: Vec<u8> = new
                    .iter()
                    .flat_map(|s| (s.len() as u32).to_be_bytes())
                    .collect();
                table.extend(atom(b"stsz", &[&[0; 8], &count, &sizes]))
            }
            b"stsc" => {
                let one = 1u32.to_be_bytes();
                table.extend(atom(b"stsc", &[&[0; 4], &one, &one, &count, &one]))
            }
            b"stco" | b"co64" => {
                table.extend(atom(b"co64", &[&[0; 4], &1u32.to_be_bytes(), &[0; 8]]))
            }
            b"stz2" => return None,
            _ => table.extend(&moov[r]),
        }
    }
    let n = u32::try_from(table.len()).ok()?;
    table[..4].copy_from_slice(&n.to_be_bytes());
    let mut out = moov[..stbl.start].to_vec();
    out.extend(&table);
    out.extend(&moov[stbl.end..]);
    let delta = table.len() as i64 - stbl.len() as i64;
    for at in [0, trak.start, mdia.start, minf.start] {
        let n = u32::try_from(u32at(&out, at)? as i64 + delta).ok()?;
        out[at..at + 4].copy_from_slice(&n.to_be_bytes());
    }
    if let Some(x) = nero_list(&out, titles) {
        out = x?
    }
    Some((out, new.concat()))
}
// None when moov has no such list. A list of other chapters is dropped.
fn nero_list(moov: &[u8], titles: &[String]) -> Option<Option<Vec<u8>>> {
    let r = child(moov, &(0..moov.len()), b"udta")?;
    child(moov, &r, b"chpl")?;
    Some(put(moov, 8, b"udta", |u| {
        put(u?, 8, b"chpl", |c| {
            Some(nero(c?, titles).unwrap_or_default())
        })
    }))
}
// Nero's list with new titles; None when it lists other chapters.
fn nero(b: &[u8], titles: &[String]) -> Option<Vec<u8>> {
    let mut i = if *b.get(8)? == 1 { 16 } else { 12 };
    if *b.get(i)? as usize != titles.len() {
        return None;
    }
    i += 1;
    let mut out = b[..i].to_vec();
    for t in titles {
        out.extend(b.get(i..i + 8)?);
        i += 9 + *b.get(i + 8)? as usize;
        let mut end = t.len().min(255);
        while !t.is_char_boundary(end) {
            end -= 1
        }
        out.push(end as u8);
        out.extend(&t.as_bytes()[..end]);
    }
    let n = u32::try_from(out.len()).ok()?;
    out[..4].copy_from_slice(&n.to_be_bytes());
    Some(out)
}
fn aim(moov: &mut [u8], at: u64) -> Option<()> {
    let table = child(moov, &text_track(moov)?[3], b"co64")?;
    moov.get_mut(table.start + 16..table.start + 24)?
        .copy_from_slice(&at.to_be_bytes());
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
/// Writes `src` with the edits, and with new chapter titles if given, to
/// `out`. `src` is only read.
pub fn copy(
    src: &Path,
    out: &Path,
    edits: &[Edit],
    titles: Option<&[String]>,
    stop: &Stop,
    progress: impl Fn(f32),
) -> Result<()> {
    let mut f = File::open(src).map_err(err)?;
    let (at, old, len) = movie(&mut f).ok_or_else(invalid)?;
    let (named, text) = match titles {
        Some(t) => rename(&mut f, &old, t).ok_or_else(invalid)?,
        None => (old.clone(), vec![]),
    };
    let mut new = edit(&named, edits).ok_or_else(invalid)?;
    let end = at + old.len() as u64;
    let delta = new.len() as i64 - old.len() as i64;
    shift(&mut new, end, delta).ok_or_else(invalid)?;
    if !text.is_empty() {
        aim(&mut new, len.saturating_add_signed(delta) + 8).ok_or_else(invalid)?;
    }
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
    if !text.is_empty() {
        w.write_all(&atom(b"mdat", &[&text])).map_err(err)?;
    }
    w.sync_all().map_err(err)
}
