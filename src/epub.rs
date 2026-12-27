// EPUB reading and metadata editing without dependencies, shared by the
// desktop app and the web app (compiled to WebAssembly by web/epub.rs).
//
// Saving never rewrites the book: entries that do not change are copied
// with their original compressed bytes. Only the package document (OPF), a
// replaced cover image and a contents file with new titles are written anew,
// stored without compression.
// Metadata groups that the user did not change are left exactly as they were.

use std::fmt::Write as _;

#[derive(Debug, PartialEq)]
pub enum Error {
    NotZip,
    Encrypted,
    Drm,
    NoPackage,
    Broken(String),
}
impl Error {
    pub fn message(&self, ru: bool) -> String {
        match self {
            Error::NotZip => if ru { "Это не EPUB: файл не является ZIP-архивом." } else { "Not an EPUB: the file is not a ZIP archive." }.into(),
            Error::Encrypted | Error::Drm => if ru { "Книга защищена DRM. BookSplice не снимает защиту и не может её изменить." } else { "The book is protected by DRM. BookSplice does not remove protection and cannot change it." }.into(),
            Error::NoPackage => if ru { "В архиве нет описания книги (OPF), это не EPUB." } else { "The archive has no package document (OPF), so it is not an EPUB." }.into(),
            Error::Broken(s) => if ru { format!("EPUB повреждён: {s}") } else { format!("The EPUB is damaged: {s}") },
        }
    }
}

// ---------------------------------------------------------------- CRC-32

fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for (i, v) in t.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xedb88320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *v = c;
    }
    t
}
pub fn crc32(data: &[u8]) -> u32 {
    let t = crc_table();
    let mut c = !0u32;
    for &b in data {
        c = t[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

// ---------------------------------------------------------------- inflate

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
    count: u32,
}
impl Bits<'_> {
    fn need(&mut self, n: u32) -> Result<(), ()> {
        while self.count < n {
            let b = *self.data.get(self.pos).ok_or(())?;
            self.pos += 1;
            self.bit |= (b as u32) << self.count;
            self.count += 8;
        }
        Ok(())
    }
    fn get(&mut self, n: u32) -> Result<u32, ()> {
        if n == 0 {
            return Ok(0);
        }
        self.need(n)?;
        let v = self.bit & ((1u32 << n) - 1);
        self.bit >>= n;
        self.count -= n;
        Ok(v)
    }
}
// Canonical Huffman decoding table: counts per length and symbols in order.
struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}
impl Huffman {
    fn new(lengths: &[u8]) -> Result<Self, ()> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        let mut offs = [0u16; 16];
        for i in 1..16 {
            offs[i] = offs[i - 1] + counts[i - 1];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize] as usize] = s as u16;
                offs[l as usize] += 1;
            }
        }
        Ok(Huffman { counts, symbols })
    }
    fn decode(&self, b: &mut Bits) -> Result<u16, ()> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= b.get(1)? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return self
                    .symbols
                    .get((index + (code - first)) as usize)
                    .copied()
                    .ok_or(());
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err(())
    }
}
const LBASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEXT: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DBASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DEXT: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

// Raw DEFLATE with fixed Huffman codes and LZ77 matches (RFC 1951). Good
// enough for text: about a third of the stored size.
pub fn deflate(data: &[u8]) -> Vec<u8> {
    struct W {
        out: Vec<u8>,
        acc: u32,
        n: u32,
    }
    impl W {
        fn bits(&mut self, v: u32, n: u32) {
            self.acc |= v << self.n;
            self.n += n;
            while self.n >= 8 {
                self.out.push(self.acc as u8);
                self.acc >>= 8;
                self.n -= 8;
            }
        }
        // Huffman codes go most significant bit first.
        fn code(&mut self, v: u32, n: u32) {
            let mut r = 0;
            for i in 0..n {
                r |= ((v >> i) & 1) << (n - 1 - i);
            }
            self.bits(r, n)
        }
        fn lit(&mut self, v: u32) {
            match v {
                0..=143 => self.code(0x30 + v, 8),
                144..=255 => self.code(0x190 + v - 144, 9),
                256..=279 => self.code(v - 256, 7),
                _ => self.code(0xc0 + v - 280, 8),
            }
        }
    }
    let mut w = W {
        out: Vec::with_capacity(data.len() / 2 + 16),
        acc: 0,
        n: 0,
    };
    w.bits(1, 1); // final block
    w.bits(1, 2); // fixed codes
    const WINDOW: usize = 32768;
    const HASH: usize = 1 << 15;
    let mut head = vec![usize::MAX; HASH];
    let mut prev = vec![usize::MAX; WINDOW];
    let hash = |i: usize| {
        ((data[i] as usize) << 10 ^ (data[i + 1] as usize) << 5 ^ data[i + 2] as usize) & (HASH - 1)
    };
    let insert = |i: usize, head: &mut Vec<usize>, prev: &mut Vec<usize>| {
        if i + 2 < data.len() {
            let h = hash(i);
            prev[i % WINDOW] = head[h];
            head[h] = i;
        }
    };
    let mut i = 0;
    while i < data.len() {
        let (mut best, mut dist) = (0, 0);
        if i + 2 < data.len() {
            let mut c = head[hash(i)];
            let mut tries = 48;
            let max = (data.len() - i).min(258);
            while c != usize::MAX && i - c <= WINDOW && tries > 0 {
                let mut l = 0;
                while l < max && data[c + l] == data[i + l] {
                    l += 1;
                }
                if l > best {
                    best = l;
                    dist = i - c;
                    if l == max {
                        break;
                    }
                }
                let next = prev[c % WINDOW];
                if next == usize::MAX || next >= c {
                    break;
                }
                c = next;
                tries -= 1;
            }
        }
        if best >= 3 {
            let li = LBASE.iter().rposition(|&b| b as usize <= best).unwrap();
            w.lit(257 + li as u32);
            w.bits((best - LBASE[li] as usize) as u32, LEXT[li] as u32);
            let di = DBASE.iter().rposition(|&b| b as usize <= dist).unwrap();
            w.code(di as u32, 5);
            w.bits((dist - DBASE[di] as usize) as u32, DEXT[di] as u32);
            for k in i..i + best {
                insert(k, &mut head, &mut prev);
            }
            i += best;
        } else {
            w.lit(data[i] as u32);
            insert(i, &mut head, &mut prev);
            i += 1;
        }
    }
    w.lit(256);
    if w.n > 0 {
        w.out.push(w.acc as u8);
    }
    w.out
}

/// A new EPUB archive: "mimetype" first and stored, the rest compressed.
pub fn zip_new(files: &[(&str, &[u8])]) -> Result<Vec<u8>, Error> {
    let mut o = vec![];
    let mut dir = vec![];
    write_entry(
        &mut o,
        &mut dir,
        "mimetype",
        0,
        crc32(b"application/epub+zip"),
        b"application/epub+zip",
        20,
        0,
        0x21,
    );
    for (name, bytes) in files {
        // Pictures are compressed already.
        let lower = name.to_ascii_lowercase();
        if [".jpg", ".jpeg", ".png", ".gif", ".webp"]
            .iter()
            .any(|x| lower.ends_with(x))
        {
            write_entry(
                &mut o,
                &mut dir,
                name,
                0,
                crc32(bytes),
                bytes,
                bytes.len(),
                0,
                0x21,
            );
            continue;
        }
        let packed = deflate(bytes);
        let (method, raw) = if packed.len() < bytes.len() {
            (8, &packed[..])
        } else {
            (0, *bytes)
        };
        write_entry(
            &mut o,
            &mut dir,
            name,
            method,
            crc32(bytes),
            raw,
            bytes.len(),
            0,
            0x21,
        );
    }
    finish(o, &dir)
}

// Raw DEFLATE (RFC 1951). `limit` caps the output against zip bombs.
pub fn inflate(data: &[u8], limit: usize) -> Result<Vec<u8>, ()> {
    let mut out = Vec::with_capacity(data.len() * 3);
    let mut b = Bits {
        data,
        pos: 0,
        bit: 0,
        count: 0,
    };
    loop {
        let last = b.get(1)?;
        match b.get(2)? {
            0 => {
                b.bit = 0;
                b.count = 0;
                let p = b.pos;
                let len =
                    u16::from_le_bytes([*data.get(p).ok_or(())?, *data.get(p + 1).ok_or(())?]);
                let nlen =
                    u16::from_le_bytes([*data.get(p + 2).ok_or(())?, *data.get(p + 3).ok_or(())?]);
                if len != !nlen {
                    return Err(());
                }
                let s = data.get(p + 4..p + 4 + len as usize).ok_or(())?;
                out.extend_from_slice(s);
                b.pos = p + 4 + len as usize;
            }
            kind @ (1 | 2) => {
                let (lit, dist) = if kind == 1 {
                    let mut l = [8u8; 288];
                    l[144..256].fill(9);
                    l[256..280].fill(7);
                    (Huffman::new(&l)?, Huffman::new(&[5u8; 30])?)
                } else {
                    let hlit = b.get(5)? as usize + 257;
                    let hdist = b.get(5)? as usize + 1;
                    let hclen = b.get(4)? as usize + 4;
                    const ORDER: [usize; 19] = [
                        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                    ];
                    let mut cl = [0u8; 19];
                    for &o in ORDER.iter().take(hclen) {
                        cl[o] = b.get(3)? as u8;
                    }
                    let ch = Huffman::new(&cl)?;
                    let mut lens = vec![0u8; hlit + hdist];
                    let mut i = 0;
                    while i < hlit + hdist {
                        let sym = ch.decode(&mut b)?;
                        let (val, rep) = match sym {
                            0..=15 => (sym as u8, 1),
                            16 => (
                                *lens.get(i.checked_sub(1).ok_or(())?).ok_or(())?,
                                3 + b.get(2)? as usize,
                            ),
                            17 => (0, 3 + b.get(3)? as usize),
                            18 => (0, 11 + b.get(7)? as usize),
                            _ => return Err(()),
                        };
                        if i + rep > lens.len() {
                            return Err(());
                        }
                        lens[i..i + rep].fill(val);
                        i += rep;
                    }
                    (Huffman::new(&lens[..hlit])?, Huffman::new(&lens[hlit..])?)
                };
                loop {
                    let sym = lit.decode(&mut b)? as usize;
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let s = sym - 257;
                        if s >= 29 {
                            return Err(());
                        }
                        let len = LBASE[s] as usize + b.get(LEXT[s] as u32)? as usize;
                        let d = dist.decode(&mut b)? as usize;
                        if d >= 30 {
                            return Err(());
                        }
                        let back = DBASE[d] as usize + b.get(DEXT[d] as u32)? as usize;
                        if back > out.len() {
                            return Err(());
                        }
                        let start = out.len() - back;
                        for k in 0..len {
                            let v = out[start + k];
                            out.push(v);
                        }
                    }
                    if out.len() > limit {
                        return Err(());
                    }
                }
            }
            _ => return Err(()),
        }
        if out.len() > limit {
            return Err(());
        }
        if last == 1 {
            return Ok(out);
        }
    }
}

