// RTF to EPUB 3, without dependencies, shared by the desktop app and the web
// app (web/epub.rs). A tokenizer walks the groups and control words, keeps
// the text with its bold, italic and alignment, decodes the code pages and
// \u escapes, and turns styles or big bold lines into headings, fields into
// links, footnotes into notes, PNG and JPEG pictures into images and table
// rows into tables. The pages are cut by the TXT converter's assembly.
use crate::epub::{self, Error, Meta};
use crate::html;
use crate::pack;
use crate::txt::{self, Block, Book};
use std::collections::HashMap;
use std::fmt::Write as _;

fn broken(ru: bool, en: &str, ruf: &str) -> Error {
    Error::Broken(if ru { ruf.into() } else { en.into() })
}

const B: u8 = 1;
const I: u8 = 2;
const U: u8 = 4;
const S: u8 = 8;
const SUP: u8 = 16;
const SUB: u8 = 32;

const MAX_DEPTH: usize = 400;

#[derive(Clone, Copy, PartialEq)]
enum Dest {
    Text,
    Fonts,
    Styles,
    Info,
    /// title, author, subject, keywords, doccomm, creatim
    Meta(u8),
    Pict,
    FldInst,
    Bookmark,
    ListText,
}

#[derive(Clone, Copy)]
struct St {
    dest: Dest,
    uc: u32,
    font: i32,
    fmt: u8,
    hidden: bool,
    fs: u16,
    link: u32,
    align: u8,
    outline: u8,
    style: i32,
    intbl: bool,
}

#[derive(Clone)]
enum Run {
    T(String, u8, u16, u32),
    Img(String),
    Note(usize),
    Anchor(usize),
    Br,
}

struct Para {
    runs: Vec<Run>,
    align: u8,
    outline: u8,
    style: i32,
    gap: usize,
    page: bool,
    table: Option<Vec<Vec<Vec<Run>>>>,
}

#[derive(Default)]
struct Target {
    paras: Vec<Para>,
    runs: Vec<Run>,
    rows: Vec<Vec<Vec<Run>>>,
    row: Vec<Vec<Run>>,
    gap: usize,
    page: bool,
    /// The group depth that opened this target (footnotes).
    depth: usize,
    note: usize,
}

struct Field {
    depth: usize,
    inst: String,
}

struct Pict {
    depth: usize,
    kind: u8, // 0 unknown, 1 png, 2 jpeg, 3 something we skip
    nibble: Option<u8>,
    bytes: Vec<u8>,
}

enum Link {
    Url(String),
    Anchor(String),
}

struct Parser<'a> {
    d: &'a [u8],
    stack: Vec<St>,
    st: St,
    ansicpg: u32,
    deff: i32,
    fonts: HashMap<i32, u32>,
    font_def: i32,
    styles: HashMap<i32, (String, u8)>,
    style_def: Option<i32>,
    pend: Vec<u8>,
    high: Option<u16>,
    skip: u32,
    star: bool,
    info: [String; 5],
    date: [i32; 3],
    targets: Vec<Target>,
    notes: Vec<Option<Vec<Para>>>,
    fields: Vec<Field>,
    links: Vec<Link>,
    pict: Option<Pict>,
    images: Vec<(String, Vec<u8>, &'static str)>,
    bookmark: Option<(usize, String)>,
    bookmarks: HashMap<String, usize>,
    listtext: Option<(usize, String)>,
}

fn decode_cp(b: &[u8], cp: u32) -> String {
    match cp {
        1251 => crate::fb2::cp1251(b),
        65001 => String::from_utf8_lossy(b).into_owned(),
        866 => txt::single_byte(b, &txt::CP866),
        20866 => txt::single_byte(b, &txt::KOI8R),
        _ => html::cp1252(b),
    }
}
fn charset_cp(cs: i32) -> u32 {
    match cs {
        204 => 1251,
        161 => 1253,
        162 => 1254,
        177 => 1255,
        178 => 1256,
        186 => 1257,
        238 => 1250,
        _ => 0,
    }
}

const SKIP: &[&str] = &[
    "colortbl",
    "listtable",
    "listoverridetable",
    "rsidtbl",
    "generator",
    "xmlnstbl",
    "header",
    "headerl",
    "headerr",
    "headerf",
    "footer",
    "footerl",
    "footerr",
    "footerf",
    "pnseclvl",
    "filetbl",
    "revtbl",
    "objdata",
    "objclass",
    "objname",
    "objalias",
    "themedata",
    "colorschememapping",
    "latentstyles",
    "datastore",
    "pgdsctbl",
    "docvar",
    "private",
    "ftnsep",
    "ftnsepc",
    "ftncn",
    "aftnsep",
    "aftnsepc",
    "aftncn",
    "annotation",
    "atnid",
    "atnauthor",
    "atndate",
    "atnref",
    "xe",
    "tc",
    "tcn",
    "txe",
    "nonshppict",
    "pn",
    "pntext",
    "pntxta",
    "pntxtb",
    "bkmkend",
    "comment",
    "operator",
    "company",
    "manager",
    "category",
    "revtim",
    "printim",
    "buptim",
    "hlinkbase",
    "userprops",
    "template",
    "shpinst",
    "picprop",
    "blipuid",
    "mmathPr",
    "wgrffmtfilter",
    "defchp",
    "defpap",
    "fchars",
    "lchars",
    "protusertbl",
    "listpicture",
    "falt",
    "panose",
    "fname",
    "expandedcolortbl",
    "fldtype",
    "datafield",
    "formfield",
    "ud",
    "pgptbl",
    "oldcprops",
    "oldpprops",
    "oldsprops",
    "oldtprops",
    "mhtmltag",
    "htmltag",
];

impl<'a> Parser<'a> {
    fn new(d: &'a [u8]) -> Self {
        let st = St {
            dest: Dest::Text,
            uc: 1,
            font: -1,
            fmt: 0,
            hidden: false,
            fs: 24,
            link: 0,
            align: 0,
            outline: 0,
            style: -1,
            intbl: false,
        };
        Parser {
            d,
            stack: vec![],
            st,
            ansicpg: 1252,
            deff: -1,
            fonts: HashMap::new(),
            font_def: -1,
            styles: HashMap::new(),
            style_def: None,
            pend: vec![],
            high: None,
            skip: 0,
            star: false,
            info: Default::default(),
            date: [0; 3],
            targets: vec![Target::default()],
            notes: vec![],
            fields: vec![],
            links: vec![],
            pict: None,
            images: vec![],
            bookmark: None,
            bookmarks: HashMap::new(),
            listtext: None,
        }
    }

    fn cp(&self) -> u32 {
        let f = if self.st.font >= 0 {
            self.st.font
        } else {
            self.deff
        };
        match self.fonts.get(&f) {
            Some(&cp) if cp != 0 => cp,
            _ => self.ansicpg,
        }
    }

    fn target(&mut self) -> &mut Target {
        if self.targets.is_empty() {
            self.targets.push(Target::default());
        }
        let n = self.targets.len();
        &mut self.targets[n - 1]
    }

    fn flush(&mut self) {
        if self.pend.is_empty() {
            return;
        }
        let b = std::mem::take(&mut self.pend);
        let s = decode_cp(&b, self.cp());
        self.deliver(&s);
    }

