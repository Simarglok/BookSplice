// DOCX and ODT (Word, LibreOffice, Pages) to EPUB 3, without dependencies,
// shared by the desktop app and the web app (web/epub.rs).
//
// Both formats are read into one list of blocks (paragraphs, headings, list
// items, tables) that already hold their XHTML. The blocks are then split
// into pages at top-level headings and at page breaks, footnotes go to the
// end of the page that refers to them, endnotes to a page of their own,
// links are resolved once every id has its page, and pack::build writes and
// checks the book.
use crate::epub::{self, El, Entry, Error, Meta};
use crate::mobi;
use crate::pack::{self, Item, Toc};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

/// A page is cut at any block after this many bytes...
const PIECE: usize = 200_000;
/// ...and at a page break of the document after this many.
const BREAK: usize = 20_000;
/// Nesting limit for tables, text boxes, sections and fields.
const DEEP: usize = 40;
/// The language guess and the title fallback come from this much of the
/// document, so describe() can stop reading there and still agree with
/// convert().
const PREFIX: usize = 256 * 1024;

fn broken(ru: bool, en: &str, ruf: &str) -> Error {
    Error::Broken(if ru { ruf.into() } else { en.into() })
}
fn damaged(ru: bool) -> Error {
    broken(ru, "the document is damaged", "документ повреждён")
}

// ---------------------------------------------------------------- input

struct Zip<'a> {
    d: &'a [u8],
    list: Vec<Entry>,
}
impl<'a> Zip<'a> {
    fn open(d: &'a [u8], ru: bool) -> Result<Self, Error> {
        let list = epub::entries(d).map_err(|_| damaged(ru))?;
        Ok(Zip { d, list })
    }
    fn entry(&self, name: &str) -> Option<&Entry> {
        self.list
            .iter()
            .find(|e| e.name == name)
            .or_else(|| self.list.iter().find(|e| e.name.eq_ignore_ascii_case(name)))
    }
    fn has(&self, name: &str) -> bool {
        self.entry(name).is_some()
    }
    fn get(&self, name: &str) -> Option<Vec<u8>> {
        epub::read(self.d, self.entry(name)?).ok()
    }
    fn text(&self, name: &str) -> Option<String> {
        let b = self.get(name)?;
        Some(if let Some(r) = b.strip_prefix(b"\xef\xbb\xbf") {
            String::from_utf8_lossy(r).into_owned()
        } else if let Some(r) = b.strip_prefix(b"\xff\xfe") {
            crate::fb2::utf16(r, true)
        } else if let Some(r) = b.strip_prefix(b"\xfe\xff") {
            crate::fb2::utf16(r, false)
        } else {
            String::from_utf8(b)
                .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
        })
    }
}

/// The XML elements with their children.
struct Tree<'a> {
    xml: &'a str,
    els: Vec<El>,
    kids: Vec<Vec<usize>>,
}
impl<'a> Tree<'a> {
    fn new(xml: &'a str) -> Self {
        let els = epub::parse(xml);
        let mut kids: Vec<Vec<usize>> = vec![Vec::new(); els.len()];
        let mut stack: Vec<usize> = vec![];
        for (k, e) in els.iter().enumerate() {
            stack.truncate(e.depth);
            if let Some(&p) = stack.last() {
                kids[p].push(k);
            }
            stack.push(k);
        }
        Tree { xml, els, kids }
    }
    fn name(&self, i: usize) -> &str {
        self.els[i].local()
    }
    fn attr(&self, i: usize, name: &str) -> Option<&str> {
        self.els[i].attr(name)
    }
    fn kid(&self, i: usize, name: &str) -> Option<usize> {
        self.kids[i].iter().copied().find(|&k| self.name(k) == name)
    }
    fn val(&self, i: usize, name: &str) -> Option<&str> {
        self.kid(i, name).and_then(|k| self.attr(k, "val"))
    }
    fn under(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let d = self.els[i].depth;
        (i + 1..self.els.len()).take_while(move |&k| self.els[k].depth > d)
    }
    fn find(&self, i: usize, name: &str) -> Option<usize> {
        self.under(i).find(|&k| self.name(k) == name)
    }
    fn finds(&self, i: usize, name: &str) -> Vec<usize> {
        self.under(i).filter(|&k| self.name(k) == name).collect()
    }
    fn first(&self, name: &str) -> Option<usize> {
        self.els.iter().position(|e| e.local() == name)
    }
    /// The text as written (w:t keeps its spaces).
    fn raw(&self, i: usize) -> String {
        let e = &self.els[i];
        epub::unescape(&strip(self.xml.get(e.inner.0..e.inner.1).unwrap_or("")))
    }
    /// The text with whitespace collapsed.
    fn text(&self, i: usize) -> String {
        epub::text(self.xml, &self.els[i])
    }
    /// Every value of an element, for metadata.
    fn values(&self, name: &str) -> Vec<String> {
        (0..self.els.len())
            .filter(|&k| self.name(k) == name)
            .map(|k| self.text(k))
            .filter(|s| !s.is_empty())
            .collect()
    }
}
/// Markup removed: comments and tags inside text.
fn strip(s: &str) -> String {
    if !s.contains('<') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = if rest.starts_with("<!--") { "-->" } else { ">" };
        rest = rest.find(end).map_or("", |j| &rest[j + end.len()..]);
    }
    out.push_str(rest);
    out
}
/// Characters XML 1.0 allows; the link markers are removed too.
fn clean(s: &str) -> String {
    s.chars()
        .filter(|&c| {
            matches!(c, '\t' | '\n' | '\r') || (c >= ' ' && c != '\u{fffe}' && c != '\u{ffff}')
        })
        .collect()
}
fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// Lowercase letters and digits only, to compare titles.
fn letters(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
/// A style name for matching: lowercase, without spaces or underscores.
fn norm(s: &str) -> String {
    s.replace("_20_", " ")
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_' && *c != '-')
        .flat_map(char::to_lowercase)
        .collect()
}
fn numbered(name: &str, prefixes: &[&str]) -> Option<usize> {
    prefixes.iter().find_map(|p| {
        name.strip_prefix(p)
            .and_then(|r| r.parse::<usize>().ok())
            .filter(|n| (1..=9).contains(n))
    })
}
fn heading_level(name: &str) -> Option<usize> {
    numbered(name, &["heading", "заголовок", "überschrift", "titre"]).map(|n| n.min(6))
}
fn safe_url(u: &str) -> Option<String> {
    let u = clean(u.trim());
    let (scheme, _) = u.split_once(':')?;
    matches!(
        scheme.to_ascii_lowercase().as_str(),
        "http" | "https" | "mailto" | "ftp" | "tel" | "news"
    )
    .then_some(u)
}
/// A valid XML id from a bookmark name.
fn safe_id(s: &str) -> String {
    let ok = |c: char| {
        c.is_ascii_alphanumeric() || ('\u{c0}'..='\u{1fff}').contains(&c) && c.is_alphabetic()
    };
    let mut o: String = s
        .chars()
        .take(60)
        .map(|c| {
            if ok(c) || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if !o.starts_with(|c: char| (ok(c) && !c.is_ascii_digit()) || c == '_') {
        o.insert(0, '_');
    }
    o
}
fn em(v: f32) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s}em")
}
fn sniff(b: &[u8]) -> Option<(&'static str, &'static str)> {
    if let Some(x) = mobi::sniff(b) {
        return Some(x);
    }
    let head = String::from_utf8_lossy(&b[..b.len().min(1024)]).to_string();
    let t = head.trim_start_matches('\u{feff}').trim_start();
    ((t.starts_with("<?xml") || t.starts_with("<svg")) && head.contains("<svg"))
        .then_some(("image/svg+xml", "svg"))
}
/// The end of the last whole paragraph within PREFIX bytes.
fn cut_at(xml: &str, closers: &[&str]) -> usize {
    if xml.len() <= PREFIX {
        return xml.len();
    }
    let mut end = PREFIX;
    while !xml.is_char_boundary(end) {
        end -= 1;
    }
    let head = &xml[..end];
    closers
        .iter()
        .filter_map(|c| head.rfind(c).map(|i| i + c.len()))
        .max()
        .unwrap_or(0)
}
fn guess(sample: &str) -> &'static str {
    let (mut cyr, mut lat) = (0usize, 0usize);
    for c in sample.chars() {
        if ('\u{400}'..='\u{4ff}').contains(&c) {
            cyr += 1;
        } else if c.is_ascii_alphabetic() {
            lat += 1;
        }
    }
    if cyr > lat {
        "ru"
    } else {
        "en"
    }
}
fn roman(mut n: usize) -> String {
    let mut s = String::new();
    for (v, r) in [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ] {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

// ---------------------------------------------------------------- metadata

fn authors(s: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for part in s.split([';', '\n', '&']) {
        let p = part.trim();
        let names: Vec<String> = match p.matches(',').count() {
            0 => vec![p.to_string()],
            // "Last, First" is one author; "Ann Lee, Bob Ray" are two.
            1 => {
                let (a, b) = p.split_once(',').unwrap_or((p, ""));
                let (a, b) = (a.trim(), b.trim());
                if b.is_empty() {
                    vec![a.into()]
                } else if a.split_whitespace().count() >= 2 && b.split_whitespace().count() >= 2 {
                    vec![a.into(), b.into()]
                } else {
                    vec![format!("{b} {a}")]
                }
            }
            _ => p.split(',').map(|x| x.trim().to_string()).collect(),
        };
        for n in names {
            let n = collapse(&n);
            if !n.is_empty() && !out.contains(&n) {
                out.push(n);
            }
        }
    }
    out
}
fn lang_tag(s: &str) -> String {
    let s = s.trim();
    if s.is_empty()
        || s.len() > 20
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return String::new();
    }
    s.replace('_', "-")
}
fn date_of(s: &str) -> String {
    let s = s.trim();
    let digits = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
    match s.get(..10) {
        Some(d) if digits(&d[..4]) && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-' => {
            d.to_string()
        }
        _ => match s.get(..4) {
            Some(y) if digits(y) => y.to_string(),
            _ => String::new(),
        },
    }
}
/// Metadata from docProps/core.xml or meta.xml.
fn read_meta(xml: &str, odt: bool) -> Meta {
    let t = Tree::new(xml);
    let one = |n: &str| t.values(n).into_iter().next().unwrap_or_default();
    let mut m = Meta {
        title: one("title"),
        language: lang_tag(&one("language")),
        description: one("description"),
        ..Meta::default()
    };
    let creator = if odt && !one("initial-creator").is_empty() {
        one("initial-creator")
    } else {
        one("creator")
    };
    m.authors = authors(&creator);
    for s in ["subject", "keywords", "keyword"]
        .iter()
        .flat_map(|n| t.values(n))
    {
        for x in s.split([',', ';']) {
            let x = collapse(x);
            if !x.is_empty() && !m.subjects.contains(&x) {
                m.subjects.push(x);
            }
        }
    }
    m.date = date_of(&one(if odt { "creation-date" } else { "created" }));
    m
}

// ---------------------------------------------------------------- looks

/// Character formatting; None means inherited.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Run {
    b: Option<bool>,
    i: Option<bool>,
    u: Option<bool>,
    s: Option<bool>,
    pos: Option<i8>,
    hide: Option<bool>,
}
const B: u8 = 1;
const NB: u8 = 2;
const IT: u8 = 4;
const NI: u8 = 8;
const UL: u8 = 16;
const ST: u8 = 32;
const SUP: u8 = 64;
const SUB: u8 = 128;
const OPEN: [&str; 8] = [
    "<strong>",
    "<span class=\"nb\">",
    "<em>",
    "<span class=\"ni\">",
    "<u>",
    "<s>",
    "<sup>",
    "<sub>",
];
const CLOSE: [&str; 8] = [
    "</strong>",
    "</span>",
    "</em>",
    "</span>",
    "</u>",
    "</s>",
    "</sup>",
    "</sub>",
];
impl Run {
    fn over(self, u: Run) -> Run {
        Run {
            b: self.b.or(u.b),
            i: self.i.or(u.i),
            u: self.u.or(u.u),
            s: self.s.or(u.s),
            pos: self.pos.or(u.pos),
            hide: self.hide.or(u.hide),
        }
    }
    /// The tags for this run in a paragraph that looks like `base`.
    fn fmt(self, base: Run, in_link: bool) -> u8 {
        let on = |x: Option<bool>| x == Some(true);
        let mut f = 0;
        if on(self.b) && !on(base.b) {
            f |= B;
        }
        if self.b == Some(false) && on(base.b) {
            f |= NB;
        }
        if on(self.i) && !on(base.i) {
            f |= IT;
        }
        if self.i == Some(false) && on(base.i) {
            f |= NI;
        }
        if on(self.u) && !in_link {
            f |= UL;
        }
        if on(self.s) {
            f |= ST;
        }
        match self.pos {
            Some(1) => f |= SUP,
            Some(-1) => f |= SUB,
            _ => {}
        }
        f
    }
}

/// Paragraph formatting in em; None means inherited.
#[derive(Clone, Default, Debug)]
struct Para {
    align: Option<&'static str>,
    first: Option<f32>,
    left: Option<f32>,
    top: Option<f32>,
    bottom: Option<f32>,
    brk: Option<bool>,
    outline: Option<usize>,
    num: Option<(String, usize)>,
}
impl Para {
    fn over(mut self, u: &Para) -> Para {
        self.align = self.align.or(u.align);
        self.first = self.first.or(u.first);
        self.left = self.left.or(u.left);
        self.top = self.top.or(u.top);
        self.bottom = self.bottom.or(u.bottom);
        self.brk = self.brk.or(u.brk);
        self.outline = self.outline.or(u.outline);
        if self.num.is_none() {
            self.num = u.num.clone();
        }
        self
    }
    fn css(&self, r: Run, heading: bool, brk: bool) -> String {
        let mut s = String::new();
        if let Some(a) = self.align.filter(|&a| a != "left") {
            let _ = write!(s, "text-align:{a};");
        }
        if let Some(v) = self.first.filter(|v| v.abs() >= 0.05) {
            let _ = write!(s, "text-indent:{};", em(v.clamp(-5.0, 10.0)));
        }
        if let Some(v) = self.left.filter(|&v| v >= 0.05) {
            let _ = write!(s, "margin-left:{};", em(v.min(15.0)));
        }
        if let Some(v) = self.top.filter(|&v| v >= 0.05) {
            let _ = write!(s, "margin-top:{};", em(v.min(4.0)));
        }
        if let Some(v) = self.bottom.filter(|&v| v >= 0.05) {
            let _ = write!(s, "margin-bottom:{};", em(v.min(4.0)));
        }
        if !heading && r.b == Some(true) {
            s.push_str("font-weight:bold;");
        }
        if heading && r.b == Some(false) {
            s.push_str("font-weight:normal;");
        }
        if r.i == Some(true) {
            s.push_str("font-style:italic;");
        }
        if brk {
            s.push_str("page-break-before:always;");
        }
        s
    }
}

/// A style with its ancestors applied.
#[derive(Clone, Default)]
struct Look {
    p: Para,
    r: Run,
    head: Option<usize>,
    title: bool,
    toc: Option<usize>,
    list: Option<String>,
}

// ---------------------------------------------------------------- blocks

struct Mark {
    level: usize,
    title: String,
    id: String,
}
#[derive(Default)]
struct Block {
    head: usize,
    title: bool,
    table: bool,
    class: Option<String>,
    html: String,
    /// Plain text, at most 300 characters.
    text: String,
    /// Characters other than whitespace.
    len: usize,
    images: usize,
    image: Option<String>,
    ids: Vec<String>,
    notes: Vec<usize>,
    brk: bool,
    list: Option<(String, usize, bool)>,
    hid: Option<String>,
    mark: Option<Mark>,
    /// Within the first PREFIX bytes of the source.
    early: bool,
}
fn solid(b: &Block) -> bool {
    b.len > 0 || b.images > 0
}
/// How a paragraph looks, for Book::block.
#[derive(Default)]
struct Shape {
    p: Para,
    base: Run,
    head: usize,
    title: bool,
    brk: bool,
    list: Option<(String, usize, bool)>,
    early: bool,
}

