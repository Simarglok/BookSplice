// Kindle books without DRM (MOBI, AZW, AZW3) to EPUB 3, without
// dependencies, shared by the desktop app and the web app (web/epub.rs).
//
// A Kindle book is a Palm database. Record 0 holds the MOBI header and the
// EXTH metadata; the text follows in compressed records, then pictures,
// fonts and indexes. Old books (KF6, "MOBI") are one HTML text with page
// breaks and byte-offset links. New books (KF8, "AZW3") keep the files of
// the EPUB they were made from: skeletons with fragments inserted, styles in
// separate flows, and kindle: links to positions, pictures and flows. A
// MOBI file may hold both; the KF8 part is used then.
use crate::epub::{self, Error, Meta};
use crate::html::{self, Html};
use crate::pack::{self, Item, Toc};
use std::collections::{HashMap, HashSet};

const PIECE: usize = 200_000;
const NONE: u32 = 0xffff_ffff;

fn broken(ru: bool, en: &str, ruf: &str) -> Error {
    Error::Broken(if ru { ruf.into() } else { en.into() })
}

/// A Kindle book in the MOBI container (MOBI, AZW, AZW3, PRC).
pub fn is_mobi(d: &[u8]) -> bool {
    d.get(60..68) == Some(b"BOOKMOBI")
}
/// The newer Kindle format, which BookSplice does not read.
pub fn is_kfx(d: &[u8]) -> bool {
    d.starts_with(b"CONT") || d.starts_with(b"\xeaDRMION\xee")
}
/// Topaz, an old Kindle format for scanned books.
pub fn is_topaz(d: &[u8]) -> bool {
    d.starts_with(b"TPZ")
}

fn be16(d: &[u8], o: usize) -> u32 {
    d.get(o..o + 2)
        .map_or(0, |b| u16::from_be_bytes([b[0], b[1]]) as u32)
}
fn be32(d: &[u8], o: usize) -> u32 {
    d.get(o..o + 4)
        .map_or(NONE, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

struct Palm<'a> {
    d: &'a [u8],
    offs: Vec<usize>,
}
impl<'a> Palm<'a> {
    fn new(d: &'a [u8]) -> Option<Self> {
        let n = be16(d, 76) as usize;
        let mut offs = Vec::with_capacity(n + 1);
        for i in 0..n {
            let o = be32(d, 78 + i * 8) as usize;
            if o > d.len() || offs.last().is_some_and(|&l| o < l) {
                return None;
            }
            offs.push(o);
        }
        offs.push(d.len());
        (n > 0).then_some(Palm { d, offs })
    }
    fn len(&self) -> usize {
        self.offs.len() - 1
    }
    fn rec(&self, i: usize) -> &'a [u8] {
        if i + 1 < self.offs.len() {
            &self.d[self.offs[i]..self.offs[i + 1]]
        } else {
            &[]
        }
    }
}

struct Header<'a> {
    compression: u32,
    text_len: usize,
    text_records: usize,
    encryption: u32,
    version: u32,
    utf8: bool,
    full_name: &'a [u8],
    locale: u32,
    first_image: u32,
    extra_flags: u32,
    ncx: u32,
    fdst: u32,
    frag: u32,
    skel: u32,
    exth: Vec<(u32, &'a [u8])>,
}
fn header(r: &[u8]) -> Option<Header<'_>> {
    if r.get(16..20) != Some(b"MOBI") {
        return None;
    }
    let len = be32(r, 20) as usize;
    let version = be32(r, 36);
    let at = |o: usize| if len + 16 > o { be32(r, o) } else { NONE };
    let name_off = be32(r, 84) as usize;
    let name_len = be32(r, 88) as usize;
    let mut exth = vec![];
    if be32(r, 128) & 0x40 != 0 {
        let e = 16 + len;
        if r.get(e..e + 4) == Some(b"EXTH") {
            let count = be32(r, e + 8) as usize;
            let mut o = e + 12;
            for _ in 0..count.min(10_000) {
                let t = be32(r, o);
                let l = be32(r, o + 4) as usize;
                if l < 8 || o + l > r.len() {
                    break;
                }
                exth.push((t, &r[o + 8..o + l]));
                o += l;
            }
        }
    }
    Some(Header {
        compression: be16(r, 0),
        text_len: be32(r, 4) as usize,
        text_records: be16(r, 8) as usize,
        encryption: be16(r, 12),
        version,
        utf8: be32(r, 28) == 65001,
        full_name: r.get(name_off..name_off + name_len).unwrap_or(&[]),
        locale: be32(r, 92),
        first_image: be32(r, 108),
        extra_flags: if len >= 0xe4 { be16(r, 0xf2) } else { 0 },
        ncx: at(0xf4),
        fdst: if version >= 8 { at(0xc0) } else { NONE },
        frag: if version >= 8 { at(0xf8) } else { NONE },
        skel: if version >= 8 { at(0xfc) } else { NONE },
        exth,
    })
}
impl Header<'_> {
    fn text(&self, utf8: bool, b: &[u8]) -> String {
        if utf8 {
            String::from_utf8_lossy(b).into_owned()
        } else {
            html::cp1252(b)
        }
    }
    fn exth_all(&self, t: u32) -> impl Iterator<Item = String> + '_ {
        self.exth
            .iter()
            .filter(move |(k, _)| *k == t)
            .map(|(_, v)| self.text(self.utf8, v).trim().to_string())
            .filter(|s| !s.is_empty())
    }
    fn exth(&self, t: u32) -> Option<String> {
        self.exth_all(t).next()
    }
    fn exth_u32(&self, t: u32) -> Option<u32> {
        self.exth
            .iter()
            .find(|(k, v)| *k == t && v.len() == 4)
            .map(|(_, v)| be32(v, 0))
            .filter(|&v| v != NONE)
    }
}

// ---------------------------------------------------------------- text