// ---------------------------------------------------------------- ZIP

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    flags: u16,
    method: u16,
    time: u16,
    date: u16,
    crc: u32,
    csize: usize,
    usize: usize,
    data: usize, // offset of the compressed bytes
}
fn u16at(d: &[u8], p: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(p..p + 2)?.try_into().ok()?))
}
fn u32at(d: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(p..p + 4)?.try_into().ok()?))
}
pub fn entries(d: &[u8]) -> Result<Vec<Entry>, Error> {
    if d.len() < 22 || u32at(d, 0) != Some(0x04034b50) {
        return Err(Error::NotZip);
    }
    let min = d.len().saturating_sub(22 + 65535);
    let eocd = (min..=d.len() - 22)
        .rev()
        .find(|&p| u32at(d, p) == Some(0x06054b50))
        .ok_or(Error::NotZip)?;
    let count = u16at(d, eocd + 10).ok_or(Error::NotZip)? as usize;
    let mut p = u32at(d, eocd + 16).ok_or(Error::NotZip)? as usize;
    let broken = |s: &str| Error::Broken(s.into());
    let mut list = Vec::with_capacity(count);
    for _ in 0..count {
        if u32at(d, p) != Some(0x02014b50) {
            return Err(broken("central directory"));
        }
        let f = |o| u16at(d, p + o).ok_or(broken("central directory"));
        let g = |o| u32at(d, p + o).ok_or(broken("central directory"));
        let (flags, method, time, date) = (f(8)?, f(10)?, f(12)?, f(14)?);
        let (crc, csize, usize_, nlen, xlen, clen, local) = (
            g(16)?,
            g(20)? as usize,
            g(24)? as usize,
            f(28)? as usize,
            f(30)? as usize,
            f(32)? as usize,
            g(42)? as usize,
        );
        if csize == 0xffff_ffff || usize_ == 0xffff_ffff || local == 0xffff_ffff {
            return Err(broken("ZIP64 is not supported"));
        }
        let raw = d.get(p + 46..p + 46 + nlen).ok_or(broken("file name"))?;
        let name = String::from_utf8_lossy(raw).into_owned();
        // A damaged entry is kept in the list with no data, so the rest of
        // the book stays usable and the damage can be reported.
        let data = match (u32at(d, local), u16at(d, local + 26), u16at(d, local + 28)) {
            (Some(0x04034b50), Some(ln), Some(lx))
                if local + 30 + ln as usize + lx as usize + csize <= d.len() =>
            {
                local + 30 + ln as usize + lx as usize
            }
            _ => usize::MAX,
        };
        list.push(Entry {
            name,
            flags,
            method,
            time,
            date,
            crc,
            csize,
            usize: usize_,
            data,
        });
        p += 46 + nlen + xlen + clen;
    }
    Ok(list)
}
// Uncompressed bytes of an entry, checked against its CRC.
pub fn read(d: &[u8], e: &Entry) -> Result<Vec<u8>, Error> {
    if e.flags & 1 != 0 {
        return Err(Error::Encrypted);
    }
    if e.data == usize::MAX {
        return Err(Error::Broken(e.name.clone()));
    }
    let raw = &d[e.data..e.data + e.csize];
    let out = match e.method {
        0 => raw.to_vec(),
        8 => inflate(raw, e.usize.max(1) + 1024).map_err(|_| Error::Broken(e.name.clone()))?,
        _ => {
            return Err(Error::Broken(format!(
                "{}: compression {}",
                e.name, e.method
            )))
        }
    };
    if out.len() != e.usize || crc32(&out) != e.crc {
        return Err(Error::Broken(e.name.clone()));
    }
    Ok(out)
}

// ---------------------------------------------------------------- XML

#[derive(Debug, Clone)]
pub struct El {
    pub name: String, // as written, with prefix
    pub attrs: Vec<(String, String)>,
    pub start: usize,          // '<' of the start tag
    pub end: usize,            // after the end tag (or the empty tag)
    pub inner: (usize, usize), // content range
    pub depth: usize,
}
impl El {
    pub fn local(&self) -> &str {
        self.name.rsplit(':').next().unwrap_or(&self.name)
    }
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name || k.rsplit(':').next() == Some(name))
            .map(|(_, v)| v.as_str())
    }
}
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(j) = rest.find(';').filter(|&j| j < 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..j];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                u32::from_str_radix(&ent[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[j + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
// Text content with tags removed, whitespace collapsed.
pub fn text(xml: &str, el: &El) -> String {
    let inner = &xml[el.inner.0..el.inner.1];
    let mut out = String::new();
    let mut rest = inner;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(c) = rest.strip_prefix("<![CDATA[") {
            let j = c.find("]]>").unwrap_or(c.len());
            out.push_str(&escape(&c[..j]));
            rest = c.get(j + 3..).unwrap_or("");
        } else {
            rest = rest.find('>').map_or("", |j| &rest[j + 1..]);
        }
    }
    out.push_str(rest);
    unescape(&out)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
// All elements in document order. Tolerant: unknown constructs are skipped.
pub fn parse(xml: &str) -> Vec<El> {
    let b = xml.as_bytes();
    let mut out: Vec<El> = vec![];
    let mut stack: Vec<usize> = vec![];
    let mut i = 0;
    while let Some(off) = xml[i..].find('<') {
        let s = i + off;
        let rest = &xml[s..];
        if rest.starts_with("<!--") {
            i = rest.find("-->").map_or(xml.len(), |j| s + j + 3);
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            i = rest.find("]]>").map_or(xml.len(), |j| s + j + 3);
            continue;
        }
        if rest.starts_with("<?") || rest.starts_with("<!") {
            i = rest.find('>').map_or(xml.len(), |j| s + j + 1);
            continue;
        }
        // Find the end of the tag, skipping quoted attribute values.
        let mut j = s + 1;
        let mut quote = 0u8;
        while j < b.len() {
            let c = b[j];
            if quote != 0 {
                if c == quote {
                    quote = 0
                }
            } else if c == b'"' || c == b'\'' {
                quote = c
            } else if c == b'>' {
                break;
            }
            j += 1;
        }
        if j >= b.len() {
            break;
        }
        let tag = &xml[s + 1..j];
        i = j + 1;
        if let Some(name) = tag.strip_prefix('/') {
            let name = name.trim();
            // Close the nearest open element with this name.
            if let Some(k) = stack.iter().rposition(|&e| out[e].name == name) {
                for &e in &stack[k..] {
                    if out[e].inner.1 == usize::MAX {
                        out[e].inner.1 = s;
                        out[e].end = i;
                    }
                }
                stack.truncate(k);
            }
            continue;
        }
        let empty = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        let name_end = tag.find(|c: char| c.is_whitespace()).unwrap_or(tag.len());
        let name = tag[..name_end].to_string();
        let mut attrs = vec![];
        let mut a = &tag[name_end..];
        loop {
            a = a.trim_start();
            let Some(eq) = a.find('=') else { break };
            let key = a[..eq].trim().to_string();
            let v = a[eq + 1..].trim_start();
            let Some(q) = v.chars().next().filter(|c| *c == '"' || *c == '\'') else {
                break;
            };
            let Some(close) = v[1..].find(q) else { break };
            attrs.push((key, unescape(&v[1..1 + close])));
            a = &v[close + 2..];
        }
        out.push(El {
            name,
            attrs,
            start: s,
            end: if empty { i } else { usize::MAX },
            inner: if empty { (i, i) } else { (i, usize::MAX) },
            depth: stack.len(),
        });
        if !empty {
            stack.push(out.len() - 1);
        }
    }
    // Unclosed elements end at the end of the document.
    for e in &mut out {
        if e.inner.1 == usize::MAX {
            e.inner.1 = xml.len();
            e.end = xml.len();
        }
    }
    out
}

// ---------------------------------------------------------------- metadata

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub title: String,
    pub authors: Vec<String>,
    pub series: String,
    pub series_index: String,
    pub language: String,
    pub publisher: String,
    pub date: String,
    pub isbn: String,
    pub description: String,
    pub subjects: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toc {
    pub title: String,
    pub depth: usize,
    /// Where the entry leads: the file in the archive and "#anchor", if any.
    pub href: String,
}

#[derive(Clone, Debug)]
pub struct Book {
    pub entries: Vec<Entry>,
    pub opf_path: String,
    pub opf: String,
    pub version: String,
    pub meta: Meta,
    pub cover: Option<Cover>,
    pub toc: Vec<Toc>,
    // The navigation files; the contents are read from the first that has any.
    pub nav: Option<String>,
    pub ncx: Option<String>,
    pub chapters: usize, // spine items
    // Entries that were already damaged in the source file.
    pub damaged: Vec<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Cover {
    pub path: String,
    pub media: String,
}

fn dir(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..=i])
}
pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
// Resolve an href relative to a file, handling "../".
pub fn resolve(base: &str, href: &str) -> String {
    let href = percent_decode(href.split('#').next().unwrap_or(""));
    let mut parts: Vec<&str> = dir(base).split('/').filter(|s| !s.is_empty()).collect();
    for p in href.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(p),
        }
    }
    parts.join("/")
}

