// Kindle KFX books without DRM to EPUB 3, without dependencies, shared by
// the desktop app and the web app (web/epub.rs).
//
// A KFX file is a container ("CONT") of entities ("ENTY"). Most entities
// are Amazon Ion binary values, called fragments here; pictures and fonts
// are raw bytes. Symbols up to the shared YJ_symbols table are numbers
// (written $N below); the book's own symbols, such as fragment names, come
// from the container's symbol table.
//
// The book: a reading order lists sections; a section's page template
// points to a storyline; a storyline is a tree of content nodes (text,
// containers, images, lists, tables). Text lives in separate content
// fragments, styles in style fragments, and links go to anchors that name
// a node by its id.
use crate::epub::{self, Error, Meta};
use crate::html;
use crate::mobi;
use crate::pack::{self, Item, Toc};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

const PIECE: usize = 200_000;

fn broken(ru: bool, en: &str, ruf: &str) -> Error {
    Error::Broken(if ru { ruf.into() } else { en.into() })
}

/// A KFX container, or a KFX file under DRM.
pub fn is_kfx(d: &[u8]) -> bool {
    d.starts_with(b"CONT") || is_drmion(d)
}
fn is_drmion(d: &[u8]) -> bool {
    d.starts_with(b"\xeaDRMION\xee")
}

// ---------------------------------------------------------------- Ion

#[derive(Clone, Debug)]
enum V {
    Null,
    Int(i64),
    Num(f64),
    Str(String),
    Sym(u32),
    List(Vec<V>),
    Struct(Vec<(u32, V)>),
}
static NO: V = V::Null;
impl V {
    fn get(&self, k: u32) -> &V {
        match self {
            V::Struct(f) => f.iter().find(|(n, _)| *n == k).map_or(&NO, |(_, v)| v),
            _ => &NO,
        }
    }
    fn has(&self, k: u32) -> bool {
        !matches!(self.get(k), V::Null)
    }
    fn list(&self) -> &[V] {
        match self {
            V::List(l) => l,
            _ => &[],
        }
    }
    fn sym(&self) -> Option<u32> {
        match self {
            V::Sym(s) => Some(*s),
            _ => None,
        }
    }
    fn int(&self) -> Option<i64> {
        match self {
            V::Int(i) => Some(*i),
            V::Num(f) if f.is_finite() => Some(*f as i64),
            _ => None,
        }
    }
    fn num(&self) -> Option<f64> {
        match self {
            V::Int(i) => Some(*i as f64),
            V::Num(f) if f.is_finite() => Some(*f),
            _ => None,
        }
    }
    fn str(&self) -> Option<&str> {
        match self {
            V::Str(s) => Some(s),
            _ => None,
        }
    }
}

struct Reader<'a> {
    d: &'a [u8],
    p: usize,
}
impl Reader<'_> {
    fn byte(&mut self) -> Option<u8> {
        let b = *self.d.get(self.p)?;
        self.p += 1;
        Some(b)
    }
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let end = self.p.checked_add(n)?;
        let s = self.d.get(self.p..end)?;
        self.p = end;
        Some(s)
    }
    fn varuint(&mut self) -> Option<u64> {
        let mut v: u64 = 0;
        for _ in 0..10 {
            let b = self.byte()?;
            v = v.checked_mul(128)? | u64::from(b & 0x7f);
            if b & 0x80 != 0 {
                return Some(v);
            }
        }
        None
    }
    fn varint(&mut self) -> Option<i64> {
        let b = self.byte()?;
        let neg = b & 0x40 != 0;
        let mut v = i64::from(b & 0x3f);
        let mut end = b & 0x80 != 0;
        let mut n = 0;
        while !end {
            let b = self.byte()?;
            v = v.checked_mul(128)? | i64::from(b & 0x7f);
            end = b & 0x80 != 0;
            n += 1;
            if n > 9 {
                return None;
            }
        }
        Some(if neg { -v } else { v })
    }
    fn magnitude(s: &[u8]) -> Option<u64> {
        let s = &s[s.iter().position(|&b| b != 0).unwrap_or(s.len())..];
        if s.len() > 8 {
            return None;
        }
        Some(s.iter().fold(0u64, |a, &b| (a << 8) | u64::from(b)))
    }
    /// The next value; Ok(None) for padding.
    fn value(&mut self, depth: usize) -> Option<Option<V>> {
        if depth > 64 {
            return None;
        }
        let td = self.byte()?;
        let (t, l) = (td >> 4, td & 0x0f);
        if l == 15 {
            return Some(Some(V::Null));
        }
        if t == 1 {
            return Some(Some(V::Int(i64::from(l == 1))));
        }
        let len = if l == 14 {
            usize::try_from(self.varuint()?).ok()?
        } else {
            usize::from(l)
        };
        // A sorted struct has its length after the descriptor.
        let len = if t == 13 && l == 1 {
            usize::try_from(self.varuint()?).ok()?
        } else {
            len
        };
        let body = self.take(len)?;
        let mut r = Reader { d: body, p: 0 };
        Some(Some(match t {
            0 => return Some(None),
            2 => V::Int(i64::try_from(Self::magnitude(body)?).ok()?),
            3 => V::Int(-i64::try_from(Self::magnitude(body)?).ok()?),
            4 => match len {
                0 => V::Num(0.0),
                4 => V::Num(f64::from(f32::from_be_bytes(body.try_into().ok()?))),
                8 => V::Num(f64::from_be_bytes(body.try_into().ok()?)),
                _ => return None,
            },
            5 => {
                if len == 0 {
                    V::Num(0.0)
                } else {
                    let exp = r.varint()?;
                    let rest = &body[r.p..];
                    let (neg, mag) = match rest.split_first() {
                        Some((&f, tail)) => {
                            let mut m = vec![f & 0x7f];
                            m.extend_from_slice(tail);
                            (f & 0x80 != 0, Self::magnitude(&m)?)
                        }
                        None => (false, 0),
                    };
                    let v = mag as f64 * 10f64.powi(i32::try_from(exp).ok()?);
                    V::Num(if neg { -v } else { v })
                }
            }
            6 => V::Null,
            7 => V::Sym(u32::try_from(Self::magnitude(body)?).ok()?),
            8 => V::Str(String::from_utf8_lossy(body).into_owned()),
            9 | 10 => V::Null,
            11 | 12 => {
                let mut l = vec![];
                while r.p < body.len() {
                    if let Some(v) = r.value(depth + 1)? {
                        l.push(v);
                    }
                }
                V::List(l)
            }
            13 => {
                let mut f = vec![];
                while r.p < body.len() {
                    let k = u32::try_from(r.varuint()?).ok()?;
                    if let Some(v) = r.value(depth + 1)? {
                        f.push((k, v));
                    }
                }
                V::Struct(f)
            }
            14 => {
                // Annotations are skipped: the wrapped value is what counts.
                let n = usize::try_from(r.varuint()?).ok()?;
                r.take(n)?;
                loop {
                    match r.value(depth + 1)? {
                        Some(v) => break v,
                        None if r.p < body.len() => continue,
                        None => break V::Null,
                    }
                }
            }
            _ => return None,
        }))
    }
}
/// The first value of an Ion stream.
fn ion(d: &[u8]) -> Option<V> {
    let mut r = Reader { d, p: 0 };
    loop {
        if r.d.get(r.p..r.p + 4) == Some(&[0xe0, 0x01, 0x00, 0xea]) {
            r.p += 4;
            continue;
        }
        if r.p >= d.len() {
            return None;
        }
        if let Some(v) = r.value(0)? {
            return Some(v);
        }
    }
}