/// One paragraph being written.
#[derive(Default)]
struct Line {
    html: String,
    text: String,
    len: usize,
    open: u8,
    images: usize,
    image: Option<String>,
    ids: Vec<String>,
    notes: Vec<usize>,
    links: usize,
    link_at: Option<usize>,
    cap: Option<(String, String)>,
    brk_before: bool,
    brk_after: bool,
}
impl Line {
    fn shut(&mut self) {
        for k in (0..8).rev() {
            if self.open & (1 << k) != 0 {
                self.html.push_str(CLOSE[k]);
            }
        }
        self.open = 0;
    }
    fn put(&mut self, s: &str, f: u8) {
        let s = clean(s);
        if s.is_empty() {
            return;
        }
        if f != self.open {
            self.shut();
            for (k, tag) in OPEN.iter().enumerate() {
                if f & (1 << k) != 0 {
                    self.html.push_str(tag);
                }
            }
            self.open = f;
        }
        self.html.push_str(&epub::escape(&s));
        self.len += s.chars().filter(|c| !c.is_whitespace()).count();
        self.text.push_str(&s);
        if let Some((_, c)) = &mut self.cap {
            c.push_str(&s);
        }
    }
    fn tag(&mut self, h: &str) {
        self.shut();
        self.html.push_str(h);
    }
    fn anchor(&mut self, id: &str) {
        self.tag(&format!("<span id=\"{id}\"></span>"));
        self.ids.push(id.to_string());
    }
    fn link_open(&mut self, attr: Option<String>, cap: Option<String>) {
        self.links += 1;
        if self.link_at.is_none() {
            if let Some(a) = attr {
                self.tag(&format!("<a{a}>"));
                self.link_at = Some(self.links);
                self.cap = cap.map(|k| (k, String::new()));
            }
        }
    }
    fn link_close(&mut self) -> Option<(String, String)> {
        let mut got = None;
        if self.links > 0 && self.link_at == Some(self.links) {
            self.tag("</a>");
            self.link_at = None;
            got = self.cap.take();
        }
        self.links = self.links.saturating_sub(1);
        got
    }
    fn end(&mut self) -> Option<(String, String)> {
        let mut got = None;
        if self.link_at.is_some() {
            self.tag("</a>");
            self.link_at = None;
            got = self.cap.take();
        }
        self.shut();
        got
    }
}

enum Target {
    Out(String),
    In(String),
}
/// An internal link: the href attribute is written once every id has its
/// page.
fn marker(key: &str) -> String {
    format!("\u{1}{}\u{2}", clean(key))
}

struct Note {
    id: String,
    back: String,
    label: String,
    html: String,
    ids: Vec<String>,
    end: bool,
    refs: usize,
}
struct TocLink {
    key: String,
    text: String,
    style: Option<usize>,
    indent: f32,
}

/// What both readers share: pictures, ids, notes, styles for the CSS.
struct Book<'z> {
    zip: &'z Zip<'z>,
    light: bool,
    pics: HashMap<String, Option<String>>,
    files: Vec<Item>,
    keys: HashMap<String, String>,
    used: HashSet<String>,
    serial: usize,
    notes: Vec<Note>,
    classes: HashMap<String, String>,
    css: String,
    links: Vec<TocLink>,
    toc_region: usize,
    para_toc: (Option<usize>, f32),
    sample: String,
}
impl<'z> Book<'z> {
    fn new(zip: &'z Zip<'z>, light: bool) -> Self {
        Book {
            zip,
            light,
            pics: HashMap::new(),
            files: vec![],
            keys: HashMap::new(),
            used: HashSet::new(),
            serial: 0,
            notes: vec![],
            classes: HashMap::new(),
            css: String::new(),
            links: vec![],
            toc_region: 0,
            para_toc: (None, 0.0),
            sample: String::new(),
        }
    }
    fn unique(&mut self, base: String) -> String {
        let mut id = base.clone();
        let mut n = 2;
        while self.used.contains(&id) {
            id = format!("{base}-{n}");
            n += 1;
        }
        self.used.insert(id.clone());
        id
    }
    /// The id of a bookmark, or None when it is already placed.
    fn define(&mut self, name: Option<&str>) -> Option<String> {
        let name = name.filter(|n| !n.is_empty() && *n != "_GoBack")?;
        let key = format!("b:{name}");
        if self.keys.contains_key(&key) {
            return None;
        }
        let id = self.unique(safe_id(name));
        self.keys.insert(key, id.clone());
        Some(id)
    }
    fn fresh(&mut self, prefix: &str) -> String {
        self.serial += 1;
        let id = self.unique(format!("{prefix}{}", self.serial));
        self.keys.insert(id.clone(), id.clone());
        id
    }
    fn bookmark(&mut self, name: Option<&str>, line: &mut Line) {
        if let Some(id) = self.define(name) {
            line.anchor(&id);
        }
    }
    fn class(&mut self, decl: &str) -> Option<String> {
        if decl.is_empty() {
            return None;
        }
        if let Some(c) = self.classes.get(decl) {
            return Some(c.clone());
        }
        let name = format!("c{}", self.classes.len() + 1);
        let _ = writeln!(self.css, ".{name}{{{decl}}}");
        self.classes.insert(decl.to_string(), name.clone());
        Some(name)
    }
    fn picture(&mut self, path: &str) -> Option<String> {
        if let Some(p) = self.pics.get(path) {
            return p.clone();
        }
        let out = self.zip.get(path).and_then(|bytes| {
            let (media, ext) = sniff(&bytes)?;
            let file = path.rsplit('/').next().unwrap_or(path);
            let stem: String = file
                .rsplit_once('.')
                .map_or(file, |x| x.0)
                .chars()
                .take(40)
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let stem = if stem.is_empty() {
                "image".to_string()
            } else {
                stem
            };
            let mut name = format!("images/{stem}.{ext}");
            let mut n = 2;
            while self.files.iter().any(|f| f.path == name) {
                name = format!("images/{stem}-{n}.{ext}");
                n += 1;
            }
            self.files.push(Item {
                path: name.clone(),
                media: media.into(),
                bytes,
            });
            Some(name)
        });
        self.pics.insert(path.to_string(), out.clone());
        out
    }
    /// A picture into the line; false when it cannot be shown.
    fn img(&mut self, line: &mut Line, path: &str, alt: &str) -> bool {
        if self.light {
            line.images += 1;
            return true;
        }
        let Some(src) = self.picture(path) else {
            return false;
        };
        line.tag(&format!(
            "<img src=\"{}\" alt=\"{}\"/>",
            epub::escape(&src),
            epub::escape(&collapse(&clean(alt)))
        ));
        line.images += 1;
        line.image = Some(src);
        true
    }
    fn open_link(&mut self, line: &mut Line, target: Option<Target>) {
        let (attr, cap) = match target {
            Some(Target::Out(u)) => (Some(format!(" href=\"{}\"", epub::escape(&u))), None),
            Some(Target::In(key)) => {
                let cap = (self.toc_region > 0).then(|| key.clone());
                (Some(marker(&key)), cap)
            }
            None => (None, None),
        };
        line.link_open(attr, cap);
    }
    fn close_link(&mut self, line: &mut Line) {
        if let Some((key, text)) = line.link_close() {
            self.toc_link(key, text);
        }
    }
    fn toc_link(&mut self, key: String, text: String) {
        let text = collapse(text.split(['\u{2003}', '\t']).next().unwrap_or(""));
        if !text.is_empty() {
            self.links.push(TocLink {
                key,
                text,
                style: self.para_toc.0,
                indent: self.para_toc.1,
            });
        }
    }
    fn block(&mut self, mut line: Line, mut shape: Shape, in_note: bool) -> Block {
        if let Some((k, t)) = line.end() {
            self.toc_link(k, t);
        }
        if shape.list.is_some() {
            // The list indents its items itself.
            shape.p.left = None;
            shape.p.first = None;
        }
        let css = shape
            .p
            .css(shape.base, shape.head > 0 || shape.title, shape.brk);
        let class = self.class(&css);
        if shape.early && !in_note && self.sample.len() < 200_000 {
            self.sample.push_str(&line.text);
            self.sample.push(' ');
        }
        let text: String = collapse(&line.text).chars().take(300).collect();
        Block {
            head: shape.head,
            title: shape.title,
            class,
            html: line.html,
            text,
            len: line.len,
            images: line.images,
            image: line.image,
            ids: line.ids,
            notes: line.notes,
            brk: shape.brk,
            list: shape.list,
            early: shape.early,
            ..Block::default()
        }
    }
    /// A block that only holds ids.
    fn ids_block(ids: Vec<String>) -> Block {
        Block {
            html: ids
                .iter()
                .map(|id| format!("<span id=\"{id}\"></span>"))
                .collect(),
            ids,
            ..Block::default()
        }
    }
    fn note(&mut self, mut blocks: Vec<Block>, label: String, end: bool) -> usize {
        let id = self.fresh("fn");
        let back = self.fresh("nr");
        let link = format!(
            "<a{} class=\"noteback\">{}</a> ",
            marker(&back),
            epub::escape(&clean(&label))
        );
        match blocks.first_mut() {
            Some(b) if !b.table && b.list.is_none() => {
                b.html.insert_str(0, &link);
                b.len += 1;
            }
            _ => blocks.insert(
                0,
                Block {
                    html: link,
                    len: 1,
                    ..Block::default()
                },
            ),
        }
        let ids = blocks.iter().flat_map(|b| b.ids.iter().cloned()).collect();
        let refs: Vec<&Block> = blocks.iter().collect();
        let html = render(&refs);
        self.notes.push(Note {
            id,
            back,
            label,
            html,
            ids,
            end,
            refs: 0,
        });
        self.notes.len() - 1
    }
    fn noteref(&mut self, line: &mut Line, n: usize) {
        let Some(note) = self.notes.get_mut(n) else {
            return;
        };
        let label = epub::escape(&clean(&note.label));
        line.notes.push(n);
        if line.link_at.is_some() {
            line.tag(&format!("<sup>{label}</sup>"));
            return;
        }
        let id = if note.refs == 0 {
            line.ids.push(note.back.clone());
            format!(" id=\"{}\"", note.back)
        } else {
            String::new()
        };
        note.refs += 1;
        line.tag(&format!(
            "<a{}{id} class=\"noteref\" epub:type=\"noteref\">{label}</a>",
            marker(&note.id)
        ));
    }
}

/// A table cell: its grid column, spans and content.
struct Cell {
    col: usize,
    span: usize,
    rows: usize,
    /// Word's vertical merge: Some(true) starts one, Some(false) continues.
    vm: Option<bool>,
    blocks: Vec<Block>,
}
fn table_block(rows: Vec<Vec<Cell>>) -> Block {
    let mut b = Block {
        table: true,
        ..Block::default()
    };
    let mut html = String::from("<table class=\"t\"><tbody>\n");
    for (r, row) in rows.iter().enumerate() {
        html.push_str("<tr>");
        for c in row {
            if c.vm == Some(false) {
                continue;
            }
            let mut rs = c.rows;
            if c.vm == Some(true) {
                rs = 1 + rows[r + 1..]
                    .iter()
                    .take_while(|row| row.iter().any(|x| x.col == c.col && x.vm == Some(false)))
                    .count();
            }
            html.push_str("<td");
            if c.span > 1 {
                let _ = write!(html, " colspan=\"{}\"", c.span);
            }
            if rs > 1 {
                let _ = write!(html, " rowspan=\"{rs}\"");
            }
            html.push('>');
            let refs: Vec<&Block> = c.blocks.iter().collect();
            html.push_str(&render(&refs));
            html.push_str("</td>");
        }
        html.push_str("</tr>\n");
    }
    html.push_str("</tbody></table>");
    for c in rows.into_iter().flatten() {
        for x in c.blocks {
            b.ids.extend(x.ids);
            b.notes.extend(x.notes);
            b.len += x.len;
            b.images += x.images;
            if b.text.len() < 300 {
                b.text.push_str(&x.text);
                b.text.push(' ');
            }
        }
    }
    b.html = html;
    b
}

// ---------------------------------------------------------------- XHTML

fn class_attr(b: &Block, extra: &str) -> String {
    match (&b.class, extra.is_empty()) {
        (Some(c), true) => format!(" class=\"{c}\""),
        (Some(c), false) => format!(" class=\"{c} {extra}\""),
        (None, false) => format!(" class=\"{extra}\""),
        (None, true) => String::new(),
    }
}
fn one(b: &Block) -> String {
    if b.table {
        return b.html.clone();
    }
    if !solid(b) {
        if !b.ids.is_empty() {
            // Only ids: no height, so bookmarks do not add blank lines.
            return format!("<div{}>{}</div>", class_attr(b, ""), b.html);
        }
        return format!("<p{}><br/></p>", class_attr(b, "empty"));
    }
    let id = b
        .hid
        .as_ref()
        .map(|h| format!(" id=\"{h}\""))
        .unwrap_or_default();
    if b.len == 0 {
        return format!("<p{id}{}>{}</p>", class_attr(b, "image"), b.html);
    }
    let tag = if b.head > 0 || b.title {
        format!("h{}", b.head.clamp(1, 6))
    } else {
        "p".into()
    };
    let extra = if b.title { "title" } else { "" };
    format!("<{tag}{id}{}>{}</{tag}>", class_attr(b, extra), b.html)
}
/// Blocks as XHTML, with list items gathered into lists.
fn render(blocks: &[&Block]) -> String {
    let mut s = String::new();
    let mut stack: Vec<(usize, bool)> = vec![];
    let mut counters: HashMap<(String, usize), usize> = HashMap::new();
    let close =
        |s: &mut String, o: bool| s.push_str(if o { "</li></ol>\n" } else { "</li></ul>\n" });
    for b in blocks {
        let Some((key, level, ordered)) = &b.list else {
            while let Some((_, o)) = stack.pop() {
                close(&mut s, o);
            }
            s.push_str(&one(b));
            s.push('\n');
            continue;
        };
        let (level, ordered) = (*level, *ordered);
        while let Some(&(l, o)) = stack.last() {
            if l > level || (l == level && o != ordered) {
                close(&mut s, o);
                stack.pop();
            } else {
                break;
            }
        }
        match stack.last() {
            Some(&(l, _)) if l == level => s.push_str("</li>\n"),
            _ => {
                let n = counters.get(&(key.clone(), level)).copied().unwrap_or(0);
                if !ordered {
                    s.push_str("<ul>");
                } else if n > 0 {
                    let _ = write!(s, "<ol start=\"{}\">", n + 1);
                } else {
                    s.push_str("<ol>");
                }
                stack.push((level, ordered));
            }
        }
        *counters.entry((key.clone(), level)).or_insert(0) += 1;
        counters.retain(|(k, l), _| k != key || *l <= level);
        let _ = write!(s, "<li{}>", class_attr(b, ""));
        if solid(b) || !b.ids.is_empty() {
            s.push_str(&b.html);
        }
    }
    while let Some((_, o)) = stack.pop() {
        close(&mut s, o);
    }
    s
}