pub fn isbn(s: &str) -> Option<String> {
    let d: String = s
        .trim()
        .trim_start_matches("urn:isbn:")
        .trim_start_matches("URN:ISBN:")
        .trim_start_matches("isbn:")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_uppercase();
    let ok = match d.len() {
        13 if d.bytes().all(|c| c.is_ascii_digit())
            && (d.starts_with("978") || d.starts_with("979")) =>
        {
            d.bytes()
                .enumerate()
                .map(|(i, c)| (c - b'0') as u32 * if i % 2 == 0 { 1 } else { 3 })
                .sum::<u32>()
                % 10
                == 0
        }
        10 if d[..9].bytes().all(|c| c.is_ascii_digit())
            && (d.as_bytes()[9].is_ascii_digit() || d.ends_with('X')) =>
        {
            d.bytes()
                .enumerate()
                .map(|(i, c)| (10 - i as u32) * if c == b'X' { 10 } else { (c - b'0') as u32 })
                .sum::<u32>()
                % 11
                == 0
        }
        _ => false,
    };
    ok.then_some(d)
}

// Elements of the OPF metadata block, grouped by what they describe.
#[derive(PartialEq, Clone, Copy, Debug)]
enum Group {
    Title,
    Author,
    Series,
    Language,
    Publisher,
    Date,
    Isbn,
    Description,
    Subjects,
}
struct Parsed {
    els: Vec<El>,
    metadata: usize,
    manifest: Option<usize>,
    unique: String,
}
fn parse_opf(opf: &str) -> Result<Parsed, Error> {
    let els = parse(opf);
    let package = els
        .iter()
        .position(|e| e.local() == "package")
        .ok_or(Error::NoPackage)?;
    let unique = els[package]
        .attr("unique-identifier")
        .unwrap_or("")
        .to_string();
    let metadata = els
        .iter()
        .position(|e| e.local() == "metadata")
        .ok_or(Error::NoPackage)?;
    let manifest = els.iter().position(|e| e.local() == "manifest");
    Ok(Parsed {
        els,
        metadata,
        manifest,
        unique,
    })
}
fn children(p: &Parsed, parent: usize) -> impl Iterator<Item = (usize, &El)> {
    let pe = &p.els[parent];
    let (s, e, d) = (pe.start, pe.end, pe.depth);
    p.els
        .iter()
        .enumerate()
        .filter(move |(_, x)| x.start > s && x.end <= e && x.depth == d + 1)
}
fn is_author(opf: &str, p: &Parsed, i: usize) -> bool {
    let e = &p.els[i];
    if e.local() != "creator" {
        return false;
    }
    let role = e.attr("role").map(str::to_string).or_else(|| {
        let id = e.attr("id")?;
        refines(opf, p, id)
            .into_iter()
            .find(|(k, _)| k == "role")
            .map(|(_, v)| v)
    });
    role.is_none_or(|r| r.trim() == "aut")
}
// EPUB 3 refinements of an id: (property, value).
fn refines(opf: &str, p: &Parsed, id: &str) -> Vec<(String, String)> {
    let target = format!("#{id}");
    children(p, p.metadata)
        .filter(|(_, e)| e.local() == "meta" && e.attr("refines") == Some(target.as_str()))
        .map(|(_, e)| (e.attr("property").unwrap_or("").to_string(), text(opf, e)))
        .collect()
}
fn groups(opf: &str, p: &Parsed) -> Vec<(usize, Group)> {
    let mut out = vec![];
    for (i, e) in children(p, p.metadata) {
        let g = match e.local() {
            "title" => Some(Group::Title),
            "creator" if is_author(opf, p, i) => Some(Group::Author),
            "language" => Some(Group::Language),
            "publisher" => Some(Group::Publisher),
            "date" => Some(Group::Date),
            "description" => Some(Group::Description),
            "subject" => Some(Group::Subjects),
            "identifier" => {
                let unique = !p.unique.is_empty() && e.attr("id") == Some(p.unique.as_str());
                (isbn(&text(opf, e)).is_some() && !unique).then_some(Group::Isbn)
            }
            "meta" => match (e.attr("name"), e.attr("property")) {
                (Some("calibre:series" | "calibre:series_index"), _) => Some(Group::Series),
                (_, Some("belongs-to-collection")) => Some(Group::Series),
                _ => None,
            },
            _ => None,
        };
        if let Some(g) = g {
            out.push((i, g));
        }
    }
    out
}

pub fn open(d: &[u8]) -> Result<Book, Error> {
    let entries = entries(d)?;
    let find = |n: &str| entries.iter().find(|e| e.name == n);
    if find("META-INF/rights.xml").is_some() || find("META-INF/sinf.xml").is_some() {
        return Err(Error::Drm);
    }
    if let Some(e) = find("META-INF/encryption.xml") {
        let xml = String::from_utf8_lossy(&read(d, e)?).into_owned();
        // Font obfuscation is allowed; anything else is DRM.
        let drm = parse(&xml).iter().any(|el| {
            el.local() == "EncryptionMethod"
                && !matches!(
                    el.attr("Algorithm"),
                    Some("http://www.idpf.org/2008/embedding" | "http://ns.adobe.com/pdf/enc#RC")
                )
        });
        if drm {
            return Err(Error::Drm);
        }
    }
    let container = find("META-INF/container.xml").ok_or(Error::NoPackage)?;
    let cxml = String::from_utf8_lossy(&read(d, container)?).into_owned();
    let opf_path = parse(&cxml)
        .iter()
        .find(|e| e.local() == "rootfile")
        .and_then(|e| e.attr("full-path"))
        .map(percent_decode)
        .ok_or(Error::NoPackage)?;
    let opf_entry = find(&opf_path).ok_or(Error::NoPackage)?;
    let raw = read(d, opf_entry)?;
    let opf = String::from_utf8(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw).to_vec())
        .map_err(|_| Error::Broken("OPF is not UTF-8".into()))?;
    let p = parse_opf(&opf)?;
    let version = p
        .els
        .iter()
        .find(|e| e.local() == "package")
        .and_then(|e| e.attr("version"))
        .unwrap_or("2.0")
        .to_string();
    let meta = read_meta(&opf, &p);
    // Manifest items by id.
    let items: Vec<&El> = p.manifest.map_or(vec![], |m| {
        children(&p, m)
            .map(|(_, e)| e)
            .filter(|e| e.local() == "item")
            .collect()
    });
    let item = |id: &str| items.iter().find(|e| e.attr("id") == Some(id)).copied();
    let cover_item = items
        .iter()
        .find(|e| {
            e.attr("properties")
                .is_some_and(|p| p.split_whitespace().any(|x| x == "cover-image"))
        })
        .copied()
        .or_else(|| {
            children(&p, p.metadata)
                .find(|(_, e)| e.local() == "meta" && e.attr("name") == Some("cover"))
                .and_then(|(_, e)| item(e.attr("content")?))
        })
        .filter(|e| {
            e.attr("media-type")
                .is_some_and(|m| m.starts_with("image/"))
        });
    let cover = cover_item.and_then(|e| {
        let path = resolve(&opf_path, e.attr("href")?);
        find(&path)?;
        Some(Cover {
            path,
            media: e.attr("media-type").unwrap_or("").to_string(),
        })
    });
    let chapters = p.els.iter().filter(|e| e.local() == "itemref").count();
    // Table of contents: EPUB 3 nav, then the NCX.
    let nav = items
        .iter()
        .find(|e| {
            e.attr("properties")
                .is_some_and(|p| p.split_whitespace().any(|x| x == "nav"))
        })
        .and_then(|e| e.attr("href"));
    let ncx = items
        .iter()
        .find(|e| e.attr("media-type") == Some("application/x-dtbncx+xml"))
        .and_then(|e| e.attr("href"));
    let path = |h: Option<&str>| h.map(|h| resolve(&opf_path, h));
    let (nav, ncx) = (path(nav), path(ncx));
    let labels = |p: &Option<String>, f: Labels| -> Vec<Toc> {
        p.as_ref()
            .and_then(|p| Some((p, read(d, find(p)?).ok()?)))
            .map(|(p, x)| f(p, &String::from_utf8_lossy(&x)))
            .unwrap_or_default()
            .into_iter()
            .map(|l| l.toc)
            .collect()
    };
    let mut toc = labels(&nav, nav_labels);
    if toc.is_empty() {
        toc = labels(&ncx, ncx_labels);
    }
    let damaged = entries
        .iter()
        .filter(|e| read(d, e).is_err())
        .map(|e| e.name.clone())
        .collect();
    Ok(Book {
        entries,
        opf_path,
        opf,
        version,
        meta,
        cover,
        toc,
        nav,
        ncx,
        chapters,
        damaged,
    })
}