// ---------------------------------------------------------------- container

struct Kfx<'a> {
    /// Ids from this one on are the book's own symbols.
    base: u32,
    names: Vec<String>,
    ids: HashMap<String, u32>,
    /// id, type, payload.
    ents: Vec<(u32, u32, &'a [u8])>,
    container_id: String,
}
fn le32(d: &[u8], o: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize)
}
fn le64(d: &[u8], o: usize) -> Option<usize> {
    usize::try_from(u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?)).ok()
}
fn slice(d: &[u8], off: usize, len: usize) -> Option<&[u8]> {
    d.get(off..off.checked_add(len)?)
}

fn open(d: &[u8], ru: bool) -> Result<Kfx<'_>, Error> {
    if is_drmion(d) {
        return Err(Error::Drm);
    }
    let bad = || broken(ru, "the KFX file is damaged", "файл KFX повреждён");
    if !d.starts_with(b"CONT") {
        return Err(bad());
    }
    let header_len = le32(d, 6).ok_or_else(bad)?;
    let info = slice(
        d,
        le32(d, 10).ok_or_else(bad)?,
        le32(d, 14).ok_or_else(bad)?,
    )
    .and_then(ion)
    .ok_or_else(bad)?;
    if info.get(411).int().unwrap_or(0) != 0 || info.get(410).int().unwrap_or(0) != 0 {
        return Err(Error::Drm);
    }
    let container_id = info.get(409).str().unwrap_or("").to_string();
    // The book's symbols follow the system table (9) and the imports.
    let mut base: u32 = 10;
    let mut names = vec![];
    if let (Some(o), Some(l)) = (info.get(415).int(), info.get(416).int()) {
        let st = slice(d, o as usize, l as usize)
            .and_then(ion)
            .ok_or_else(bad)?;
        let mut max = 9u32;
        for imp in st.get(6).list() {
            let m = imp.get(8).int().unwrap_or(0).max(9) as u32;
            max = max.saturating_add(m - 9);
        }
        base = max.saturating_add(1);
        names = st
            .get(7)
            .list()
            .iter()
            .map(|s| s.str().unwrap_or("").to_string())
            .collect();
    }
    let ids = names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.clone(), base + i as u32))
        .collect();
    let mut ents = vec![];
    let (io, il) = (info.get(413).int(), info.get(414).int());
    if let (Some(io), Some(il)) = (io, il) {
        let table = slice(d, io as usize, il as usize).ok_or_else(bad)?;
        for e in table.chunks_exact(24) {
            let id = le32(e, 0).ok_or_else(bad)? as u32;
            let ty = le32(e, 4).ok_or_else(bad)? as u32;
            let off = header_len
                .checked_add(le64(e, 8).ok_or_else(bad)?)
                .ok_or_else(bad)?;
            let ent = slice(d, off, le64(e, 16).ok_or_else(bad)?).ok_or_else(bad)?;
            if !ent.starts_with(b"ENTY") {
                return Err(bad());
            }
            let hl = le32(ent, 6).ok_or_else(bad)?;
            ents.push((id, ty, ent.get(hl..).ok_or_else(bad)?));
        }
    }
    if ents.is_empty() {
        return Err(bad());
    }
    Ok(Kfx {
        base,
        names,
        ids,
        ents,
        container_id,
    })
}
impl Kfx<'_> {
    fn name(&self, v: &V) -> String {
        match v {
            V::Str(s) => s.clone(),
            V::Sym(s) if *s >= self.base => self
                .names
                .get((*s - self.base) as usize)
                .cloned()
                .unwrap_or_default(),
            V::Sym(s) => format!("${s}"),
            _ => String::new(),
        }
    }
    /// The symbol id of a name, as a fragment id.
    fn id(&self, v: &V) -> Option<u32> {
        match v {
            V::Sym(s) => Some(*s),
            V::Str(s) => self.ids.get(s.as_str()).copied(),
            _ => None,
        }
    }
    /// Parsed fragments of the given types.
    fn frags(&self, types: &[u32]) -> HashMap<(u32, u32), V> {
        self.ents
            .iter()
            .filter(|(_, t, _)| types.contains(t))
            .filter_map(|(i, t, p)| Some(((*t, *i), ion(p)?)))
            .collect()
    }
    fn first(&self, ty: u32) -> Option<V> {
        self.ents
            .iter()
            .filter(|(_, t, _)| *t == ty)
            .find_map(|(_, _, p)| ion(p))
    }
    fn raw(&self, ty: u32, id: u32) -> Option<&[u8]> {
        self.ents
            .iter()
            .find(|(i, t, _)| *t == ty && *i == id)
            .map(|(_, _, p)| *p)
    }
}

// ---------------------------------------------------------------- metadata

fn flip(a: &str) -> String {
    let a = a.trim();
    match a.split_once(',') {
        Some((last, first)) if !first.contains(',') && !first.trim().is_empty() => {
            format!("{} {}", first.trim(), last.trim())
        }
        _ => a.to_string(),
    }
}
fn meta(k: &Kfx) -> (Meta, Option<String>, String) {
    let mut m = Meta::default();
    let mut cover = None;
    let mut asin = String::new();
    let mut put = |key: &str, v: &V, m: &mut Meta| {
        let s = match v {
            V::Str(s) => s.trim().to_string(),
            _ => return,
        };
        if s.is_empty() {
            return;
        }
        match key {
            "title" if m.title.is_empty() => m.title = s,
            "author" => {
                for a in s.split(['&', ';']) {
                    let a = flip(a);
                    if !a.is_empty() && !m.authors.contains(&a) {
                        m.authors.push(a);
                    }
                }
            }
            "publisher" if m.publisher.is_empty() => m.publisher = s,
            "language" if m.language.is_empty() => {
                m.language = s.split(['-', '_']).next().unwrap_or("").to_lowercase()
            }
            "issue_date" if m.date.is_empty() => {
                m.date = s.chars().take(10).collect();
                if m.date.get(..4).is_none_or(|y| y.parse::<u32>().is_err()) {
                    m.date.clear();
                }
            }
            "description" if m.description.is_empty() => m.description = html::plain(&s),
            "cover_image" => cover = Some(s),
            "ASIN" | "content_id" if asin.is_empty() => asin = s,
            _ => {}
        }
    };
    if let Some(md) = k.first(490) {
        for cat in md.get(491).list() {
            for kv in cat.get(258).list() {
                put(kv.get(492).str().unwrap_or(""), kv.get(307), &mut m);
            }
        }
    }
    // Older books keep the fields in the $258 fragment.
    if let Some(md) = k.first(258) {
        for (key, n) in [
            ("title", 153),
            ("author", 222),
            ("publisher", 232),
            ("language", 10),
            ("issue_date", 219),
            ("description", 154),
            ("ASIN", 224),
        ] {
            put(key, md.get(n), &mut m);
        }
        if cover.is_none() {
            let c = k.name(md.get(424));
            if !c.is_empty() {
                cover = Some(c);
            }
        }
    }
    m.title = m.title.split_whitespace().collect::<Vec<_>>().join(" ");
    (m, cover, asin)
}