fn palmdoc(src: &[u8], out: &mut Vec<u8>) {
    let start = out.len();
    let mut i = 0;
    while i < src.len() {
        let c = src[i];
        i += 1;
        match c {
            0 | 0x09..=0x7f => out.push(c),
            1..=8 => {
                let n = (c as usize).min(src.len() - i);
                out.extend_from_slice(&src[i..i + n]);
                i += n;
            }
            0xc0..=0xff => {
                out.push(b' ');
                out.push(c ^ 0x80);
            }
            _ => {
                let Some(&next) = src.get(i) else { break };
                i += 1;
                let v = (c as usize) << 8 | next as usize;
                let dist = (v >> 3) & 0x7ff;
                let n = (v & 7) + 3;
                if dist == 0 || dist > out.len() - start {
                    continue;
                }
                for _ in 0..n {
                    out.push(out[out.len() - dist]);
                }
            }
        }
    }
}
// Bytes at the end of a text record that are not text.
fn trailing(r: &[u8], flags: u32) -> usize {
    let mut size = r.len();
    let mut num = 0;
    let mut f = flags >> 1;
    while f != 0 {
        if f & 1 != 0 {
            // A backward variable-width number.
            let (mut v, mut bit, mut p) = (0usize, 0, size - num.min(size));
            while p > 0 {
                let b = r[p - 1];
                v |= ((b & 0x7f) as usize) << bit;
                bit += 7;
                p -= 1;
                if b & 0x80 != 0 || bit >= 28 {
                    break;
                }
            }
            num += v;
        }
        f >>= 1;
    }
    if flags & 1 != 0 && num < size {
        num += (r[size - num - 1] & 3) as usize + 1;
    }
    size = size.min(num);
    size
}
fn raw_text(p: &Palm, base: usize, h: &Header, ru: bool) -> Result<Vec<u8>, Error> {
    if h.encryption != 0 {
        return Err(Error::Drm);
    }
    if h.compression == 17480 {
        return Err(broken(
            ru,
            "this Kindle book uses Huffman compression, which BookSplice does not read",
            "в этой книге Kindle используется сжатие Хаффмана, BookSplice его не читает",
        ));
    }
    if !matches!(h.compression, 1 | 2) {
        return Err(broken(ru, "unknown compression", "неизвестное сжатие"));
    }
    let mut out = Vec::with_capacity(h.text_len.min(64 << 20));
    for i in 1..=h.text_records {
        let r = p.rec(base + i);
        let r = &r[..r.len() - trailing(r, h.extra_flags).min(r.len())];
        if h.compression == 2 {
            palmdoc(r, &mut out);
        } else {
            out.extend_from_slice(r);
        }
        if out.len() > 512 << 20 {
            return Err(broken(ru, "the text is too large", "текст слишком большой"));
        }
    }
    out.truncate(h.text_len.max(1).min(out.len()));
    Ok(out)
}

// ---------------------------------------------------------------- indexes

fn vwi(d: &[u8], o: &mut usize) -> u32 {
    let mut v: u32 = 0;
    while let Some(&b) = d.get(*o) {
        *o += 1;
        v = v.wrapping_shl(7) | (b & 0x7f) as u32;
        if b & 0x80 != 0 {
            break;
        }
    }
    v
}
struct Entry {
    label: Vec<u8>,
    tags: HashMap<u8, Vec<u32>>,
}
struct Index {
    entries: Vec<Entry>,
    cncx: HashMap<u32, Vec<u8>>,
}
fn index(p: &Palm, abs: usize) -> Option<Index> {
    let d = p.rec(abs);
    if !d.starts_with(b"INDX") {
        return None;
    }
    let hlen = be32(d, 4) as usize;
    let count = be32(d, 24) as usize;
    let nctoc = be32(d, 52) as usize;
    // The tag table.
    if d.get(hlen..hlen + 4) != Some(b"TAGX") {
        return None;
    }
    let first = be32(d, hlen + 4) as usize;
    let cbytes = be32(d, hlen + 8) as usize;
    let mut table = vec![];
    let mut o = hlen + 12;
    while o + 4 <= hlen + first && o + 4 <= d.len() {
        table.push((d[o], d[o + 1], d[o + 2], d[o + 3]));
        o += 4;
    }
    let mut cncx = HashMap::new();
    for j in 0..nctoc {
        let c = p.rec(abs + count + 1 + j);
        let mut o = 0;
        while o < c.len() && c[o] != 0 {
            let at = o;
            let n = vwi(c, &mut o) as usize;
            let end = (o + n).min(c.len());
            cncx.insert((at + j * 0x10000) as u32, c[o..end].to_vec());
            o = end;
        }
    }
    let mut entries = vec![];
    for k in 1..=count.min(10_000) {
        let r = p.rec(abs + k);
        if !r.starts_with(b"INDX") {
            break;
        }
        let idxt = be32(r, 20) as usize;
        let n = be32(r, 24) as usize;
        let mut pos: Vec<usize> = (0..n.min(65_536))
            .map(|j| be16(r, idxt + 4 + 2 * j) as usize)
            .collect();
        pos.push(idxt);
        for j in 0..pos.len() - 1 {
            let (s, e) = (pos[j], pos[j + 1].min(r.len()));
            if s >= e {
                continue;
            }
            let ll = r[s] as usize;
            let label = r.get(s + 1..s + 1 + ll).unwrap_or(&[]).to_vec();
            let start = s + 1 + ll;
            // Which tags are present, and how many values each has.
            let mut present: Vec<(u8, Option<usize>, Option<usize>, u8)> = vec![];
            let mut ci = 0;
            for &(tag, per, mask, end) in &table {
                if end == 1 {
                    ci += 1;
                    continue;
                }
                let Some(&cb) = r.get(start + ci) else { break };
                let mut v = cb & mask;
                if v == 0 {
                    continue;
                }
                if v == mask && mask.count_ones() > 1 {
                    present.push((tag, None, Some(0), per));
                } else {
                    let mut m = mask;
                    while m & 1 == 0 {
                        m >>= 1;
                        v >>= 1;
                    }
                    present.push((tag, Some(v as usize), None, per));
                }
            }
            let mut o = start + cbytes;
            // Byte counts for multi-bit masks come first.
            for t in present.iter_mut() {
                if t.2.is_some() {
                    t.2 = Some(vwi(r, &mut o) as usize);
                }
            }
            let mut tags = HashMap::new();
            for (tag, count, bytes, per) in present {
                let mut vals = vec![];
                match (count, bytes) {
                    (Some(c), _) => {
                        for _ in 0..c * per as usize {
                            if o >= e {
                                break;
                            }
                            vals.push(vwi(r, &mut o));
                        }
                    }
                    (None, Some(b)) => {
                        let stop = (o + b).min(e);
                        while o < stop {
                            vals.push(vwi(r, &mut o));
                        }
                    }
                    _ => {}
                }
                tags.insert(tag, vals);
            }
            entries.push(Entry { label, tags });
        }
    }
    Some(Index { entries, cncx })
}
impl Entry {
    fn get(&self, tag: u8, k: usize) -> Option<u32> {
        self.tags.get(&tag).and_then(|v| v.get(k)).copied()
    }
}

fn base32(s: &str) -> Option<u32> {
    let mut v: u32 = 0;
    for c in s.chars() {
        v = v.checked_mul(32)?.checked_add(c.to_digit(32)?)?;
    }
    Some(v)
}

// ---------------------------------------------------------------- metadata