fn read_meta(opf: &str, p: &Parsed) -> Meta {
    let mut m = Meta::default();
    let gs = groups(opf, p);
    let all = |g: Group| {
        gs.iter()
            .filter(move |(_, x)| *x == g)
            .map(|(i, _)| &p.els[*i])
    };
    // The main title: EPUB 3 title-type "main" if marked, else the first.
    let titles: Vec<&El> = all(Group::Title).collect();
    m.title = titles
        .iter()
        .find(|e| {
            e.attr("id").is_some_and(|id| {
                refines(opf, p, id)
                    .iter()
                    .any(|(k, v)| k == "title-type" && v == "main")
            })
        })
        .or(titles.first())
        .map(|e| text(opf, e))
        .unwrap_or_default();
    m.authors = all(Group::Author)
        .map(|e| text(opf, e))
        .filter(|s| !s.is_empty())
        .collect();
    m.language = all(Group::Language)
        .next()
        .map(|e| text(opf, e))
        .unwrap_or_default();
    m.publisher = all(Group::Publisher)
        .next()
        .map(|e| text(opf, e))
        .unwrap_or_default();
    m.date = all(Group::Date)
        .next()
        .map(|e| text(opf, e))
        .unwrap_or_default();
    m.description = all(Group::Description)
        .next()
        .map(|e| text(opf, e))
        .unwrap_or_default();
    m.subjects = all(Group::Subjects)
        .map(|e| text(opf, e))
        .filter(|s| !s.is_empty())
        .collect();
    m.isbn = all(Group::Isbn)
        .find_map(|e| isbn(&text(opf, e)))
        .unwrap_or_default();
    if m.isbn.is_empty() {
        // The unique identifier may be the ISBN itself.
        m.isbn = children(p, p.metadata)
            .filter(|(_, e)| e.local() == "identifier")
            .find_map(|(_, e)| isbn(&text(opf, e)))
            .unwrap_or_default();
    }
    for e in all(Group::Series) {
        match (e.attr("name"), e.attr("property")) {
            (Some("calibre:series"), _) if m.series.is_empty() => {
                m.series = e.attr("content").unwrap_or("").trim().to_string()
            }
            (Some("calibre:series_index"), _) if m.series_index.is_empty() => {
                m.series_index = number(e.attr("content").unwrap_or(""))
            }
            (_, Some("belongs-to-collection")) => {
                let r = e
                    .attr("id")
                    .map(|id| refines(opf, p, id))
                    .unwrap_or_default();
                let kind = r
                    .iter()
                    .find(|(k, _)| k == "collection-type")
                    .map(|(_, v)| v.as_str());
                if kind.is_none_or(|k| k == "series") {
                    m.series = text(opf, e);
                    if let Some((_, v)) = r.iter().find(|(k, _)| k == "group-position") {
                        m.series_index = number(v);
                    }
                }
            }
            _ => {}
        }
    }
    m
}
// "2.0" -> "2", "1.5" stays.
fn number(s: &str) -> String {
    let s = s.trim();
    match s.parse::<f64>() {
        Ok(v) if v.fract() == 0. && v >= 0. => format!("{}", v as u64),
        Ok(_) => s.to_string(),
        Err(_) => String::new(),
    }
}

// A contents entry and where its title stands in the navigation file.
struct Label {
    toc: Toc,
    at: (usize, usize),
}
// Reads the entries of a navigation file: its path and text.
type Labels = fn(&str, &str) -> Vec<Label>;
// Where a link leads: the file in the archive and "#anchor", if any.
fn target(base: &str, href: &str) -> String {
    let (file, anchor) = href.split_once('#').unwrap_or((href, ""));
    let file = if file.is_empty() {
        base.to_string()
    } else {
        resolve(base, file)
    };
    if anchor.is_empty() {
        file
    } else {
        format!("{file}#{}", percent_decode(anchor))
    }
}
// The range of an element's title. A title wrapped in one inner element, like
// <a><span>1</span></a>, keeps the wrapper.
fn title_at(xml: &str, els: &[El], mut i: usize) -> (usize, usize) {
    let whole = text(xml, &els[i]);
    loop {
        let end = els[i].inner.1;
        let mut inside = els[i + 1..]
            .iter()
            .take_while(|e| e.start < end)
            .filter(|e| e.depth == els[i].depth + 1);
        match (inside.next(), inside.next()) {
            (Some(one), None) if text(xml, one) == whole => {
                i += 1;
            }
            _ => return els[i].inner,
        }
    }
}
fn nav_labels(path: &str, xml: &str) -> Vec<Label> {
    let els = parse(xml);
    let Some(nav) = els
        .iter()
        .position(|e| {
            e.local() == "nav"
                && e.attr("type")
                    .is_some_and(|t| t.split_whitespace().any(|x| x == "toc"))
        })
        .or_else(|| els.iter().position(|e| e.local() == "nav"))
    else {
        return vec![];
    };
    let mut out = vec![];
    // The open elements around the current one, by index.
    let mut open: Vec<usize> = vec![];
    for (i, e) in els.iter().enumerate().skip(nav + 1) {
        if e.start >= els[nav].inner.1 {
            break;
        }
        while open.last().is_some_and(|&o| els[o].end <= e.start) {
            open.pop();
        }
        let wanted = match e.local() {
            "a" => true,
            // A heading without a link: no link in the same item, and not a
            // part of a link or of another heading.
            "span" => {
                let li = open.iter().rposition(|&o| els[o].local() == "li");
                li.is_some_and(|li| {
                    let inside = open[li + 1..]
                        .iter()
                        .any(|&o| matches!(els[o].local(), "a" | "span"));
                    let li = open[li];
                    !inside
                        && !els[li + 1..]
                            .iter()
                            .take_while(|x| x.start < els[li].end && x.local() != "li")
                            .any(|x| x.local() == "a")
                })
            }
            _ => false,
        };
        let title = if wanted { text(xml, e) } else { String::new() };
        if !title.is_empty() {
            out.push(Label {
                toc: Toc {
                    title,
                    depth: open
                        .iter()
                        .filter(|&&o| els[o].local() == "ol")
                        .count()
                        .saturating_sub(1),
                    href: e.attr("href").map_or(String::new(), |h| target(path, h)),
                },
                at: title_at(xml, &els, i),
            });
        }
        open.push(i);
    }
    out
}
fn ncx_labels(path: &str, xml: &str) -> Vec<Label> {
    let els = parse(xml);
    let mut out = vec![];
    let mut open: Vec<usize> = vec![];
    for (i, e) in els.iter().enumerate() {
        if e.local() != "navPoint" {
            continue;
        }
        while open.last().is_some_and(|&o| els[o].end <= e.start) {
            open.pop();
        }
        let depth = open.len();
        open.push(i);
        // The entry's own label and link, before any nested entry.
        let own = || {
            els[i + 1..]
                .iter()
                .take_while(|x| x.start < e.end && x.local() != "navPoint")
        };
        let Some(label) = own().find(|x| x.local() == "text") else {
            continue;
        };
        let title = text(xml, label);
        if !title.is_empty() {
            out.push(Label {
                toc: Toc {
                    title,
                    depth,
                    href: own()
                        .find(|x| x.local() == "content")
                        .and_then(|x| x.attr("src"))
                        .map_or(String::new(), |h| target(path, h)),
                },
                at: label.inner,
            });
        }
    }
    out
}
/// A contents title as it is written: one line without control characters.
pub fn clean_title(s: &str) -> String {
    s.split_whitespace()
        .map(|w| w.chars().filter(|c| !c.is_control()).collect::<String>())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
// The navigation files with new titles; everything else in them stays byte
// for byte. An empty title keeps the old one.
fn retitle(d: &[u8], book: &Book, titles: &[String]) -> Result<Vec<(String, Vec<u8>)>, Error> {
    let bad = |s: &str| Error::Broken(s.to_string());
    if titles.len() != book.toc.len() {
        return Err(bad("table of contents: wrong number of titles"));
    }
    let new: Vec<Option<String>> = titles
        .iter()
        .zip(&book.toc)
        .map(|(n, t)| Some(clean_title(n)).filter(|n| !n.is_empty() && *n != t.title))
        .collect();
    if new.iter().all(|n| n.is_none()) {
        return Ok(vec![]);
    }
    let mut out = vec![];
    let mut main = false;
    let files: [(&Option<String>, Labels); 2] = [(&book.nav, nav_labels), (&book.ncx, ncx_labels)];
    for (path, labels) in files {
        let Some(path) = path else { continue };
        let Some(e) = book.entries.iter().find(|e| &e.name == path) else {
            continue;
        };
        let xml = read(d, e).ok().and_then(|x| String::from_utf8(x).ok());
        let Some(xml) = xml else { continue };
        let labels = labels(path, &xml);
        let mut edits: Vec<((usize, usize), &str)> = vec![];
        if labels.iter().map(|l| &l.toc).eq(&book.toc) {
            main = true;
            for (l, n) in labels.iter().zip(&new) {
                if let Some(n) = n {
                    edits.push((l.at, n));
                }
            }
        } else {
            // The older contents may be shorter or worded otherwise: an entry
            // is the same if it leads to the same place, first with the same
            // title, then as the only one leading there.
            let mut used = vec![false; labels.len()];
            for (i, t) in book.toc.iter().enumerate() {
                let same = |l: &&(usize, &Label)| l.1.toc.href == t.href && !t.href.is_empty();
                let free: Vec<(usize, &Label)> = labels
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| !used[*k])
                    .collect();
                let titled = free.iter().filter(same).find(|l| l.1.toc.title == t.title);
                let alone = || {
                    let mut l = free.iter().filter(same);
                    let first = l.next()?;
                    let only = l.next().is_none()
                        && book.toc.iter().filter(|x| x.href == t.href).count() == 1;
                    only.then_some(first)
                };
                if let Some((k, l)) = titled.or_else(alone) {
                    used[*k] = true;
                    if let Some(n) = &new[i] {
                        edits.push((l.at, n));
                    }
                }
            }
        }
        if edits.is_empty() {
            continue;
        }
        edits.sort_by_key(|e| e.0);
        let mut s = String::with_capacity(xml.len() + 1024);
        let mut at = 0;
        for ((a, b), n) in edits {
            if a < at {
                return Err(bad("table of contents: overlapping entries"));
            }
            s.push_str(&xml[at..a]);
            s.push_str(&escape(n));
            at = b;
        }
        s.push_str(&xml[at..]);
        out.push((path.clone(), s.into_bytes()));
    }
    if !main {
        return Err(bad("the table of contents is not UTF-8"));
    }
    Ok(out)
}