/// The metadata of a KFX book without reading its text.
pub fn describe(d: &[u8], ru: bool) -> Result<Meta, Error> {
    Ok(meta(&open(d, ru)?).0)
}

// ---------------------------------------------------------------- styles

fn number(x: f64) -> String {
    let s = format!("{:.4}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s.to_string()
    }
}
/// A length: {$307 value, $306 unit}.
fn length(v: &V, line: bool) -> Option<String> {
    let x = v.get(307).num().unwrap_or(0.0);
    let unit = v.get(306).sym()?;
    Some(match unit {
        308 if line => number(x),
        308 => format!("{}em", number(x)),
        // Line heights: 1.2em each.
        310 if line => number(x * 1.2),
        310 => format!("{}em", number(x * 1.2)),
        314 => format!("{}%", number(x)),
        318 => format!("{}pt", number(x)),
        319 => format!("{}px", number(x)),
        505 => format!("{}rem", number(x)),
        _ if x == 0.0 => "0".into(),
        _ => return None,
    })
}
fn color(v: &V) -> Option<String> {
    let c = u32::try_from(v.int()?).ok()?;
    let a = c >> 24;
    let rgb = c & 0xff_ffff;
    Some(if a == 0xff || a == 0 {
        format!("#{rgb:06x}")
    } else {
        format!(
            "rgba({},{},{},{})",
            rgb >> 16,
            (rgb >> 8) & 0xff,
            rgb & 0xff,
            number(f64::from(a) / 255.0)
        )
    })
}
fn family(s: &str, default: &str) -> Option<String> {
    let mut out = vec![];
    for f in s.split(',') {
        let f = f.trim().trim_matches(['"', '\'']);
        let f = if f == "default" { default } else { f };
        if f.is_empty() || f.contains(['<', '>', '{', '}', ';', '\\']) {
            continue;
        }
        let generic = matches!(
            f,
            "serif" | "sans-serif" | "monospace" | "cursive" | "fantasy"
        );
        let f = if generic {
            f.to_string()
        } else {
            format!("\"{}\"", f.replace('"', ""))
        };
        if !out.contains(&f) {
            out.push(f);
        }
    }
    (!out.is_empty()).then(|| out.join(","))
}
/// CSS declarations of a KFX style.
fn css(s: &V, default_family: &str) -> String {
    let mut out = String::new();
    let mut put = |k: &str, v: Option<String>| {
        if let Some(v) = v {
            let _ = write!(out, "{k}:{v};");
        }
    };
    put(
        "font-family",
        s.get(11).str().and_then(|f| family(f, default_family)),
    );
    put(
        "font-style",
        s.get(12).sym().and_then(|v| match v {
            382 => Some("italic".into()),
            381 => Some("oblique".into()),
            350 => Some("normal".into()),
            _ => None,
        }),
    );
    put(
        "font-weight",
        s.get(13).sym().and_then(|v| {
            Some(
                match v {
                    350 => "normal",
                    355 => "100",
                    356 => "200",
                    357 => "300",
                    359 => "500",
                    360 => "600",
                    361 => "bold",
                    362 => "800",
                    363 => "900",
                    _ => return None,
                }
                .to_string(),
            )
        }),
    );
    put("font-size", length(s.get(16), false));
    put("color", color(s.get(19)));
    let mut deco = vec![];
    if s.get(23).sym() == Some(328) {
        deco.push("underline");
    }
    if s.get(27).sym() == Some(328) {
        deco.push("line-through");
    }
    if !deco.is_empty() {
        put("text-decoration", Some(deco.join(" ")));
    } else if s.get(23).sym() == Some(349) && s.get(27).sym() != Some(328) {
        put("text-decoration", Some("none".into()));
    }
    put("letter-spacing", length(s.get(32), false));
    put("word-spacing", length(s.get(33), false));
    put(
        "text-align",
        s.get(34).sym().and_then(|v| {
            Some(
                match v {
                    59 => "left",
                    61 => "right",
                    320 => "center",
                    321 => "justify",
                    _ => return None,
                }
                .to_string(),
            )
        }),
    );
    put("text-indent", length(s.get(36), false));
    put(
        "text-transform",
        s.get(41).sym().and_then(|v| {
            Some(
                match v {
                    349 => "none",
                    372 => "uppercase",
                    373 => "lowercase",
                    374 => "capitalize",
                    _ => return None,
                }
                .to_string(),
            )
        }),
    );
    put("line-height", length(s.get(42), true));
    put(
        "vertical-align",
        s.get(44).sym().and_then(|v| {
            Some(
                match v {
                    370 => "super",
                    371 => "sub",
                    350 => "baseline",
                    _ => return None,
                }
                .to_string(),
            )
        }),
    );
    for (k, n) in [
        ("margin-top", 47),
        ("margin-left", 48),
        ("margin-bottom", 49),
        ("margin-right", 50),
        ("padding-top", 52),
        ("padding-left", 53),
        ("padding-bottom", 54),
        ("padding-right", 55),
        ("width", 56),
    ] {
        put(k, length(s.get(n), false));
    }
    // Percent heights only make sense on a fixed page.
    put(
        "height",
        length(s.get(57), false).filter(|h| !h.ends_with('%')),
    );
    if let Some(b) = s.get(88).sym() {
        let style = match b {
            330 => "dashed",
            336 => "dotted",
            349 => "none",
            _ => "solid",
        };
        let w = length(s.get(93), false).unwrap_or_else(|| "1px".into());
        let c = color(s.get(83)).unwrap_or_else(|| "currentColor".into());
        put("border", Some(format!("{w} {style} {c}")));
    }
    put(
        "hyphens",
        s.get(127).sym().and_then(|v| {
            Some(
                match v {
                    349 => "none",
                    383 => "auto",
                    384 => "manual",
                    _ => return None,
                }
                .to_string(),
            )
        }),
    );
    if s.get(135).sym() == Some(353) {
        put("page-break-inside", Some("avoid".into()));
    }
    out
}
fn class(name: &str) -> String {
    let mut c = String::from("k");
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            c.push(ch);
        } else {
            let _ = write!(c, "_{:x}", ch as u32);
        }
    }
    c
}

// ---------------------------------------------------------------- content

struct Conv<'a, 'b> {
    k: &'b Kfx<'a>,
    frags: HashMap<(u32, u32), V>,
    /// Text fragments by name.
    texts: HashMap<u32, Vec<String>>,
    /// Pictures by resource name: path in the book.
    images: HashMap<u32, Option<String>>,
    files: Vec<Item>,
    used_styles: HashSet<u32>,
    targets: HashSet<i64>,
    /// Node id: index of the page it is on.
    placed: HashMap<i64, usize>,
    pages: Vec<String>,
    cur: String,
    seen_text: bool,
}