const CSS: &str = "body{margin:0 4%;line-height:1.4}
p{margin:0}
h1,h2,h3,h4,h5,h6{margin:1.2em 0 .6em;line-height:1.25;page-break-after:avoid}
h1{font-size:1.6em}h2{font-size:1.35em}h3{font-size:1.2em}h4{font-size:1.1em}h5,h6{font-size:1em}
h1.title{font-size:2em;text-align:center}
img{max-width:100%}
p.image{text-indent:0}
table.t{border-collapse:collapse;margin:.6em 0}
table.t td{border:1px solid #999;padding:.2em .4em;vertical-align:top}
table.t td p{text-indent:0}
ul,ol{margin:.4em 0;padding-left:2em}
a.noteref{vertical-align:super;font-size:.75em;line-height:0;text-decoration:none}
a.noteback{text-decoration:none}
section.footnotes{margin-top:2em;border-top:1px solid #999;font-size:.9em}
aside p{text-indent:0}
.nb{font-weight:normal}.ni{font-style:normal}
body.cover{margin:0;padding:0}div.cover{text-align:center}div.cover img{max-height:100%}
";

/// Fills in the internal links.
fn fill(
    s: &str,
    keys: &HashMap<String, String>,
    at: &HashMap<String, usize>,
    files: &[String],
) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('\u{1}') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let end = tail.find('\u{2}').unwrap_or(tail.len());
        let key = &tail[..end];
        if let Some((id, p)) = keys.get(key).and_then(|id| Some((id, *at.get(id)?))) {
            let _ = write!(out, " href=\"{}#{}\"", files[p], id);
        }
        rest = tail.get(end + 1..).unwrap_or("");
    }
    out.push_str(rest);
    out
}

/// Title and language when the document does not give them.
fn fallbacks(m: &mut Meta, blocks: &[Block], sample: &str) {
    if m.title.trim().is_empty() {
        if let Some(b) = blocks
            .iter()
            .find(|b| (b.head > 0 || b.title) && b.early && !b.text.trim().is_empty())
        {
            m.title = b.text.trim().to_string();
        } else if let Some(b) = blocks.iter().find(|b| solid(b) && b.early) {
            // Else the first paragraph, when it is short enough for a title.
            if !b.table && b.len <= 120 && !b.text.trim().is_empty() {
                m.title = b.text.trim().to_string();
            }
        }
    }
    if m.language.is_empty() {
        m.language = guess(sample).into();
    }
}

/// Headings from the document's own contents: links in a table of contents
/// field become the outline, and the paragraphs they point to headings.
/// Nothing happens unless at least `min` links lead somewhere.
fn promote_links(book: &mut Book, blocks: &mut [Block], min: usize) {
    let links = std::mem::take(&mut book.links);
    if links.is_empty() {
        return;
    }
    let styled = links.iter().any(|l| l.style.is_some());
    let step = |v: f32| (v * 10.0).round() as i32;
    let mut indents: Vec<i32> = links.iter().map(|l| step(l.indent)).collect();
    indents.sort_unstable();
    indents.dedup();
    let mut owner: HashMap<String, usize> = HashMap::new();
    for (k, b) in blocks.iter().enumerate() {
        for id in &b.ids {
            owner.entry(id.clone()).or_insert(k);
        }
    }
    let found = links
        .iter()
        .filter(|l| {
            book.keys
                .get(&l.key)
                .is_some_and(|id| owner.contains_key(id))
        })
        .count();
    if found < min {
        return;
    }
    for l in links {
        let level = if styled {
            l.style.unwrap_or(1)
        } else {
            indents
                .iter()
                .position(|&x| x == step(l.indent))
                .unwrap_or(0)
                + 1
        }
        .clamp(1, 6);
        let Some(id) = book.keys.get(&l.key) else {
            continue;
        };
        let Some(&k) = owner.get(id) else {
            continue;
        };
        if blocks[k].mark.is_some() {
            continue;
        }
        blocks[k].mark = Some(Mark {
            level,
            title: l.text.chars().take(200).collect(),
            id: id.clone(),
        });
        for b in blocks.iter_mut().skip(k).take(4) {
            if !solid(b) {
                continue;
            }
            if b.head == 0
                && !b.table
                && b.list.is_none()
                && b.len <= 200
                && similar(&b.text, &l.text)
            {
                b.head = level;
            }
            break;
        }
    }
}
fn similar(a: &str, b: &str) -> bool {
    let (a, b) = (letters(a), letters(b));
    !a.is_empty() && !b.is_empty() && (a.starts_with(&b) || b.starts_with(&a))
}
/// An entry of a printed table of contents without its page number.
fn entry_key(s: &str) -> String {
    let s = s.split(['\u{2003}', '\t', '…']).next().unwrap_or("");
    letters(s.split("..").next().unwrap_or(""))
}
/// Headings from a printed table of contents: a run of short paragraphs
/// near the start whose texts come back later, in order, as paragraphs.
fn contents(book: &mut Book, blocks: &mut [Block]) {
    let n = blocks.len();
    let keys: Vec<String> = blocks
        .iter()
        .map(|b| {
            if !b.table
                && b.head == 0
                && b.list.is_none()
                && b.len > 0
                && b.len <= 100
                && b.images == 0
            {
                entry_key(&b.text)
            } else {
                String::new()
            }
        })
        .collect();
    let mut runs = vec![];
    let mut k = 0;
    while k < n / 3 + 1 && k < n && runs.len() < 40 {
        if keys[k].is_empty() {
            k += 1;
            continue;
        }
        let s = k;
        while k < n && !keys[k].is_empty() {
            k += 1;
        }
        if k - s >= 3 && k - s <= 2000 {
            runs.push((s, k));
        }
    }
    let mut best: Vec<(usize, usize)> = vec![];
    for (s, e) in runs {
        // The list may start after a heading line ("Contents"); it ends
        // where its first entry comes back as the text's own heading.
        for a in s..(s + 3).min(e) {
            let Some(back) = (a + 1..n).find(|&j| keys[j] == keys[a]) else {
                continue;
            };
            let e = e.min(back);
            if e - a < 3 {
                continue;
            }
            let mut want = a;
            let mut got = vec![];
            for j in back..n {
                if keys[j].is_empty() {
                    continue;
                }
                if let Some(d) = (0..4).find(|&d| want + d < e && keys[want + d] == keys[j]) {
                    got.push((want + d, j));
                    want += d + 1;
                    if want >= e {
                        break;
                    }
                }
            }
            if got.len() >= 3 && got.len() * 2 >= e - a && got.len() > best.len() {
                best = got;
            }
        }
    }
    for (entry, j) in best {
        let id = book.fresh("h");
        let b = &mut blocks[j];
        b.head = 1;
        b.hid = Some(id.clone());
        b.ids.push(id.clone());
        b.mark = Some(Mark {
            level: 1,
            title: b.text.clone(),
            id: id.clone(),
        });
        let e = &mut blocks[entry];
        if !e.html.contains("<a") {
            e.html = format!("<a{}>{}</a>", marker(&id), e.html);
        }
    }
}

/// The EPUB from the blocks.
fn finish(
    mut book: Book,
    mut blocks: Vec<Block>,
    m: Meta,
    uid: String,
    modified: &str,
    ru: bool,
) -> Result<Vec<u8>, Error> {
    if !blocks.iter().any(solid) {
        return Err(broken(
            ru,
            "the document has no text",
            "в документе нет текста",
        ));
    }
    let lang = if m.language.is_empty() {
        "en".to_string()
    } else {
        m.language.clone()
    };
    let title = m.title.clone();

    // A picture before any text is the cover.
    let mut cover = None;
    if let Some(k) = blocks.iter().position(solid) {
        let b = &mut blocks[k];
        if b.len == 0 && b.images == 1 && !b.table && b.list.is_none() {
            if let Some(src) = b.image.take() {
                cover = Some(src);
                if b.ids.is_empty() {
                    blocks.remove(k);
                } else {
                    b.images = 0;
                    b.html = Book::ids_block(b.ids.clone()).html;
                }
            }
        }
    }

    // The outline: a table of contents field when there is one, else the
    // headings, else a printed table of contents.
    let styled = blocks.iter().any(|b| b.head > 0 && !b.title && b.len > 0);
    promote_links(&mut book, &mut blocks, if styled { 3 } else { 1 });
    let linked = blocks.iter().any(|b| b.mark.is_some());
    if !linked && styled {
        for b in blocks.iter_mut() {
            if b.head > 0 && !b.title && b.len > 0 {
                let id = book.fresh("h");
                b.ids.push(id.clone());
                b.hid = Some(id.clone());
                b.mark = Some(Mark {
                    level: b.head,
                    title: b.text.chars().take(200).collect(),
                    id,
                });
            }
        }
    } else if !linked {
        contents(&mut book, &mut blocks);
    }
    let top = blocks
        .iter()
        .filter_map(|b| b.mark.as_ref().map(|m| m.level))
        .min()
        .unwrap_or(1);

    // Pages.
    let mut pages: Vec<Vec<usize>> = vec![vec![]];
    let (mut size, mut has) = (0, false);
    for (k, b) in blocks.iter().enumerate() {
        let at_top = b.mark.as_ref().is_some_and(|m| m.level == top);
        if has && (at_top || (b.brk && size >= BREAK) || size >= PIECE) {
            let cur = pages.last_mut().expect("a page");
            let mut carry = vec![];
            while let Some(&l) = cur.last() {
                if solid(&blocks[l]) {
                    break;
                }
                carry.push(l);
                cur.pop();
            }
            carry.reverse();
            size = carry.iter().map(|&l| blocks[l].html.len()).sum();
            pages.push(carry);
            has = false;
        }
        pages.last_mut().expect("a page").push(k);
        size += b.html.len();
        has |= solid(b);
    }
    pages.retain(|p| !p.is_empty());

    // XHTML, with footnotes at the end of their page.
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut bodies: Vec<String> = vec![];
    let mut placed = vec![false; book.notes.len()];
    let mut endnotes = vec![];
    for (p, list) in pages.iter().enumerate() {
        let refs: Vec<&Block> = list.iter().map(|&k| &blocks[k]).collect();
        let mut body = render(&refs);
        let mut foot = String::new();
        for b in &refs {
            for id in &b.ids {
                at.insert(id.clone(), p);
            }
            for &n in &b.notes {
                if n >= placed.len() || placed[n] {
                    continue;
                }
                placed[n] = true;
                let note = &book.notes[n];
                if note.end {
                    endnotes.push(n);
                    continue;
                }
                let _ = writeln!(
                    foot,
                    "<aside id=\"{}\" class=\"footnote\" epub:type=\"footnote\">{}</aside>",
                    note.id, note.html
                );
                at.insert(note.id.clone(), p);
                for id in &note.ids {
                    at.insert(id.clone(), p);
                }
            }
        }
        if !foot.is_empty() {
            let _ = write!(
                body,
                "<section class=\"footnotes\" epub:type=\"footnotes\">\n{foot}</section>"
            );
        }
        bodies.push(body);
    }
    let notes_title = if lang.starts_with("ru") {
        "Примечания"
    } else {
        "Notes"
    };
    let mut notes_page = None;
    if !endnotes.is_empty() {
        let p = bodies.len();
        let mut body = format!(
            "<section class=\"endnotes\" epub:type=\"endnotes\">\n<h1>{notes_title}</h1>\n"
        );
        for n in endnotes {
            let note = &book.notes[n];
            let _ = writeln!(
                body,
                "<aside id=\"{}\" class=\"endnote\" epub:type=\"endnote\">{}</aside>",
                note.id, note.html
            );
            at.insert(note.id.clone(), p);
            for id in &note.ids {
                at.insert(id.clone(), p);
            }
        }
        body.push_str("</section>");
        bodies.push(body);
        notes_page = Some(p);
    }
    let files: Vec<String> = (0..bodies.len())
        .map(|p| format!("part{p:04}.xhtml"))
        .collect();

    // The table of contents.
    let mut toc = vec![];
    for list in &pages {
        for &k in list {
            if let Some(mk) = &blocks[k].mark {
                if let Some(&p) = at.get(&mk.id) {
                    toc.push(Toc {
                        title: if mk.title.is_empty() {
                            "…".into()
                        } else {
                            mk.title.clone()
                        },
                        href: format!("{}#{}", files[p], mk.id),
                        depth: mk.level - top,
                    });
                }
            }
        }
    }
    if toc.is_empty() {
        toc.push(Toc {
            title: if title.is_empty() {
                "1".into()
            } else {
                title.clone()
            },
            href: files[0].clone(),
            depth: 0,
        });
    }
    if let Some(p) = notes_page {
        toc.push(Toc {
            title: notes_title.into(),
            href: files[p].clone(),
            depth: 0,
        });
    }

    let style = vec!["style.css".to_string()];
    let pages: Vec<Item> = bodies
        .iter()
        .zip(&files)
        .map(|(b, f)| Item {
            path: f.clone(),
            media: "application/xhtml+xml".into(),
            bytes: mobi::page(
                &lang,
                &title,
                &style,
                &[],
                "",
                &fill(b, &book.keys, &at, &files),
            )
            .into_bytes(),
        })
        .collect();
    let cover_page = cover.as_ref().map(|c| {
        mobi::page(
            &lang,
            &title,
            &style,
            &[],
            " class=\"cover\"",
            &format!(
                "<div class=\"cover\"><img src=\"{}\" alt=\"\"/></div>",
                epub::escape(c)
            ),
        )
    });
    let mut files = std::mem::take(&mut book.files);
    files.push(Item {
        path: "style.css".into(),
        media: "text/css".into(),
        bytes: format!("{CSS}{}", book.css).into_bytes(),
    });
    let mut m = m;
    if m.language.is_empty() {
        m.language = lang.clone();
    }
    pack::build(
        pack::Pack {
            uid,
            lang: lang.clone(),
            meta: m,
            modified: modified.to_string(),
            pages,
            files,
            cover,
            cover_page,
            toc,
        },
        &|body| mobi::page(&lang, &title, &style, &[], "", body),
    )
}

// ---------------------------------------------------------------- DOCX

struct Rels {
    by_id: HashMap<String, (String, bool)>,
    by_type: Vec<(String, String)>,
}
/// The relationships of a part, targets resolved against it.
fn rels(zip: &Zip, part: &str) -> Rels {
    let (dir, file) = part.rsplit_once('/').map_or(("", part), |(d, f)| (d, f));
    let path = if dir.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{dir}/_rels/{file}.rels")
    };
    let mut r = Rels {
        by_id: HashMap::new(),
        by_type: vec![],
    };
    let Some(xml) = zip.text(&path) else {
        return r;
    };
    for e in epub::parse(&xml) {
        if e.local() != "Relationship" {
            continue;
        }
        let (Some(id), Some(target)) = (e.attr("Id"), e.attr("Target")) else {
            continue;
        };
        let external = e.attr("TargetMode") == Some("External");
        let target = if external {
            target.to_string()
        } else if let Some(abs) = target.strip_prefix('/') {
            epub::resolve("", abs)
        } else {
            epub::resolve(part, target)
        };
        let kind = e
            .attr("Type")
            .unwrap_or("")
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_string();
        if !external {
            r.by_type.push((kind, target.clone()));
        }
        r.by_id.insert(id.to_string(), (target, external));
    }
    r
}
impl Rels {
    fn of(&self, kind: &str) -> Option<&str> {
        self.by_type
            .iter()
            .find(|(k, _)| k == kind)
            .map(|(_, t)| t.as_str())
    }
}