// "Brandon Sanderson" -> "Sanderson, Brandon".
pub fn file_as(name: &str) -> String {
    let n = name.trim();
    if n.contains(',') {
        return n.to_string();
    }
    match n.rsplit_once(' ') {
        Some((first, last)) => format!("{last}, {first}"),
        None => n.to_string(),
    }
}

pub struct Change<'a> {
    pub meta: &'a Meta,
    // New cover bytes in the same format as the current cover, or a JPEG or
    // PNG when the book has none.
    pub cover: Option<(&'a [u8], &'a str)>,
    // New titles for every entry of the contents, in their order.
    pub toc: Option<&'a [String]>,
}

fn unique_id(opf: &str, want: &str) -> String {
    let mut id = want.to_string();
    let mut n = 2;
    while opf.contains(&format!("id=\"{id}\"")) || opf.contains(&format!("id='{id}'")) {
        id = format!("{want}-{n}");
        n += 1;
    }
    id
}

// The package document with changed metadata. Unchanged groups are kept.
pub fn edit_opf(
    opf: &str,
    version: &str,
    old: &Meta,
    new: &Meta,
    cover_item: Option<(&str, &str)>,
) -> Result<String, Error> {
    let p = parse_opf(opf)?;
    let epub3 = version.starts_with('3');
    let gs = groups(opf, &p);
    let mut drop: Vec<Group> = vec![];
    let changed = |g: Group| match g {
        Group::Title => old.title != new.title,
        Group::Author => old.authors != new.authors,
        Group::Series => old.series != new.series || old.series_index != new.series_index,
        Group::Language => old.language != new.language,
        Group::Publisher => old.publisher != new.publisher,
        Group::Date => old.date != new.date,
        Group::Isbn => old.isbn != new.isbn,
        Group::Description => old.description != new.description,
        Group::Subjects => old.subjects != new.subjects,
    };
    for g in [
        Group::Title,
        Group::Author,
        Group::Series,
        Group::Language,
        Group::Publisher,
        Group::Date,
        Group::Isbn,
        Group::Description,
        Group::Subjects,
    ] {
        if changed(g) {
            drop.push(g)
        }
    }
    if drop.is_empty() && cover_item.is_none() {
        return Ok(opf.to_string());
    }
    // Ranges to remove: dropped elements and their EPUB 3 refinements.
    let mut cut: Vec<(usize, usize)> = vec![];
    let mut ids: Vec<String> = vec![];
    for (i, g) in &gs {
        if drop.contains(g) {
            let e = &p.els[*i];
            cut.push((e.start, e.end));
            if let Some(id) = e.attr("id") {
                ids.push(format!("#{id}"));
            }
        }
    }
    for (_, e) in children(&p, p.metadata) {
        if e.local() == "meta"
            && e.attr("refines")
                .is_some_and(|r| ids.iter().any(|x| x == r))
        {
            cut.push((e.start, e.end));
        }
        if cover_item.is_some() && e.local() == "meta" && e.attr("name") == Some("cover") {
            cut.push((e.start, e.end));
        }
    }
    // Prefix of Dublin Core elements, as the book writes it.
    let dc = children(&p, p.metadata)
        .find(|(_, e)| e.name.ends_with(":title"))
        .map(|(_, e)| e.name.trim_end_matches("title").to_string())
        .unwrap_or_else(|| "dc:".into());
    let opf_prefix = if opf.contains("xmlns:opf=") {
        "opf:"
    } else {
        ""
    };
    let mut add = String::new();
    let ind = "\n    ";
    let mut line = |s: String| {
        add.push_str(ind);
        add.push_str(&s);
    };
    let mut taken = opf.to_string();
    let mut id = |want: &str| {
        let v = unique_id(&taken, want);
        taken.push_str(&format!(" id=\"{v}\""));
        v
    };
    if drop.contains(&Group::Title) && !new.title.trim().is_empty() {
        line(format!(
            "<{dc}title>{}</{dc}title>",
            escape(new.title.trim())
        ));
    }
    if drop.contains(&Group::Author) {
        for a in new
            .authors
            .iter()
            .map(|a| a.trim())
            .filter(|a| !a.is_empty())
        {
            if epub3 {
                let i = id("author");
                line(format!(
                    "<{dc}creator id=\"{i}\">{}</{dc}creator>",
                    escape(a)
                ));
                line(format!(
                    "<meta refines=\"#{i}\" property=\"role\" scheme=\"marc:relators\">aut</meta>"
                ));
                line(format!(
                    "<meta refines=\"#{i}\" property=\"file-as\">{}</meta>",
                    escape(&file_as(a))
                ));
            } else if !opf_prefix.is_empty() {
                line(format!(
                    "<{dc}creator {opf_prefix}role=\"aut\" {opf_prefix}file-as=\"{}\">{}</{dc}creator>",
                    escape(&file_as(a)),
                    escape(a)
                ));
            } else {
                line(format!("<{dc}creator>{}</{dc}creator>", escape(a)));
            }
        }
    }
    if drop.contains(&Group::Language) && !new.language.trim().is_empty() {
        line(format!(
            "<{dc}language>{}</{dc}language>",
            escape(new.language.trim())
        ));
    }
    if drop.contains(&Group::Publisher) && !new.publisher.trim().is_empty() {
        line(format!(
            "<{dc}publisher>{}</{dc}publisher>",
            escape(new.publisher.trim())
        ));
    }
    if drop.contains(&Group::Date) && !new.date.trim().is_empty() {
        line(format!("<{dc}date>{}</{dc}date>", escape(new.date.trim())));
    }
    if drop.contains(&Group::Isbn) {
        if let Some(code) = isbn(&new.isbn) {
            // The book's unique identifier is never replaced.
            let present = children(&p, p.metadata).any(|(_, e)| {
                e.local() == "identifier"
                    && isbn(&text(opf, e)).as_deref() == Some(code.as_str())
                    && !cut.contains(&(e.start, e.end))
            });
            if !present {
                if epub3 {
                    line(format!("<{dc}identifier>urn:isbn:{code}</{dc}identifier>"));
                } else if !opf_prefix.is_empty() {
                    line(format!(
                        "<{dc}identifier {opf_prefix}scheme=\"ISBN\">{code}</{dc}identifier>"
                    ));
                } else {
                    line(format!("<{dc}identifier>urn:isbn:{code}</{dc}identifier>"));
                }
            }
        }
    }
    if drop.contains(&Group::Description) && !new.description.trim().is_empty() {
        line(format!(
            "<{dc}description>{}</{dc}description>",
            escape(new.description.trim())
        ));
    }
    if drop.contains(&Group::Subjects) {
        for s in new
            .subjects
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            line(format!("<{dc}subject>{}</{dc}subject>", escape(s)));
        }
    }
    if drop.contains(&Group::Series) && !new.series.trim().is_empty() {
        let series = escape(new.series.trim());
        let index = number(&new.series_index);
        if epub3 {
            let i = id("series");
            line(format!(
                "<meta property=\"belongs-to-collection\" id=\"{i}\">{series}</meta>"
            ));
            line(format!(
                "<meta refines=\"#{i}\" property=\"collection-type\">series</meta>"
            ));
            if !index.is_empty() {
                line(format!(
                    "<meta refines=\"#{i}\" property=\"group-position\">{index}</meta>"
                ));
            }
        }
        // Calibre, KOReader and older readers.
        line(format!(
            "<meta name=\"calibre:series\" content=\"{series}\"/>"
        ));
        if !index.is_empty() {
            line(format!(
                "<meta name=\"calibre:series_index\" content=\"{index}\"/>"
            ));
        }
    }
    if let Some((cid, _)) = cover_item {
        line(format!("<meta name=\"cover\" content=\"{cid}\"/>"));
    }
    // Apply: remove ranges (with the line they stood on), insert new lines
    // before </metadata>, and add the cover item to the manifest.
    let meta_close = p.els[p.metadata].inner.1;
    let mut edits: Vec<(usize, usize, String)> = cut
        .iter()
        .map(|&(s, e)| {
            // Take the preceding indentation and newline too.
            let before = &opf[..s];
            let ws = before.len() - before.trim_end_matches([' ', '\t']).len();
            let s2 = if before[..s - ws].ends_with('\n') {
                s - ws - 1
            } else {
                s
            };
            let s2 = if s2 > 0 && opf.as_bytes()[s2.saturating_sub(1)] == b'\r' && s2 < s {
                s2 - 1
            } else {
                s2
            };
            (s2, e, String::new())
        })
        .collect();
    edits.push((meta_close, meta_close, add + "\n  "));
    if let Some((cid, item)) = cover_item {
        let m = p.manifest.ok_or(Error::NoPackage)?;
        let close = p.els[m].inner.1;
        let _ = cid;
        edits.push((close, close, format!("  {item}\n  ")));
    }
    edits.sort_by_key(|e| (e.0, e.1));
    // Drop overlapping cuts (a refinement may already be inside a range).
    let mut out = String::with_capacity(opf.len() + 512);
    let mut at = 0;
    for (s, e, ins) in edits {
        if s < at {
            continue;
        }
        out.push_str(&opf[at..s]);
        out.push_str(&ins);
        at = e;
    }
    out.push_str(&opf[at..]);
    // Clean up the whitespace left before </metadata>.
    Ok(out)
}