fn language(h: &Header) -> String {
    if let Some(l) = h.exth(524) {
        return l.split(['_', ' ']).next().unwrap_or("").to_string();
    }
    match h.locale & 0xff {
        0x09 => "en",
        0x19 => "ru",
        0x07 => "de",
        0x0c => "fr",
        0x0a => "es",
        0x10 => "it",
        0x13 => "nl",
        0x15 => "pl",
        0x16 => "pt",
        0x22 => "uk",
        0x23 => "be",
        0x04 => "zh",
        0x11 => "ja",
        0x12 => "ko",
        0x05 => "cs",
        0x1d => "sv",
        0x0b => "fi",
        0x06 => "da",
        0x14 => "no",
        0x1f => "tr",
        _ => "",
    }
    .to_string()
}
fn meta(h: &Header) -> Meta {
    let mut authors = vec![];
    for a in h.exth_all(100) {
        for x in a.split([';', '&']) {
            let x = x.trim();
            if !x.is_empty() && !authors.iter().any(|y: &String| y == x) {
                authors.push(x.to_string());
            }
        }
    }
    let mut subjects = vec![];
    for s in h.exth_all(105) {
        for x in s.split(';') {
            let x = x.trim();
            if !x.is_empty() && !subjects.iter().any(|y: &String| y == x) {
                subjects.push(x.to_string());
            }
        }
    }
    let date = h
        .exth(106)
        .map(|d| {
            let d = d.trim();
            let ymd = d.len() >= 10
                && d.as_bytes()[4] == b'-'
                && d.as_bytes()[7] == b'-'
                && d[..4]
                    .bytes()
                    .chain(d[5..7].bytes())
                    .chain(d[8..10].bytes())
                    .all(|b| b.is_ascii_digit());
            if ymd {
                d[..10].to_string()
            } else {
                d.chars().take_while(|c| c.is_ascii_digit()).collect()
            }
        })
        // Calibre writes year 101 for an unknown date.
        .filter(|d| d.len() >= 4 && d[..4].parse::<u32>().is_ok_and(|y| y >= 1000))
        .unwrap_or_default();
    let title = h
        .exth(503)
        .unwrap_or_else(|| h.text(h.utf8, h.full_name).trim().to_string());
    Meta {
        title: title.split_whitespace().collect::<Vec<_>>().join(" "),
        authors,
        series: String::new(),
        series_index: String::new(),
        language: language(h),
        publisher: h.exth(101).unwrap_or_default(),
        date,
        isbn: h.exth(104).unwrap_or_default(),
        description: h.exth(103).map(|d| html::plain(&d)).unwrap_or_default(),
        subjects,
    }
}

fn open<'a>(d: &'a [u8], ru: bool) -> Result<(Palm<'a>, usize, Header<'a>, Header<'a>), Error> {
    if is_kfx(d) {
        return Err(broken(
            ru,
            "KFX books are not supported. Calibre with the KFX Input plugin can convert them to EPUB",
            "книги KFX не поддерживаются. Calibre с дополнением KFX Input умеет конвертировать их в EPUB",
        ));
    }
    if is_topaz(d) {
        return Err(broken(
            ru,
            "Topaz books are not supported",
            "книги Topaz не поддерживаются",
        ));
    }
    let bad = || broken(ru, "this is not a Kindle book", "это не книга Kindle");
    if !is_mobi(d) {
        return Err(bad());
    }
    let p = Palm::new(d).ok_or_else(bad)?;
    let h6 = header(p.rec(0)).ok_or_else(bad)?;
    if h6.encryption != 0 {
        return Err(Error::Drm);
    }
    // A joint file: the KF8 part starts at the record EXTH 121 names.
    let kf8 = h6
        .exth_u32(121)
        .map(|b| b as usize)
        .filter(|&b| b > 0 && b < p.len())
        .and_then(|b| header(p.rec(b)).filter(|h| h.version >= 8).map(|h| (b, h)));
    let (base, h) = match kf8 {
        Some((b, h)) => (b, h),
        None => (0, header(p.rec(0)).ok_or_else(bad)?),
    };
    if h.encryption != 0 {
        return Err(Error::Drm);
    }
    Ok((p, base, h6, h))
}

/// The metadata of a Kindle book without reading its text.
pub fn describe(d: &[u8], ru: bool) -> Result<Meta, Error> {
    let (_, _, h6, _) = open(d, ru)?;
    Ok(meta(&h6))
}

// ---------------------------------------------------------------- resources

fn sniff(b: &[u8]) -> Option<(&'static str, &'static str)> {
    match b {
        [0xff, 0xd8, ..] => Some(("image/jpeg", "jpg")),
        [0x89, b'P', b'N', b'G', ..] => Some(("image/png", "png")),
        [b'G', b'I', b'F', ..] => Some(("image/gif", "gif")),
        _ if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" => {
            Some(("image/webp", "webp"))
        }
        _ => None,
    }
}
// A font record: optionally XOR-obfuscated, optionally zlib-compressed.
fn font(r: &[u8]) -> Option<(Vec<u8>, &'static str, &'static str)> {
    let size = be32(r, 4) as usize;
    let flags = be32(r, 8);
    let start = be32(r, 12) as usize;
    let xor_len = be32(r, 16) as usize;
    let xor_start = be32(r, 20) as usize;
    let mut data = r.get(start..)?.to_vec();
    if flags & 2 != 0 && xor_len > 0 {
        let key = r.get(xor_start..xor_start + xor_len)?;
        for (i, b) in data.iter_mut().take(1040).enumerate() {
            *b ^= key[i % xor_len];
        }
    }
    if flags & 1 != 0 {
        data = epub::inflate(data.get(2..)?, size.max(1) * 2).ok()?;
    }
    match data.get(..4)? {
        b"\0\x01\0\0" | b"true" => Some((data, "font/ttf", "ttf")),
        b"OTTO" => Some((data, "font/otf", "otf")),
        _ => None,
    }
}