fn on(t: &Tree, i: usize) -> bool {
    !matches!(t.attr(i, "val"), Some("0" | "false" | "off" | "none"))
}
fn number(t: &Tree, i: usize, name: &str) -> Option<f32> {
    t.attr(i, name)?
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}
fn ppr_of(t: &Tree, i: usize) -> Para {
    let mut p = Para::default();
    for &k in &t.kids[i] {
        match t.name(k) {
            "jc" => {
                p.align = t.attr(k, "val").map(|v| match v {
                    "center" => "center",
                    "right" | "end" => "right",
                    "both" | "distribute" | "lowKashida" | "mediumKashida" | "highKashida"
                    | "thaiDistribute" => "justify",
                    _ => "left",
                })
            }
            "ind" => {
                // Twips at 12 pt, or hundredths of a character.
                let tw = |n: &str| number(t, k, n).map(|v| v / 240.0);
                let ch = |n: &str| number(t, k, n).filter(|v| *v != 0.0).map(|v| v / 100.0);
                p.left = ch("leftChars")
                    .or_else(|| ch("startChars"))
                    .or_else(|| tw("left"))
                    .or_else(|| tw("start"));
                p.first = ch("firstLineChars")
                    .or_else(|| ch("hangingChars").map(|v| -v))
                    .or_else(|| tw("firstLine"))
                    .or_else(|| tw("hanging").map(|v| -v));
            }
            "spacing" => {
                let tw = |n: &str| number(t, k, n).map(|v| v / 240.0);
                let lines = |n: &str| number(t, k, n).map(|v| v / 100.0 * 1.2);
                p.top = lines("beforeLines").or_else(|| tw("before"));
                p.bottom = lines("afterLines").or_else(|| tw("after"));
            }
            "pageBreakBefore" => p.brk = Some(on(t, k)),
            "outlineLvl" => p.outline = t.attr(k, "val").and_then(|v| v.parse().ok()),
            "numPr" => {
                if let Some(id) = t.val(k, "numId") {
                    let lvl = t
                        .val(k, "ilvl")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0usize);
                    p.num = Some((id.to_string(), lvl.min(8)));
                }
            }
            _ => {}
        }
    }
    p
}
fn rpr_of(t: &Tree, i: usize) -> Run {
    let mut r = Run::default();
    for &k in &t.kids[i] {
        match t.name(k) {
            "b" => r.b = Some(on(t, k)),
            "i" => r.i = Some(on(t, k)),
            "u" => {
                r.u = Some(!matches!(
                    t.attr(k, "val"),
                    Some("" | "none" | "0" | "false" | "off")
                ))
            }
            "strike" | "dstrike" => r.s = Some(on(t, k)),
            "vertAlign" => {
                r.pos = Some(match t.attr(k, "val") {
                    Some("superscript") => 1,
                    Some("subscript") => -1,
                    _ => 0,
                })
            }
            "vanish" => r.hide = Some(on(t, k)),
            _ => {}
        }
    }
    r
}

struct WRaw {
    name: String,
    based: Option<String>,
    p: Para,
    r: Run,
}
#[derive(Default)]
struct WStyles {
    looks: HashMap<String, Look>,
    def_p: Option<String>,
    doc_p: Para,
    doc_r: Run,
}
fn wlook(raw: &HashMap<String, WRaw>, id: &str, depth: usize) -> Look {
    let Some(s) = raw.get(id) else {
        return Look::default();
    };
    let parent = match &s.based {
        Some(b) if depth < 16 && b != id => wlook(raw, b, depth + 1),
        _ => Look::default(),
    };
    let n = norm(&s.name);
    let idn = norm(id);
    Look {
        p: s.p.clone().over(&parent.p),
        r: s.r.over(parent.r),
        head: heading_level(&n)
            .or_else(|| heading_level(&idn))
            .or(parent.head),
        title: n == "title" || parent.title,
        toc: numbered(&n, &["toc"]).or(parent.toc),
        list: None,
    }
}
fn wstyles(xml: &str) -> WStyles {
    let t = Tree::new(xml);
    let mut raw = HashMap::new();
    let mut st = WStyles::default();
    for i in 0..t.els.len() {
        match t.name(i) {
            "style" => {
                let Some(id) = t.attr(i, "styleId") else {
                    continue;
                };
                if t.attr(i, "type") == Some("paragraph")
                    && t.attr(i, "default")
                        .is_some_and(|v| v == "1" || v == "true")
                {
                    st.def_p = Some(id.to_string());
                }
                raw.insert(
                    id.to_string(),
                    WRaw {
                        name: t.val(i, "name").unwrap_or(id).to_string(),
                        based: t.val(i, "basedOn").map(String::from),
                        p: t.kid(i, "pPr").map(|k| ppr_of(&t, k)).unwrap_or_default(),
                        r: t.kid(i, "rPr").map(|k| rpr_of(&t, k)).unwrap_or_default(),
                    },
                );
            }
            "pPrDefault" => st.doc_p = t.kid(i, "pPr").map(|k| ppr_of(&t, k)).unwrap_or_default(),
            "rPrDefault" => st.doc_r = t.kid(i, "rPr").map(|k| rpr_of(&t, k)).unwrap_or_default(),
            _ => {}
        }
    }
    for id in raw.keys() {
        st.looks.insert(id.clone(), wlook(&raw, id, 0));
    }
    st
}
/// For each list: whether each level is numbered (None: no marker).
fn numbering(xml: &str) -> HashMap<String, Vec<Option<bool>>> {
    let t = Tree::new(xml);
    let fmt = |k: usize| match t.val(k, "numFmt") {
        Some("bullet") => Some(false),
        Some("none") => None,
        _ => Some(true),
    };
    let levels = |i: usize, into: &mut Vec<Option<bool>>| {
        for &l in &t.kids[i] {
            if t.name(l) == "lvl" {
                let n = t
                    .attr(l, "ilvl")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                if n < 9 {
                    into[n] = fmt(l);
                }
            }
        }
    };
    let mut abs: HashMap<String, Vec<Option<bool>>> = HashMap::new();
    for i in 0..t.els.len() {
        if t.name(i) == "abstractNum" {
            let mut v = vec![Some(false); 9];
            levels(i, &mut v);
            abs.insert(t.attr(i, "abstractNumId").unwrap_or("").to_string(), v);
        }
    }
    let mut out = HashMap::new();
    for i in 0..t.els.len() {
        if t.name(i) == "num" {
            let Some(id) = t.attr(i, "numId") else {
                continue;
            };
            let mut v = t
                .val(i, "abstractNumId")
                .and_then(|a| abs.get(a))
                .cloned()
                .unwrap_or_else(|| vec![Some(false); 9]);
            for &o in &t.kids[i] {
                if t.name(o) == "lvlOverride" {
                    if let Some(l) = t.kid(o, "lvl") {
                        let n = t
                            .attr(o, "ilvl")
                            .and_then(|v| v.parse::<usize>().ok())
                            .unwrap_or(0);
                        if n < 9 {
                            v[n] = fmt(l);
                        }
                    }
                }
            }
            out.insert(id.to_string(), v);
        }
    }
    out
}

struct Part<'a> {
    t: Tree<'a>,
    rels: Rels,
    /// Note id → element, in the notes parts.
    notes: HashMap<String, usize>,
}
impl<'a> Part<'a> {
    fn new(xml: &'a str, rels: Rels) -> Self {
        let t = Tree::new(xml);
        let mut notes = HashMap::new();
        for i in 0..t.els.len() {
            if matches!(t.name(i), "footnote" | "endnote")
                && t.attr(i, "type").is_none_or(|v| v == "normal")
            {
                if let Some(id) = t.attr(i, "id") {
                    notes.insert(id.to_string(), i);
                }
            }
        }
        Part { t, rels, notes }
    }
}

#[derive(Default)]
struct Field {
    instr: String,
    sep: bool,
    link: bool,
    hide: bool,
    toc: bool,
}