    fn deliver(&mut self, s: &str) {
        // Only characters XML allows.
        let bad = |c: char| {
            (c < ' ' && c != '\t') || matches!(c, '\u{fffe}' | '\u{ffff}' | '\u{7f}'..='\u{9f}')
        };
        let owned;
        let s = if s.chars().any(bad) {
            owned = s.chars().filter(|&c| !bad(c)).collect::<String>();
            owned.as_str()
        } else {
            s
        };
        if s.is_empty() {
            return;
        }
        match self.st.dest {
            Dest::Text => {
                if self.st.hidden {
                    return;
                }
                let (fmt, fs, link) = (self.st.fmt, self.st.fs, self.st.link);
                let t = self.target();
                if let Some(Run::T(prev, f, z, l)) = t.runs.last_mut() {
                    if *f == fmt && *z == fs && *l == link {
                        prev.push_str(s);
                        return;
                    }
                }
                t.runs.push(Run::T(s.to_string(), fmt, fs, link));
            }
            Dest::Meta(k) => {
                if let Some(x) = self.info.get_mut(k as usize) {
                    if x.len() < 10_000 {
                        x.push_str(s);
                    }
                }
            }
            Dest::FldInst => {
                if let Some(f) = self.fields.last_mut() {
                    if f.inst.len() < 10_000 {
                        f.inst.push_str(s);
                    }
                }
            }
            Dest::Bookmark => {
                if let Some((_, b)) = self.bookmark.as_mut() {
                    if b.len() < 1000 {
                        b.push_str(s);
                    }
                }
            }
            Dest::ListText => {
                if let Some((_, b)) = self.listtext.as_mut() {
                    if b.len() < 100 {
                        b.push_str(s);
                    }
                }
            }
            Dest::Styles => {
                if let Some(k) = self.style_def {
                    let e = self.styles.entry(k).or_insert((String::new(), 0));
                    if e.0.len() < 200 {
                        e.0.push_str(s);
                    }
                }
            }
            Dest::Fonts | Dest::Info | Dest::Pict => {}
        }
    }