struct Res<'a> {
    p: &'a Palm<'a>,
    base: usize, // record of resource 1
    flows: Vec<Vec<u8>>,
    utf8: bool,
    map: HashMap<u32, Option<String>>,
    flow_map: HashMap<u32, Option<String>>,
    files: Vec<Item>,
}
impl Res<'_> {
    // Resource n (from 1): a picture or a font, by its path in OEBPS.
    fn embed(&mut self, n: u32) -> Option<String> {
        if let Some(v) = self.map.get(&n) {
            return v.clone();
        }
        let r = (n as usize)
            .checked_sub(1)
            .and_then(|k| self.base.checked_add(k))
            .map_or(&[][..], |i| self.p.rec(i));
        let v = if r.is_empty() {
            None
        } else if r.starts_with(b"FONT") {
            font(r).map(|(bytes, media, ext)| {
                let path = format!("fonts/font{n:04}.{ext}");
                self.files.push(Item {
                    path: path.clone(),
                    media: media.into(),
                    bytes,
                });
                path
            })
        } else {
            sniff(r).map(|(media, ext)| {
                let path = format!("images/img{n:04}.{ext}");
                self.files.push(Item {
                    path: path.clone(),
                    media: media.into(),
                    bytes: r.to_vec(),
                });
                path
            })
        };
        self.map.insert(n, v.clone());
        v
    }
    // Flow n: a stylesheet or an SVG picture.
    fn flow(&mut self, n: u32, mime: &str) -> Option<String> {
        if let Some(v) = self.flow_map.get(&n) {
            return v.clone();
        }
        self.flow_map.insert(n, None);
        let data = self.flows.get(n as usize)?.clone();
        let text = if self.utf8 {
            String::from_utf8_lossy(&data).into_owned()
        } else {
            html::cp1252(&data)
        };
        let svg = mime.contains("svg") || text.trim_start().starts_with("<svg");
        let (path, media, prefix) = if svg {
            (format!("images/flow{n:04}.svg"), "image/svg+xml", "../")
        } else if mime.is_empty() || mime.contains("css") {
            (format!("styles/flow{n:04}.css"), "text/css", "../")
        } else {
            return None;
        };
        let body = self.rewrite(&text, prefix);
        self.files.push(Item {
            path: path.clone(),
            media: media.into(),
            bytes: body.into_bytes(),
        });
        self.flow_map.insert(n, Some(path.clone()));
        Some(path)
    }
    // A kindle:embed or kindle:flow link as a path from `prefix`.
    fn link(&mut self, url: &str, prefix: &str) -> Option<String> {
        let (body, query) = url.split_once('?').unwrap_or((url, ""));
        let mime = query.strip_prefix("mime=").unwrap_or("");
        if let Some(n) = body.strip_prefix("kindle:embed:") {
            return self.embed(base32(n)?).map(|p| format!("{prefix}{p}"));
        }
        if let Some(n) = body.strip_prefix("kindle:flow:") {
            return self.flow(base32(n)?, mime).map(|p| format!("{prefix}{p}"));
        }
        None
    }
    // kindle: links inside a stylesheet or an SVG flow.
    fn rewrite(&mut self, s: &str, prefix: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(i) = rest.find("kindle:") {
            out.push_str(&rest[..i]);
            let tail = &rest[i..];
            let end = tail
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | ')' | '<' | '>' | ';' | ',')
                })
                .unwrap_or(tail.len());
            let url = &tail[..end];
            match self.link(url, prefix) {
                Some(p) => out.push_str(&p),
                None => out.push_str("missing"),
            }
            rest = &tail[end..];
        }
        out.push_str(rest);
        out
    }
}

// An SVG flow shown with <img> goes into the page itself: pictures inside
// an SVG image are not loaded, so the cover would be blank.
fn inline_svg(src: &str, flows: &[Vec<u8>], utf8: bool) -> String {
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while let Some(at) = html::find_ci(b, i, b"<img") {
        let end = src[at..].find('>').map_or(src.len(), |j| at + j + 1);
        let tag = &src[at..end];
        let svg = tag.find("kindle:flow:").and_then(|f| {
            let digits: String = tag[f + 12..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            let data = flows.get(base32(&digits)? as usize)?;
            let t = if utf8 {
                String::from_utf8_lossy(data).into_owned()
            } else {
                html::cp1252(data)
            };
            let start = html::find_ci(t.as_bytes(), 0, b"<svg")?;
            t[..start]
                .trim_start()
                .starts_with("<?xml")
                .then_some(())
                .or(t[..start].trim().is_empty().then_some(()))?;
            Some(t[start..].to_string())
        });
        out.push_str(&src[i..at]);
        match svg {
            Some(s) => out.push_str(&s),
            None => out.push_str(tag),
        }
        i = end;
    }
    out.push_str(&src[i..]);
    out
}

// ---------------------------------------------------------------- pages

const KF6_CSS: &str = "body{margin:0 2%}p{margin:0;text-indent:1.5em}img{max-width:100%}\n";

fn page(
    lang: &str,
    title: &str,
    links: &[String],
    styles: &[String],
    body_attrs: &str,
    body: &str,
) -> String {
    let mut head = String::new();
    for l in links {
        head.push_str(&format!(
            "<link rel=\"stylesheet\" type=\"text/css\" href=\"{}\"/>",
            html::escape(l)
        ));
    }
    for s in styles {
        head.push_str(&format!(
            "<style>{}</style>",
            s.replace('&', "&amp;").replace('<', "&lt;")
        ));
    }
    let lang = html::escape(lang);
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{lang}\" lang=\"{lang}\">\n<head><meta charset=\"utf-8\"/><title>{}</title>{head}</head>\n<body{body_attrs}>\n{body}\n</body>\n</html>\n",
        html::escape(title)
    )
}

// Links between pages are written as \x01doc#id\x02 while converting and
// filled in once every page has its file name.
fn marker(doc: usize, id: &str) -> String {
    format!("\u{1}{doc}#{id}\u{2}")
}
fn fill(s: &str, ids: &HashMap<(usize, String), String>, first: &HashMap<usize, String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('\u{1}') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let end = tail.find('\u{2}').unwrap_or(tail.len());
        let m = &tail[..end];
        let (doc, id) = m.split_once('#').unwrap_or((m, ""));
        let doc: usize = doc.parse().unwrap_or(usize::MAX);
        let target = match ids.get(&(doc, id.to_string())) {
            Some(f) => format!("{f}#{}", html::escape(id)),
            None => first.get(&doc).cloned().unwrap_or_default(),
        };
        out.push_str(&target);
        rest = tail.get(end + 1..).unwrap_or("");
    }
    out.push_str(rest);
    out
}

struct Doc {
    html: Html,
    from: usize, // document number for links
}

fn headings_toc(pages: &[(String, String)]) -> Vec<Toc> {
    let mut toc = vec![];
    for (file, body) in pages {
        for h in ["<h1", "<h2", "<h3"] {
            if let Some(i) = body.find(h) {
                let close = format!("</{}", &h[1..]);
                let start = body[i..].find('>').map_or(body.len(), |j| i + j + 1);
                let end = body[start..].find(&close).map_or(body.len(), |j| start + j);
                let t = html::plain(&body[start..end]).replace("\n\n", " ");
                if !t.is_empty() {
                    toc.push(Toc {
                        title: t.chars().take(200).collect(),
                        href: file.clone(),
                        depth: 0,
                    });
                }
                break;
            }
        }
    }
    toc
}