/// The argument words of a field instruction, quotes removed.
fn field_args(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    for c in s.chars() {
        match c {
            '"' => {
                if quoted {
                    out.push(std::mem::take(&mut cur));
                }
                quoted = !quoted;
            }
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
fn hyperlink_field(instr: &str) -> Option<Target> {
    let args = field_args(instr);
    let (mut url, mut anchor) = (None, None);
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        if a == "\\l" {
            anchor = it.next().cloned();
        } else if a == "\\o" || a == "\\t" {
            it.next();
        } else if !a.starts_with('\\') && url.is_none() {
            url = Some(a.clone());
        }
    }
    match (url, anchor) {
        (Some(u), a) => {
            let u = match a {
                Some(a) => format!("{u}#{a}"),
                None => u,
            };
            safe_url(&u).map(Target::Out)
        }
        (None, Some(a)) => Some(Target::In(format!("b:{a}"))),
        _ => None,
    }
}
/// The branch of mc:AlternateContent to read: the first choice.
fn choose(t: &Tree, i: usize) -> Option<usize> {
    t.kid(i, "Choice").or_else(|| t.kid(i, "Fallback"))
}

struct Word<'a, 'z> {
    b: Book<'z>,
    styles: WStyles,
    num: HashMap<String, Vec<Option<bool>>>,
    foot: Option<&'a Part<'a>>,
    end: Option<&'a Part<'a>>,
    fields: Vec<Field>,
    lost: usize,
    next_break: bool,
    pending: Vec<String>,
    side: Vec<Block>,
    in_note: bool,
    note_map: HashMap<(bool, String), usize>,
    counts: (usize, usize),
    cut: usize,
}
impl<'a, 'z> Word<'a, 'z> {
    fn showing(&self) -> bool {
        self.fields.iter().all(|f| f.sep && !f.hide)
    }
    fn blocks(&mut self, part: &'a Part<'a>, i: usize, depth: usize, out: &mut Vec<Block>) {
        if depth > DEEP {
            return;
        }
        let t = &part.t;
        for &k in &t.kids[i] {
            match t.name(k) {
                "p" => self.para(part, k, depth + 1, out),
                "tbl" => self.table(part, k, depth + 1, out),
                "sdt" => {
                    let toc = t
                        .find(k, "docPartGallery")
                        .and_then(|g| t.attr(g, "val"))
                        .is_some_and(|v| v.contains("Table of Contents"));
                    if toc {
                        self.b.toc_region += 1;
                    }
                    if let Some(c) = t.kid(k, "sdtContent") {
                        self.blocks(part, c, depth + 1, out);
                    }
                    if toc {
                        self.b.toc_region -= 1;
                    }
                }
                "customXml" | "ins" | "moveTo" | "smartTag" => self.blocks(part, k, depth + 1, out),
                "AlternateContent" => {
                    if let Some(c) = choose(t, k) {
                        self.blocks(part, c, depth + 1, out);
                    }
                }
                "bookmarkStart" => {
                    if let Some(id) = self.b.define(t.attr(k, "name")) {
                        self.pending.push(id);
                    }
                }
                _ => {}
            }
        }
        if !self.pending.is_empty() {
            out.push(Book::ids_block(std::mem::take(&mut self.pending)));
        }
    }
    fn para(&mut self, part: &'a Part<'a>, i: usize, depth: usize, out: &mut Vec<Block>) {
        let t = &part.t;
        let outer_side = std::mem::take(&mut self.side);
        let ppr = t.kid(i, "pPr");
        let sid = ppr
            .and_then(|p| t.val(p, "pStyle"))
            .map(String::from)
            .or_else(|| self.styles.def_p.clone());
        let look = sid
            .as_deref()
            .and_then(|s| self.styles.looks.get(s))
            .cloned()
            .unwrap_or_default();
        let direct = ppr.map(|p| ppr_of(t, p)).unwrap_or_default();
        let p = direct.over(&look.p).over(&self.styles.doc_p);
        let base = look.r.over(self.styles.doc_r);
        let mut head = look.head.unwrap_or(0);
        if head == 0 && !look.title {
            if let Some(o) = p.outline.filter(|&o| o < 9) {
                head = (o + 1).min(6);
            }
        }
        let list = if head == 0 && !look.title {
            p.num.as_ref().and_then(|(n, l)| {
                let o = (*self.num.get(n)?.get(*l)?)?;
                Some((format!("w{n}"), *l, o))
            })
        } else {
            None
        };
        self.b.para_toc = (look.toc, p.left.unwrap_or(0.0));
        let mut line = Line::default();
        for id in std::mem::take(&mut self.pending) {
            line.anchor(&id);
        }
        self.inline(part, i, &mut line, base, depth);
        let brk = std::mem::take(&mut self.next_break) || p.brk == Some(true) || line.brk_before;
        if line.brk_after || ppr.is_some_and(|x| t.kid(x, "sectPr").is_some()) {
            self.next_break = true;
        }
        let shape = Shape {
            head,
            title: look.title,
            brk,
            list,
            early: t.els[i].end <= self.cut,
            p,
            base,
        };
        let b = self.b.block(line, shape, self.in_note);
        out.push(b);
        let mine = std::mem::replace(&mut self.side, outer_side);
        out.extend(mine);
    }
    fn table(&mut self, part: &'a Part<'a>, i: usize, depth: usize, out: &mut Vec<Block>) {
        if depth > DEEP {
            return;
        }
        if !self.pending.is_empty() {
            out.push(Book::ids_block(std::mem::take(&mut self.pending)));
        }
        let t = &part.t;
        // Rows and cells, also inside content controls.
        let items = |i: usize, name: &str| -> Vec<usize> {
            let mut v = vec![];
            for &k in &t.kids[i] {
                if t.name(k) == name {
                    v.push(k);
                } else if matches!(t.name(k), "sdt" | "customXml") {
                    let inner = t.kid(k, "sdtContent").unwrap_or(k);
                    v.extend(t.kids[inner].iter().copied().filter(|&x| t.name(x) == name));
                }
            }
            v
        };
        let mut rows = vec![];
        for r in items(i, "tr") {
            let mut col = t
                .kid(r, "trPr")
                .and_then(|p| t.val(p, "gridBefore"))
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0)
                .min(64);
            let mut cells = vec![];
            for c in items(r, "tc") {
                let pr = t.kid(c, "tcPr");
                let span = pr
                    .and_then(|p| t.val(p, "gridSpan"))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, 64);
                let vm = pr
                    .and_then(|p| t.kid(p, "vMerge"))
                    .map(|v| t.attr(v, "val") == Some("restart"));
                let mut blocks = vec![];
                if vm != Some(false) {
                    self.blocks(part, c, depth + 1, &mut blocks);
                }
                cells.push(Cell {
                    col,
                    span,
                    rows: 1,
                    vm,
                    blocks,
                });
                col += span;
            }
            rows.push(cells);
        }
        if !rows.is_empty() {
            out.push(table_block(rows));
        }
    }
    fn inline(&mut self, part: &'a Part<'a>, i: usize, line: &mut Line, base: Run, depth: usize) {
        if depth > DEEP {
            return;
        }
        let t = &part.t;
        for &k in &t.kids[i] {
            match t.name(k) {
                "r" => self.run(part, k, line, base, depth + 1),
                "hyperlink" => {
                    let target = self.link_target(part, k);
                    self.b.open_link(line, target);
                    self.inline(part, k, line, base, depth + 1);
                    self.b.close_link(line);
                }
                "ins" | "moveTo" | "smartTag" | "customXml" | "dir" | "bdo" | "sdtContent" => {
                    self.inline(part, k, line, base, depth + 1)
                }
                "sdt" => {
                    if let Some(c) = t.kid(k, "sdtContent") {
                        self.inline(part, c, line, base, depth + 1);
                    }
                }
                "fldSimple" => {
                    self.fld_begin();
                    if let Some(f) = self.fields.last_mut() {
                        f.instr = t.attr(k, "instr").unwrap_or("").to_string();
                    }
                    self.fld_sep(line);
                    self.inline(part, k, line, base, depth + 1);
                    self.fld_end(line);
                }
                "bookmarkStart" => self.b.bookmark(t.attr(k, "name"), line),
                "oMath" | "oMathPara" => {
                    if self.showing() {
                        let s: String = t.finds(k, "t").into_iter().map(|x| t.raw(x)).collect();
                        line.put(&s, 0);
                    }
                }
                "AlternateContent" => {
                    if let Some(c) = choose(t, k) {
                        self.inline(part, c, line, base, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }
    fn link_target(&self, part: &Part, k: usize) -> Option<Target> {
        let t = &part.t;
        let anchor = t.attr(k, "anchor");
        if let Some((url, true)) = t.attr(k, "id").and_then(|r| part.rels.by_id.get(r)) {
            let u = match anchor {
                Some(a) => format!("{url}#{a}"),
                None => url.clone(),
            };
            return safe_url(&u).map(Target::Out);
        }
        anchor.map(|a| Target::In(format!("b:{a}")))
    }
    fn run(&mut self, part: &'a Part<'a>, r: usize, line: &mut Line, base: Run, depth: usize) {
        let t = &part.t;
        let rpr = t.kid(r, "rPr");
        let direct = rpr.map(|x| rpr_of(t, x)).unwrap_or_default();
        let cs = rpr
            .and_then(|x| t.val(x, "rStyle"))
            .and_then(|s| self.styles.looks.get(s))
            .map(|l| l.r)
            .unwrap_or_default();
        let eff = direct.over(cs).over(base);
        if eff.hide == Some(true) {
            return;
        }
        let f = eff.fmt(base, line.link_at.is_some());
        self.run_kids(part, r, line, f, base, depth);
    }
    fn run_kids(
        &mut self,
        part: &'a Part<'a>,
        r: usize,
        line: &mut Line,
        f: u8,
        base: Run,
        depth: usize,
    ) {
        if depth > DEEP {
            return;
        }
        let t = &part.t;
        for &k in &t.kids[r] {
            match t.name(k) {
                "t" => {
                    if self.showing() {
                        line.put(&t.raw(k), f);
                    }
                }
                "tab" | "ptab" => {
                    if self.showing() {
                        line.put("\u{2003}", f);
                    }
                }
                "br" => match t.attr(k, "type") {
                    Some("page") => {
                        if line.len == 0 && line.images == 0 {
                            line.brk_before = true;
                        } else {
                            line.brk_after = true;
                        }
                    }
                    Some("column") => {}
                    _ => line.tag("<br/>"),
                },
                "cr" => line.tag("<br/>"),
                "noBreakHyphen" => line.put("\u{2011}", f),
                "softHyphen" => line.put("\u{ad}", f),
                "sym" => {
                    if let Some(c) = t
                        .attr(k, "char")
                        .and_then(|c| u32::from_str_radix(c, 16).ok())
                        .filter(|c| !(0xe000..=0xf8ff).contains(c))
                        .and_then(char::from_u32)
                    {
                        line.put(&c.to_string(), f);
                    }
                }
                "bookmarkStart" => self.b.bookmark(t.attr(k, "name"), line),
                "drawing" => self.drawing(part, k, line, depth + 1),
                "pict" | "object" => self.vml(part, k, line, depth + 1),
                "footnoteReference" => self.noteref(line, t.attr(k, "id"), false, depth),
                "endnoteReference" => self.noteref(line, t.attr(k, "id"), true, depth),
                "fldChar" => match t.attr(k, "fldCharType") {
                    Some("begin") => self.fld_begin(),
                    Some("separate") => self.fld_sep(line),
                    Some("end") => self.fld_end(line),
                    _ => {}
                },
                "instrText" => {
                    if let Some(fl) = self.fields.last_mut() {
                        if !fl.sep && fl.instr.len() < 4000 {
                            fl.instr.push_str(&t.raw(k));
                        }
                    }
                }
                "AlternateContent" => {
                    if let Some(c) = choose(t, k) {
                        self.run_kids(part, c, line, f, base, depth + 1);
                    }
                }
                "ruby" => {
                    if let Some(rb) = t.kid(k, "rubyBase") {
                        self.inline(part, rb, line, base, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }
    fn fld_begin(&mut self) {
        if self.fields.len() < 32 {
            self.fields.push(Field::default());
        } else {
            self.lost += 1;
        }
    }
    fn fld_sep(&mut self, line: &mut Line) {
        let Some(f) = self.fields.last_mut() else {
            return;
        };
        if f.sep {
            return;
        }
        f.sep = true;
        let word = f
            .instr
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        match word.as_str() {
            "HYPERLINK" => {
                f.link = true;
                let target = hyperlink_field(&f.instr);
                self.b.open_link(line, target);
            }
            "PAGEREF" | "PAGE" | "NUMPAGES" | "SECTIONPAGES" => f.hide = true,
            "TOC" => {
                f.toc = true;
                self.b.toc_region += 1;
            }
            _ => {}
        }
    }
    fn fld_end(&mut self, line: &mut Line) {
        if self.lost > 0 {
            self.lost -= 1;
            return;
        }
        if let Some(f) = self.fields.pop() {
            if f.link {
                self.b.close_link(line);
            }
            if f.toc {
                self.b.toc_region = self.b.toc_region.saturating_sub(1);
            }
        }
    }
    /// Text boxes in a drawing: their paragraphs follow the paragraph.
    fn boxes(&mut self, part: &'a Part<'a>, k: usize, depth: usize) -> bool {
        let t = &part.t;
        let mut last_end = 0;
        let mut any = false;
        for b in t.finds(k, "txbxContent") {
            if t.els[b].start < last_end {
                continue;
            }
            last_end = t.els[b].end;
            any = true;
            let mut v = vec![];
            self.blocks(part, b, depth + 1, &mut v);
            self.side.extend(v);
        }
        any
    }
    fn drawing(&mut self, part: &'a Part<'a>, k: usize, line: &mut Line, depth: usize) {
        if depth > DEEP || self.boxes(part, k, depth) {
            return;
        }
        let t = &part.t;
        let alt = t
            .find(k, "docPr")
            .and_then(|d| t.attr(d, "descr"))
            .unwrap_or("");
        for blip in t.finds(k, "blip") {
            if let Some(rid) = t.attr(blip, "embed") {
                self.image(part, rid, alt, line);
            }
        }
    }
    fn vml(&mut self, part: &'a Part<'a>, k: usize, line: &mut Line, depth: usize) {
        if depth > DEEP || self.boxes(part, k, depth) {
            return;
        }
        let t = &part.t;
        for d in t.finds(k, "imagedata") {
            if let Some(rid) = t.attr(d, "id") {
                self.image(part, rid, t.attr(d, "title").unwrap_or(""), line);
            }
        }
    }
    fn image(&mut self, part: &Part, rid: &str, alt: &str, line: &mut Line) {
        if let Some((target, false)) = part.rels.by_id.get(rid) {
            self.b.img(line, target, alt);
        }
    }
    fn noteref(&mut self, line: &mut Line, wid: Option<&str>, end: bool, depth: usize) {
        let Some(wid) = wid else { return };
        if self.in_note || self.b.light || depth > DEEP {
            return;
        }
        let Some(part) = (if end { self.end } else { self.foot }) else {
            return;
        };
        let n = match self.note_map.get(&(end, wid.to_string())) {
            Some(&n) => n,
            None => {
                let Some(&el) = part.notes.get(wid) else {
                    return;
                };
                self.in_note = true;
                let fields = std::mem::take(&mut self.fields);
                let lost = std::mem::take(&mut self.lost);
                let pending = std::mem::take(&mut self.pending);
                let brk = std::mem::take(&mut self.next_break);
                let side = std::mem::take(&mut self.side);
                let toc = std::mem::take(&mut self.b.toc_region);
                let para_toc = self.b.para_toc;
                let mut blocks = vec![];
                self.blocks(part, el, depth + 1, &mut blocks);
                self.fields = fields;
                self.lost = lost;
                self.pending = pending;
                self.next_break = brk;
                self.side = side;
                self.b.toc_region = toc;
                self.b.para_toc = para_toc;
                self.in_note = false;
                let label = if end {
                    self.counts.1 += 1;
                    roman(self.counts.1)
                } else {
                    self.counts.0 += 1;
                    self.counts.0.to_string()
                };
                let n = self.b.note(blocks, label, end);
                self.note_map.insert((end, wid.to_string()), n);
                n
            }
        };
        self.b.noteref(line, n);
    }
}

fn docx(zip: &Zip, modified: Option<&str>, ru: bool) -> Result<(Meta, Vec<u8>), Error> {
    let root = rels(zip, "");
    let main = root
        .of("officeDocument")
        .filter(|p| zip.has(p))
        .unwrap_or("word/document.xml")
        .to_string();
    let core = root.of("core-properties").unwrap_or("docProps/core.xml");
    let mut m = zip
        .text(core)
        .map(|x| read_meta(&x, false))
        .unwrap_or_default();
    m.title = collapse(&m.title);
    let light = modified.is_none();
    if !zip.has(&main) {
        return Err(damaged(ru));
    }
    if light && !m.title.is_empty() && !m.language.is_empty() {
        return Ok((m, vec![]));
    }
    let xml = zip.text(&main).ok_or_else(|| damaged(ru))?;
    let cut = cut_at(&xml, &["</w:p>"]);
    let body_xml = if light { &xml[..cut] } else { &xml[..] };
    let doc_rels = rels(zip, &main);
    let styles = doc_rels
        .of("styles")
        .and_then(|p| zip.text(p))
        .map(|x| wstyles(&x))
        .unwrap_or_default();
    let num = doc_rels
        .of("numbering")
        .and_then(|p| zip.text(p))
        .map(|x| numbering(&x))
        .unwrap_or_default();
    let notes_xml = |kind: &str| -> Option<(String, String)> {
        if light {
            return None;
        }
        let p = doc_rels.of(kind)?.to_string();
        Some((zip.text(&p)?, p))
    };
    let foot_src = notes_xml("footnotes");
    let end_src = notes_xml("endnotes");
    let foot = foot_src.as_ref().map(|(x, p)| Part::new(x, rels(zip, p)));
    let end = end_src.as_ref().map(|(x, p)| Part::new(x, rels(zip, p)));
    let doc = Part::new(body_xml, doc_rels);
    let body = doc.t.first("body").ok_or_else(|| damaged(ru))?;
    let mut w = Word {
        b: Book::new(zip, light),
        styles,
        num,
        foot: foot.as_ref(),
        end: end.as_ref(),
        fields: vec![],
        lost: 0,
        next_break: false,
        pending: vec![],
        side: vec![],
        in_note: false,
        note_map: HashMap::new(),
        counts: (0, 0),
        cut,
    };
    let mut blocks = vec![];
    w.blocks(&doc, body, 0, &mut blocks);
    fallbacks(&mut m, &blocks, &w.b.sample);
    let Some(modified) = modified else {
        return Ok((m, vec![]));
    };
    let uid = format!("booksplice-docx:{:08x}", epub::crc32(xml.as_bytes()));
    let out = finish(w.b, blocks, m.clone(), uid, modified, ru)?;
    Ok((m, out))
}

// ---------------------------------------------------------------- ODT

fn olen(s: &str) -> Option<f32> {
    let s = s.trim();
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))
        .unwrap_or(s.len());
    let v: f32 = s[..end].parse().ok().filter(|v: &f32| v.is_finite())?;
    let pt = match &s[end..] {
        "in" => v * 72.0,
        "cm" => v * 28.35,
        "mm" => v * 2.835,
        "pt" => v,
        "pc" => v * 12.0,
        "px" => v * 0.75,
        "em" => v * 12.0,
        _ => return None,
    };
    Some(pt / 12.0)
}
fn opara(t: &Tree, k: usize) -> Para {
    Para {
        align: t.attr(k, "text-align").map(|v| match v {
            "center" => "center",
            "end" | "right" => "right",
            "justify" => "justify",
            _ => "left",
        }),
        first: t.attr(k, "text-indent").and_then(olen),
        left: t.attr(k, "margin-left").and_then(olen),
        top: t.attr(k, "margin-top").and_then(olen),
        bottom: t.attr(k, "margin-bottom").and_then(olen),
        brk: t.attr(k, "break-before").map(|v| v == "page"),
        ..Para::default()
    }
}
fn otext(t: &Tree, k: usize) -> Run {
    Run {
        b: t.attr(k, "font-weight")
            .map(|v| v == "bold" || v.parse::<u32>().is_ok_and(|n| n >= 600)),
        i: t.attr(k, "font-style")
            .map(|v| v == "italic" || v == "oblique"),
        u: t.attr(k, "text-underline-style").map(|v| v != "none"),
        s: t.attr(k, "text-line-through-style").map(|v| v != "none"),
        pos: t.attr(k, "text-position").map(|v| {
            let w = v.split_whitespace().next().unwrap_or("");
            match w {
                "super" => 1,
                "sub" => -1,
                _ => {
                    let n: f32 = w.trim_end_matches('%').parse().unwrap_or(0.0);
                    if n > 0.0 {
                        1
                    } else if n < 0.0 {
                        -1
                    } else {
                        0
                    }
                }
            }
        }),
        hide: t.attr(k, "display").map(|v| v == "none"),
    }
}
struct ORaw {
    name: String,
    parent: Option<String>,
    p: Para,
    r: Run,
    outline: Option<usize>,
    list: Option<String>,
}
fn olook(raw: &HashMap<String, ORaw>, key: &str, family: &str, depth: usize) -> Look {
    let Some(s) = raw.get(key) else {
        return Look::default();
    };
    let parent = match &s.parent {
        Some(p) if depth < 16 => olook(raw, &format!("{family}:{p}"), family, depth + 1),
        _ => Look::default(),
    };
    let n = norm(&s.name);
    Look {
        p: s.p.clone().over(&parent.p),
        r: s.r.over(parent.r),
        head: heading_level(&n)
            .or(s.outline.map(|o| o.clamp(1, 6)))
            .or(parent.head),
        title: n == "title" || parent.title,
        toc: numbered(&n, &["contents", "toc"]).or(parent.toc),
        list: s.list.clone().or(parent.list),
    }
}

struct Odt<'a, 'z> {
    b: Book<'z>,
    t: &'a Tree<'a>,
    looks: HashMap<String, Look>,
    dflt: Look,
    lists: HashMap<String, Vec<bool>>,
    next_break: bool,
    side: Vec<Block>,
    in_note: bool,
    counts: (usize, usize),
    list_n: usize,
    cut: usize,
}
impl<'a, 'z> Odt<'a, 'z> {
    fn styles(&mut self, trees: &[&Tree]) {
        let mut raw: HashMap<String, ORaw> = HashMap::new();
        let mut dp = Para::default();
        let mut dr = Run::default();
        for t in trees {
            for i in 0..t.els.len() {
                match t.name(i) {
                    "style" => {
                        let (Some(name), Some(family)) = (t.attr(i, "name"), t.attr(i, "family"))
                        else {
                            continue;
                        };
                        raw.insert(
                            format!("{family}:{name}"),
                            ORaw {
                                name: t.attr(i, "display-name").unwrap_or(name).to_string(),
                                parent: t.attr(i, "parent-style-name").map(String::from),
                                p: t.kid(i, "paragraph-properties")
                                    .map(|k| opara(t, k))
                                    .unwrap_or_default(),
                                r: t.kid(i, "text-properties")
                                    .map(|k| otext(t, k))
                                    .unwrap_or_default(),
                                outline: t
                                    .attr(i, "default-outline-level")
                                    .and_then(|v| v.parse().ok()),
                                list: t
                                    .attr(i, "list-style-name")
                                    .filter(|v| !v.is_empty())
                                    .map(String::from),
                            },
                        );
                        if t.attr(i, "master-page-name").is_some_and(|v| !v.is_empty()) {
                            // A new page style starts a new page.
                            if let Some(r) = raw.get_mut(&format!("{family}:{name}")) {
                                r.p.brk = r.p.brk.or(Some(true));
                            }
                        }
                    }
                    "default-style" if t.attr(i, "family") == Some("paragraph") => {
                        dp = t
                            .kid(i, "paragraph-properties")
                            .map(|k| opara(t, k))
                            .unwrap_or_default();
                        dr = t
                            .kid(i, "text-properties")
                            .map(|k| otext(t, k))
                            .unwrap_or_default();
                    }
                    "list-style" => {
                        let Some(name) = t.attr(i, "name") else {
                            continue;
                        };
                        let mut v = vec![false; 10];
                        for &l in &t.kids[i] {
                            let lv = t
                                .attr(l, "level")
                                .and_then(|x| x.parse::<usize>().ok())
                                .unwrap_or(1);
                            if (1..=10).contains(&lv) {
                                v[lv - 1] = t.name(l) == "list-level-style-number";
                            }
                        }
                        self.lists.insert(name.to_string(), v);
                    }
                    _ => {}
                }
            }
        }
        for key in raw.keys() {
            let family = key.split(':').next().unwrap_or("");
            let mut l = olook(&raw, key, family, 0);
            if family == "paragraph" {
                l.p = l.p.over(&dp);
                l.r = l.r.over(dr);
            }
            self.looks.insert(key.clone(), l);
        }
        self.dflt = Look {
            p: dp,
            r: dr,
            ..Look::default()
        };
    }
    fn blocks(&mut self, i: usize, depth: usize, out: &mut Vec<Block>) {
        if depth > DEEP {
            return;
        }
        for &k in &self.t.kids[i] {
            self.node(k, depth, out);
        }
    }
    fn node(&mut self, k: usize, depth: usize, out: &mut Vec<Block>) {
        let t = self.t;
        match t.name(k) {
            "p" => self.para(k, false, None, depth + 1, out),
            "h" => self.para(k, true, None, depth + 1, out),
            "list" => {
                self.list_n += 1;
                let key = format!("o{}", self.list_n);
                self.list(k, 0, None, &key, depth + 1, out);
            }
            "table" => self.table(k, depth + 1, out),
            "table-of-content" => {
                self.b.toc_region += 1;
                if let Some(b) = t.kid(k, "index-body") {
                    self.blocks(b, depth + 1, out);
                }
                self.b.toc_region -= 1;
            }
            "illustration-index" | "alphabetical-index" | "table-index" | "object-index"
            | "user-index" | "bibliography" => {
                if let Some(b) = t.kid(k, "index-body") {
                    self.blocks(b, depth + 1, out);
                }
            }
            "section" | "index-body" | "index-title" | "body" | "text" => {
                self.blocks(k, depth + 1, out)
            }
            "frame" => {
                let outer = std::mem::take(&mut self.side);
                let mut line = Line::default();
                self.frame(k, &mut line, depth + 1);
                if line.images > 0 {
                    let shape = Shape {
                        early: t.els[k].end <= self.cut,
                        ..Shape::default()
                    };
                    let b = self.b.block(line, shape, self.in_note);
                    out.push(b);
                }
                let mine = std::mem::replace(&mut self.side, outer);
                out.extend(mine);
            }
            _ => {}
        }
    }
    fn para(
        &mut self,
        i: usize,
        h: bool,
        list: Option<(String, usize, bool)>,
        depth: usize,
        out: &mut Vec<Block>,
    ) {
        let t = self.t;
        let outer = std::mem::take(&mut self.side);
        let look = t
            .attr(i, "style-name")
            .and_then(|s| self.looks.get(&format!("paragraph:{s}")))
            .cloned()
            .unwrap_or_else(|| self.dflt.clone());
        let head = if h {
            t.attr(i, "outline-level")
                .and_then(|v| v.parse::<usize>().ok())
                .or(look.head)
                .unwrap_or(1)
                .clamp(1, 6)
        } else if look.title {
            0
        } else {
            look.head.unwrap_or(0)
        };
        self.b.para_toc = (look.toc, look.p.left.unwrap_or(0.0));
        let mut line = Line::default();
        self.inline(i, &mut line, look.r, look.r, depth);
        let brk =
            std::mem::take(&mut self.next_break) || look.p.brk == Some(true) || line.brk_before;
        let shape = Shape {
            head,
            title: !h && look.title,
            brk,
            list: if head == 0 { list } else { None },
            early: t.els[i].end <= self.cut,
            p: look.p,
            base: look.r,
        };
        let b = self.b.block(line, shape, self.in_note);
        out.push(b);
        let mine = std::mem::replace(&mut self.side, outer);
        out.extend(mine);
    }
    #[allow(clippy::too_many_arguments)]
    fn list(
        &mut self,
        i: usize,
        level: usize,
        style: Option<&str>,
        key: &str,
        depth: usize,
        out: &mut Vec<Block>,
    ) {
        if depth > DEEP {
            return;
        }
        let t = self.t;
        let style: Option<String> = t.attr(i, "style-name").or(style).map(String::from);
        let ordered = style
            .as_ref()
            .and_then(|s| self.lists.get(s))
            .and_then(|v| v.get(level))
            .copied()
            .unwrap_or(false);
        for &it in &t.kids[i] {
            if !matches!(t.name(it), "list-item" | "list-header") {
                continue;
            }
            for &c in &t.kids[it] {
                match t.name(c) {
                    "p" => self.para(
                        c,
                        false,
                        Some((key.to_string(), level.min(8), ordered)),
                        depth + 1,
                        out,
                    ),
                    "list" => self.list(c, level + 1, style.as_deref(), key, depth + 1, out),
                    _ => self.node(c, depth + 1, out),
                }
            }
        }
    }
    fn table(&mut self, i: usize, depth: usize, out: &mut Vec<Block>) {
        if depth > DEEP {
            return;
        }
        let t = self.t;
        let mut row_els = vec![];
        let mut stack = vec![(i, 0)];
        while let Some((x, d)) = stack.pop() {
            for &k in t.kids[x].iter().rev() {
                match t.name(k) {
                    "table-row" => row_els.push(k),
                    "table-header-rows" | "table-rows" | "table-row-group" if d < 8 => {
                        stack.push((k, d + 1))
                    }
                    _ => {}
                }
            }
        }
        row_els.sort_unstable();
        let mut rows = vec![];
        for r in row_els {
            let mut col = 0;
            let mut cells = vec![];
            for &c in &t.kids[r] {
                match t.name(c) {
                    "table-cell" => {
                        let n = |a: &str| {
                            t.attr(c, a)
                                .and_then(|v| v.parse::<usize>().ok())
                                .unwrap_or(1)
                        };
                        let span = n("number-columns-spanned").clamp(1, 64);
                        let mut blocks = vec![];
                        self.blocks(c, depth + 1, &mut blocks);
                        cells.push(Cell {
                            col,
                            span,
                            rows: n("number-rows-spanned").clamp(1, 1000),
                            vm: None,
                            blocks,
                        });
                        col += span;
                    }
                    "covered-table-cell" => col += 1,
                    _ => {}
                }
            }
            rows.push(cells);
        }
        if !rows.is_empty() {
            out.push(table_block(rows));
        }
    }
    fn gap(&mut self, a: usize, b: usize, line: &mut Line, cur: Run, base: Run) {
        let Some(s) = self.t.xml.get(a..b) else {
            return;
        };
        if s.is_empty() {
            return;
        }
        let s = epub::unescape(&strip(s));
        let mut o = String::with_capacity(s.len());
        let mut space = false;
        for c in s.chars() {
            if matches!(c, ' ' | '\t' | '\r' | '\n') {
                if !space {
                    o.push(' ');
                }
                space = true;
            } else {
                o.push(c);
                space = false;
            }
        }
        line.put(&o, cur.fmt(base, line.link_at.is_some()));
    }
    fn inline(&mut self, i: usize, line: &mut Line, cur: Run, base: Run, depth: usize) {
        if depth > DEEP || cur.hide == Some(true) {
            return;
        }
        let t = self.t;
        let mut pos = t.els[i].inner.0;
        for &k in &t.kids[i] {
            self.gap(pos, t.els[k].start, line, cur, base);
            pos = pos.max(t.els[k].end);
            let f = || cur.fmt(base, line.link_at.is_some());
            match t.name(k) {
                "span" => {
                    let r = t
                        .attr(k, "style-name")
                        .and_then(|s| self.looks.get(&format!("text:{s}")))
                        .map_or(Run::default(), |l| l.r)
                        .over(cur);
                    self.inline(k, line, r, base, depth + 1);
                }
                "a" => {
                    let target = t.attr(k, "href").and_then(|h| match h.strip_prefix('#') {
                        Some(a) => Some(Target::In(format!(
                            "b:{}",
                            a.split('|').next().unwrap_or(a)
                        ))),
                        None => safe_url(h).map(Target::Out),
                    });
                    self.b.open_link(line, target);
                    self.inline(k, line, cur, base, depth + 1);
                    self.b.close_link(line);
                }
                "s" => {
                    let n = t
                        .attr(k, "c")
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(1)
                        .clamp(1, 100);
                    let s = if n == 1 {
                        " ".to_string()
                    } else {
                        format!("{} ", "\u{a0}".repeat(n - 1))
                    };
                    let f = f();
                    line.put(&s, f);
                }
                "tab" => {
                    let f = f();
                    line.put("\u{2003}", f);
                }
                "line-break" => line.tag("<br/>"),
                "note" => self.note(k, line, depth + 1),
                "bookmark" | "bookmark-start" => self.b.bookmark(t.attr(k, "name"), line),
                "frame" => self.frame(k, line, depth + 1),
                "ruby" => {
                    if let Some(rb) = t.kid(k, "ruby-base") {
                        self.inline(rb, line, cur, base, depth + 1);
                    }
                }
                "p" | "h" | "list" | "table" => {
                    let mut v = vec![];
                    self.node(k, depth + 1, &mut v);
                    self.side.extend(v);
                }
                "soft-page-break"
                | "bookmark-end"
                | "annotation"
                | "annotation-end"
                | "change"
                | "change-start"
                | "change-end"
                | "toc-mark"
                | "toc-mark-start"
                | "toc-mark-end"
                | "alphabetical-index-mark"
                | "alphabetical-index-mark-start"
                | "alphabetical-index-mark-end"
                | "user-index-mark"
                | "user-index-mark-start"
                | "user-index-mark-end"
                | "reference-mark"
                | "reference-mark-start"
                | "reference-mark-end"
                | "page-number"
                | "page-count"
                | "note-citation"
                | "note-body"
                | "tracked-changes" => {}
                _ => self.inline(k, line, cur, base, depth + 1),
            }
        }
        self.gap(pos, t.els[i].inner.1, line, cur, base);
    }
    fn frame(&mut self, k: usize, line: &mut Line, depth: usize) {
        if depth > DEEP {
            return;
        }
        let t = self.t;
        let alt = t
            .kid(k, "title")
            .or_else(|| t.kid(k, "desc"))
            .map(|x| t.text(x))
            .unwrap_or_default();
        let mut shown = false;
        for &c in &t.kids[k] {
            match t.name(c) {
                "image" if !shown => {
                    if let Some(h) = t.attr(c, "href").filter(|h| !h.contains(':')) {
                        let path = epub::resolve("", h.trim_start_matches("./"));
                        shown = self.b.img(line, &path, &alt);
                    }
                }
                "text-box" => {
                    let mut v = vec![];
                    self.blocks(c, depth + 1, &mut v);
                    self.side.extend(v);
                }
                _ => {}
            }
        }
    }
    fn note(&mut self, k: usize, line: &mut Line, depth: usize) {
        if self.in_note || self.b.light || depth > DEEP {
            return;
        }
        let t = self.t;
        let end = t.attr(k, "note-class") == Some("endnote");
        let label = t
            .kid(k, "note-citation")
            .map(|c| t.text(c))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if end {
                    roman(self.counts.1 + 1)
                } else {
                    (self.counts.0 + 1).to_string()
                }
            });
        if end {
            self.counts.1 += 1;
        } else {
            self.counts.0 += 1;
        }
        let mut blocks = vec![];
        if let Some(body) = t.kid(k, "note-body") {
            self.in_note = true;
            let brk = std::mem::take(&mut self.next_break);
            let side = std::mem::take(&mut self.side);
            let toc = std::mem::take(&mut self.b.toc_region);
            let para_toc = self.b.para_toc;
            self.blocks(body, depth + 1, &mut blocks);
            self.next_break = brk;
            self.side = side;
            self.b.toc_region = toc;
            self.b.para_toc = para_toc;
            self.in_note = false;
        }
        let n = self.b.note(blocks, label, end);
        self.b.noteref(line, n);
    }
}

fn odt(zip: &Zip, modified: Option<&str>, ru: bool) -> Result<(Meta, Vec<u8>), Error> {
    let mut m = zip
        .text("meta.xml")
        .map(|x| read_meta(&x, true))
        .unwrap_or_default();
    m.title = collapse(&m.title);
    let light = modified.is_none();
    if !zip.has("content.xml") {
        return Err(damaged(ru));
    }
    if light && !m.title.is_empty() && !m.language.is_empty() {
        return Ok((m, vec![]));
    }
    let xml = zip.text("content.xml").ok_or_else(|| damaged(ru))?;
    let cut = cut_at(&xml, &["</text:p>", "</text:h>"]);
    let body_xml = if light { &xml[..cut] } else { &xml[..] };
    let styles_xml = zip.text("styles.xml").unwrap_or_default();
    let st = Tree::new(&styles_xml);
    let t = Tree::new(body_xml);
    let text = t
        .first("text")
        .filter(|&i| t.els[i].name.ends_with(":text") || t.els[i].name == "text");
    let body = text
        .or_else(|| t.first("body"))
        .ok_or_else(|| damaged(ru))?;
    let mut o = Odt {
        b: Book::new(zip, light),
        t: &t,
        looks: HashMap::new(),
        dflt: Look::default(),
        lists: HashMap::new(),
        next_break: false,
        side: vec![],
        in_note: false,
        counts: (0, 0),
        list_n: 0,
        cut,
    };
    o.styles(&[&st, &t]);
    drop(st);
    let mut blocks = vec![];
    o.blocks(body, 0, &mut blocks);
    fallbacks(&mut m, &blocks, &o.b.sample);
    let Some(modified) = modified else {
        return Ok((m, vec![]));
    };
    let uid = format!("booksplice-odt:{:08x}", epub::crc32(xml.as_bytes()));
    let out = finish(o.b, blocks, m.clone(), uid, modified, ru)?;
    Ok((m, out))
}

// ---------------------------------------------------------------- API

/// A Word document saved with a password: an OLE compound file holding an
/// EncryptedPackage stream instead of a ZIP.
pub fn is_locked_word(d: &[u8]) -> bool {
    let name: Vec<u8> = "EncryptedPackage"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    d.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1")
        && d.windows(name.len()).any(|w| w == name.as_slice())
}
fn locked(ru: bool) -> Error {
    broken(
        ru,
        "the document is protected by a password. BookSplice does not remove protection: open it in Word or LibreOffice, remove the password and save a copy",
        "документ защищён паролем. BookSplice не снимает защиту: откройте его в Word или LibreOffice, уберите пароль и сохраните копию",
    )
}
fn read(d: &[u8], modified: Option<&str>, ru: bool) -> Result<(Meta, Vec<u8>), Error> {
    if is_locked_word(d) {
        return Err(locked(ru));
    }
    let zip = Zip::open(d, ru)?;
    // OpenDocument with a password: the parts are encrypted (manifest.xml says so).
    if zip
        .get("META-INF/manifest.xml")
        .is_some_and(|m| m.windows(15).any(|w| w == b"encryption-data"))
    {
        return Err(locked(ru));
    }
    let mime = zip.get("mimetype").unwrap_or_default();
    if mime.starts_with(b"application/vnd.oasis.opendocument.text")
        || (zip.has("content.xml") && !zip.has("word/document.xml"))
    {
        return odt(&zip, modified, ru);
    }
    if zip.has("word/document.xml") || zip.has("_rels/.rels") {
        return docx(&zip, modified, ru);
    }
    Err(broken(
        ru,
        "this is not a Word or OpenDocument text document",
        "это не документ Word или OpenDocument",
    ))
}

/// An EPUB 3 made from a DOCX or ODT document, metadata included.
pub fn convert(d: &[u8], modified: &str, ru: bool) -> Result<Vec<u8>, Error> {
    read(d, Some(modified), ru).map(|x| x.1)
}
/// The metadata without converting the text.
pub fn describe(d: &[u8], ru: bool) -> Result<Meta, Error> {
    read(d, None, ru).map(|x| x.0)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\0\0\0\rIDATx\x9cc\xf8\xff\xff?\0\x05\xfe\x02\xfe\xa7\x35\x81\x84\0\0\0\0IEND\xaeB`\x82";
    const W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"";

    fn p(style: &str, body: &str) -> String {
        let ppr = if style.is_empty() {
            String::new()
        } else {
            format!("<w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>")
        };
        format!("<w:p>{ppr}{body}</w:p>")
    }
    fn r(props: &str, text: &str) -> String {
        format!("<w:r><w:rPr>{props}</w:rPr><w:t xml:space=\"preserve\">{text}</w:t></w:r>")
    }
    fn drawing(rid: &str) -> String {
        format!("<w:r><w:drawing><wp:inline><wp:docPr id=\"1\" name=\"p\" descr=\"A &amp; B\"/><a:graphic><a:graphicData><pic:pic xmlns:pic=\"x\"><pic:blipFill><a:blip r:embed=\"{rid}\"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>")
    }

    pub(crate) fn sample_docx() -> Vec<u8> {
        let styles = format!(
            "<?xml version=\"1.0\"?><w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val=\"24\"/></w:rPr></w:rPrDefault></w:docDefaults>\
<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:pPr><w:ind w:firstLine=\"360\"/><w:jc w:val=\"both\"/></w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Заголовок2\"><w:name w:val=\"Заголовок 2\"/><w:basedOn w:val=\"Normal\"/></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Chapter\"><w:name w:val=\"Chapter\"/><w:basedOn w:val=\"1\"/></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Quote\"><w:name w:val=\"Quote\"/><w:basedOn w:val=\"Normal\"/><w:rPr><w:i/></w:rPr></w:style>\
<w:style w:type=\"character\" w:styleId=\"Strong\"><w:name w:val=\"Strong\"/><w:rPr><w:b/></w:rPr></w:style></w:styles>"
        );
        let numbering = format!(
            "<w:numbering {W}><w:abstractNum w:abstractNumId=\"0\"><w:lvl w:ilvl=\"0\"><w:numFmt w:val=\"bullet\"/></w:lvl><w:lvl w:ilvl=\"1\"><w:numFmt w:val=\"decimal\"/></w:lvl></w:abstractNum>\
<w:abstractNum w:abstractNumId=\"1\"><w:lvl w:ilvl=\"0\"><w:numFmt w:val=\"decimal\"/></w:lvl></w:abstractNum>\
<w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num><w:num w:numId=\"2\"><w:abstractNumId w:val=\"1\"/></w:num></w:numbering>"
        );
        let footnotes = format!(
            "<w:footnotes {W}><w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>\
<w:footnote w:id=\"1\"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space=\"preserve\"> A note with </w:t></w:r><w:hyperlink r:id=\"rIdN\"><w:r><w:t>a link</w:t></w:r></w:hyperlink></w:p></w:footnote></w:footnotes>"
        );
        let endnotes = format!(
            "<w:endnotes {W}><w:endnote w:id=\"2\"><w:p><w:r><w:t>The end note.</w:t></w:r></w:p></w:endnote></w:endnotes>"
        );
        let numpr = |id: u32, lvl: u32, text: &str| {
            format!("<w:p><w:pPr><w:numPr><w:ilvl w:val=\"{lvl}\"/><w:numId w:val=\"{id}\"/></w:numPr></w:pPr>{}</w:p>", r("", text))
        };
        let cell = |props: &str, text: &str| {
            format!(
                "<w:tc><w:tcPr>{props}</w:tcPr>{}</w:tc>",
                p("", &r("", text))
            )
        };
        let body = [
            p("", &drawing("rIdCover")),
            p("Title", &r("", "The Book &amp; Its Title")),
            p("1", &r("", "Chapter One")),
            p("", &format!(
                "{}{}{}{}{}{}{}<w:r><w:tab/><w:t>tab</w:t><w:br/><w:t>after break</w:t></w:r>",
                r("<w:b/>", "bold"),
                r("<w:i/>", " italic"),
                r("<w:u w:val=\"single\"/>", " under"),
                r("<w:strike/>", " struck"),
                r("<w:vertAlign w:val=\"superscript\"/>", "2"),
                r("<w:vertAlign w:val=\"subscript\"/>", "x"),
                r("<w:rStyle w:val=\"Strong\"/>", " strong")
            )),
            p("", &format!(
                "<w:hyperlink r:id=\"rIdLink\">{}</w:hyperlink><w:r><w:t xml:space=\"preserve\"> and </w:t></w:r><w:hyperlink w:anchor=\"target\">{}</w:hyperlink>{}<w:r><w:footnoteReference w:id=\"1\"/></w:r><w:r><w:endnoteReference w:id=\"2\"/></w:r>",
                r("", "an outside link"),
                r("", "a link inside"),
                r("", " notes")
            )),
            p("", &format!(
                "{}<w:del><w:r><w:delText>DELETED</w:delText></w:r></w:del><w:ins>{}</w:ins>\
<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText> DATE \\@ \"yyyy\" </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>{}<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>{}\
<w:sdt><w:sdtContent>{}</w:sdtContent></w:sdt>",
                r("", "kept"),
                r("", " inserted"),
                r("", " 2024"),
                r("<w:vanish/>", "HIDDEN"),
                r("", " control")
            )),
            p("Quote", &format!("{}{}", r("", "quoted "), r("<w:i w:val=\"0\"/>", "upright"))),
            numpr(1, 0, "bullet one"),
            numpr(1, 1, "nested number"),
            numpr(1, 0, "bullet two"),
            numpr(2, 0, "first"),
            numpr(2, 0, "second"),
            format!(
                "<w:tbl><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr><w:tr>{}</w:tr></w:tbl>",
                cell("<w:vMerge w:val=\"restart\"/>", "tall"),
                cell("", "b1"),
                cell("<w:vMerge/>", ""),
                cell("", "b2"),
                cell("<w:gridSpan w:val=\"2\"/>", "wide")
            ),
            p("", &format!("{}{}", r("", "A picture: "), drawing("rIdPic"))),
            p("", "<w:r><w:pict><v:shape><v:imagedata r:id=\"rIdPic\" o:title=\"vml\"/></v:shape></w:pict></w:r><w:r><w:t>vml</w:t></w:r>"),
            p("", "<w:r><w:br w:type=\"page\"/></w:r>"),
            p("Chapter", &format!("<w:bookmarkStart w:id=\"5\" w:name=\"target\"/>{}<w:bookmarkEnd w:id=\"5\"/>", r("", "Chapter Two"))),
            p("Заголовок2", &r("", "Section 2.1")),
            p("", &r("", "Последний абзац.")),
            "<w:sectPr/>".to_string(),
        ]
        .concat();
        let doc = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document {W}><w:body>{body}</w:body></w:document>");
        let rels = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"numbering.xml\"/>\
<Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes\" Target=\"footnotes.xml\"/>\
<Relationship Id=\"rId4\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/endnotes\" Target=\"endnotes.xml\"/>\
<Relationship Id=\"rIdLink\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"https://example.com/?a=1&amp;b=2\" TargetMode=\"External\"/>\
<Relationship Id=\"rIdCover\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/cover.png\"/>\
<Relationship Id=\"rIdPic\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"/word/media/image1.png\"/></Relationships>";
        let foot_rels = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rIdN\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"http://note.example/\" TargetMode=\"External\"/></Relationships>";
        let root = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>";
        let core = "<cp:coreProperties xmlns:cp=\"x\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\">\
<dc:title>Test  Document</dc:title><dc:creator>Doe, John; Ann Lee</dc:creator><dc:language>en-GB</dc:language>\
<dc:description>About it.</dc:description><dc:subject>Testing</dc:subject><cp:keywords>alpha, beta; gamma</cp:keywords>\
<dcterms:created>2021-03-04T05:06:07Z</dcterms:created></cp:coreProperties>";
        epub::zip_new(&[
            ("[Content_Types].xml", b"<Types/>"),
            ("_rels/.rels", root.as_bytes()),
            ("docProps/core.xml", core.as_bytes()),
            ("word/document.xml", doc.as_bytes()),
            ("word/_rels/document.xml.rels", rels.as_bytes()),
            ("word/_rels/footnotes.xml.rels", foot_rels.as_bytes()),
            ("word/styles.xml", styles.as_bytes()),
            ("word/numbering.xml", numbering.as_bytes()),
            ("word/footnotes.xml", footnotes.as_bytes()),
            ("word/endnotes.xml", endnotes.as_bytes()),
            ("word/media/cover.png", PNG),
            ("word/media/image1.png", PNG),
        ])
        .unwrap()
    }

    /// Markup without class attributes.
    fn bare(s: &str) -> String {
        let mut out = String::new();
        let mut rest = s;
        while let Some(i) = rest.find(" class=\"") {
            out.push_str(&rest[..i]);
            let tail = &rest[i + 8..];
            rest = &tail[tail.find('"').unwrap() + 1..];
        }
        out + rest
    }
    fn files(out: &[u8]) -> (epub::Book, HashMap<String, String>) {
        let book = epub::open(out).unwrap();
        let mut m = HashMap::new();
        for e in &book.entries {
            if e.name.ends_with(".xhtml") || e.name.ends_with(".css") {
                m.insert(
                    e.name.clone(),
                    String::from_utf8(epub::read(out, e).unwrap()).unwrap(),
                );
            }
        }
        (book, m)
    }
    // Every page is well-formed: tags balance, ids are unique, and every
    // link and picture points to something in the book.
    fn check_pages(out: &[u8], pages: &HashMap<String, String>) {
        let book = epub::open(out).unwrap();
        let names: HashSet<&str> = book.entries.iter().map(|e| e.name.as_str()).collect();
        let mut ids: HashMap<String, HashSet<String>> = HashMap::new();
        for (name, s) in pages {
            if !name.ends_with(".xhtml") {
                continue;
            }
            let mut stack: Vec<String> = vec![];
            let mut rest = s.as_str();
            let mut seen = HashSet::new();
            while let Some(i) = rest.find('<') {
                let j = rest[i..].find('>').unwrap() + i;
                let tag = &rest[i + 1..j];
                rest = &rest[j + 1..];
                if tag.starts_with('?') || tag.starts_with('!') {
                    continue;
                }
                if let Some(n) = tag.strip_prefix('/') {
                    assert_eq!(stack.pop().as_deref(), Some(n), "{name}: {s}");
                } else if !tag.ends_with('/') {
                    stack.push(tag.split_whitespace().next().unwrap().to_string());
                }
                for id in epub::parse(&format!("<{tag}>"))
                    .iter()
                    .filter_map(|e| e.attr("id"))
                {
                    assert!(seen.insert(id.to_string()), "{name}: duplicate id {id}");
                }
            }
            assert!(stack.is_empty(), "{name}");
            assert!(!s.contains('\u{1}'));
            ids.insert(name.clone(), seen);
        }
        for (name, s) in pages {
            if !name.ends_with(".xhtml") {
                continue;
            }
            for e in epub::parse(s) {
                for a in ["href", "src"] {
                    let Some(v) = e.attr(a) else { continue };
                    if v.contains("://") || v.starts_with("mailto:") {
                        continue;
                    }
                    let (file, frag) = v.split_once('#').unwrap_or((v, ""));
                    let target = epub::resolve(name, file);
                    assert!(names.contains(target.as_str()), "{name}: {v}");
                    if !frag.is_empty() {
                        assert!(ids[&target].contains(frag), "{name}: {v}");
                    }
                }
            }
        }
    }

    #[test]
    fn refuses_password_documents() {
        let mut ole = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1".to_vec();
        ole.resize(1024, 0);
        ole.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(crate::pack::source_kind(&ole, "x.docx"), Some("DOCX"));
        let e = crate::pack::to_epub(&ole, "x.docx", "", true)
            .unwrap()
            .unwrap_err();
        assert!(e.contains("защищён паролем"), "{e}");
        let mut plain = ole.clone();
        plain.truncate(1024);
        assert_eq!(crate::pack::source_kind(&plain, "x.doc"), None);

        let odt = sample_odt();
        let entries = crate::epub::entries(&odt).unwrap();
        let mut files: Vec<(String, Vec<u8>)> = entries
            .iter()
            .filter(|e| !e.name.ends_with('/') && e.name != "META-INF/manifest.xml")
            .map(|e| (e.name.clone(), crate::epub::read(&odt, e).unwrap()))
            .collect();
        files.push((
            "META-INF/manifest.xml".into(),
            b"<manifest:manifest><manifest:file-entry manifest:full-path=\"content.xml\"><manifest:encryption-data/></manifest:file-entry></manifest:manifest>".to_vec(),
        ));
        let refs: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let locked = crate::epub::tests::zip(&refs);
        let e = convert(&locked, "", false).unwrap_err().message(false);
        assert!(e.contains("protected by a password"), "{e}");
        assert!(convert(&odt, "", false).is_ok());
    }

    #[test]
    fn converts_a_docx() {
        let data = sample_docx();
        assert_eq!(pack::source_kind(&data, "a.docx"), Some("DOCX"));
        let out = convert(&data, "2026-12-21T10:00:00Z", false).unwrap();
        let (book, pages) = files(&out);
        let m = &book.meta;
        assert_eq!(m.title, "Test Document");
        assert_eq!(m.authors, ["John Doe", "Ann Lee"]);
        assert_eq!(m.language, "en-GB");
        assert_eq!(m.description, "About it.");
        assert_eq!(m.subjects, ["Testing", "alpha", "beta", "gamma"]);
        assert_eq!(m.date, "2021-03-04");
        assert_eq!(describe(&data, false).unwrap(), *m);
        assert_eq!(book.cover.as_ref().unwrap().path, "OEBPS/images/cover.png");
        let toc: Vec<_> = book
            .toc
            .iter()
            .map(|t| (t.depth, t.title.as_str()))
            .collect();
        assert_eq!(
            toc,
            [
                (0, "Chapter One"),
                (0, "Chapter Two"),
                (1, "Section 2.1"),
                (0, "Notes")
            ]
        );
        let p0 = &pages["OEBPS/part0000.xhtml"];
        assert!(
            p0.contains("<h1 class=\"title\">The Book &amp; Its Title</h1>"),
            "{p0}"
        );
        let p1 = &bare(&pages["OEBPS/part0001.xhtml"]);
        assert!(p1.contains("<h1 id=\"h"), "{p1}");
        assert!(p1.contains(">Chapter One</h1>"));
        for s in [
            "<strong>bold</strong><em> italic</em><u> under</u><s> struck</s><sup>2</sup><sub>x</sub><strong> strong</strong>\u{2003}tab<br/>after break",
            "<a href=\"https://example.com/?a=1&amp;b=2\">an outside link</a>",
            "<a href=\"part0002.xhtml#target\">a link inside</a>",
            "epub:type=\"noteref\">1</a>",
            "epub:type=\"noteref\">i</a>",
            "kept inserted 2024 control",
            "quoted <span>upright</span>",
            "<ul><li>bullet one<ol><li>nested number</li></ol>\n</li>\n<li>bullet two</li></ul>",
            "<ol><li>first</li>\n<li>second</li></ol>",
            "<td rowspan=\"2\"><p",
            "<td colspan=\"2\">",
            "A picture: <img src=\"images/image1.png\" alt=\"A &amp; B\"/>",
            "<img src=\"images/image1.png\" alt=\"vml\"/>vml",
            "<aside id=\"fn",
            "A note with <a href=\"http://note.example/\">a link</a>",
        ] {
            assert!(p1.contains(s), "{s}\n{p1}");
        }
        for s in ["DELETED", "HIDDEN", "DATE", "cover.png"] {
            assert!(!p1.contains(s), "{s}");
        }
        let p2 = &pages["OEBPS/part0002.xhtml"];
        assert!(
            p2.contains("<span id=\"target\"></span>Chapter Two</h1>"),
            "{p2}"
        );
        assert!(p2.contains(">Section 2.1</h2>"));
        assert!(pages["OEBPS/part0003.xhtml"].contains("The end note."));
        let css = &pages["OEBPS/style.css"];
        assert!(
            css.contains("text-align:justify;text-indent:1.5em;"),
            "{css}"
        );
        assert!(css.contains("font-style:italic"));
        check_pages(&out, &pages);
    }

    #[test]
    fn docx_without_metadata() {
        // No core.xml, no styles: the title is the first heading-like
        // paragraph, the language comes from the text.
        let doc = format!(
            "<w:document {W}><w:body><w:p><w:pPr><w:outlineLvl w:val=\"0\"/></w:pPr><w:r><w:t>Глава первая</w:t></w:r></w:p><w:p><w:r><w:t>Текст книги на русском языке.</w:t></w:r></w:p></w:body></w:document>"
        );
        let data = epub::zip_new(&[("word/document.xml", doc.as_bytes())]).unwrap();
        let m = describe(&data, true).unwrap();
        assert_eq!(
            (m.title.as_str(), m.language.as_str()),
            ("Глава первая", "ru")
        );
        let out = convert(&data, "2026-12-21T10:00:00Z", true).unwrap();
        let (book, pages) = files(&out);
        assert_eq!(book.meta, m);
        assert!(book.cover.is_none());
        check_pages(&out, &pages);
    }

    #[test]
    fn toc_field_and_printed_contents() {
        // A Word table of contents field: its links give the outline.
        let entry = |name: &str, text: &str, ind: u32| {
            format!("<w:p><w:pPr><w:ind w:leftChars=\"{ind}\"/></w:pPr><w:hyperlink w:anchor=\"{name}\"><w:r><w:t>{text}</w:t></w:r><w:r><w:tab/></w:r><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText>PAGEREF {name} \\h</w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>7</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:hyperlink></w:p>")
        };
        let target = |name: &str, text: &str| {
            format!("<w:p><w:pPr><w:pageBreakBefore/></w:pPr><w:bookmarkStart w:id=\"1\" w:name=\"{name}\"/><w:bookmarkEnd w:id=\"1\"/></w:p><w:p><w:r><w:t>{text}</w:t></w:r></w:p><w:p><w:r><w:t>{}</w:t></w:r></w:p>", "Some text. ".repeat(50))
        };
        let doc = format!(
            "<w:document {W}><w:body><w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText> TOC \\o \"1-3\" \\h </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r></w:p>{}{}{}<w:p><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>{}{}{}</w:body></w:document>",
            entry("p1", "Part One", 0),
            entry("c1", "Chapter 1", 200),
            entry("c2", "Chapter 2", 200),
            target("p1", "Part One"),
            target("c1", "Chapter 1"),
            target("c2", "Chapter 2"),
        );
        let data = epub::zip_new(&[("word/document.xml", doc.as_bytes())]).unwrap();
        let out = convert(&data, "2026-12-21T10:00:00Z", false).unwrap();
        let (book, pages) = files(&out);
        let toc: Vec<_> = book
            .toc
            .iter()
            .map(|t| (t.depth, t.title.as_str()))
            .collect();
        assert_eq!(toc, [(0, "Part One"), (1, "Chapter 1"), (1, "Chapter 2")]);
        let p0 = &pages["OEBPS/part0000.xhtml"];
        assert!(
            p0.contains("<a href=\"part0001.xhtml#c1\">Chapter 1\u{2003}</a>"),
            "{p0}"
        );
        assert!(!p0.contains(">7<"), "page numbers are dropped");
        assert!(bare(&pages["OEBPS/part0001.xhtml"]).contains("<h2>Chapter 1</h2>"));
        check_pages(&out, &pages);

        // Plain paragraphs only: a printed contents list is matched.
        let mut body = String::from("<w:p><w:r><w:t>Contents</w:t></w:r></w:p>");
        for k in 1..=4 {
            body += &format!("<w:p><w:r><w:t>Chapter {k}</w:t></w:r></w:p>");
        }
        for k in 1..=4 {
            body += &format!("<w:p><w:r><w:t>Chapter {k}</w:t></w:r></w:p><w:p><w:r><w:t>Text of chapter {k}.</w:t></w:r></w:p>");
        }
        let doc = format!("<w:document {W}><w:body>{body}</w:body></w:document>");
        let data = epub::zip_new(&[("word/document.xml", doc.as_bytes())]).unwrap();
        let out = convert(&data, "2026-12-21T10:00:00Z", false).unwrap();
        let (book, pages) = files(&out);
        let toc: Vec<_> = book.toc.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(toc, ["Chapter 1", "Chapter 2", "Chapter 3", "Chapter 4"]);
        assert_eq!(pages.keys().filter(|k| k.contains("/part")).count(), 5);
        check_pages(&out, &pages);
    }

    pub(crate) fn sample_odt() -> Vec<u8> {
        let ns = "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\"";
        let styles = format!(
            "<office:document-styles {ns}><office:styles><style:default-style style:family=\"paragraph\"><style:paragraph-properties fo:margin-bottom=\"0.1in\"/></style:default-style>\
<style:style style:name=\"Standard\" style:family=\"paragraph\"/>\
<style:style style:name=\"Heading_20_1\" style:display-name=\"Heading 1\" style:family=\"paragraph\" style:default-outline-level=\"1\"><style:text-properties fo:font-weight=\"bold\"/></style:style>\
<style:style style:name=\"Title\" style:family=\"paragraph\"/>\
<text:list-style style:name=\"Numbering_20_123\"><text:list-level-style-number text:level=\"1\"/><text:list-level-style-bullet text:level=\"2\"/></text:list-style>\
</office:styles></office:document-styles>"
        );
        let content = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-content {ns}><office:automatic-styles>\
<style:style style:name=\"P1\" style:family=\"paragraph\" style:parent-style-name=\"Standard\"><style:paragraph-properties fo:text-align=\"center\" fo:text-indent=\"0.5in\"/><style:text-properties fo:font-weight=\"bold\"/></style:style>\
<style:style style:name=\"P2\" style:family=\"paragraph\" style:parent-style-name=\"Standard\"><style:paragraph-properties fo:break-before=\"page\"/></style:style>\
<style:style style:name=\"T1\" style:family=\"text\"><style:text-properties fo:font-style=\"italic\"/></style:style>\
<style:style style:name=\"T2\" style:family=\"text\"><style:text-properties style:text-position=\"super 58%\"/></style:style>\
<style:style style:name=\"T3\" style:family=\"text\"><style:text-properties style:text-underline-style=\"solid\" style:text-line-through-style=\"solid\"/></style:style>\
<style:style style:name=\"T4\" style:family=\"text\"><style:text-properties text:display=\"none\"/></style:style>\
</office:automatic-styles><office:body><office:text><text:tracked-changes><text:changed-region><text:deletion><text:p>GONE</text:p></text:deletion></text:changed-region></text:tracked-changes>\
<text:p text:style-name=\"Title\">Заглавие книги</text:p>\
<text:h text:style-name=\"Heading_20_1\" text:outline-level=\"1\"><text:bookmark text:name=\"start\"/>Первая глава</text:h>\
<text:p text:style-name=\"P1\">Жирный <text:span text:style-name=\"T1\">курсив</text:span> E=mc<text:span text:style-name=\"T2\">2</text:span> <text:span text:style-name=\"T3\">оба</text:span><text:span text:style-name=\"T4\">СКРЫТО</text:span></text:p>\
<text:p>a<text:s text:c=\"3\"/>b<text:tab/>c<text:line-break/>d <text:a xlink:href=\"https://example.org/\">ссылка</text:a> и <text:a xlink:href=\"#start\">наверх</text:a>\
<text:note text:id=\"n1\" text:note-class=\"footnote\"><text:note-citation>1</text:note-citation><text:note-body><text:p>Сноска.</text:p></text:note-body></text:note>.</text:p>\
<text:list text:style-name=\"Numbering_20_123\"><text:list-item><text:p>один</text:p><text:list><text:list-item><text:p>вложенный</text:p></text:list-item></text:list></text:list-item><text:list-item><text:p>два</text:p></text:list-item></text:list>\
<table:table><table:table-column table:number-columns-repeated=\"2\"/><table:table-row><table:table-cell table:number-columns-spanned=\"2\"><text:p>шапка</text:p></table:table-cell><table:covered-table-cell/></table:table-row>\
<table:table-row><table:table-cell><text:p>a1</text:p></table:table-cell><table:table-cell><text:p>b1</text:p></table:table-cell></table:table-row></table:table>\
<text:p>Картинка: <draw:frame draw:name=\"f\"><draw:image xlink:href=\"Pictures/pic.png\"/><svg:title>подпись</svg:title></draw:frame></text:p>\
<text:p><draw:frame><draw:image xlink:href=\"Pictures/pic.wmf\"/></draw:frame>без картинки</text:p>\
<text:h text:outline-level=\"2\">Подраздел</text:h><text:p text:style-name=\"P2\">С новой страницы.</text:p>\
</office:text></office:body></office:document-content>"
        );
        let meta = "<office:document-meta xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\"><office:meta>\
<meta:initial-creator>Иван Петров</meta:initial-creator><dc:creator>someone else</dc:creator><dc:title>Книга</dc:title><dc:language>ru-RU</dc:language>\
<meta:keyword>проза</meta:keyword><meta:keyword>тест</meta:keyword><meta:creation-date>2019-05-06T07:08:09</meta:creation-date></office:meta></office:document-meta>";
        epub::tests::zip(&[
            ("mimetype", b"application/vnd.oasis.opendocument.text"),
            ("content.xml", content.as_bytes()),
            ("styles.xml", styles.as_bytes()),
            ("meta.xml", meta.as_bytes()),
            ("Pictures/pic.png", PNG),
            ("Pictures/pic.wmf", b"\xd7\xcd\xc6\x9a\0\0"),
        ])
    }

    #[test]
    fn converts_an_odt() {
        let data = sample_odt();
        assert_eq!(pack::source_kind(&data, "a.odt"), Some("ODT"));
        let out = convert(&data, "2026-12-21T10:00:00Z", true).unwrap();
        let (book, pages) = files(&out);
        let m = &book.meta;
        assert_eq!(m.title, "Книга");
        assert_eq!(m.authors, ["Иван Петров"]);
        assert_eq!(m.language, "ru-RU");
        assert_eq!(m.subjects, ["проза", "тест"]);
        assert_eq!(m.date, "2019-05-06");
        assert_eq!(describe(&data, true).unwrap(), *m);
        assert!(book.cover.is_none());
        let toc: Vec<_> = book
            .toc
            .iter()
            .map(|t| (t.depth, t.title.as_str()))
            .collect();
        assert_eq!(toc, [(0, "Первая глава"), (1, "Подраздел")]);
        let all: String = bare(&pages.values().cloned().collect::<String>());
        for s in [
            "<h1>Заглавие книги</h1>",
            "<span id=\"start\"></span>Первая глава</h1>",
            "Жирный <em>курсив</em> E=mc<sup>2</sup> <u><s>оба</s></u></p>",
            "a\u{a0}\u{a0} b\u{2003}c<br/>d <a href=\"https://example.org/\">ссылка</a> и <a href=\"part0001.xhtml#start\">наверх</a>",
            "epub:type=\"noteref\">1</a>.</p>",
            "Сноска.",
            "<ol><li>один<ul><li>вложенный</li></ul>\n</li>\n<li>два</li></ol>",
            "<td colspan=\"2\">",
            "Картинка: <img src=\"images/pic.png\" alt=\"подпись\"/>",
            "без картинки",
        ] {
            assert!(all.contains(s), "{s}\n{all}");
        }
        for s in ["GONE", "СКРЫТО", "pic.wmf"] {
            assert!(!all.contains(s), "{s}");
        }
        let css = &pages["OEBPS/style.css"];
        assert!(
            css.contains("text-align:center;text-indent:3em;margin-bottom:0.6em;font-weight:bold;"),
            "{css}"
        );
        assert!(css.contains("page-break-before:always"));
        check_pages(&out, &pages);
    }

    #[test]
    fn helpers() {
        assert_eq!(authors("Толстой, Лев"), ["Лев Толстой"]);
        assert_eq!(authors("Ann Lee, Bob Ray"), ["Ann Lee", "Bob Ray"]);
        assert_eq!(authors("A B, C D, E"), ["A B", "C D", "E"]);
        assert_eq!(authors("Ann & Bob ; Ann"), ["Ann", "Bob"]);
        assert_eq!(safe_id("1 глава/«x»"), "_1_глава__x_");
        assert_eq!(roman(14), "xiv");
        assert_eq!(olen("1.27cm"), Some(28.35 * 1.27 / 12.0));
        assert_eq!(date_of("2020"), "2020");
        assert_eq!(date_of("20"), "");
        assert_eq!(entry_key("Глава 1 ........ 12"), "глава1");
        assert_eq!(guess("Hello мир"), "en");
        assert_eq!(
            field_args("HYPERLINK \\l \"a b\""),
            ["HYPERLINK", "\\l", "a b"]
        );
    }

    #[test]
    fn survives_damage() {
        for data in [sample_docx(), sample_odt()] {
            // Truncated anywhere, every byte flipped somewhere: errors, no
            // panics, and whatever converts is a valid book.
            let step = (data.len() / 300).max(1);
            for n in (0..data.len()).step_by(step) {
                let _ = convert(&data[..n], "2026-12-21T10:00:00Z", false);
                let _ = describe(&data[..n], false);
                let mut bad = data.clone();
                bad[n] ^= 0x5a;
                if let Ok(out) = convert(&bad, "2026-12-21T10:00:00Z", false) {
                    epub::open(&out).unwrap();
                }
            }
        }
        for junk in [&b""[..], b"PK", b"PK\x03\x04garbage", &[0u8; 100]] {
            assert!(convert(junk, "2026-12-21T10:00:00Z", true).is_err());
            assert!(describe(junk, true).is_err());
        }
        // Hostile XML: deep nesting, unclosed and stray tags, bad entities.
        let deep = "<w:tbl><w:tr><w:tc>".repeat(3000) + "<w:p><w:r><w:t>deep</w:t></w:r></w:p>";
        let bad = format!(
            "<w:document {W}><w:body>{deep}</w:body></w:document><w:p><w:r><w:t>&#0;&#xD800;&bogus;\u{1}</w:t></w:r></w:p></w:r>"
        );
        let data = epub::zip_new(&[("word/document.xml", bad.as_bytes())]).unwrap();
        let _ = convert(&data, "2026-12-21T10:00:00Z", false);
        let mut fields = String::new();
        for _ in 0..200 {
            fields += "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText>HYPERLINK \\l \"x\"</w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:hyperlink w:anchor=\"y\"><w:r><w:t>t</w:t></w:r>";
        }
        let doc = format!("<w:document {W}><w:body><w:p>{fields}</w:p><w:p><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p></w:body></w:document>");
        let data = epub::zip_new(&[("word/document.xml", doc.as_bytes())]).unwrap();
        let out = convert(&data, "2026-12-21T10:00:00Z", false).unwrap();
        let (_, pages) = files(&out);
        check_pages(&out, &pages);
    }

    // BOOKSPLICE_OFFICE_LIST: a file with one DOCX or ODT path per line;
    // BOOKSPLICE_OFFICE_OUT: where the EPUBs go. Sources are only read.
    #[test]
    #[ignore]
    fn office_corpus() {
        let (Some(list), Some(out)) = (
            std::env::var_os("BOOKSPLICE_OFFICE_LIST"),
            std::env::var_os("BOOKSPLICE_OFFICE_OUT"),
        ) else {
            return;
        };
        let out = std::path::PathBuf::from(out);
        let mut failed = 0;
        for line in std::fs::read_to_string(list)
            .unwrap()
            .lines()
            .filter(|l| !l.trim().is_empty())
        {
            let data = std::fs::read(line).unwrap();
            let name = std::path::Path::new(line)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_string();
            let t = std::time::Instant::now();
            match convert(&data, "2026-12-21T00:00:00Z", true) {
                Ok(e) => {
                    let ms = t.elapsed().as_millis();
                    let t2 = std::time::Instant::now();
                    let d = describe(&data, true).unwrap();
                    let b = epub::open(&e).unwrap();
                    assert_eq!(d, b.meta, "{name}");
                    eprintln!(
                        "{name:12} ok {ms:>5} ms (describe {:>3} ms) {:>6} KB -> {:>6} KB pages {:>3} toc {:>3} cover {} | {} — {} [{}]",
                        t2.elapsed().as_millis(),
                        data.len() / 1024,
                        e.len() / 1024,
                        b.chapters,
                        b.toc.len(),
                        b.cover.is_some(),
                        b.meta.authors.join(", "),
                        b.meta.title,
                        b.meta.language
                    );
                    std::fs::write(out.join(format!("{name}.epub")), e).unwrap();
                }
                Err(e) => {
                    failed += 1;
                    eprintln!("{name} FAILED {}", e.message(true));
                }
            }
        }
        assert_eq!(failed, 0);
    }
}