    fn text_byte(&mut self, b: u8) {
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        if self.st.dest == Dest::Pict {
            self.hex(b);
            return;
        }
        self.pend.push(b);
    }
    fn hex(&mut self, b: u8) {
        let v = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => return,
        };
        if let Some(p) = self.pict.as_mut() {
            match p.nibble.take() {
                Some(h) => p.bytes.push(h << 4 | v),
                None => p.nibble = Some(v),
            }
        }
    }
    fn char(&mut self, c: char) {
        self.flush();
        let mut buf = [0u8; 4];
        let s = c.encode_utf8(&mut buf);
        self.deliver(s);
    }

    fn open(&mut self) {
        self.flush();
        self.skip = 0;
        self.stack.push(self.st);
        if self.st.dest == Dest::Styles {
            self.style_def = Some(0);
        }
        if self.st.dest == Dest::Fonts {
            self.font_def = -1;
        }
    }

    fn close(&mut self) {
        self.flush();
        self.skip = 0;
        let depth = self.stack.len();
        if depth == 0 {
            return;
        }
        // Whatever this group started ends with it.
        if self.pict.as_ref().is_some_and(|p| p.depth == depth) {
            self.finish_pict();
        }
        if self.bookmark.as_ref().is_some_and(|b| b.0 == depth) {
            if let Some((_, name)) = self.bookmark.take() {
                let name = name.trim().to_string();
                if !name.is_empty() {
                    let n = self.bookmarks.len();
                    let k = *self.bookmarks.entry(name).or_insert(n);
                    self.target().runs.push(Run::Anchor(k));
                }
            }
        }
        if self.listtext.as_ref().is_some_and(|b| b.0 == depth) {
            if let Some((_, t)) = self.listtext.take() {
                let t = t.trim();
                let mark = if t.chars().any(char::is_alphanumeric) {
                    format!("{t} ")
                } else {
                    "• ".to_string()
                };
                if let Some(prev) = self.stack.last().copied() {
                    let saved = self.st;
                    self.st = prev;
                    self.st.dest = Dest::Text;
                    self.deliver(&mark);
                    self.st = saved;
                }
            }
        }
        if self.fields.last().is_some_and(|f| f.depth == depth) {
            self.fields.pop();
        }
        if self.targets.len() > 1 && self.targets.last().is_some_and(|t| t.depth == depth) {
            self.finish_note();
        }
        if let Some(st) = self.stack.pop() {
            self.st = st;
        }
    }

    fn finish_note(&mut self) {
        self.end_par(true);
        self.flush_table();
        if let Some(t) = self.targets.pop() {
            if let Some(slot) = self.notes.get_mut(t.note) {
                *slot = Some(t.paras);
            }
        }
    }

    fn finish_pict(&mut self) {
        let Some(p) = self.pict.take() else { return };
        if p.kind == 3 || self.images.len() >= 5000 {
            return;
        }
        if let Some((media, ext)) = crate::mobi::sniff(&p.bytes) {
            let path = format!("images/img{:04}.{ext}", self.images.len() + 1);
            self.images.push((path.clone(), p.bytes, media));
            self.target().runs.push(Run::Img(path));
        }
    }

    fn flush_table(&mut self) {
        let t = self.target();
        if !t.row.is_empty() {
            let row = std::mem::take(&mut t.row);
            t.rows.push(row);
        }
        if t.rows.is_empty() {
            return;
        }
        let rows = std::mem::take(&mut t.rows);
        let gap = std::mem::take(&mut t.gap);
        t.paras.push(Para {
            runs: vec![],
            align: 0,
            outline: 0,
            style: -1,
            gap,
            page: false,
            table: Some(rows),
        });
    }

    /// The end of a paragraph; `any` ends one even inside a table cell.
    fn end_par(&mut self, any: bool) {
        let st = self.st;
        if st.intbl && !any {
            self.target().runs.push(Run::Br);
            return;
        }
        if !self.target().rows.is_empty() || !self.target().row.is_empty() {
            self.flush_table();
        }
        let t = self.target();
        let visible = t.runs.iter().any(|r| match r {
            Run::T(s, ..) => !s.trim().is_empty(),
            Run::Img(_) | Run::Note(_) => true,
            Run::Anchor(_) | Run::Br => false,
        });
        if !visible {
            // Keep the anchors for the next paragraph.
            t.runs.retain(|r| matches!(r, Run::Anchor(_)));
            t.gap += 1;
            return;
        }
        let runs = std::mem::take(&mut t.runs);
        let gap = std::mem::take(&mut t.gap);
        let page = std::mem::take(&mut t.page);
        t.paras.push(Para {
            runs,
            align: st.align,
            outline: st.outline,
            style: st.style,
            gap,
            page,
            table: None,
        });
    }

    fn cell(&mut self) {
        let t = self.target();
        let mut runs = std::mem::take(&mut t.runs);
        while matches!(runs.last(), Some(Run::Br)) {
            runs.pop();
        }
        t.row.push(runs);
    }

    fn skip_group(&mut self, i: &mut usize) {
        self.skip_raw(i);
        // The group was opened with its state pushed: drop it.
        if let Some(st) = self.stack.pop() {
            self.st = st;
        }
        self.skip = 0;
    }

    /// Past the end of the group the position is in.
    fn skip_raw(&self, i: &mut usize) {
        let d = self.d;
        let mut depth = 1usize;
        while *i < d.len() {
            match d[*i] {
                b'\\' => {
                    if d[*i..].starts_with(b"\\bin") {
                        let mut j = *i + 4;
                        let mut n: usize = 0;
                        while j < d.len() && d[j].is_ascii_digit() && j < *i + 14 {
                            n = n.saturating_mul(10).saturating_add((d[j] - b'0') as usize);
                            j += 1;
                        }
                        if j < d.len() && d[j] == b' ' {
                            j += 1;
                        }
                        *i = j.saturating_add(n).min(d.len());
                        continue;
                    }
                    *i += 2;
                }
                b'{' => {
                    depth += 1;
                    *i += 1;
                }
                b'}' => {
                    depth -= 1;
                    *i += 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => *i += 1,
            }
        }
    }

    fn word(&mut self, w: &[u8], p: Option<i32>, i: &mut usize) {
        let star = std::mem::take(&mut self.star);
        let Ok(w) = std::str::from_utf8(w) else {
            return;
        };
        if w == "u" {
            self.unicode(p.unwrap_or(0));
            return;
        }
        self.flush();
        if w == "bin" {
            let n = p.unwrap_or(0).max(0) as usize;
            let end = i.saturating_add(n).min(self.d.len());
            if self.st.dest == Dest::Pict {
                let bytes = &self.d[*i..end];
                if let Some(pc) = self.pict.as_mut() {
                    pc.bytes.extend_from_slice(bytes);
                }
            }
            *i = end;
            return;
        }
        let on = p != Some(0);
        let dest = self.st.dest;
        let depth = self.stack.len();
        match w {
            "fonttbl" => self.st.dest = Dest::Fonts,
            "stylesheet" => self.st.dest = Dest::Styles,
            "info" => self.st.dest = Dest::Info,
            "title" | "author" | "subject" | "keywords" | "doccomm" | "creatim"
                if dest == Dest::Info =>
            {
                let k = [
                    "title", "author", "subject", "keywords", "doccomm", "creatim",
                ]
                .iter()
                .position(|x| *x == w)
                .unwrap_or(0);
                self.st.dest = Dest::Meta(k as u8);
            }
            "yr" | "mo" | "dy" if dest == Dest::Meta(5) => {
                let k = match w {
                    "yr" => 0,
                    "mo" => 1,
                    _ => 2,
                };
                self.date[k] = p.unwrap_or(0);
            }
            _ if dest == Dest::Info && w != "upr" => {
                if SKIP.contains(&w) || star {
                    self.skip_group(i);
                }
            }
            "f" if dest == Dest::Fonts => self.font_def = p.unwrap_or(-1),
            "fcharset" if dest == Dest::Fonts => {
                let cp = charset_cp(p.unwrap_or(0));
                if cp != 0 {
                    self.fonts.insert(self.font_def, cp);
                }
            }
            "cpg" if dest == Dest::Fonts => {
                self.fonts
                    .insert(self.font_def, p.unwrap_or(0).max(0) as u32);
            }
            "s" if dest == Dest::Styles => self.style_def = p,
            "cs" | "ds" | "ts" | "tsrowd" if dest == Dest::Styles => self.style_def = None,
            "outlinelevel" if dest == Dest::Styles => {
                if let (Some(k), Some(l @ 0..=8)) = (self.style_def, p) {
                    self.styles.entry(k).or_insert((String::new(), 0)).1 = l as u8 + 1;
                }
            }
            _ if matches!(dest, Dest::Fonts | Dest::Styles) => {
                if star || SKIP.contains(&w) {
                    self.skip_group(i);
                }
            }
            "pict" => {
                self.st.dest = Dest::Pict;
                self.pict = Some(Pict {
                    depth,
                    kind: 0,
                    nibble: None,
                    bytes: vec![],
                });
            }
            "pngblip" | "jpegblip" if dest == Dest::Pict => {
                if let Some(pc) = self.pict.as_mut() {
                    pc.kind = if w == "pngblip" { 1 } else { 2 };
                }
            }
            "emfblip" | "wmetafile" | "macpict" | "pmmetafile" | "dibitmap" | "wbitmap"
                if dest == Dest::Pict =>
            {
                if let Some(pc) = self.pict.as_mut() {
                    pc.kind = 3;
                }
            }
            _ if dest == Dest::Pict => {
                if star {
                    self.skip_group(i);
                }
            }
            "fldinst" => self.st.dest = Dest::FldInst,
            _ if dest == Dest::FldInst => {
                if star || SKIP.contains(&w) {
                    self.skip_group(i);
                }
            }
            _ if matches!(dest, Dest::Meta(_) | Dest::Bookmark | Dest::ListText) => {
                if star || SKIP.contains(&w) {
                    self.skip_group(i);
                } else {
                    self.control(w, p, on);
                }
            }
            "field" => self.fields.push(Field {
                depth,
                inst: String::new(),
            }),
            "fldrslt" => {
                let inst = self
                    .fields
                    .last()
                    .map(|f| f.inst.clone())
                    .unwrap_or_default();
                if let Some(l) = hyperlink(&inst) {
                    self.links.push(l);
                    self.st.link = self.links.len() as u32;
                }
            }
            "footnote" => {
                let k = self.notes.len();
                self.notes.push(None);
                self.target().runs.push(Run::Note(k));
                self.targets.push(Target {
                    depth,
                    note: k,
                    ..Target::default()
                });
                self.st.fmt = 0;
                self.st.link = 0;
                self.st.intbl = false;
            }
            "bkmkstart" => {
                self.st.dest = Dest::Bookmark;
                self.bookmark = Some((depth, String::new()));
            }
            "listtext" => {
                self.st.dest = Dest::ListText;
                self.listtext = Some((depth, String::new()));
            }
            "shppict" | "shprslt" | "result" | "object" | "shp" | "shptxt" | "upr" => {}
            _ if SKIP.contains(&w) => self.skip_group(i),
            _ if star => {
                // An unknown destination that may be ignored.
                self.skip_group(i)
            }
            _ => self.control(w, p, on),
        }
    }

    fn control(&mut self, w: &str, p: Option<i32>, on: bool) {
        let set = |fmt: &mut u8, bit: u8, on: bool| {
            if on {
                *fmt |= bit
            } else {
                *fmt &= !bit
            }
        };
        match w {
            "ansicpg" => {
                if let Some(cp) = p.filter(|&x| x > 0) {
                    self.ansicpg = cp as u32;
                }
            }
            "ansi" => self.ansicpg = 1252,
            "mac" => self.ansicpg = 10000,
            "pc" => self.ansicpg = 437,
            "pca" => self.ansicpg = 850,
            "deff" => self.deff = p.unwrap_or(-1),
            "uc" => self.st.uc = p.unwrap_or(1).clamp(0, 10) as u32,
            "par" => self.end_par(false),
            "sect" | "page" | "pagebb" => {
                if w != "pagebb" {
                    self.end_par(false);
                }
                self.target().page = true;
            }
            "line" | "softline" | "lbr" => self.target().runs.push(Run::Br),
            "cell" => self.cell(),
            "row" => {
                let t = self.target();
                if !t.runs.is_empty() {
                    let runs = std::mem::take(&mut t.runs);
                    if runs.iter().any(|r| !matches!(r, Run::Br)) {
                        t.row.push(runs);
                    }
                }
                let row = std::mem::take(&mut t.row);
                if !row.is_empty() {
                    t.rows.push(row);
                }
            }
            "nestcell" => self.char(' '),
            "nestrow" => self.target().runs.push(Run::Br),
            "tab" => self.char(' '),
            "emdash" => self.char('—'),
            "endash" => self.char('–'),
            "bullet" => self.char('•'),
            "lquote" => self.char('‘'),
            "rquote" => self.char('’'),
            "ldblquote" => self.char('“'),
            "rdblquote" => self.char('”'),
            "emspace" => self.char('\u{2003}'),
            "enspace" => self.char('\u{2002}'),
            "qmspace" => self.char('\u{2005}'),
            "zwj" => self.char('\u{200d}'),
            "zwnj" => self.char('\u{200c}'),
            "plain" => {
                self.st.fmt = 0;
                self.st.fs = 24;
                self.st.hidden = false;
                self.st.font = -1;
            }
            "b" => set(&mut self.st.fmt, B, on),
            "i" => set(&mut self.st.fmt, I, on),
            "ul" | "uld" | "uldb" | "uldash" | "uldashd" | "uldashdd" | "ulth" | "ulw"
            | "ulwave" | "ulhwave" | "ululdbwave" | "ulthd" | "ulthdash" | "ulldash" => {
                set(&mut self.st.fmt, U, on)
            }
            "ulnone" => set(&mut self.st.fmt, U, false),
            "strike" | "striked" => set(&mut self.st.fmt, S, on),
            "super" => {
                self.st.fmt = (self.st.fmt & !SUB) | SUP;
            }
            "sub" => {
                self.st.fmt = (self.st.fmt & !SUP) | SUB;
            }
            "nosupersub" => self.st.fmt &= !(SUP | SUB),
            "up" => set(&mut self.st.fmt, SUP, p.unwrap_or(6) > 0),
            "dn" => set(&mut self.st.fmt, SUB, p.unwrap_or(6) > 0),
            "v" => self.st.hidden = on,
            "fs" => self.st.fs = p.unwrap_or(24).clamp(1, 2000) as u16,
            "f" => self.st.font = p.unwrap_or(-1),
            "pard" => {
                self.st.align = 0;
                self.st.outline = 0;
                self.st.style = -1;
                self.st.intbl = false;
            }
            "s" => self.st.style = p.unwrap_or(-1),
            "outlinelevel" => {
                self.st.outline = match p {
                    Some(l @ 0..=8) => l as u8 + 1,
                    _ => 0,
                }
            }
            "qc" => self.st.align = 1,
            "qr" => self.st.align = 2,
            "ql" | "qj" | "qd" => self.st.align = 0,
            "intbl" => self.st.intbl = true,
            "itap" => self.st.intbl = p.unwrap_or(1) > 0,
            _ => {}
        }
    }

    fn unicode(&mut self, n: i32) {
        let v = if n < 0 { n + 65536 } else { n } as u32;
        self.flush();
        let c = match v {
            0xd800..=0xdbff => {
                self.high = Some(v as u16);
                None
            }
            0xdc00..=0xdfff => self
                .high
                .take()
                .and_then(|h| char::from_u32(0x10000 + ((h as u32 - 0xd800) << 10) + (v - 0xdc00))),
            _ => char::from_u32(v),
        };
        if let Some(c) = c {
            if self.st.dest != Dest::Pict {
                self.char(c);
            }
        }
        self.skip = self.st.uc;
    }

    fn run(&mut self) {
        let d = self.d;
        let mut i = 0;
        while i < d.len() {
            let c = d[i];
            match c {
                b'{' => {
                    i += 1;
                    if self.stack.len() >= MAX_DEPTH {
                        self.flush();
                        self.skip_raw(&mut i);
                    } else {
                        self.open();
                    }
                }
                b'}' => {
                    i += 1;
                    self.close();
                }
                b'\\' => {
                    let Some(&n) = d.get(i + 1) else { break };
                    if n.is_ascii_alphabetic() {
                        let start = i + 1;
                        let mut j = start;
                        while j < d.len() && d[j].is_ascii_alphabetic() && j - start < 32 {
                            j += 1;
                        }
                        let word = &d[start..j];
                        let mut neg = false;
                        if j + 1 < d.len() && d[j] == b'-' && d[j + 1].is_ascii_digit() {
                            neg = true;
                            j += 1;
                        }
                        let ps = j;
                        let mut v: i64 = 0;
                        while j < d.len() && d[j].is_ascii_digit() && j - ps < 10 {
                            v = v * 10 + (d[j] - b'0') as i64;
                            j += 1;
                        }
                        let p = (j > ps).then(|| {
                            let v = if neg { -v } else { v };
                            v.clamp(i32::MIN as i64, i32::MAX as i64) as i32
                        });
                        if j < d.len() && d[j] == b' ' {
                            j += 1;
                        }
                        i = j;
                        if self.skip > 0 && word != b"bin" {
                            // A control word in place of skipped characters.
                            self.skip -= 1;
                            continue;
                        }
                        self.word(word, p, &mut i);
                    } else {
                        i += 2;
                        match n {
                            b'\'' => {
                                let h = |b: u8| (b as char).to_digit(16);
                                let pair = (
                                    d.get(i).and_then(|&b| h(b)),
                                    d.get(i + 1).and_then(|&b| h(b)),
                                );
                                if let (Some(a), Some(b)) = pair {
                                    i += 2;
                                    if self.st.dest == Dest::Pict {
                                        continue;
                                    }
                                    self.text_byte((a * 16 + b) as u8);
                                }
                            }
                            b'\\' | b'{' | b'}' => self.text_byte(n),
                            b'~' => self.char('\u{a0}'),
                            b'_' => self.char('\u{2011}'),
                            b'-' => {}
                            b'*' => self.star = true,
                            b'\n' | b'\r' => {
                                self.flush();
                                self.end_par(false)
                            }
                            b'\t' => self.char(' '),
                            _ => {}
                        }
                    }
                }
                b'\r' | b'\n' => i += 1,
                b'\t' => {
                    i += 1;
                    self.text_byte(b' ');
                }
                0 => i += 1,
                _ => {
                    i += 1;
                    self.text_byte(c);
                }
            }
        }
        self.flush();
        // A cut file: close what is open.
        self.pict = None;
        while self.targets.len() > 1 {
            self.finish_note();
        }
        self.st.intbl = false;
        self.end_par(true);
        self.flush_table();
    }
}