// JPEG XR pictures become JPEG or PNG.
fn jxr_web(raw: &[u8]) -> Option<(Vec<u8>, &'static str)> {
    if !crate::jxr::is_jxr(raw) {
        return None;
    }
    crate::jxr::to_web(raw).ok()
}

fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' | '\u{2028}' => out.push_str("<br/>"),
            '\t' | '\r' => out.push(' '),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

impl Conv<'_, '_> {
    fn frag(&self, ty: u32, v: &V) -> Option<&V> {
        let id = self.k.id(v)?;
        self.frags.get(&(ty, id))
    }
    fn image(&mut self, name: &V) -> Option<String> {
        let id = self.k.id(name)?;
        if let Some(p) = self.images.get(&id) {
            return p.clone();
        }
        let path = (|| {
            let r = self.frags.get(&(164, id))?;
            let loc = self.k.id(r.get(165))?;
            let raw = self.k.raw(417, loc)?;
            let (bytes, media, ext) = if let Some((m, e)) = mobi::sniff(raw) {
                (raw.to_vec(), m, e)
            } else if let Some((b, m)) = jxr_web(raw) {
                (b, m, if m == "image/png" { "png" } else { "jpg" })
            } else {
                return None;
            };
            let path = format!("images/i{:04}.{ext}", self.files.len());
            self.files.push(Item {
                path: path.clone(),
                media: media.into(),
                bytes,
            });
            Some(path)
        })();
        self.images.insert(id, path.clone());
        path
    }
    fn attrs(&mut self, n: &V) -> String {
        let mut a = String::new();
        if let Some(e) = n.get(155).int() {
            self.placed.entry(e).or_insert(self.pages.len());
            if self.targets.contains(&e) {
                let _ = write!(a, " id=\"k{e}\"");
            }
        }
        if let Some(s) = self.k.id(n.get(157)) {
            if self.frags.contains_key(&(157, s)) {
                self.used_styles.insert(s);
                let _ = write!(a, " class=\"{}\"", class(&self.k.name(n.get(157))));
            }
        }
        a
    }
    fn link(&self, anchor: &V) -> Option<String> {
        let a = self.frag(266, anchor)?;
        if let Some(u) = a.get(186).str() {
            return Some(html::escape(u));
        }
        let e = a.get(183).get(155).int()?;
        Some(format!("\u{1}{e}\u{2}"))
    }
    /// A text with its style events as spans and links.
    fn text(&mut self, n: &V) -> String {
        let t = n.get(145);
        let s: String = match t {
            V::Str(s) => s.clone(),
            _ => {
                let idx = t.get(403).int().unwrap_or(-1);
                self.k
                    .id(t.get(4))
                    .and_then(|id| self.texts.get(&id))
                    .and_then(|l| l.get(usize::try_from(idx).ok()?))
                    .cloned()
                    .unwrap_or_default()
            }
        };
        if !s.trim().is_empty() {
            self.seen_text = true;
        }
        let chars: Vec<char> = s.chars().collect();
        let n_chars = chars.len();
        // (start, end, open, close)
        let mut ev: Vec<(usize, usize, String, &'static str)> = vec![];
        for e in n.get(142).list() {
            let start = e.get(143).int().unwrap_or(0).max(0) as usize;
            let len = e.get(144).int().unwrap_or(0).max(0) as usize;
            let end = start.saturating_add(len).min(n_chars);
            if start >= end {
                continue;
            }
            let mut attrs = String::new();
            if let Some(sid) = self.k.id(e.get(157)) {
                if self.frags.contains_key(&(157, sid)) {
                    self.used_styles.insert(sid);
                    let _ = write!(attrs, " class=\"{}\"", class(&self.k.name(e.get(157))));
                }
            }
            let href = if e.has(179) {
                self.link(e.get(179))
            } else {
                None
            };
            match href {
                Some(h) => ev.push((start, end, format!("<a href=\"{h}\"{attrs}>"), "</a>")),
                None if !attrs.is_empty() => {
                    ev.push((start, end, format!("<span{attrs}>"), "</span>"))
                }
                None => {}
            }
        }
        ev.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        let mut out = String::new();
        let mut stack: Vec<(usize, &str, bool)> = vec![]; // end, close, is_link
        let mut k = 0;
        let mut pos = 0;
        let mut buf = String::new();
        while pos <= n_chars {
            while let Some(&(end, close, _)) = stack.last() {
                if end <= pos {
                    out.push_str(&clean(&buf));
                    buf.clear();
                    out.push_str(close);
                    stack.pop();
                } else {
                    break;
                }
            }
            while k < ev.len() && ev[k].0 == pos {
                let (_, end, open, close) = &ev[k];
                let limit = stack.last().map_or(n_chars, |s| s.0);
                let in_link = stack.iter().any(|s| s.2);
                let is_link = *close == "</a>";
                k += 1;
                if is_link && in_link {
                    continue;
                }
                out.push_str(&clean(&buf));
                buf.clear();
                out.push_str(open);
                stack.push(((*end).min(limit), close, is_link));
            }
            if pos < n_chars {
                buf.push(chars[pos]);
            }
            pos += 1;
        }
        out.push_str(&clean(&buf));
        while let Some((_, close, _)) = stack.pop() {
            out.push_str(close);
        }
        out
    }
    fn children<'v>(&self, n: &'v V) -> Vec<&'v V> {
        n.get(146).list().iter().collect()
    }
    /// Renders a node into `out`. Inline nodes become spans.
    fn node(&mut self, n: &V, out: &mut String, inline: bool, depth: usize) {
        if depth > 60 {
            return;
        }
        let n = match n {
            V::Sym(_) | V::Str(_) => match self.frag(259, n).or_else(|| self.frag(260, n)) {
                Some(f) => &f.clone(),
                None => return,
            },
            n => n,
        };
        let ty = n.get(159).sym().unwrap_or(270);
        let attrs = self.attrs(n);
        let heading = n
            .get(790)
            .int()
            .filter(|h| (1..=6).contains(h))
            .map(|h| format!("h{h}"));
        let kids = self.children(n);
        // A node that points to a storyline: its nodes are the children.
        let story: Vec<V> = if n.has(176) {
            self.frag(259, n.get(176))
                .map(|s| s.get(146).list().to_vec())
                .unwrap_or_default()
        } else {
            vec![]
        };
        match ty {
            271 => {
                if let Some(src) = self.image(n.get(175)) {
                    let alt = n.get(584).str().unwrap_or("");
                    let _ = write!(
                        out,
                        "<img src=\"{}\" alt=\"{}\"{attrs}/>",
                        html::escape(&src),
                        html::escape(alt)
                    );
                }
            }
            596 if !inline => {
                let _ = write!(out, "<hr{attrs}/>");
            }
            _ if n.has(145) => {
                let tag = if inline {
                    "span".to_string()
                } else {
                    heading.unwrap_or_else(|| "p".into())
                };
                let body = self.text(n);
                let _ = write!(out, "<{tag}{attrs}>{body}</{tag}>");
            }
            276 if !inline => {
                let ordered = n.get(100).sym().is_some_and(|s| s >= 343);
                let tag = if ordered { "ol" } else { "ul" };
                let _ = write!(out, "<{tag}{attrs}>");
                for c in kids {
                    if c.get(159).sym() == Some(277) {
                        self.node(c, out, false, depth + 1);
                    } else {
                        out.push_str("<li style=\"list-style:none\">");
                        self.node(c, out, false, depth + 1);
                        out.push_str("</li>");
                    }
                }
                let _ = write!(out, "</{tag}>");
            }
            277 if !inline => {
                let _ = write!(out, "<li{attrs}>");
                for c in kids {
                    self.node(c, out, false, depth + 1);
                }
                out.push_str("</li>");
            }
            278 if !inline => {
                let _ = write!(out, "<table{attrs}>");
                let cols = n.get(152).list();
                if !cols.is_empty() {
                    out.push_str("<colgroup>");
                    for c in cols {
                        match length(c.get(56), false) {
                            Some(w) => {
                                let _ = write!(out, "<col style=\"width:{w}\"/>");
                            }
                            None => out.push_str("<col/>"),
                        }
                    }
                    out.push_str("</colgroup>");
                }
                let mut body_open = false;
                for c in kids {
                    match c.get(159).sym() {
                        Some(151) | Some(454) => {
                            if body_open {
                                out.push_str("</tbody>");
                                body_open = false;
                            }
                            let t = if c.get(159).sym() == Some(151) {
                                "thead"
                            } else {
                                "tbody"
                            };
                            let a = self.attrs(c);
                            let _ = write!(out, "<{t}{a}>");
                            for r in self.children(c) {
                                self.row(r, out, depth + 2);
                            }
                            let _ = write!(out, "</{t}>");
                        }
                        _ => {
                            if !body_open {
                                out.push_str("<tbody>");
                                body_open = true;
                            }
                            self.row(c, out, depth + 1);
                        }
                    }
                }
                if body_open {
                    out.push_str("</tbody>");
                }
                out.push_str("</table>");
            }
            _ => {
                let tag = if inline {
                    "span".to_string()
                } else if heading.is_some()
                    && kids
                        .iter()
                        .all(|c| c.has(145) || c.get(159).sym() == Some(271))
                {
                    heading.clone().unwrap_or_default()
                } else {
                    "div".to_string()
                };
                let inner_inline = inline || tag.starts_with('h');
                let _ = write!(out, "<{tag}{attrs}>");
                for c in kids {
                    self.node(c, out, inner_inline, depth + 1);
                }
                for c in &story {
                    self.node(c, out, inner_inline, depth + 1);
                }
                let _ = write!(out, "</{tag}>");
            }
        }
    }
    fn row(&mut self, r: &V, out: &mut String, depth: usize) {
        let a = self.attrs(r);
        let _ = write!(out, "<tr{a}>");
        for c in self.children(r) {
            let a = self.attrs(c);
            let _ = write!(out, "<td{a}>");
            if c.has(145) {
                let t = self.text(c);
                out.push_str(&t);
            } else {
                for x in self.children(c) {
                    self.node(x, out, false, depth + 1);
                }
            }
            out.push_str("</td>");
        }
        out.push_str("</tr>");
    }
    fn flush(&mut self) {
        let body = std::mem::take(&mut self.cur);
        self.pages.push(body);
    }
    /// A section: its first page template, its storyline split into pages.
    fn section(&mut self, s: &V) {
        let Some(t) = s.get(141).list().first() else {
            return;
        };
        let t = t.clone();
        let story: Vec<V> = self
            .frag(259, t.get(176))
            .map(|x| x.get(146).list().to_vec())
            .unwrap_or_default();
        if let Some(e) = t.get(155).int() {
            self.placed.entry(e).or_insert(self.pages.len());
            if self.targets.contains(&e) {
                let _ = write!(self.cur, "<div id=\"k{e}\"></div>");
            }
        }
        let mut kids: Vec<V> = t.get(146).list().to_vec();
        kids.extend(story);
        for c in &kids {
            let mut out = String::new();
            self.node(c, &mut out, false, 0);
            self.cur.push_str(&out);
            if self.cur.len() > PIECE {
                self.flush();
            }
        }
        if !self.cur.is_empty() {
            self.flush();
        }
    }
}