// ---------------------------------------------------------------- writing

fn put16(o: &mut Vec<u8>, v: u16) {
    o.extend_from_slice(&v.to_le_bytes())
}
fn put32(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_le_bytes())
}
struct Out {
    name: String,
    flags: u16,
    method: u16,
    time: u16,
    date: u16,
    crc: u32,
    csize: usize,
    usize: usize,
    offset: usize,
}
#[allow(clippy::too_many_arguments)]
fn write_entry(
    o: &mut Vec<u8>,
    dir: &mut Vec<Out>,
    name: &str,
    method: u16,
    crc: u32,
    raw: &[u8],
    usize: usize,
    time: u16,
    date: u16,
) {
    // Bit 11: UTF-8 names. No data descriptors: sizes are known.
    let flags = if name.is_ascii() { 0 } else { 0x800 };
    let offset = o.len();
    put32(o, 0x04034b50);
    put16(o, if method == 8 { 20 } else { 10 });
    put16(o, flags);
    put16(o, method);
    put16(o, time);
    put16(o, date);
    put32(o, crc);
    put32(o, raw.len() as u32);
    put32(o, usize as u32);
    put16(o, name.len() as u16);
    put16(o, 0);
    o.extend_from_slice(name.as_bytes());
    o.extend_from_slice(raw);
    dir.push(Out {
        name: name.into(),
        flags,
        method,
        time,
        date,
        crc,
        csize: raw.len(),
        usize,
        offset,
    });
}

// A new EPUB with changed metadata and cover. `d` is the original file.
pub fn save(d: &[u8], book: &Book, change: &Change) -> Result<Vec<u8>, Error> {
    let mut cover_item = None;
    let mut cover_path = book.cover.as_ref().map(|c| c.path.clone());
    let mut new_file: Option<(String, &[u8])> = None;
    if let Some((bytes, media)) = change.cover {
        match &book.cover {
            Some(c) => new_file = Some((c.path.clone(), bytes)),
            None => {
                let ext = if media == "image/png" { "png" } else { "jpg" };
                let href_name = unique_name(
                    &book.entries,
                    &format!("{}booksplice-cover.{ext}", dir(&book.opf_path)),
                );
                let href = href_name[dir(&book.opf_path).len()..].to_string();
                let id = unique_id(&book.opf, "booksplice-cover");
                let props = if book.version.starts_with('3') {
                    " properties=\"cover-image\""
                } else {
                    ""
                };
                cover_item = Some((
                    id.clone(),
                    format!(
                        "<item id=\"{id}\" href=\"{}\" media-type=\"{media}\"{props}/>",
                        escape(&href)
                    ),
                ));
                cover_path = Some(href_name.clone());
                new_file = Some((href_name, bytes));
            }
        }
    }
    let _ = cover_path;
    let opf = edit_opf(
        &book.opf,
        &book.version,
        &book.meta,
        change.meta,
        cover_item.as_ref().map(|(a, b)| (a.as_str(), b.as_str())),
    )?;
    let contents = match change.toc {
        Some(t) => retitle(d, book, t)?,
        None => vec![],
    };
    let new_bytes = |name: &str| -> Option<&[u8]> {
        if let Some((_, b)) = new_file.as_ref().filter(|(p, _)| p == name) {
            return Some(b);
        }
        contents
            .iter()
            .find(|(p, _)| p == name)
            .map(|(_, b)| &b[..])
    };
    let mut o = Vec::with_capacity(d.len() + 4096);
    let mut dir_out = vec![];
    // The mimetype entry comes first, stored, as OCF requires.
    let mime = b"application/epub+zip";
    write_entry(
        &mut o,
        &mut dir_out,
        "mimetype",
        0,
        crc32(mime),
        mime,
        mime.len(),
        0,
        0x21,
    );
    for e in &book.entries {
        if e.name == "mimetype" {
            continue;
        }
        if e.name == book.opf_path {
            let b = opf.as_bytes();
            write_entry(
                &mut o,
                &mut dir_out,
                &e.name,
                0,
                crc32(b),
                b,
                b.len(),
                e.time,
                e.date,
            );
        } else if let Some(bytes) = new_bytes(&e.name) {
            write_entry(
                &mut o,
                &mut dir_out,
                &e.name,
                0,
                crc32(bytes),
                bytes,
                bytes.len(),
                e.time,
                e.date,
            );
        } else {
            if e.flags & 1 != 0 {
                return Err(Error::Encrypted);
            }
            // Without a valid header the bytes cannot be found: leave it out.
            if e.data == usize::MAX {
                continue;
            }
            let raw = &d[e.data..e.data + e.csize];
            write_entry(
                &mut o,
                &mut dir_out,
                &e.name,
                e.method,
                e.crc,
                raw,
                e.usize,
                e.time,
                e.date,
            );
        }
    }
    if let Some((path, bytes)) = &new_file {
        if !book.entries.iter().any(|e| &e.name == path) {
            write_entry(
                &mut o,
                &mut dir_out,
                path,
                0,
                crc32(bytes),
                bytes,
                bytes.len(),
                0,
                0x21,
            );
        }
    }
    finish(o, &dir_out)
}
// The central directory and its end record.
fn finish(mut o: Vec<u8>, dir_out: &[Out]) -> Result<Vec<u8>, Error> {
    let cd = o.len();
    for e in dir_out {
        put32(&mut o, 0x02014b50);
        put16(&mut o, 0x031e); // made by: Unix, 3.0
        put16(&mut o, if e.method == 8 { 20 } else { 10 });
        put16(&mut o, e.flags);
        put16(&mut o, e.method);
        put16(&mut o, e.time);
        put16(&mut o, e.date);
        put32(&mut o, e.crc);
        put32(&mut o, e.csize as u32);
        put32(&mut o, e.usize as u32);
        put16(&mut o, e.name.len() as u16);
        put16(&mut o, 0);
        put16(&mut o, 0);
        put16(&mut o, 0);
        put16(&mut o, 0);
        put32(&mut o, 0o100644 << 16);
        put32(&mut o, e.offset as u32);
        o.extend_from_slice(e.name.as_bytes());
    }
    let size = o.len() - cd;
    if o.len() > u32::MAX as usize || dir_out.len() > 0xffff {
        return Err(Error::Broken("too large".into()));
    }
    put32(&mut o, 0x06054b50);
    put16(&mut o, 0);
    put16(&mut o, 0);
    put16(&mut o, dir_out.len() as u16);
    put16(&mut o, dir_out.len() as u16);
    put32(&mut o, size as u32);
    put32(&mut o, cd as u32);
    put16(&mut o, 0);
    Ok(o)
}
fn unique_name(entries: &[Entry], want: &str) -> String {
    let mut name = want.to_string();
    let mut n = 2;
    while entries.iter().any(|e| e.name == name) {
        let (stem, ext) = want.rsplit_once('.').unwrap_or((want, ""));
        name = format!("{stem}-{n}.{ext}");
        n += 1;
    }
    name
}