/// The target of a HYPERLINK field.
fn hyperlink(inst: &str) -> Option<Link> {
    let s = inst.trim_start();
    let rest = s
        .strip_prefix("HYPERLINK")
        .or_else(|| s.strip_prefix("hyperlink"))?;
    // Words and quoted strings.
    let mut words: Vec<String> = vec![];
    let mut cs = rest.chars().peekable();
    while let Some(&c) = cs.peek() {
        if c.is_whitespace() {
            cs.next();
        } else if c == '"' {
            cs.next();
            let mut w = String::new();
            for c in cs.by_ref() {
                if c == '"' {
                    break;
                }
                w.push(c);
            }
            words.push(w);
        } else {
            let mut w = String::new();
            while let Some(&c) = cs.peek() {
                if c.is_whitespace() {
                    break;
                }
                w.push(c);
                cs.next();
            }
            words.push(w);
        }
    }
    let mut url = None;
    let mut anchor = None;
    let mut k = 0;
    while k < words.len() {
        match words[k].as_str() {
            "\\l" => {
                anchor = words.get(k + 1).cloned();
                k += 2;
            }
            "\\o" | "\\t" => k += 2,
            w if w.starts_with('\\') => k += 1,
            w => {
                if url.is_none() {
                    url = Some(w.to_string());
                }
                k += 1;
            }
        }
    }
    if let Some(a) = anchor {
        return Some(Link::Anchor(a));
    }
    let url = url?.replace("\\\\", "\\");
    let lower = url.to_ascii_lowercase();
    if ["http://", "https://", "mailto:", "ftp://"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        Some(Link::Url(url))
    } else {
        None
    }
}