/// An EPUB 3 made from a KFX book, metadata included.
pub fn convert(d: &[u8], modified: &str, ru: bool) -> Result<Vec<u8>, Error> {
    let k = open(d, ru)?;
    let (mut m, cover_name, asin) = meta(&k);
    let frags = k.frags(&[145, 157, 164, 259, 260, 262, 266, 391]);
    let mut texts = HashMap::new();
    for ((t, id), v) in &frags {
        if *t == 145 {
            let l: Vec<String> = v
                .get(146)
                .list()
                .iter()
                .map(|s| s.str().unwrap_or("").to_string())
                .collect();
            texts.insert(*id, l);
        }
    }
    let doc = k.first(538);
    let order_frag = k.first(258);
    let default_family = doc
        .as_ref()
        .and_then(|d| d.get(11).str().map(str::to_string))
        .unwrap_or_default();
    // Reading order: the first one listed.
    let mut sections: Vec<u32> = vec![];
    for src in [&doc, &order_frag].into_iter().flatten() {
        if let Some(o) = src.get(169).list().first() {
            sections = o.get(170).list().iter().filter_map(|s| k.id(s)).collect();
            if !sections.is_empty() {
                break;
            }
        }
    }
    if sections.is_empty() {
        sections = k.ents.iter().filter(|e| e.1 == 260).map(|e| e.0).collect();
    }
    // Navigation and link targets.
    let nav_root = k.first(389);
    let mut navs: Vec<V> = vec![];
    if let Some(n) = &nav_root {
        if let Some(o) = n.list().first() {
            for c in o.get(392).list() {
                match c {
                    V::Struct(_) => navs.push(c.clone()),
                    other => {
                        if let Some(f) = k.id(other).and_then(|id| frags.get(&(391, id))) {
                            navs.push(f.clone());
                        }
                    }
                }
            }
        }
    }
    let mut targets: HashSet<i64> = HashSet::new();
    for ((t, _), v) in &frags {
        if *t == 266 {
            if let Some(e) = v.get(183).get(155).int() {
                targets.insert(e);
            }
        }
    }
    fn walk_nav(v: &V, out: &mut Vec<(String, i64, usize)>, depth: usize) {
        if depth > 20 {
            return;
        }
        for e in v.get(247).list() {
            let label = e.get(241).get(244).str().unwrap_or("").trim().to_string();
            let mut d = depth;
            if let (false, Some(t)) = (label.is_empty(), e.get(246).get(155).int()) {
                out.push((label, t, depth));
                d += 1;
            }
            walk_nav(e, out, d);
        }
    }
    let mut toc_targets = vec![];
    for n in &navs {
        if n.get(235).sym() == Some(212) {
            walk_nav(n, &mut toc_targets, 0);
        }
    }
    for (_, e, _) in &toc_targets {
        targets.insert(*e);
    }

    let mut c = Conv {
        k: &k,
        frags,
        texts,
        images: HashMap::new(),
        files: vec![],
        used_styles: HashSet::new(),
        targets,
        placed: HashMap::new(),
        pages: vec![],
        cur: String::new(),
        seen_text: false,
    };
    for s in &sections {
        if let Some(sec) = c.frags.get(&(260, *s)).cloned() {
            c.section(&sec);
        }
    }
    if !c.seen_text && c.files.is_empty() {
        return Err(broken(ru, "the book has no text", "в книге нет текста"));
    }
    // Empty pages join the next one.
    let mut keep: Vec<usize> = vec![]; // old index -> new index
    let mut bodies: Vec<String> = vec![];
    let mut pending = String::new();
    for p in &c.pages {
        pending.push_str(p);
        keep.push(bodies.len());
        let has = !html::plain(&pending).trim().is_empty() || pending.contains("<img");
        if has {
            bodies.push(std::mem::take(&mut pending));
        }
    }
    if !pending.is_empty() {
        match bodies.last_mut() {
            Some(l) => l.push_str(&pending),
            None => bodies.push(pending),
        }
    }
    let last = bodies.len().saturating_sub(1);
    let file = |i: usize| {
        format!(
            "part{:04}.xhtml",
            keep.get(i).copied().unwrap_or(0).min(last)
        )
    };
    let place = |e: i64| c.placed.get(&e).map(|&i| file(i));
    // Links.
    let fill = |s: &str| -> String {
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(i) = rest.find('\u{1}') {
            out.push_str(&rest[..i]);
            let end = rest[i..].find('\u{2}').map_or(rest.len(), |j| i + j);
            let e: i64 = rest[i + 1..end].parse().unwrap_or(-1);
            match place(e) {
                Some(f) => {
                    let _ = write!(out, "{f}#k{e}");
                }
                None => out.push('#'),
            }
            rest = rest.get(end + 1..).unwrap_or("");
        }
        out.push_str(rest);
        out
    };
    if m.title.is_empty() {
        m.title = toc_targets.first().map(|t| t.0.clone()).unwrap_or_default();
    }
    let lang = if m.language.is_empty() {
        "und".to_string()
    } else {
        m.language.clone()
    };
    let title = m.title.clone();

    // Styles and fonts.
    // Kindle draws only what the styles say: no default margins or heading sizes.
    let mut sheet = String::from(
        "p,div,h1,h2,h3,h4,h5,h6,ul,ol,li,table,hr{margin:0}\nh1,h2,h3,h4,h5,h6{font-size:1em;font-weight:normal}\nimg{max-width:100%}\ntable{border-collapse:collapse}\n",
    );
    let mut body_css = String::new();
    if let Some(d) = &doc {
        if let Some(f) = d.get(11).str().and_then(|f| family(f, "")) {
            let _ = write!(body_css, "font-family:{f};");
        }
        if let Some(l) = length(d.get(42), true) {
            let _ = write!(body_css, "line-height:{l};");
        }
    }
    if !body_css.is_empty() {
        let _ = writeln!(sheet, "body{{{body_css}}}");
    }
    let font_frags: Vec<V> = c
        .frags
        .iter()
        .filter(|((t, _), _)| *t == 262)
        .map(|(_, v)| v.clone())
        .collect();
    for (i, f) in font_frags.iter().enumerate() {
        let Some(raw) = k.id(f.get(165)).and_then(|l| k.raw(418, l)) else {
            continue;
        };
        let (ext, media) = match raw {
            [b'O', b'T', b'T', b'O', ..] => ("otf", "font/otf"),
            [b'w', b'O', b'F', b'F', ..] => ("woff", "font/woff"),
            [b'w', b'O', b'F', b'2', ..] => ("woff2", "font/woff2"),
            _ => ("ttf", "font/ttf"),
        };
        let path = format!("fonts/f{i:03}.{ext}");
        let fam = f
            .get(11)
            .str()
            .unwrap_or("")
            .replace(['"', '\\', ';', '{', '}'], "");
        let mut face = format!("@font-face{{font-family:\"{fam}\";src:url({path});");
        let st = css(
            &V::Struct(vec![(12, f.get(12).clone()), (13, f.get(13).clone())]),
            "",
        );
        face.push_str(&st);
        face.push_str("}\n");
        sheet.push_str(&face);
        c.files.push(Item {
            path,
            media: media.into(),
            bytes: raw.to_vec(),
        });
    }
    let mut styles: Vec<u32> = c.used_styles.iter().copied().collect();
    styles.sort();
    for s in styles {
        let Some(v) = c.frags.get(&(157, s)) else {
            continue;
        };
        let decl = css(v, &default_family);
        let name = class(&k.name(&V::Sym(s)));
        if !decl.is_empty() {
            let _ = writeln!(sheet, ".{name}{{{decl}}}");
        }
        // Centered boxes, pictures among them.
        if v.get(580).sym() == Some(320) {
            let _ = writeln!(sheet, "img.{name}{{display:block}}");
            if !v.has(48) && !v.has(50) {
                let _ = writeln!(sheet, ".{name}{{margin-left:auto;margin-right:auto}}");
            }
        }
    }
    c.files.push(Item {
        path: "style.css".into(),
        media: "text/css".into(),
        bytes: sheet.into_bytes(),
    });

    let pages: Vec<(String, String)> = bodies
        .iter()
        .enumerate()
        .map(|(i, b)| {
            (
                format!("part{i:04}.xhtml"),
                mobi::page(&lang, &title, &["style.css".into()], &[], "", &fill(b)),
            )
        })
        .collect();
    let mut toc: Vec<Toc> = toc_targets
        .iter()
        .map(|(t, e, depth)| Toc {
            title: t.chars().take(200).collect(),
            href: match place(*e) {
                Some(f) => format!("{f}#k{e}"),
                None => "part0000.xhtml".into(),
            },
            depth: *depth,
        })
        .collect();
    // Some books list only "Start": headings do better then.
    if toc.len() <= 1 {
        let h = mobi::headings_toc(&pages);
        if h.len() > toc.len() {
            toc = h;
        }
    }
    if toc.is_empty() {
        toc.push(Toc {
            title: if title.is_empty() {
                "1".into()
            } else {
                title.clone()
            },
            href: "part0000.xhtml".into(),
            depth: 0,
        });
    }
    let cover = cover_name.and_then(|n| {
        let id = k.ids.get(n.as_str()).copied()?;
        c.image(&V::Sym(id))
    });
    let cover_page = cover.as_ref().and_then(|cv| {
        let shown = pages.first().is_some_and(|(_, b)| b.contains(cv.as_str()));
        (!shown).then(|| {
            mobi::page(
                &lang,
                &title,
                &[],
                &[
                    "body{margin:0;padding:0;text-align:center}img{max-width:100%;max-height:100%}"
                        .into(),
                ],
                "",
                &format!("<div><img src=\"{}\" alt=\"\"/></div>", html::escape(cv)),
            )
        })
    });
    let id = if !asin.is_empty() {
        asin
    } else if !k.container_id.is_empty() {
        k.container_id.clone()
    } else {
        format!(
            "{:08x}",
            epub::crc32(d.get(..d.len().min(65536)).unwrap_or(d))
        )
    };
    let files = std::mem::take(&mut c.files);
    pack::build(
        pack::Pack {
            uid: format!("booksplice-kfx:{id}"),
            lang: lang.clone(),
            meta: m,
            modified: modified.to_string(),
            pages: pages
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
        &|body| mobi::page(&lang, &title, &[], &[], "", body),
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // Ion writer for tests.
    fn len_td(t: u8, body: Vec<u8>) -> Vec<u8> {
        let mut out = vec![];
        if body.len() < 14 {
            out.push((t << 4) | body.len() as u8);
        } else {
            out.push((t << 4) | 14);
            out.extend(varuint(body.len() as u64));
        }
        out.extend(body);
        out
    }
    fn varuint(mut v: u64) -> Vec<u8> {
        let mut b = vec![(v & 0x7f) as u8 | 0x80];
        v >>= 7;
        while v > 0 {
            b.insert(0, (v & 0x7f) as u8);
            v >>= 7;
        }
        b
    }
    pub(crate) enum W {
        I(u64),
        S(&'static str),
        Y(u32),
        L(Vec<W>),
        T(Vec<(u32, W)>),
        D(i64, u8), // value * 10^-scale
    }
    fn enc(w: &W) -> Vec<u8> {
        match w {
            W::I(0) => vec![0x20],
            W::I(i) => {
                let b: Vec<u8> = i
                    .to_be_bytes()
                    .into_iter()
                    .skip_while(|&x| x == 0)
                    .collect();
                len_td(2, b)
            }
            W::S(s) => len_td(8, s.as_bytes().to_vec()),
            W::Y(y) => {
                let b: Vec<u8> = y
                    .to_be_bytes()
                    .into_iter()
                    .skip_while(|&x| x == 0)
                    .collect();
                len_td(7, b)
            }
            W::L(l) => len_td(11, l.iter().flat_map(enc).collect()),
            W::T(f) => len_td(
                13,
                f.iter()
                    .flat_map(|(k, v)| {
                        let mut b = varuint(u64::from(*k));
                        b.extend(enc(v));
                        b
                    })
                    .collect(),
            ),
            W::D(v, scale) => {
                let mut b = vec![0x80 | 0x40 | *scale];
                let m: Vec<u8> = v
                    .unsigned_abs()
                    .to_be_bytes()
                    .into_iter()
                    .skip_while(|&x| x == 0)
                    .collect();
                let mut m = if m.first().is_some_and(|f| f & 0x80 != 0) || m.is_empty() {
                    let mut x = vec![0];
                    x.extend(m);
                    x
                } else {
                    m
                };
                if *v < 0 {
                    m[0] |= 0x80;
                }
                b.extend(m);
                len_td(5, b)
            }
        }
    }
    fn bvm(w: &W) -> Vec<u8> {
        let mut b = vec![0xe0, 0x01, 0x00, 0xea];
        b.extend(enc(w));
        b
    }
    /// A KFX container: (id, type, payload) entities.
    pub(crate) fn container(symbols: &[&'static str], ents: Vec<(u32, u32, Vec<u8>)>) -> Vec<u8> {
        let st = bvm(&W::T(vec![
            (
                6,
                W::L(vec![W::T(vec![
                    (4, W::S("YJ_symbols")),
                    (5, W::I(10)),
                    (8, W::I(842)),
                ])]),
            ),
            (7, W::L(symbols.iter().map(|s| W::S(s)).collect())),
        ]));
        let mut payload = vec![];
        let mut table = vec![];
        for (id, ty, body) in ents {
            let mut e = b"ENTY".to_vec();
            e.extend(1u16.to_le_bytes());
            e.extend(10u32.to_le_bytes());
            e.extend(body);
            table.extend(id.to_le_bytes());
            table.extend(ty.to_le_bytes());
            table.extend((payload.len() as u64).to_le_bytes());
            table.extend((e.len() as u64).to_le_bytes());
            payload.extend(e);
        }
        let header_fixed = 18;
        let st_off = header_fixed;
        let table_off = st_off + st.len();
        let info_off_guess = table_off + table.len();
        let info = |io: usize| {
            bvm(&W::T(vec![
                (409, W::S("CR!TEST")),
                (410, W::I(0)),
                (411, W::I(0)),
                (412, W::I(4096)),
                (413, W::I(io as u64)),
                (414, W::I(table.len() as u64)),
                (415, W::I(st_off as u64)),
                (416, W::I(st.len() as u64)),
            ]))
        };
        let ci = info(table_off);
        let header_len = info_off_guess + ci.len();
        let mut out = b"CONT".to_vec();
        out.extend(2u16.to_le_bytes());
        out.extend((header_len as u32).to_le_bytes());
        out.extend((info_off_guess as u32).to_le_bytes());
        out.extend((ci.len() as u32).to_le_bytes());
        out.extend(st);
        out.extend(table);
        out.extend(ci);
        out.extend(payload);
        out
    }
    pub(crate) fn sample() -> Vec<u8> {
        // Local symbols start at 843.
        let syms = [
            "c0",
            "l0",
            "content_1",
            "s0",
            "s1",
            "a0",
            "e0",
            "rsrc0",
            "c1",
            "l1",
            "nav0",
        ];
        let id = |n: &str| 843 + syms.iter().position(|s| *s == n).unwrap() as u32;
        let png: Vec<u8> = {
            let mut p = b"\x89PNG\r\n\x1a\n".to_vec();
            p.extend([0; 16]);
            p
        };
        let text = W::T(vec![
            (4, W::Y(id("content_1"))),
            (
                146,
                W::L(vec![
                    W::S("Chapter One"),
                    W::S("Hello <world> & a link."),
                    W::S("Second"),
                ]),
            ),
        ]);
        let story0 = W::T(vec![
            (176, W::Y(id("l0"))),
            (
                146,
                W::L(vec![
                    W::T(vec![
                        (155, W::I(1)),
                        (159, W::Y(269)),
                        (790, W::I(1)),
                        (145, W::T(vec![(4, W::Y(id("content_1"))), (403, W::I(0))])),
                    ]),
                    W::T(vec![
                        (155, W::I(2)),
                        (157, W::Y(id("s0"))),
                        (159, W::Y(269)),
                        (
                            142,
                            W::L(vec![
                                W::T(vec![(143, W::I(18)), (144, W::I(5)), (179, W::Y(id("a0")))]),
                                W::T(vec![(143, W::I(0)), (144, W::I(5)), (157, W::Y(id("s1")))]),
                            ]),
                        ),
                        (145, W::T(vec![(4, W::Y(id("content_1"))), (403, W::I(1))])),
                    ]),
                    W::T(vec![
                        (155, W::I(3)),
                        (159, W::Y(271)),
                        (175, W::Y(id("e0"))),
                        (584, W::S("pic")),
                    ]),
                ]),
            ),
        ]);
        let story1 = W::T(vec![
            (176, W::Y(id("l1"))),
            (
                146,
                W::L(vec![W::T(vec![
                    (155, W::I(4)),
                    (159, W::Y(269)),
                    (145, W::T(vec![(4, W::Y(id("content_1"))), (403, W::I(2))])),
                ])]),
            ),
        ]);
        let sec = |c: &str, l: &str, e: u64| {
            W::T(vec![
                (174, W::Y(id(c))),
                (
                    141,
                    W::L(vec![W::T(vec![
                        (155, W::I(e)),
                        (176, W::Y(id(l))),
                        (159, W::Y(270)),
                    ])]),
                ),
            ])
        };
        let doc = W::T(vec![
            (
                169,
                W::L(vec![W::T(vec![
                    (178, W::Y(351)),
                    (170, W::L(vec![W::Y(id("c0")), W::Y(id("c1"))])),
                ])]),
            ),
            (42, W::T(vec![(307, W::D(12, 1)), (306, W::Y(308))])),
        ]);
        let style0 = W::T(vec![
            (173, W::Y(id("s0"))),
            (34, W::Y(321)),
            (36, W::T(vec![(307, W::D(15, 1)), (306, W::Y(308))])),
        ]);
        let style1 = W::T(vec![(173, W::Y(id("s1"))), (13, W::Y(361))]);
        let anchor = W::T(vec![
            (180, W::Y(id("a0"))),
            (183, W::T(vec![(155, W::I(4))])),
        ]);
        let res = W::T(vec![
            (175, W::Y(id("e0"))),
            (161, W::Y(284)),
            (165, W::S("rsrc0")),
            (422, W::I(2)),
            (423, W::I(2)),
        ]);
        let nav = W::L(vec![W::T(vec![
            (178, W::Y(351)),
            (
                392,
                W::L(vec![W::T(vec![
                    (235, W::Y(212)),
                    (
                        247,
                        W::L(vec![
                            W::T(vec![
                                (241, W::T(vec![(244, W::S("Chapter One"))])),
                                (246, W::T(vec![(155, W::I(1)), (143, W::I(0))])),
                            ]),
                            W::T(vec![
                                (241, W::T(vec![(244, W::S("Two"))])),
                                (246, W::T(vec![(155, W::I(4)), (143, W::I(0))])),
                            ]),
                        ]),
                    ),
                ])]),
            ),
        ])]);
        let md = W::T(vec![(
            491,
            W::L(vec![W::T(vec![
                (495, W::S("kindle_title_metadata")),
                (
                    258,
                    W::L(vec![
                        W::T(vec![(492, W::S("title")), (307, W::S("Test  Book"))]),
                        W::T(vec![(492, W::S("author")), (307, W::S("Doe, Jane"))]),
                        W::T(vec![(492, W::S("language")), (307, W::S("en-US"))]),
                        W::T(vec![(492, W::S("issue_date")), (307, W::S("2020-05-01"))]),
                        W::T(vec![(492, W::S("cover_image")), (307, W::S("e0"))]),
                        W::T(vec![(492, W::S("ASIN")), (307, W::S("B000TEST"))]),
                    ]),
                ),
            ])]),
        )]);
        container(
            &syms,
            vec![
                (538, 538, bvm(&doc)),
                (id("c0"), 260, bvm(&sec("c0", "l0", 10))),
                (id("c1"), 260, bvm(&sec("c1", "l1", 11))),
                (id("l0"), 259, bvm(&story0)),
                (id("l1"), 259, bvm(&story1)),
                (id("content_1"), 145, bvm(&text)),
                (id("s0"), 157, bvm(&style0)),
                (id("s1"), 157, bvm(&style1)),
                (id("a0"), 266, bvm(&anchor)),
                (id("e0"), 164, bvm(&res)),
                (id("rsrc0"), 417, png),
                (389, 389, bvm(&nav)),
                (490, 490, bvm(&md)),
            ],
        )
    }

    #[test]
    fn converts_a_kfx() {
        let d = sample();
        assert!(is_kfx(&d));
        let m = describe(&d, false).unwrap();
        assert_eq!(m.title, "Test Book");
        assert_eq!(m.authors, vec!["Jane Doe".to_string()]);
        assert_eq!(m.language, "en");
        assert_eq!(m.date, "2020-05-01");
        let out = convert(&d, "2026-01-01T00:00:00Z", false).unwrap();
        let book = epub::open(&out).unwrap();
        assert_eq!(book.meta.title, "Test Book");
        let es = epub::entries(&out).unwrap();
        let get = |n: &str| {
            let e = es
                .iter()
                .find(|e| e.name == n)
                .unwrap_or_else(|| panic!("{n}"));
            String::from_utf8(epub::read(&out, e).unwrap()).unwrap()
        };
        let p0 = get("OEBPS/part0000.xhtml");
        assert!(p0.contains("<h1 id=\"k1\">Chapter One</h1>"), "{p0}");
        assert!(p0.contains("<span class=\"ks1\">Hello</span> &lt;world&gt; &amp; a <a href=\"part0001.xhtml#k4\">link.</a>"), "{p0}");
        assert!(
            p0.contains("<img src=\"images/i0000.png\" alt=\"pic\"/>"),
            "{p0}"
        );
        let p1 = get("OEBPS/part0001.xhtml");
        assert!(p1.contains("<p id=\"k4\">Second</p>"), "{p1}");
        let css = get("OEBPS/style.css");
        assert!(
            css.contains(".ks0{text-align:justify;text-indent:1.5em;}"),
            "{css}"
        );
        assert!(css.contains(".ks1{font-weight:bold;}"), "{css}");
        assert!(css.contains("body{line-height:1.2;}"), "{css}");
        let nav = get("OEBPS/nav.xhtml");
        assert!(
            nav.contains("part0000.xhtml#k1") && nav.contains("part0001.xhtml#k4"),
            "{nav}"
        );
        let opf = get("OEBPS/content.opf");
        assert!(
            opf.contains("cover-image") && opf.contains("booksplice-kfx:B000TEST"),
            "{opf}"
        );
    }

    #[test]
    fn refuses_drm_and_garbage() {
        assert!(matches!(
            convert(b"\xeaDRMION\xee rest", "", false),
            Err(Error::Drm)
        ));
        let d = sample();
        for cut in [10, 30, 100, d.len() / 2, d.len() - 5] {
            let _ = convert(&d[..cut], "", false);
        }
        let mut x = d.clone();
        let mut seed = 7u32;
        for _ in 0..300 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let i = (seed as usize >> 4) % x.len();
            x[i] ^= (seed >> 20) as u8 | 1;
            let _ = convert(&x, "", false);
        }
    }

    // Every KFX file listed in BOOKSPLICE_KFX_LIST converts; the EPUBs go to
    // BOOKSPLICE_KFX_OUT when set.
    #[test]
    #[ignore]
    fn kfx_corpus() {
        let list = std::env::var("BOOKSPLICE_KFX_LIST").expect("BOOKSPLICE_KFX_LIST");
        let out = std::env::var("BOOKSPLICE_KFX_OUT").ok();
        let mut failed = 0;
        for (i, p) in std::fs::read_to_string(list).unwrap().lines().enumerate() {
            if p.is_empty() {
                continue;
            }
            let d = std::fs::read(p).unwrap();
            let t = std::time::Instant::now();
            match convert(&d, "2026-01-01T00:00:00Z", false) {
                Ok(e) => {
                    println!("ok {:.2}s {} {}", t.elapsed().as_secs_f64(), e.len(), p);
                    if let Some(o) = &out {
                        std::fs::write(format!("{o}/{i:03}.epub"), e).unwrap();
                    }
                }
                Err(e) => {
                    failed += 1;
                    println!("FAIL {} {}", e.message(false), p);
                }
            }
        }
        assert_eq!(failed, 0);
    }
}