/// Saves the changes and checks the result by reading it back.
pub fn save_checked(d: &[u8], book: &Book, change: &Change) -> Result<Vec<u8>, Error> {
    let out = save(d, book, change)?;
    let back = verify(&out, change.meta, &book.damaged)?;
    let same = back.toc.len() == book.toc.len()
        && back
            .toc
            .iter()
            .zip(&book.toc)
            .enumerate()
            .all(|(i, (a, b))| {
                let want = change.toc.map_or(String::new(), |t| clean_title(&t[i]));
                let want = if want.is_empty() { &b.title } else { &want };
                a.title == *want && a.depth == b.depth && a.href == b.href
            });
    if !same {
        return Err(Error::Broken(
            "the table of contents did not read back".into(),
        ));
    }
    Ok(out)
}
// Every entry decompresses and matches its CRC, and the metadata reads back.
// Entries damaged in the source (`known`) may stay damaged.
pub fn verify(d: &[u8], want: &Meta, known: &[String]) -> Result<Book, Error> {
    let book = open(d)?;
    for e in &book.entries {
        if !known.contains(&e.name) {
            read(d, e)?;
        }
    }
    if d.get(30..38) != Some(b"mimetype") || d.get(38..58) != Some(b"application/epub+zip") {
        return Err(Error::Broken("mimetype".into()));
    }
    let mut got = book.meta.clone();
    let mut exp = want.clone();
    // Empty values are not written, and ISBNs are normalised.
    exp.isbn = isbn(&exp.isbn).unwrap_or_default();
    got.isbn = isbn(&got.isbn).unwrap_or_default();
    for m in [&mut got, &mut exp] {
        m.authors.retain(|a| !a.trim().is_empty());
        m.subjects.retain(|a| !a.trim().is_empty());
        for s in [
            &mut m.title,
            &mut m.series,
            &mut m.language,
            &mut m.publisher,
            &mut m.date,
            &mut m.description,
        ] {
            *s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        for a in m.authors.iter_mut().chain(m.subjects.iter_mut()) {
            *a = a.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        m.series_index = number(&m.series_index);
        if m.series.is_empty() {
            m.series_index.clear();
        }
    }
    if exp.isbn.is_empty() {
        got.isbn.clear();
    }
    if got != exp {
        let mut s = String::new();
        let _ = write!(s, "metadata did not read back: {got:?}");
        return Err(Error::Broken(s));
    }
    Ok(book)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn deflate_round_trip() {
        let text = "Глава первая. Он шёл по улице, и улица шла за ним. ".repeat(400);
        let mut noise = vec![];
        let mut x = 12345u32;
        for _ in 0..70000 {
            x = x.wrapping_mul(1103515245).wrapping_add(12345);
            noise.push((x >> 16) as u8);
        }
        for data in [
            text.as_bytes(),
            &noise[..],
            b"",
            b"a",
            b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            let d = deflate(data);
            assert_eq!(inflate(&d, 1 << 24).unwrap(), data);
        }
        assert!(deflate(text.as_bytes()).len() < text.len() / 10);
        let z = zip_new(&[("a.txt", text.as_bytes())]).unwrap();
        let e = entries(&z).unwrap();
        assert_eq!(e[0].name, "mimetype");
        assert_eq!(read(&z, &e[1]).unwrap(), text.as_bytes());
    }

    pub(crate) fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut o = vec![];
        let mut dir = vec![];
        for (n, b) in files {
            write_entry(&mut o, &mut dir, n, 0, crc32(b), b, b.len(), 0, 0x21);
        }
        let cd = o.len();
        for e in &dir {
            put32(&mut o, 0x02014b50);
            for v in [0x031e, 10, e.flags, e.method, e.time, e.date] {
                put16(&mut o, v)
            }
            put32(&mut o, e.crc);
            put32(&mut o, e.csize as u32);
            put32(&mut o, e.usize as u32);
            put16(&mut o, e.name.len() as u16);
            for _ in 0..4 {
                put16(&mut o, 0)
            }
            put32(&mut o, 0);
            put32(&mut o, e.offset as u32);
            o.extend_from_slice(e.name.as_bytes());
        }
        let size = o.len() - cd;
        put32(&mut o, 0x06054b50);
        put32(&mut o, 0);
        put16(&mut o, dir.len() as u16);
        put16(&mut o, dir.len() as u16);
        put32(&mut o, size as u32);
        put32(&mut o, cd as u32);
        put16(&mut o, 0);
        o
    }
    const CONTAINER: &[u8] = br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    const OPF3: &str = r##"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">urn:uuid:1234</dc:identifier>
    <dc:title id="t">Words &amp; Radiance</dc:title>
    <dc:creator id="c1">Brandon Sanderson</dc:creator>
    <meta refines="#c1" property="role" scheme="marc:relators">aut</meta>
    <dc:creator id="c2">Ilustrator</dc:creator>
    <meta refines="#c2" property="role" scheme="marc:relators">ill</meta>
    <dc:language>en</dc:language>
    <meta property="belongs-to-collection" id="s">The Stormlight Archive</meta>
    <meta refines="#s" property="collection-type">series</meta>
    <meta refines="#s" property="group-position">2</meta>
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="c" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="img" href="images/cover.jpg" media-type="image/jpeg" properties="cover-image"/>
  </manifest>
  <spine><itemref idref="c"/></spine>
</package>"##;
    const NAV: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="toc"><ol><li><a href="text/ch1.xhtml">Prologue</a><ol><li><a href="text/ch1.xhtml#a">1. Santhid</a></li></ol></li></ol></nav></body></html>"#;

    pub(crate) fn book3() -> Vec<u8> {
        zip(&[
            ("mimetype", b"application/epub+zip"),
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", OPF3.as_bytes()),
            ("OEBPS/nav.xhtml", NAV.as_bytes()),
            ("OEBPS/text/ch1.xhtml", b"<html/>"),
            ("OEBPS/images/cover.jpg", b"\xff\xd8\xff old"),
        ])
    }

    /// Titles in the NCX, which the reader only uses without a nav.
    pub(crate) fn ncx_titles(d: &[u8]) -> Vec<String> {
        let b = open(d).unwrap();
        let Some(e) = b
            .ncx
            .as_ref()
            .and_then(|p| b.entries.iter().find(|e| &e.name == p))
        else {
            return vec![];
        };
        let x = read(d, e).unwrap();
        ncx_labels("", &String::from_utf8_lossy(&x))
            .into_iter()
            .map(|l| l.toc.title)
            .collect()
    }

    // A book with a nav and a shorter NCX that names one entry differently.
    #[test]
    fn contents_titles() {
        let nav = r#"<html><body><h1>Contents</h1><nav epub:type="toc" id="toc"><h2>In this book</h2><ol>
<li><span>Part <i>One</i></span><ol><li><a href="t/a.xhtml"><span class="n">1</span></a></li>
<li><a href="t/a.xhtml#b"><b>2</b> Rain</a></li></ol></li><li><a href="t/c%20d.xhtml">3 &amp; 4</a></li></ol></nav><p>End &nbsp;</p></body></html>"#;
        let ncx = r#"<?xml version="1.0"?><ncx><docTitle><text>Book</text></docTitle><navMap>
<navPoint id="a"><navLabel><text>1</text></navLabel><content src="t/a.xhtml"/><navPoint id="b"><navLabel><text>Two</text></navLabel><content src="t/a.xhtml#b"/></navPoint></navPoint>
<navPoint id="x"><navLabel><text>Other</text></navLabel><content src="t/x.xhtml"/></navPoint></navMap></ncx>"#;
        let opf = OPF3.replace("<item id=\"c\"", "<item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/><item id=\"c\"");
        let make = |nav: &str| {
            zip(&[
                ("mimetype", b"application/epub+zip"),
                ("META-INF/container.xml", CONTAINER),
                ("OEBPS/content.opf", opf.as_bytes()),
                ("OEBPS/nav.xhtml", nav.as_bytes()),
                ("OEBPS/toc.ncx", ncx.as_bytes()),
                ("OEBPS/t/a.xhtml", b"<html/>"),
            ])
        };
        let d = make(nav);
        let b = open(&d).unwrap();
        let toc: Vec<_> = b
            .toc
            .iter()
            .map(|t| (t.title.as_str(), t.depth, t.href.as_str()))
            .collect();
        assert_eq!(
            toc,
            [
                ("Part One", 0, ""),
                ("1", 1, "OEBPS/t/a.xhtml"),
                ("2 Rain", 1, "OEBPS/t/a.xhtml#b"),
                ("3 & 4", 0, "OEBPS/t/c d.xhtml"),
            ]
        );
        let put = |d: &[u8], b: &Book, t: &[&str]| {
            let t: Vec<String> = t.iter().map(|s| s.to_string()).collect();
            save_checked(
                d,
                b,
                &Change {
                    meta: &b.meta,
                    cover: None,
                    toc: Some(&t),
                },
            )
        };
        let out = put(
            &d,
            &b,
            &["", " Глава 1 <a>\n\u{7} \"x\" ", "2. Snow", "3 & 4"],
        )
        .unwrap();
        let got = open(&out).unwrap();
        let file = |n: &str| {
            let e = got.entries.iter().find(|e| e.name == n).unwrap();
            String::from_utf8(read(&out, e).unwrap()).unwrap()
        };
        // Only the two titles differ, in both files.
        assert_eq!(
            file("OEBPS/nav.xhtml"),
            nav.replace(">1</span>", ">Глава 1 &lt;a&gt; &quot;x&quot;</span>")
                .replace("<b>2</b> Rain", "2. Snow")
        );
        assert_eq!(
            file("OEBPS/toc.ncx"),
            ncx.replace("<text>1<", "<text>Глава 1 &lt;a&gt; &quot;x&quot;<")
                .replace("<text>Two<", "<text>2. Snow<")
        );
        assert_eq!(got.opf, opf);
        // The same titles change nothing; a wrong count is refused.
        assert_eq!(
            put(&d, &b, &["Part One", "1", "2 Rain", "3 & 4"]).unwrap(),
            save(
                &d,
                &b,
                &Change {
                    meta: &b.meta,
                    cover: None,
                    toc: None
                }
            )
            .unwrap()
        );
        assert!(put(&d, &b, &["1"]).is_err());
        // EPUB 2: the contents come from the NCX alone.
        let d = make("<html/>");
        let b = open(&d).unwrap();
        let out = put(&d, &b, &["I", "II", "III"]).unwrap();
        assert_eq!(ncx_titles(&out), ["I", "II", "III"]);
        assert_eq!(open(&out).unwrap().toc[1].depth, 1);
    }

    #[test]
    fn reads_epub3() {
        let d = book3();
        let b = open(&d).unwrap();
        assert_eq!(b.meta.title, "Words & Radiance");
        assert_eq!(b.meta.authors, vec!["Brandon Sanderson"]);
        assert_eq!(b.meta.series, "The Stormlight Archive");
        assert_eq!(b.meta.series_index, "2");
        assert_eq!(b.meta.language, "en");
        assert_eq!(
            b.cover,
            Some(Cover {
                path: "OEBPS/images/cover.jpg".into(),
                media: "image/jpeg".into()
            })
        );
        assert_eq!(
            b.toc,
            vec![
                Toc {
                    title: "Prologue".into(),
                    depth: 0,
                    href: "OEBPS/text/ch1.xhtml".into(),
                },
                Toc {
                    title: "1. Santhid".into(),
                    depth: 1,
                    href: "OEBPS/text/ch1.xhtml#a".into(),
                }
            ]
        );
    }

    #[test]
    fn saves_only_changed_groups() {
        let d = book3();
        let b = open(&d).unwrap();
        let mut m = b.meta.clone();
        m.authors = vec!["Brandon Sanderson".into(), "Second Author".into()];
        m.series_index = "2.5".into();
        m.isbn = "978-0-7653-2636-2".into();
        let out = save(
            &d,
            &b,
            &Change {
                meta: &m,
                cover: Some((b"\xff\xd8\xff new", "image/jpeg")),
                toc: None,
            },
        )
        .unwrap();
        let v = verify(&out, &m, &[]).unwrap();
        // Untouched: title, illustrator, modified date and unique id.
        assert!(v
            .opf
            .contains(r#"<dc:title id="t">Words &amp; Radiance</dc:title>"#));
        assert!(v.opf.contains("Ilustrator"));
        assert!(v.opf.contains(
            "<meta refines=\"#c2\" property=\"role\" scheme=\"marc:relators\">ill</meta>"
        ));
        assert!(v.opf.contains("urn:uuid:1234"));
        assert!(v.opf.contains("urn:isbn:9780765326362"));
        assert!(v
            .opf
            .contains("<meta refines=\"#author-2\" property=\"file-as\">Author, Second</meta>"));
        assert!(!v.opf.contains("#c1"));
        assert_eq!(v.meta.series_index, "2.5");
        let cover = v
            .entries
            .iter()
            .find(|e| e.name == "OEBPS/images/cover.jpg")
            .unwrap();
        assert_eq!(read(&out, cover).unwrap(), b"\xff\xd8\xff new");
        // Saving without changes keeps the package document as it was.
        let same = save(
            &d,
            &b,
            &Change {
                meta: &b.meta,
                cover: None,
                toc: None,
            },
        )
        .unwrap();
        assert_eq!(open(&same).unwrap().opf, OPF3);
    }

    #[test]
    fn epub2_cover_and_series() {
        let opf = r#"<?xml version="1.0"?><package version="2.0" xmlns="http://www.idpf.org/2007/opf" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf"><dc:title>Книга</dc:title><dc:creator opf:role="aut" opf:file-as="Иванов, Иван">Иван Иванов</dc:creator><dc:identifier id="id" opf:scheme="ISBN">9785170000000</dc:identifier></metadata><manifest><item id="t" href="t.html" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="t"/></spine></package>"#;
        let d = zip(&[
            ("mimetype", b"application/epub+zip"),
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", opf.as_bytes()),
            ("OEBPS/t.html", b"x"),
        ]);
        let b = open(&d).unwrap();
        assert_eq!(b.meta.authors, vec!["Иван Иванов"]);
        assert!(b.cover.is_none());
        let mut m = b.meta.clone();
        m.series = "Цикл".into();
        m.series_index = "3".into();
        m.authors = vec!["Пётр Петров".into()];
        let out = save(
            &d,
            &b,
            &Change {
                meta: &m,
                cover: Some((b"\x89PNG", "image/png")),
                toc: None,
            },
        )
        .unwrap();
        let v = verify(&out, &m, &[]).unwrap();
        assert!(v.opf.contains(
            r#"<dc:creator opf:role="aut" opf:file-as="Петров, Пётр">Пётр Петров</dc:creator>"#
        ));
        assert!(v
            .opf
            .contains(r#"<meta name="calibre:series_index" content="3"/>"#));
        assert!(v
            .opf
            .contains(r#"<meta name="cover" content="booksplice-cover"/>"#));
        assert_eq!(v.cover.unwrap().path, "OEBPS/booksplice-cover.png");
    }

    #[test]
    fn refuses_drm_and_non_zip() {
        assert_eq!(
            open(b"not a zip at all, just text....").unwrap_err(),
            Error::NotZip
        );
        let enc = br#"<encryption><EncryptedData><EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes128-cbc"/></EncryptedData></encryption>"#;
        let d = zip(&[
            ("mimetype", b"application/epub+zip"),
            ("META-INF/encryption.xml", enc),
            ("META-INF/container.xml", CONTAINER),
        ]);
        assert_eq!(open(&d).unwrap_err(), Error::Drm);
        let font = br#"<encryption><EncryptedData><EncryptionMethod Algorithm="http://www.idpf.org/2008/embedding"/></EncryptedData></encryption>"#;
        let d = zip(&[
            ("mimetype", b"application/epub+zip"),
            ("META-INF/encryption.xml", font),
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", OPF3.as_bytes()),
        ]);
        assert!(open(&d).is_ok());
    }

    // BOOKSPLICE_EPUBS=<folder> cargo test epub_corpus -- --ignored --nocapture
    // Opens every EPUB under the folder, checks every entry, saves a copy
    // with changed metadata and a new cover and reads it back. Nothing is
    // written to disk.
    #[test]
    #[ignore]
    fn epub_corpus() {
        let root = std::path::PathBuf::from(std::env::var("BOOKSPLICE_EPUBS").unwrap());
        let mut files = vec![];
        let mut stack = vec![root];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p)
                } else if p
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("epub"))
                {
                    files.push(p)
                }
            }
        }
        let (mut ok, mut failed, mut drm) = (0, 0, 0);
        let (mut no_toc, mut no_series, mut no_isbn, mut no_author) = (0, 0, 0, 0);
        for f in &files {
            let d = std::fs::read(f).unwrap();
            let b = match open(&d) {
                Ok(b) => b,
                Err(Error::Drm | Error::Encrypted) => {
                    drm += 1;
                    continue;
                }
                Err(e) => {
                    failed += 1;
                    println!("OPEN {e:?} {}", f.display());
                    continue;
                }
            };
            if b.toc.is_empty() {
                no_toc += 1;
            }
            let mut m = b.meta.clone();
            m.title = format!("{} (test)", m.title);
            m.authors.push("Test Author".into());
            m.series = "Test Series".into();
            m.series_index = "4".into();
            m.isbn = "9780765326362".into();
            m.description = "A <b>new</b> & different description".into();
            m.subjects = vec!["Fantasy".into()];
            let cover = if b.cover.as_ref().is_some_and(|c| c.media == "image/png") {
                "image/png"
            } else {
                "image/jpeg"
            };
            let r = save(
                &d,
                &b,
                &Change {
                    meta: &m,
                    cover: Some((b"img", cover)),
                    toc: None,
                },
            )
            .and_then(|out| verify(&out, &m, &b.damaged));
            if let (Ok(dir), Ok(out)) = (std::env::var("BOOKSPLICE_EPUB_OUT"), &r) {
                let _ = out;
                if ok < 40 {
                    let saved = save(
                        &d,
                        &b,
                        &Change {
                            meta: &m,
                            cover: None,
                            toc: None,
                        },
                    )
                    .unwrap();
                    std::fs::write(format!("{dir}/{ok}.epub"), saved).unwrap();
                    #[cfg(unix)]
                    std::os::unix::fs::symlink(f, format!("{dir}/{ok}.orig.epub")).ok();
                }
            }
            if b.meta.series.is_empty() {
                no_series += 1
            }
            if b.meta.isbn.is_empty() {
                no_isbn += 1
            }
            if b.meta.authors.is_empty() {
                no_author += 1
            }
            match r {
                Ok(_) => {
                    ok += 1;
                    if !b.damaged.is_empty() {
                        println!("DAMAGED {:?} {}", b.damaged, f.display());
                    }
                }
                Err(e) => {
                    failed += 1;
                    println!("SAVE {e:?} {}", f.display());
                }
            }
        }
        println!("files {} ok {ok} drm {drm} failed {failed} without toc {no_toc} series {no_series} isbn {no_isbn} author {no_author}", files.len());
        assert_eq!(failed, 0);
    }

    #[test]
    fn isbn_checksums() {
        assert_eq!(isbn("978-0-7653-2636-2").as_deref(), Some("9780765326362"));
        assert_eq!(isbn("urn:isbn:0765326361").as_deref(), Some("0765326361"));
        assert_eq!(isbn("9780765326363"), None);
        assert_eq!(file_as("Brandon Sanderson"), "Sanderson, Brandon");
    }
}