// ---------------------------------------------------------------- output

struct Out<'a> {
    links: &'a [Link],
    bookmarks: &'a HashMap<String, usize>,
    placed: std::collections::HashSet<usize>,
}

impl Out<'_> {
    fn href(&self, link: u32) -> Option<String> {
        match self.links.get((link as usize).checked_sub(1)?)? {
            Link::Url(u) => Some(epub::escape(u)),
            Link::Anchor(a) => self
                .bookmarks
                .get(a)
                .map(|k| txt::target(&format!("bm{k}"))),
        }
    }
    fn runs(&mut self, runs: &[Run]) -> String {
        // Trim the ends: whitespace and line breaks.
        let last = runs.iter().rposition(|r| match r {
            Run::T(s, ..) => !s.trim().is_empty(),
            Run::Img(_) | Run::Note(_) => true,
            Run::Anchor(_) | Run::Br => false,
        });
        let mut at_start = true;
        let mut out = String::new();
        for (k, r) in runs.iter().enumerate() {
            let tail = last.is_none_or(|l| k > l);
            match r {
                Run::T(s, fmt, _, link) => {
                    let mut s: &str = s;
                    if at_start {
                        s = s.trim_start();
                    }
                    if Some(k) == last {
                        s = s.trim_end();
                    }
                    if s.is_empty() || tail {
                        continue;
                    }
                    at_start = false;
                    let href = if *link > 0 { self.href(*link) } else { None };
                    let tags: Vec<&str> = [
                        (B, "b"),
                        (I, "i"),
                        (U, "u"),
                        (S, "s"),
                        (SUP, "sup"),
                        (SUB, "sub"),
                    ]
                    .iter()
                    .filter(|(bit, _)| fmt & bit != 0)
                    .map(|(_, t)| *t)
                    .collect();
                    if let Some(h) = &href {
                        let _ = write!(out, "<a href=\"{h}\">");
                    }
                    for t in &tags {
                        let _ = write!(out, "<{t}>");
                    }
                    out.push_str(&html::escape(s));
                    for t in tags.iter().rev() {
                        let _ = write!(out, "</{t}>");
                    }
                    if href.is_some() {
                        out.push_str("</a>");
                    }
                }
                Run::Img(p) => {
                    at_start = false;
                    let _ = write!(out, "<img src=\"{}\" alt=\"\"/>", epub::escape(p));
                }
                Run::Note(k) => {
                    at_start = false;
                    let n = k + 1;
                    let _ = write!(
                        out,
                        "<a class=\"note\" id=\"r{n}\" href=\"{}\">{n}</a>",
                        txt::target(&format!("n{n}"))
                    );
                }
                Run::Anchor(k) => {
                    if self.placed.insert(*k) {
                        let _ = write!(out, "<span id=\"bm{k}\"></span>");
                    }
                }
                Run::Br => {
                    if !at_start && !tail {
                        out.push_str("<br/>")
                    }
                }
            }
        }
        out
    }
    fn table(&mut self, rows: &[Vec<Vec<Run>>]) -> String {
        let mut s = String::from("<table>\n");
        for row in rows {
            s.push_str("<tr>");
            for cell in row {
                let _ = write!(s, "<td>{}</td>", self.runs(cell));
            }
            s.push_str("</tr>\n");
        }
        s.push_str("</table>");
        s
    }
}