/// An EPUB 3 made from a Kindle book, metadata included, and the format it
/// was: "AZW3" or "MOBI".
pub fn convert(d: &[u8], modified: &str, ru: bool) -> Result<(Vec<u8>, &'static str), Error> {
    let (p, base, h6, h) = open(d, ru)?;
    let mut m = meta(&h6);
    if m.language.is_empty() {
        m.language = language(&h);
    }
    let lang = if m.language.is_empty() {
        "und".to_string()
    } else {
        m.language.clone()
    };
    let text = raw_text(&p, base, &h, ru)?;
    let kf8 = h.version >= 8;
    // Pictures and fonts count from the first picture of the first header.
    let res_base = if h6.first_image != NONE && h6.first_image != 0 {
        h6.first_image as usize
    } else if h.first_image != NONE {
        base + h.first_image as usize
    } else {
        usize::MAX
    };
    let ncx = if h.ncx != NONE {
        index(&p, base + h.ncx as usize)
    } else {
        None
    };
    let mut res = Res {
        p: &p,
        base: res_base,
        flows: vec![],
        utf8: h.utf8,
        map: HashMap::new(),
        flow_map: HashMap::new(),
        files: vec![],
    };
    let mut docs: Vec<Doc> = vec![];
    let mut toc_targets: Vec<(String, usize, String, usize)> = vec![]; // title, doc, id, depth
    let label = |e: &Entry, ncx: &Index| {
        e.get(3, 0)
            .and_then(|o| ncx.cncx.get(&o))
            .map(|b| h.text(h.utf8, b))
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };

    if kf8 {
        // Flows: the text and its stylesheets.
        let mut flows = vec![];
        let fd = if h.fdst != NONE {
            p.rec(base + h.fdst as usize)
        } else {
            &[]
        };
        if fd.starts_with(b"FDST") {
            let n = be32(fd, 8) as usize;
            for k in 0..n.min(10_000) {
                let s = be32(fd, 12 + 8 * k) as usize;
                let e = be32(fd, 16 + 8 * k) as usize;
                flows.push(text.get(s..e.min(text.len())).unwrap_or(&[]).to_vec());
            }
        }
        if flows.is_empty() {
            flows.push(text.clone());
        }
        let main = std::mem::take(&mut flows[0]);
        res.flows = flows;
        // Parts: each skeleton with its fragments inserted.
        let skel = if h.skel != NONE {
            index(&p, base + h.skel as usize)
        } else {
            None
        };
        let frag = if h.frag != NONE {
            index(&p, base + h.frag as usize)
        } else {
            None
        };
        // Fragment: insert position, length.
        let frags: Vec<(usize, usize)> = frag
            .as_ref()
            .map(|f| {
                f.entries
                    .iter()
                    .map(|e| {
                        (
                            String::from_utf8_lossy(&e.label)
                                .trim()
                                .parse()
                                .unwrap_or(0),
                            e.get(6, 1).unwrap_or(0) as usize,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut parts: Vec<(Vec<u8>, usize, usize)> = vec![]; // bytes, start, end
        match &skel {
            Some(s) if !s.entries.is_empty() => {
                let mut fi = 0;
                for e in &s.entries {
                    let count = e.get(1, 0).unwrap_or(0) as usize;
                    let start = e.get(6, 0).unwrap_or(0) as usize;
                    let len = e.get(6, 1).unwrap_or(0) as usize;
                    let mut at = (start + len).min(main.len());
                    let mut part = main.get(start.min(main.len())..at).unwrap_or(&[]).to_vec();
                    for _ in 0..count {
                        let Some(&(ins, flen)) = frags.get(fi) else {
                            break;
                        };
                        fi += 1;
                        let piece = main.get(at..(at + flen).min(main.len())).unwrap_or(&[]);
                        let pos = ins.saturating_sub(start).min(part.len());
                        part.splice(pos..pos, piece.iter().copied());
                        at += flen;
                    }
                    parts.push((part, start, at));
                }
            }
            _ => parts.push((main.clone(), 0, main.len())),
        }
        // Link targets: kindle:pos:fid:F:off:O is fragment F's insert
        // position plus O, inside some part; the target is the nearest
        // element with an id (or a Kindle aid) at or before it.
        let mut anchors: Vec<Vec<(usize, bool, String)>> = vec![]; // per part: tag start, is body, id
        for (b, _, _) in &parts {
            let mut list = vec![];
            let mut i = 0;
            while let Some(j) = b[i..].iter().position(|&c| c == b'<') {
                let s = i + j;
                let e = b[s..]
                    .iter()
                    .position(|&c| c == b'>')
                    .map_or(b.len(), |k| s + k + 1);
                let tag = &b[s..e];
                if tag.len() > 5 && tag[..5].eq_ignore_ascii_case(b"<body") {
                    list.push((s, true, String::new()));
                } else if tag.get(1).is_some_and(|c| c.is_ascii_alphabetic())
                    && !tag[..tag.len().min(6)].eq_ignore_ascii_case(b"<meta ")
                {
                    let t = String::from_utf8_lossy(tag);
                    let attr = |name: &str| -> Option<String> {
                        let lower = t.to_ascii_lowercase();
                        let k = lower.find(&format!(" {name}="))? + name.len() + 2;
                        let q = t[k..].chars().next()?;
                        if q == '"' || q == '\'' {
                            let v = &t[k + 1..];
                            v.find(q).map(|z| v[..z].to_string())
                        } else {
                            Some(
                                t[k..]
                                    .split(|c: char| c.is_whitespace() || c == '>' || c == '/')
                                    .next()?
                                    .to_string(),
                            )
                        }
                    };
                    if let Some(id) = attr("id").or_else(|| attr("name")) {
                        list.push((s, false, html::decode(&id)));
                    } else if let Some(aid) = attr("aid") {
                        list.push((s, false, format!("aid-{aid}")));
                    }
                }
                i = e;
            }
            anchors.push(list);
        }
        let resolve = |fid: u32, off: u32| -> Option<(usize, String)> {
            let &(ins, _) = frags.get(fid as usize)?;
            let pos = ins + off as usize;
            let k = parts
                .iter()
                .position(|&(_, s, e)| pos >= s && pos < e)
                .or_else(|| parts.iter().rposition(|&(_, s, _)| s <= pos))?;
            let b = &parts[k].0;
            let mut npos = (pos - parts[k].1).min(b.len());
            // Inside a tag, or at its start: count the whole tag.
            let gt = b[npos..].iter().position(|&c| c == b'>').map(|x| npos + x);
            let lt = b[npos..].iter().position(|&c| c == b'<').map(|x| npos + x);
            if let Some(gt) = gt {
                if lt == Some(npos) || lt.is_none_or(|lt| gt < lt) {
                    npos = gt + 1;
                }
            }
            let list = &anchors[k];
            let idx = list.partition_point(|a| a.0 < npos);
            for a in list[..idx].iter().rev() {
                if a.1 {
                    return Some((k, String::new()));
                }
                if !a.2.is_empty() {
                    return Some((k, a.2.clone()));
                }
            }
            Some((k, String::new()))
        };
        let parse_pos = |url: &str| -> Option<(u32, u32)> {
            let r = url.strip_prefix("kindle:pos:fid:")?;
            let (f, rest) = r.split_once(':')?;
            let o = rest.strip_prefix("off:")?;
            let o = o.split(['?', '#']).next()?;
            Some((base32(f)?, base32(o)?))
        };
        // Which aids are linked, so they become ids.
        let mut targets: HashMap<(u32, u32), (usize, String)> = HashMap::new();
        let mut linked: HashSet<(usize, String)> = HashSet::new();
        let mut want = |fid: u32, off: u32, targets: &mut HashMap<(u32, u32), (usize, String)>| {
            if let std::collections::hash_map::Entry::Vacant(v) = targets.entry((fid, off)) {
                if let Some(t) = resolve(fid, off) {
                    if t.1.starts_with("aid-") {
                        linked.insert(t.clone());
                    }
                    v.insert(t);
                }
            }
        };
        for (b, _, _) in &parts {
            let s = String::from_utf8_lossy(b);
            let mut rest: &str = &s;
            while let Some(i) = rest.find("kindle:pos:") {
                let tail = &rest[i..];
                let end = tail.find(['"', '\'', ' ', '>']).unwrap_or(tail.len());
                if let Some((f, o)) = parse_pos(&tail[..end]) {
                    want(f, o, &mut targets);
                }
                rest = &tail[end..];
            }
        }
        if let Some(n) = &ncx {
            for e in &n.entries {
                if let (Some(f), Some(o)) = (e.get(6, 0), e.get(6, 1)) {
                    want(f, o, &mut targets);
                }
            }
        }
        // XHTML.
        for (k, (b, _, _)) in parts.iter().enumerate() {
            let src = if h.utf8 {
                String::from_utf8_lossy(b).into_owned()
            } else {
                html::cp1252(b)
            };
            let src = inline_svg(&src, &res.flows, h.utf8);
            let res = &mut res;
            let targets = &targets;
            let linked = &linked;
            let mut hook = |tag: &str, attrs: &mut Vec<(String, String)>| {
                for (n, v) in attrs.iter_mut() {
                    if !v.starts_with("kindle:") {
                        continue;
                    }
                    if v.starts_with("kindle:pos:") {
                        *v = match parse_pos(v).and_then(|t| targets.get(&t)) {
                            Some((doc, id)) => marker(*doc, id),
                            None => String::new(),
                        };
                    } else if n == "href" || n == "src" || n == "xlink:href" {
                        *v = res.link(v, "").unwrap_or_default();
                    }
                }
                if let Some(aid) = attrs
                    .iter()
                    .find(|(n, _)| n == "aid")
                    .map(|(_, v)| v.clone())
                {
                    let id = format!("aid-{aid}");
                    if !attrs
                        .iter()
                        .any(|(n, _)| n == "id" || (n == "name" && tag == "a"))
                        && linked.contains(&(k, id.clone()))
                    {
                        attrs.push(("id".into(), id));
                    }
                }
            };
            let html = html::xhtml(&src, PIECE, &mut hook);
            docs.push(Doc { html, from: k });
        }
        if let Some(n) = &ncx {
            for e in &n.entries {
                let t = label(e, n);
                let Some((doc, id)) = e.get(6, 0).zip(e.get(6, 1)).and_then(|t| targets.get(&t))
                else {
                    continue;
                };
                if !t.is_empty() {
                    toc_targets.push((t, *doc, id.clone(), e.get(4, 0).unwrap_or(0) as usize));
                }
            }
        }
    } else {
        // KF6: one HTML text. Byte-offset link targets become anchors.
        let mut text = text;
        let mut targets: Vec<usize> = vec![];
        let mut i = 0;
        while let Some(at) = html::find_ci(&text, i, b"filepos=") {
            let mut o = at + 8;
            while o < text.len() && matches!(text[o], b'"' | b'\'') {
                o += 1;
            }
            let digits: String = text[o..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .map(|&c| c as char)
                .collect();
            if let Ok(n) = digits.parse::<usize>() {
                targets.push(n);
            }
            i = o + digits.len().max(1);
        }
        if let Some(n) = &ncx {
            for e in &n.entries {
                if let Some(pos) = e.get(1, 0) {
                    targets.push(pos as usize);
                }
            }
        }
        targets.sort_unstable();
        targets.dedup();
        for &t in targets.iter().rev() {
            let mut at = t.min(text.len());
            // Never inside a tag.
            if let Some(lt) = text[..at].iter().rposition(|&c| c == b'<') {
                if !text[lt..at].contains(&b'>') {
                    at = lt;
                }
            }
            let a = format!("<a id=\"filepos{t}\"></a>");
            text.splice(at..at, a.bytes());
        }
        let start = html::find_ci(&text, 0, b"<body")
            .and_then(|b| text[b..].iter().position(|&c| c == b'>').map(|j| b + j + 1))
            .unwrap_or(0);
        let mut end = text.len();
        let mut s = start;
        while let Some(e) = html::find_ci(&text, s, b"</body") {
            end = e;
            s = e + 1;
        }
        let body = &text[start..end.max(start)];
        // Pages at page breaks; an empty page joins the next one.
        let mut chunks: Vec<&[u8]> = vec![];
        let mut i = 0;
        while let Some(b) = html::find_ci(body, i, b"<mbp:pagebreak") {
            chunks.push(&body[i..b]);
            i = body[b..]
                .iter()
                .position(|&c| c == b'>')
                .map_or(body.len(), |j| b + j + 1);
        }
        chunks.push(&body[i..]);
        let mut carry: Vec<u8> = vec![];
        let mut joined: Vec<Vec<u8>> = vec![];
        for c in chunks {
            carry.extend_from_slice(c);
            let s = String::from_utf8_lossy(&carry);
            let has = !html::plain(&s).is_empty() || html::find_ci(&carry, 0, b"<img").is_some();
            if has {
                joined.push(std::mem::take(&mut carry));
            }
        }
        if !carry.is_empty() {
            match joined.last_mut() {
                Some(l) => l.extend_from_slice(&carry),
                None => joined.push(carry),
            }
        }
        for c in &joined {
            let src = if h.utf8 {
                String::from_utf8_lossy(c).into_owned()
            } else {
                html::cp1252(c)
            };
            let res = &mut res;
            let mut hook = |tag: &str, attrs: &mut Vec<(String, String)>| {
                if tag == "a" {
                    if let Some(k) = attrs.iter().position(|(n, _)| n == "filepos") {
                        let v: String = attrs[k].1.chars().filter(|c| c.is_ascii_digit()).collect();
                        let n: usize = v.parse().unwrap_or(0);
                        attrs.retain(|(n, _)| n != "href");
                        attrs.push(("href".into(), marker(0, &format!("filepos{n}"))));
                    } else if let Some((_, h)) = attrs.iter_mut().find(|(n, _)| n == "href") {
                        if let Some(id) = h.strip_prefix('#') {
                            *h = marker(0, id);
                        }
                    }
                }
                if tag == "img" {
                    let rec = ["recindex", "hirecindex", "lorecindex"]
                        .iter()
                        .find_map(|k| attrs.iter().find(|(n, _)| n == k))
                        .and_then(|(_, v)| v.trim().parse::<u32>().ok());
                    if let Some(n) = rec {
                        attrs.retain(|(n, _)| n != "src");
                        attrs.push(("src".into(), res.embed(n).unwrap_or_default()));
                    }
                }
            };
            let html = html::xhtml(&src, PIECE, &mut hook);
            docs.push(Doc { html, from: 0 });
        }
        if let Some(n) = &ncx {
            for e in &n.entries {
                let t = label(e, n);
                if let (Some(pos), false) = (e.get(1, 0), t.is_empty()) {
                    toc_targets.push((
                        t,
                        0,
                        format!("filepos{pos}"),
                        e.get(4, 0).unwrap_or(0) as usize,
                    ));
                }
            }
        }
    }

    // File names, and where each id ended up.
    let mut ids: HashMap<(usize, String), String> = HashMap::new();
    let mut first: HashMap<usize, String> = HashMap::new();
    let mut pages: Vec<(String, String, usize)> = vec![]; // file, body, doc index
    let mut n = 0;
    for (di, d) in docs.iter().enumerate() {
        for (j, piece) in d.html.pieces.iter().enumerate() {
            let file = format!("part{n:04}.xhtml");
            n += 1;
            first.entry(d.from).or_insert_with(|| file.clone());
            for id in &d.html.ids[j] {
                ids.entry((d.from, id.clone()))
                    .or_insert_with(|| file.clone());
            }
            pages.push((file, piece.clone(), di));
        }
    }
    if pages.is_empty() {
        return Err(broken(ru, "the book has no text", "в книге нет текста"));
    }
    let title = if m.title.is_empty() {
        docs.iter()
            .map(|d| d.html.title.clone())
            .find(|t| !t.is_empty())
            .unwrap_or_default()
    } else {
        m.title.clone()
    };
    m.title = title.clone();
    let filled: Vec<(String, String)> = pages
        .iter()
        .map(|(f, b, di)| {
            let d = &docs[*di];
            let body = fill(b, &ids, &first);
            let mut links: Vec<String> = d
                .html
                .links
                .iter()
                .filter(|l| !l.is_empty())
                .cloned()
                .collect();
            if !kf8 {
                links.insert(0, "style.css".into());
            }
            let attrs = fill(&d.html.body_attrs, &ids, &first);
            (
                f.clone(),
                page(&lang, &title, &links, &d.html.styles, &attrs, &body),
            )
        })
        .collect();

    // Table of contents.
    let mut toc: Vec<Toc> = toc_targets
        .into_iter()
        .map(|(title, doc, id, depth)| Toc {
            title: title.chars().take(200).collect(),
            href: match ids.get(&(doc, id.clone())) {
                Some(f) => format!("{f}#{id}"),
                None => first
                    .get(&doc)
                    .cloned()
                    .unwrap_or_else(|| "part0000.xhtml".into()),
            },
            depth,
        })
        .collect();
    if toc.is_empty() {
        let bodies: Vec<(String, String)> = pages
            .iter()
            .map(|(f, b, _)| (f.clone(), b.clone()))
            .collect();
        toc = headings_toc(&bodies);
    }
    if toc.is_empty() {
        toc.push(Toc {
            title: if title.is_empty() {
                "1".into()
            } else {
                title.clone()
            },
            href: pages[0].0.clone(),
            depth: 0,
        });
    }

    // Cover: EXTH 201 is its number among the resources, from 0.
    let cover = h6
        .exth_u32(201)
        .or_else(|| h.exth_u32(201))
        .and_then(|i| res.embed(i + 1))
        .filter(|c| c.starts_with("images/"));
    let cover_page = cover.as_ref().and_then(|c| {
        let shown = filled.first().is_some_and(|(_, b)| b.contains(c.as_str()));
        (!shown).then(|| {
            page(
                &lang,
                &title,
                &[],
                &[
                    "body{margin:0;padding:0;text-align:center}img{max-width:100%;max-height:100%}"
                        .into(),
                ],
                "",
                &format!("<div><img src=\"{}\" alt=\"\"/></div>", html::escape(c)),
            )
        })
    });
    let mut files = std::mem::take(&mut res.files);
    if !kf8 {
        files.push(Item {
            path: "style.css".into(),
            media: "text/css".into(),
            bytes: KF6_CSS.as_bytes().to_vec(),
        });
    }
    let id = h6
        .exth(113)
        .or_else(|| h6.exth(112))
        .unwrap_or_else(|| format!("{:08x}", epub::crc32(p.rec(0))));
    let uid = format!("booksplice-mobi:{id}");
    let out = pack::build(
        pack::Pack {
            uid,
            lang: lang.clone(),
            meta: m,
            modified: modified.to_string(),
            pages: filled
                .into_iter()
                .map(|(path, body)| Item {
                    path,
                    media: "application/xhtml+xml".into(),
                    bytes: body.into_bytes(),
                })
                .collect(),
            files,
            cover,
            cover_page,
            toc,
        },
        &|body| page(&lang, &title, &[], &[], "", body),
    )?;
    Ok((out, if kf8 { "AZW3" } else { "MOBI" }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // A PalmDoc compressor good enough for tests: literals and spaces.
    fn pack_text(t: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        for chunk in t.chunks(8) {
            out.push(chunk.len() as u8);
            out.extend_from_slice(chunk);
        }
        out
    }
    // A KF6 book with two pages, a link, a picture, EXTH metadata and the
    // multibyte trailing entry.
    pub(crate) fn kf6_sample(encryption: u16) -> Vec<u8> {
        let jpeg = [0xff, 0xd8, 0xff, 0xe0, 0, 0x10, b'J', b'F', b'I', b'F'];
        let body = "<html><head><guide></guide></head><body><h1>Глава 1</h1><p width=\"0\">Текст <a filepos=0000000XXX>далее</a></p><img recindex=\"00001\"><mbp:pagebreak/><h1 id=\"c2\">Глава 2</h1><p>Конец&nbsp;книги.</p></body></html>";
        // The link points at the second heading.
        let target = body.find("<h1 id").unwrap();
        let body = body.replace("XXX", &format!("{target:03}"));
        assert_eq!(body.find("<h1 id").unwrap(), target);
        let text = body.as_bytes();
        let mut records: Vec<Vec<u8>> = vec![];
        for c in text.chunks(4096) {
            let mut r = pack_text(c);
            r.push(0); // multibyte trailing entry: 0 extra bytes + 1
            records.push(r);
        }
        let n_text = records.len();
        // Record 0.
        let mut exth = vec![];
        for (t, v) in [
            (100u32, "Анна Петрова".as_bytes().to_vec()),
            (101, "Мир".as_bytes().to_vec()),
            (
                103,
                "<p>Первый абзац.</p><p>Второй.</p>".as_bytes().to_vec(),
            ),
            (104, b"978-0-7653-2636-2".to_vec()),
            (105, "Фэнтези".as_bytes().to_vec()),
            (106, b"2019-05-01T00:00:00+00:00".to_vec()),
            (503, "Тёмный лес".as_bytes().to_vec()),
            (524, b"ru".to_vec()),
            (201, 0u32.to_be_bytes().to_vec()),
        ] {
            exth.extend_from_slice(&t.to_be_bytes());
            exth.extend_from_slice(&(v.len() as u32 + 8).to_be_bytes());
            exth.extend_from_slice(&v);
        }
        let mut exth_block = b"EXTH".to_vec();
        exth_block.extend_from_slice(&(exth.len() as u32 + 12).to_be_bytes());
        exth_block.extend_from_slice(&9u32.to_be_bytes());
        exth_block.extend_from_slice(&exth);
        let mut r0 = vec![0u8; 16 + 0xe8];
        r0[0..2].copy_from_slice(&2u16.to_be_bytes());
        r0[4..8].copy_from_slice(&(text.len() as u32).to_be_bytes());
        r0[8..10].copy_from_slice(&(n_text as u16).to_be_bytes());
        r0[10..12].copy_from_slice(&4096u16.to_be_bytes());
        r0[12..14].copy_from_slice(&encryption.to_be_bytes());
        r0[16..20].copy_from_slice(b"MOBI");
        r0[20..24].copy_from_slice(&0xe8u32.to_be_bytes());
        r0[24..28].copy_from_slice(&2u32.to_be_bytes());
        r0[28..32].copy_from_slice(&65001u32.to_be_bytes());
        r0[36..40].copy_from_slice(&6u32.to_be_bytes());
        r0[92..96].copy_from_slice(&0x19u32.to_be_bytes());
        r0[108..112].copy_from_slice(&(n_text as u32 + 1).to_be_bytes());
        r0[128..132].copy_from_slice(&0x40u32.to_be_bytes());
        r0[0xc0..0xc4].copy_from_slice(&NONE.to_be_bytes());
        r0[0xf2..0xf4].copy_from_slice(&1u16.to_be_bytes());
        r0[0xf4..0xf8].copy_from_slice(&NONE.to_be_bytes());
        r0.extend_from_slice(&exth_block);
        let name_off = r0.len();
        r0.extend_from_slice("Тёмный лес".as_bytes());
        r0[84..88].copy_from_slice(&(name_off as u32).to_be_bytes());
        r0[88..92].copy_from_slice(&("Тёмный лес".len() as u32).to_be_bytes());
        r0.extend_from_slice(&[0, 0]);
        let mut all = vec![r0];
        all.extend(records);
        all.push(jpeg.to_vec());
        // The database.
        let mut d = vec![0u8; 78];
        d[..9].copy_from_slice(b"Temny_les");
        d[60..68].copy_from_slice(b"BOOKMOBI");
        d[76..78].copy_from_slice(&(all.len() as u16).to_be_bytes());
        let mut off = 78 + 8 * all.len() + 2;
        for (i, r) in all.iter().enumerate() {
            d.extend_from_slice(&(off as u32).to_be_bytes());
            d.extend_from_slice(&[0, 0, 0, (2 * i) as u8]);
            off += r.len();
        }
        d.extend_from_slice(&[0, 0]);
        for r in &all {
            d.extend_from_slice(r);
        }
        d
    }

    #[test]
    fn palmdoc_and_trailing() {
        let mut out = vec![];
        // "abc", a back reference of 3 bytes at distance 3, " x".
        palmdoc(&[3, b'a', b'b', b'c', 0x80, 0x18, 0xf8], &mut out);
        assert_eq!(out, b"abcabc x");
        // Multibyte entry: low 2 bits + 1 bytes; a size entry before it.
        assert_eq!(trailing(&[b'a', b'b', 1], 1), 2);
        assert_eq!(trailing(&[b'a', b'b', 0, 0x83], 3), 4);
        assert_eq!(base32("001F"), Some(47));
        assert_eq!(base32("0000000010"), Some(32));
    }

    #[test]
    fn converts_an_old_mobi() {
        let d = kf6_sample(0);
        assert!(is_mobi(&d));
        let m = describe(&d, true).unwrap();
        assert_eq!(m.title, "Тёмный лес");
        assert_eq!(m.authors, ["Анна Петрова"]);
        assert_eq!(m.description, "Первый абзац.\n\nВторой.");
        assert_eq!(m.date, "2019-05-01");
        let (epub_bytes, from) = convert(&d, "2026-12-21T00:00:00Z", true).unwrap();
        assert_eq!(from, "MOBI");
        let book = epub::open(&epub_bytes).unwrap();
        assert_eq!(book.meta.title, "Тёмный лес");
        assert_eq!(book.meta.language, "ru");
        assert_eq!(book.meta.publisher, "Мир");
        assert!(book.cover.is_some());
        let names: Vec<&str> = book.entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"OEBPS/part0000.xhtml") && names.contains(&"OEBPS/part0001.xhtml"));
        let read = |n: &str| {
            let e = book.entries.iter().find(|e| e.name == n).unwrap();
            String::from_utf8(epub::read(&epub_bytes, e).unwrap()).unwrap()
        };
        let p0 = read("OEBPS/part0000.xhtml");
        let p1 = read("OEBPS/part0001.xhtml");
        let target = p1
            .split("<a id=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_string();
        assert!(target.starts_with("filepos"));
        assert!(
            p0.contains(&format!("href=\"part0001.xhtml#{target}\"")),
            "{p0}"
        );
        assert!(p0.contains("<p style=\"text-indent:0;\">"), "{p0}");
        assert!(p0.contains("<img src=\"images/img0001.jpg\"/>"), "{p0}");
        assert!(p1.contains("Конец\u{a0}книги."));
        for p in [&p0, &p1] {
            epub::parse(p);
            assert!(!p.contains('\u{1}'));
        }
        assert_eq!(
            book.toc
                .iter()
                .map(|t| t.title.as_str())
                .collect::<Vec<_>>(),
            ["Глава 1", "Глава 2"]
        );
        // DRM is refused.
        assert_eq!(convert(&kf6_sample(2), "", true).unwrap_err(), Error::Drm);
        assert!(convert(b"CONT\x02\x00", "", false)
            .unwrap_err()
            .message(false)
            .contains("KFX"));
    }

    // BOOKSPLICE_MOBI_LIST: a file with one Kindle book path per line;
    // BOOKSPLICE_MOBI_OUT: where the EPUBs go. Sources are only read.
    #[test]
    #[ignore]
    fn mobi_corpus() {
        let (Some(list), Some(out)) = (
            std::env::var_os("BOOKSPLICE_MOBI_LIST"),
            std::env::var_os("BOOKSPLICE_MOBI_OUT"),
        ) else {
            panic!("set BOOKSPLICE_MOBI_LIST and BOOKSPLICE_MOBI_OUT")
        };
        let list = std::fs::read_to_string(list).unwrap();
        let mut failed = 0;
        for (k, path) in list.lines().filter(|l| !l.trim().is_empty()).enumerate() {
            let d = std::fs::read(path).unwrap();
            let t = std::time::Instant::now();
            match convert(&d, "2026-12-21T00:00:00Z", false) {
                Ok((e, from)) => {
                    let b = epub::open(&e).unwrap();
                    println!(
                        "{k}\t{from}\t{:.2}s\t{} pages\t{} toc\t{}",
                        t.elapsed().as_secs_f32(),
                        b.chapters,
                        b.toc.len(),
                        b.meta.title
                    );
                    std::fs::write(std::path::Path::new(&out).join(format!("{k}.epub")), e)
                        .unwrap();
                }
                Err(e) => {
                    failed += 1;
                    println!("{k}\tERROR\t{}\t{path}", e.message(false));
                }
            }
        }
        println!("failed: {failed}");
    }
}