fn plain_of(runs: &[Run]) -> String {
    let mut s = String::new();
    for r in runs {
        match r {
            Run::T(t, ..) => s.push_str(t),
            Run::Br => s.push(' '),
            _ => {}
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn heading_style(name: &str) -> Option<u8> {
    let l = name.trim().trim_end_matches(';').trim().to_lowercase();
    let level = l
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit() || c.is_whitespace())
        .filter(char::is_ascii_digit)
        .collect::<String>()
        .chars()
        .rev()
        .collect::<String>()
        .parse::<u8>()
        .unwrap_or(1);
    if [
        "heading",
        "заголовок",
        "überschrift",
        "titre",
        "título",
        "titolo",
    ]
    .iter()
    .any(|w| l.starts_with(w))
    {
        Some(level.clamp(1, 6))
    } else if l == "title" || l == "название" || l == "заглавие" {
        Some(1)
    } else {
        None
    }
}

struct Parsed {
    meta: Meta,
    lang: String,
    blocks: Vec<Block>,
    notes: Vec<String>,
    files: Vec<pack::Item>,
    cover: Option<String>,
}

fn parse(d: &[u8], ru: bool) -> Result<Parsed, Error> {
    let start = d.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(0);
    if !d[start..].starts_with(b"{\\rtf") {
        return Err(broken(ru, "this is not an RTF file", "это не файл RTF"));
    }
    let mut p = Parser::new(&d[start..]);
    p.run();
    let Parser {
        targets,
        notes,
        links,
        images,
        bookmarks,
        styles,
        info,
        date,
        ..
    } = p;
    let paras = targets
        .into_iter()
        .next()
        .map(|t| t.paras)
        .unwrap_or_default();
    let mut out = Out {
        links: &links,
        bookmarks: &bookmarks,
        placed: Default::default(),
    };

    // Headings: outline levels and heading styles first; else big or bold
    // short lines set apart, or lines like "Chapter 1".
    let n = paras.len();
    let plains: Vec<String> = paras
        .iter()
        .map(|p| {
            p.table
                .as_ref()
                .map_or_else(|| plain_of(&p.runs), |_| String::new())
        })
        .collect();
    let mut sizes: HashMap<u16, usize> = HashMap::new();
    for p in &paras {
        for r in &p.runs {
            if let Run::T(s, _, fs, _) = r {
                *sizes.entry(*fs).or_default() += s.len();
            }
        }
    }
    let body_fs = sizes.iter().max_by_key(|(_, &v)| v).map_or(24, |(&k, _)| k);
    let mut rank = vec![0u8; n];
    let mut strong = vec![false; n];
    let mut number = vec![false; n];
    let mut styled = vec![0u8; n];
    for (k, p) in paras.iter().enumerate() {
        let s = &plains[k];
        if p.table.is_some() || s.is_empty() || txt::scene_break(s) {
            continue;
        }
        let words = s.split_whitespace().count();
        let short = s.chars().count() <= 150 && words <= 20;
        let level = if p.outline > 0 {
            p.outline
        } else {
            styles
                .get(&p.style)
                .and_then(|(name, ol)| {
                    if *ol > 0 {
                        Some(*ol)
                    } else {
                        heading_style(name)
                    }
                })
                .unwrap_or(0)
        };
        if level > 0 && short {
            styled[k] = level.min(6);
            rank[k] = 2;
            strong[k] = true;
            continue;
        }
        if !short {
            continue;
        }
        if let Some(r) = txt::heading_pattern(s) {
            rank[k] = r;
            strong[k] = !txt::number_heading(s);
            number[k] = !strong[k];
            continue;
        }
        let texts: Vec<(&String, u8, u16)> = p
            .runs
            .iter()
            .filter_map(|r| match r {
                Run::T(t, f, z, _) if !t.trim().is_empty() => Some((t, *f, *z)),
                _ => None,
            })
            .collect();
        let bold = !texts.is_empty() && texts.iter().all(|(_, f, _)| f & B != 0);
        let big = texts.iter().map(|(_, _, z)| *z).min().unwrap_or(0) as usize * 4
            >= body_fs as usize * 5;
        let apart = p.align == 1 || p.page || p.gap > 0 || big;
        let first = s.chars().next().unwrap_or(' ');
        if (bold || big)
            && apart
            && s.chars().count() <= 100
            && words <= 14
            && !s.ends_with([',', ';', ':'])
            && !first.is_lowercase()
            && !matches!(first, '-' | '–' | '—')
        {
            rank[k] = 2;
        }
    }
    let close = |k: usize| paras[k].gap == 0 && !paras[k].page;
    txt::settle(&plains, &mut rank, &strong, &number, &close, 0);
    let top_styled = styled.iter().filter(|&&l| l > 0).min().copied();
    let has_parts = (0..n).any(|k| rank[k] == 1 && strong[k] && styled[k] == 0);
    let level = |k: usize| -> u8 {
        if styled[k] > 0 {
            // The top styled level is h2.
            (styled[k] + 2)
                .saturating_sub(top_styled.unwrap_or(1))
                .clamp(2, 6)
        } else if has_parts {
            rank[k] + 1
        } else {
            2
        }
    };

    let mut blocks: Vec<Block> = vec![];
    let mut cover = None;
    let mut k = 0;
    while k < n {
        let p = &paras[k];
        if let Some(rows) = &p.table {
            blocks.push(Block::Html(out.table(rows)));
            k += 1;
            continue;
        }
        let images_only = p.runs.iter().any(|r| matches!(r, Run::Img(_)))
            && plains[k].is_empty()
            && !p.runs.iter().any(|r| matches!(r, Run::Note(_)));
        if images_only {
            let imgs: Vec<&String> = p
                .runs
                .iter()
                .filter_map(|r| if let Run::Img(x) = r { Some(x) } else { None })
                .collect();
            if blocks.is_empty() && cover.is_none() && imgs.len() == 1 {
                cover = Some(imgs[0].clone());
                k += 1;
                continue;
            }
            blocks.push(Block::Html(format!(
                "<div class=\"image\">{}</div>",
                out.runs(&p.runs)
            )));
            k += 1;
            continue;
        }
        if txt::scene_break(&plains[k]) {
            blocks.push(Block::Html(format!(
                "<p class=\"break\">{}</p>",
                html::escape(&plains[k])
            )));
            k += 1;
            continue;
        }
        if rank[k] > 0 {
            let lv = level(k);
            let mut inner = out.runs(&p.runs);
            let mut text = plains[k].clone();
            while k + 1 < n
                && rank[k + 1] > 0
                && ((!strong[k + 1] && close(k + 1))
                    || (styled[k + 1] > 0
                        && level(k + 1) == lv
                        && paras[k + 1].gap <= 2
                        && !paras[k + 1].page
                        && txt::heading_pattern(&plains[k]).is_some()
                        && txt::heading_pattern(&plains[k + 1]).is_none()))
                && text.chars().count() < 120
            {
                k += 1;
                inner.push_str("<br/>");
                inner.push_str(&out.runs(&paras[k].runs));
                text.push_str(". ");
                text.push_str(&plains[k]);
            }
            blocks.push(Block::Head(lv, inner, text, ""));
            k += 1;
            continue;
        }
        let class = match p.align {
            1 => " class=\"c\"",
            2 => " class=\"r\"",
            _ => "",
        };
        blocks.push(Block::Html(format!("<p{class}>{}</p>", out.runs(&p.runs))));
        k += 1;
    }

    let mut note_html = vec![];
    for (k, note) in notes.iter().enumerate() {
        let n = k + 1;
        let mut s = format!("<div class=\"note\" id=\"n{n}\">");
        let back = format!("<a href=\"{}\">{n}.</a> ", txt::target(&format!("r{n}")));
        let paras = note.as_deref().unwrap_or(&[]);
        if paras.is_empty() {
            let _ = write!(s, "<p>{back}</p>");
        }
        for (j, p) in paras.iter().enumerate() {
            let body = match &p.table {
                Some(rows) => out.table(rows),
                None => out.runs(&p.runs),
            };
            if j == 0 {
                let _ = write!(s, "<p>{back}{body}</p>");
            } else if p.table.is_some() {
                s.push_str(&body);
            } else {
                let _ = write!(s, "<p>{body}</p>");
            }
        }
        s.push_str("</div>");
        note_html.push(s);
    }

    // Metadata.
    let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let all_text: String = plains
        .iter()
        .take(3000)
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let lang = txt::language(&all_text);
    let mut meta = Meta {
        title: clean(&info[0]),
        language: lang.clone(),
        description: clean(&info[4]),
        ..Meta::default()
    };
    meta.authors = info[1]
        .split(';')
        .map(|a| {
            let a = clean(a);
            // "БрендонСандерсон" → "Брендон Сандерсон".
            if a.contains(' ') {
                a
            } else {
                txt::camel_split(&a)
            }
        })
        .filter(|a| !a.is_empty())
        .collect();
    meta.subjects = info[3]
        .split([',', ';'])
        .map(clean)
        .filter(|a| !a.is_empty())
        .take(20)
        .collect();
    if meta.description.is_empty() {
        let subject = clean(&info[2]);
        if subject.chars().count() > 60 {
            meta.description = subject;
        }
    }
    if (1000..=9999).contains(&date[0]) {
        meta.date = if (1..=12).contains(&date[1]) && (1..=31).contains(&date[2]) {
            format!("{:04}-{:02}-{:02}", date[0], date[1], date[2])
        } else {
            format!("{:04}", date[0])
        };
    }
    if meta.title.is_empty() {
        // "Author" / "Title" lines at the start, else the first short line,
        // else the first heading.
        let firsts: Vec<usize> = (0..n).filter(|&k| !plains[k].is_empty()).take(2).collect();
        let short = |k: usize| {
            plains[k].chars().count() <= 100 && txt::heading_pattern(&plains[k]).is_none()
        };
        if let [a, b] = firsts[..] {
            if let Some(name) = txt::name_like(&plains[a]) {
                if short(b) && !plains[b].starts_with('(') && txt::name_like(&plains[b]).is_none() {
                    meta.title = plains[b].clone();
                    if meta.authors.is_empty() {
                        meta.authors = vec![name];
                    }
                }
            }
        }
        if meta.title.is_empty() {
            let pick = firsts
                .first()
                .copied()
                .filter(|&k| short(k))
                .or_else(|| (0..n).find(|&k| rank[k] > 0))
                .or_else(|| firsts.first().copied());
            meta.title = pick
                .map(|k| {
                    let s = &plains[k];
                    if s.chars().count() <= 80 {
                        s.clone()
                    } else {
                        let cut: String = s.chars().take(80).collect();
                        match cut.rfind(' ') {
                            Some(i) if i > 20 => format!("{}…", &cut[..i]),
                            _ => format!("{cut}…"),
                        }
                    }
                })
                .unwrap_or_default();
        }
    }

    let files = images
        .into_iter()
        .map(|(path, bytes, media)| pack::Item {
            path,
            media: media.into(),
            bytes,
        })
        .collect();
    Ok(Parsed {
        meta,
        lang,
        blocks,
        notes: note_html,
        files,
        cover,
    })
}

/// An EPUB 3 made from an RTF document.
pub fn convert(d: &[u8], modified: &str, ru: bool) -> Result<Vec<u8>, Error> {
    let p = parse(d, ru)?;
    txt::assemble(
        Book {
            meta: p.meta,
            lang: p.lang,
            uid: format!("booksplice-rtf:{:08x}", epub::crc32(d)),
            blocks: p.blocks,
            notes: p.notes,
            files: p.files,
            cover: p.cover,
            css: String::new(),
        },
        modified,
        ru,
    )
}
/// The metadata without converting the text.
pub fn describe(d: &[u8], ru: bool) -> Result<Meta, Error> {
    Ok(parse(d, ru)?.meta)
}

// BOOKSPLICE_RTF_LIST: a file with one RTF path per line;
// BOOKSPLICE_RTF_OUT: where the EPUBs go. Sources are only read.
#[test]
#[ignore]
fn corpus() {
    let (Some(list), Some(out)) = (
        std::env::var_os("BOOKSPLICE_RTF_LIST"),
        std::env::var_os("BOOKSPLICE_RTF_OUT"),
    ) else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    let mut failed = 0;
    for line in std::fs::read_to_string(list).unwrap().lines() {
        let data = std::fs::read(line).unwrap();
        let name = line.rsplit('/').next().unwrap_or(line);
        let t = std::time::Instant::now();
        match convert(&data, "2026-12-21T00:00:00Z", true) {
            Ok(e) => {
                let b = epub::open(&e).unwrap();
                eprintln!(
                    "{name:22} ok {:>5} ms {:>6} KB -> {:>6} KB toc {:>3} cover {} | {} — {} | {}",
                    t.elapsed().as_millis(),
                    data.len() / 1024,
                    e.len() / 1024,
                    b.toc.len(),
                    b.cover.is_some(),
                    b.meta.authors.join(", "),
                    b.meta.title,
                    b.meta.language,
                );
                std::fs::write(out.join(format!("{name}.epub")), e).unwrap();
            }
            Err(e) => {
                failed += 1;
                eprintln!("{name} FAILED {}", e.message(false));
            }
        }
    }
    assert_eq!(failed, 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::txt::tests::check_epub;

    const PNG: &str = "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da63f8cfc0f01f0005000201ffa0e6d10000000049454e44ae426082";

    fn sample() -> String {
        format!(
            r#"{{\rtf1\ansi\ansicpg1251\deff0\uc1
{{\fonttbl{{\f0\froman\fcharset204 Times New Roman;}}{{\f1\fswiss\fcharset0 Arial;}}{{\f2\fnil\fcharset2 Symbol;}}}}
{{\colortbl;\red0\green0\blue0;}}
{{\stylesheet{{\ql Normal;}}{{\s1\ql\outlinelevel0\b\fs32 heading 1;}}{{\s2 \'c7\'e0\'e3\'ee\'eb\'ee\'e2\'ee\'ea 2;}}{{\*\cs10 Default Paragraph Font;}}}}
{{\info{{\title \'d2\'b8\'ec\'ed\'fb\'e9 \'eb\'e5\'f1}}{{\author Anna Petrova; Ivan Ivanov}}{{\keywords forest, night}}{{\doccomm A short book.}}{{\operator nobody}}{{\creatim\yr2019\mo5\dy1\hr10\min3}}}}
{{\header {{\pard Header text\par}}}}
{{\*\generator Riched20;}}
\pard\plain {{\*\shppict{{\pict\pngblip\picw1\pich1
{PNG}
}}}}{{\nonshppict{{\pict\wmetafile8 0102}}}}\par
\pard\s1\qc \'c3\'eb\'e0\'e2\'e0 1\par
\pard\plain \'cf\'f0\'e8\'e2\'e5\'f2, {{\b \'ec\'e8\'f0}} \u1080?\u1081? {{\i italic \u8212\'97 dash}} a \{{brace\}} & <tag> back\\slash\~nbsp\par
\pard Text with {{\field{{\*\fldinst {{HYPERLINK "https://example.com/?a=1&b=2"}}}}{{\fldrslt {{\ul link}}}}}} and a note{{\super\chftn}}{{\footnote\pard\plain{{\super\chftn}} The \b note\b0  text.}} here.\par
{{\pard\outlinelevel1 Second level\par}}
\pard\s2 Named by style\par
\pard Jump to {{\field{{\*\fldinst HYPERLINK \\l "mark"}}{{\fldrslt back}}}} or {{\field{{\*\fldinst HYPERLINK \\l "nowhere"}}{{\fldrslt nothing}}}} and {{\field{{\*\fldinst PAGE}}{{\fldrslt 7}}}}.\par
\pard {{\*\bkmkstart mark}}Marked{{\*\bkmkend mark}} {{\v hidden}}line\line two{{\strike  struck}}{{\sub  low}}\par
\trowd\cellx1000\cellx2000\pard\intbl A1\cell B1\par more\cell\row
\trowd\cellx1000\cellx2000\pard\intbl A2\cell B2\cell\row
\pard After the table \u-10180?\u-8321? \'e9\f1\'e9\f0\par
\pard {{\listtext\f2 \'b7\tab}}Bullet item\par
{{\pard \qc * * *\par}}
\pard\plain\qc\b BIG BOLD LINE\b0\par\pard
\pard Some text after it, long enough to make the bold line a heading: lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat cupidatat non proident.\par
}}"#
        )
    }

    #[test]
    fn document() {
        let d = sample();
        let e = convert(d.as_bytes(), "2026-12-21T10:00:00Z", true).unwrap();
        let pages = check_epub(&e);
        let b = epub::open(&e).unwrap();
        assert_eq!(b.meta.title, "Тёмный лес");
        assert_eq!(b.meta.authors, ["Anna Petrova", "Ivan Ivanov"]);
        assert_eq!(b.meta.subjects, ["forest", "night"]);
        assert_eq!(b.meta.description, "A short book.");
        assert_eq!(b.meta.date, "2019-05-01");
        assert_eq!(b.meta.language, "en");
        assert!(b.cover.is_some());
        let toc: Vec<(&str, usize)> = b.toc.iter().map(|t| (t.title.as_str(), t.depth)).collect();
        assert_eq!(
            toc,
            [
                ("Глава 1", 0),
                ("Second level", 1),
                ("Named by style", 1),
                ("BIG BOLD LINE", 0),
                ("Notes", 0)
            ]
        );
        let all: String = pages.iter().map(|(_, s)| s.as_str()).collect();
        for want in [
            "Привет, <b>мир</b> ий <i>italic — dash</i> a {brace} &amp; &lt;tag&gt; back\\slash\u{a0}nbsp",
            "<a href=\"https://example.com/?a=1&amp;b=2\"><u>link</u></a>",
            "<a class=\"note\" id=\"r1\" href=\"notes.xhtml#n1\">1</a>",
            "<div class=\"note\" id=\"n1\"><p><a href=\"part0000.xhtml#r1\">1.</a> The <b>note</b> text.</p></div>",
            "<a href=\"part0001.xhtml#bm0\">back</a> or nothing and 7.",
            "<span id=\"bm0\"></span>Marked line<br/>two<s> struck</s><sub> low</sub>",
            "<table>\n<tr><td>A1</td><td>B1<br/>more</td></tr>\n<tr><td>A2</td><td>B2</td></tr>\n</table>",
            "After the table \u{1f37f} йй",
            "<p>• Bullet item</p>",
            "<p class=\"break\">* * *</p>",
            "<h2 id=\"h0\">Глава 1</h2>",
        ] {
            assert!(all.contains(want), "{want}\n{all}");
        }
        assert!(
            !all.contains("hidden") && !all.contains("Header text") && !all.contains("Riched20")
        );
        assert!(!all.contains("Default Paragraph") && !all.contains("nobody"));
        assert!(all.contains("<img src=\"images/img0001.png\" alt=\"\"/>"));
        assert_eq!(describe(d.as_bytes(), true).unwrap(), b.meta);
        let opf = &pages.iter().find(|(n, _)| n.ends_with(".opf")).unwrap().1;
        assert!(opf.contains("booksplice-rtf:"));
    }

    #[test]
    fn code_pages_and_fields() {
        let utf8 = "{\\rtf1\\ansi\\ansicpg65001 {\\info{\\title Caf\\'c3\\'a9}}Caf\\'c3\\'a9 \\'e2\\'80\\'94 ok\\par}";
        let e = convert(utf8.as_bytes(), "2026-12-21T10:00:00Z", false).unwrap();
        let all: String = check_epub(&e).into_iter().map(|(_, s)| s).collect();
        assert!(all.contains("Café — ok"));
        assert_eq!(epub::open(&e).unwrap().meta.title, "Café");
        // \uc2 skips two fallback characters, \uc0 none.
        let uc = "{\\rtf1\\ansi{\\uc2\\u1078 xyz}{\\uc0\\u1078 z}\\par}";
        let all: String =
            check_epub(&convert(uc.as_bytes(), "2026-12-21T10:00:00Z", false).unwrap())
                .into_iter()
                .map(|(_, s)| s)
                .collect();
        assert!(all.contains("<p>жzжz</p>"), "{all}");
        assert!(
            matches!(hyperlink(" HYPERLINK \"http://a.b/c\" \\o \"tip\""), Some(Link::Url(u)) if u == "http://a.b/c")
        );
        assert!(
            matches!(hyperlink("HYPERLINK \\l \"_Toc1\""), Some(Link::Anchor(a)) if a == "_Toc1")
        );
        assert!(hyperlink("HYPERLINK \"file:///x.html#a\"").is_none());
        assert!(hyperlink("PAGEREF x").is_none());
        assert_eq!(heading_style("heading 3;"), Some(3));
        assert_eq!(heading_style("Заголовок 2"), Some(2));
        assert_eq!(heading_style("Normal"), None);
    }

    #[test]
    fn hostile() {
        assert!(convert(b"", "2026-12-21T10:00:00Z", false).is_err());
        assert!(convert(b"hello", "2026-12-21T10:00:00Z", false).is_err());
        assert!(convert(b"{\\rtf1}", "2026-12-21T10:00:00Z", false).is_err());
        // Deep nesting, huge numbers, a \bin past the end, bad hex.
        let mut deep = b"{\\rtf1 ".to_vec();
        deep.extend(std::iter::repeat_n(b'{', 200_000));
        deep.extend_from_slice(b"text");
        assert!(convert(&deep, "2026-12-21T10:00:00Z", false).is_err());
        let mut deep2 = b"{\\rtf1 start\\par".to_vec();
        for _ in 0..100_000 {
            deep2.extend_from_slice(b"{\\b ");
        }
        deep2.extend_from_slice(b"inner\\par");
        deep2.extend(std::iter::repeat_n(b'}', 100_000));
        deep2.extend_from_slice(b"end\\par}");
        let e = convert(&deep2, "2026-12-21T10:00:00Z", false).unwrap();
        check_epub(&e);
        for weird in [
            "{\\rtf1 a\\fs99999999999999 b\\u99999999 c\\u-99999 d\\'zz e\\par}",
            "{\\rtf1 x\\bin999999999 }",
            "{\\rtf1 {\\pict\\pngblip\\bin5 \u{89}PNG}tail\\par}",
            "{\\rtf1 {\\footnote {\\footnote nested}} x\\par}",
            "{\\rtf1 {\\field{\\*\\fldinst HYPERLINK \"javascript:alert(1)\"}{\\fldrslt js}}\\par}",
            "{\\rtf1 \\cell\\row\\cell\\intbl x\\cell\\row\\par}",
            "{\\rtf1 }}}}} text \\par}",
            "{\\rtf1 \\'",
            "{\\rtf1 \\",
            "{\\rtf1 \\u",
            "{\\rtf1 {\\*\\bkmkstart a\"b<c}x{\\field{\\*\\fldinst HYPERLINK \\l \"a\\\"b<c\"}{\\fldrslt y}}\\par}",
        ] {
            if let Ok(e) = convert(weird.as_bytes(), "2026-12-21T10:00:00Z", false) {
                let all: String = check_epub(&e).into_iter().map(|(_, s)| s).collect();
                assert!(!all.contains("javascript"));
            }
        }
        // Cut anywhere, bits flipped: no panic, well-formed pages.
        let data = sample().into_bytes();
        for cut in (0..data.len()).step_by(5) {
            if let Ok(e) = convert(&data[..cut], "2026-12-21T10:00:00Z", false) {
                check_epub(&e);
            }
        }
        let mut seed = 99u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            seed >> 8
        };
        for _ in 0..300 {
            let mut d = data.clone();
            for _ in 0..1 + rnd() % 6 {
                let i = rnd() as usize % d.len();
                d[i] ^= 1 << (rnd() % 8);
            }
            if let Ok(e) = convert(&d, "2026-12-21T10:00:00Z", false) {
                check_epub(&e);
            }
        }
        for _ in 0..100 {
            let mut d = b"{\\rtf1 ".to_vec();
            let alphabet = b"{}\\'0123456789abcdef uparbinpict*-~ \r\nxyz";
            d.extend((0..rnd() % 2000).map(|_| alphabet[rnd() as usize % alphabet.len()]));
            if let Ok(e) = convert(&d, "2026-12-21T10:00:00Z", false) {
                check_epub(&e);
            }
        }
    }
}
