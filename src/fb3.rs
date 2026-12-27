// FB3 (FictionBook 3, LitRes) to EPUB 3, without dependencies, shared by the
// desktop app and the web app (web/epub.rs).
//
// An FB3 book is an OPC package (a ZIP with relationships): the root
// relationships name the description (metadata), the description's name the
// body, and the body's name the pictures. The body is close to FB2, so it is
// rewritten as an FB2 document and converted by src/fb2.rs, which gives the
// same pages, notes, styles and table of contents as an FB2 book.
use crate::epub::{self, Error, Meta};
use std::collections::HashMap;
use std::fmt::Write as _;

const BOOK_REL: &str = "http://www.fictionbook.org/FictionBook3/relationships/Book";
const BODY_REL: &str = "http://www.fictionbook.org/FictionBook3/relationships/body";
const THUMB_REL: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail";

fn broken(ru: bool, en: &str, ruf: &str) -> Error {
    Error::Broken(if ru { ruf.into() } else { en.into() })
}

struct Zip<'a> {
    d: &'a [u8],
    entries: Vec<epub::Entry>,
}
impl Zip<'_> {
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        let e = self.entries.iter().find(|e| e.name == name)?;
        epub::read(self.d, e).ok()
    }
    fn text(&self, name: &str) -> Option<String> {
        self.read(name).map(|b| {
            let b = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b);
            String::from_utf8_lossy(b).into_owned()
        })
    }
}

/// A part's relationships: (id, type, target path in the package).
fn rels(z: &Zip, part: &str) -> Vec<(String, String, String)> {
    let (dir, file) = match part.rfind('/') {
        Some(i) => (&part[..i + 1], &part[i + 1..]),
        None => ("", part),
    };
    let Some(xml) = z.text(&format!("{dir}_rels/{file}.rels")) else {
        return vec![];
    };
    epub::parse(&xml)
        .iter()
        .filter(|e| e.local() == "Relationship")
        .filter_map(|e| {
            let target = epub::unescape(e.attr("Target")?);
            let path = match target.strip_prefix('/') {
                Some(abs) => abs.to_string(),
                None => epub::resolve(dir, &target),
            };
            Some((
                e.attr("Id").unwrap_or("").to_string(),
                e.attr("Type").unwrap_or("").to_string(),
                path,
            ))
        })
        .collect()
}
fn rel_of(r: &[(String, String, String)], ty: &str) -> Option<String> {
    r.iter().find(|x| x.1 == ty).map(|x| x.2.clone())
}

struct Book<'a> {
    zip: Zip<'a>,
    desc_path: String,
    desc: String,
}
fn open(d: &[u8], ru: bool) -> Result<Book<'_>, Error> {
    let bad = || broken(ru, "the FB3 file is damaged", "файл FB3 повреждён");
    let entries = epub::entries(d).map_err(|_| bad())?;
    let zip = Zip { d, entries };
    let root = rels(&zip, "");
    let desc_path = rel_of(&root, BOOK_REL).unwrap_or_else(|| "fb3/description.xml".into());
    let desc = zip.text(&desc_path).ok_or_else(bad)?;
    Ok(Book {
        zip,
        desc_path,
        desc,
    })
}

// ---------------------------------------------------------------- description

fn esc(s: &str) -> String {
    epub::escape(s)
}
/// The FB2 description element made from the FB3 description.
fn description(desc: &str, cover: Option<&str>) -> String {
    let els = epub::parse(desc);
    let text = |e: &epub::El| epub::text(desc, e);
    // Direct children of an element, by local name.
    let kids = |i: usize, name: &str| -> Vec<usize> {
        let p = &els[i];
        els.iter()
            .enumerate()
            .filter(|(_, e)| e.depth == p.depth + 1 && e.start >= p.inner.0 && e.end <= p.inner.1)
            .filter(|(_, e)| e.local() == name)
            .map(|(j, _)| j)
            .collect()
    };
    let first = |i: usize, path: &[&str]| -> Option<usize> {
        let mut cur = i;
        for n in path {
            cur = *kids(cur, n).first()?;
        }
        Some(cur)
    };
    let Some(root) = els.iter().position(|e| e.local() == "fb3-description") else {
        return "<description><title-info><book-title></book-title></title-info></description>"
            .into();
    };
    let mut ti = String::new();
    if let Some(c) = first(root, &["fb3-classification"]) {
        for s in kids(c, "subject") {
            let _ = write!(ti, "<genre>{}</genre>", esc(&text(&els[s])));
        }
    }
    if let Some(r) = first(root, &["fb3-relations"]) {
        for s in kids(r, "subject") {
            if els[s].attr("link") != Some("author") {
                continue;
            }
            let part = |n: &str| first(s, &[n]).map(|x| text(&els[x])).unwrap_or_default();
            let (f, m, l) = (part("first-name"), part("middle-name"), part("last-name"));
            let shown = first(s, &["title", "main"])
                .map(|x| text(&els[x]))
                .unwrap_or_default();
            ti.push_str("<author>");
            if f.is_empty() && m.is_empty() {
                // A pen name or an organisation: the shown name is all.
                let name = if shown.is_empty() { l } else { shown };
                let _ = write!(ti, "<nickname>{}</nickname>", esc(&name));
            } else {
                let _ = write!(
                    ti,
                    "<first-name>{}</first-name><middle-name>{}</middle-name><last-name>{}</last-name>",
                    esc(&f),
                    esc(&m),
                    esc(&l)
                );
            }
            ti.push_str("</author>");
        }
    }
    let title = first(root, &["title", "main"])
        .map(|x| text(&els[x]))
        .unwrap_or_default();
    let _ = write!(ti, "<book-title>{}</book-title>", esc(&title));
    if let Some(a) = first(root, &["annotation"]) {
        ti.push_str("<annotation>");
        for p in kids(a, "p") {
            let _ = write!(ti, "<p>{}</p>", esc(&text(&els[p])));
        }
        ti.push_str("</annotation>");
    }
    if let Some(w) = first(root, &["written", "date"]) {
        let v = els[w].attr("value").unwrap_or("").to_string();
        let t = text(&els[w]);
        let _ = write!(
            ti,
            "<date value=\"{}\">{}</date>",
            esc(&v),
            esc(if t.is_empty() { &v } else { &t })
        );
    }
    if let Some(c) = cover {
        let _ = write!(ti, "<coverpage><image l:href=\"#{c}\"/></coverpage>");
    }
    let lang = first(root, &["lang"])
        .map(|x| text(&els[x]))
        .unwrap_or_default();
    let _ = write!(ti, "<lang>{}</lang>", esc(&lang));
    if let Some(s) = first(root, &["sequence"]) {
        let name = first(s, &["title", "main"])
            .map(|x| text(&els[x]))
            .unwrap_or_default();
        let n = els[s].attr("number").unwrap_or("");
        let _ = write!(
            ti,
            "<sequence name=\"{}\" number=\"{}\"/>",
            esc(&name),
            esc(n)
        );
    }
    let mut pi = String::new();
    let paper = first(root, &["paper-publish-info"]);
    if let Some(p) = paper {
        let a = |n: &str| els[p].attr(n).map(epub::unescape).unwrap_or_default();
        let _ = write!(
            pi,
            "<publisher>{}</publisher><year>{}</year>",
            esc(&a("publisher")),
            esc(&a("year"))
        );
    }
    let isbn = paper
        .and_then(|p| first(p, &["isbn"]))
        .or_else(|| first(root, &["document-info", "isbn"]))
        .map(|x| text(&els[x]))
        .unwrap_or_default();
    if !isbn.is_empty() {
        let _ = write!(pi, "<isbn>{}</isbn>", esc(&isbn));
    }
    format!(
        "<description><title-info>{ti}</title-info><publish-info>{pi}</publish-info></description>"
    )
}

// ---------------------------------------------------------------- body

struct Tag<'a> {
    name: &'a str,
    attrs: Vec<(&'a str, String)>,
    end: bool,
    empty: bool,
}
fn local(n: &str) -> &str {
    n.rsplit(':').next().unwrap_or(n)
}
fn tag(t: &str) -> Tag<'_> {
    let end = t.starts_with('/');
    let t = t.trim_start_matches('/');
    let empty = t.ends_with('/');
    let t = t.trim_end_matches('/');
    let name_end = t.find(|c: char| c.is_whitespace()).unwrap_or(t.len());
    let mut attrs = vec![];
    let mut rest = &t[name_end..];
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].trim();
        let after = rest[eq + 1..].trim_start();
        let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else {
            break;
        };
        let Some(close) = after[1..].find(q) else {
            break;
        };
        attrs.push((local(key), epub::unescape(&after[1..1 + close])));
        rest = &after[close + 2..];
    }
    Tag {
        name: local(&t[..name_end]),
        attrs,
        end,
        empty,
    }
}
pub(crate) fn base64(d: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(d.len() / 3 * 4 + 4);
    for c in d.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for k in 0..4 {
            if k <= c.len() {
                out.push(T[(n >> (18 - 6 * k)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

struct Out {
    main: String,
    notes: Vec<String>,
    in_notes: bool,
}
impl Out {
    fn buf(&mut self) -> &mut String {
        if self.in_notes {
            self.notes.last_mut().unwrap_or(&mut self.main)
        } else {
            &mut self.main
        }
    }
}

/// The FB2 bodies made from the FB3 body: the main body and the note bodies.
fn body(xml: &str, image: &mut dyn FnMut(&str) -> Option<String>) -> (String, Vec<String>) {
    let mut out = Out {
        main: String::new(),
        notes: vec![],
        in_notes: false,
    };
    // (FB3 name, what closes it in FB2)
    let mut stack: Vec<(String, String)> = vec![];
    // List counters: None for bullets.
    let mut lists: Vec<Option<u32>> = vec![];
    let mut notes_seen = 0u32;
    let mut skip = 0usize; // depth inside skipped subtrees
    let mut i = 0;
    let b = xml.as_bytes();
    let inside = |stack: &[(String, String)], n: &str| stack.iter().any(|(x, _)| x == n);
    while i < xml.len() {
        let Some(off) = xml[i..].find('<') else {
            if skip == 0 {
                out.buf().push_str(&xml[i..]);
            }
            break;
        };
        if skip == 0 {
            let text = &xml[i..i + off];
            // Text between block elements is whitespace; inside cells it counts.
            out.buf().push_str(text);
        }
        let s = i + off;
        let rest = &xml[s..];
        if rest.starts_with("<!--") {
            i = rest.find("-->").map_or(xml.len(), |j| s + j + 3);
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            let end = rest.find("]]>").map_or(rest.len(), |j| j);
            if skip == 0 {
                out.buf().push_str(&esc(&rest[9..end]));
            }
            i = (s + end + 3).min(xml.len());
            continue;
        }
        if rest.starts_with("<?") || rest.starts_with("<!") {
            i = rest.find('>').map_or(xml.len(), |j| s + j + 1);
            continue;
        }
        let mut j = s + 1;
        let mut quote = 0u8;
        while j < b.len() {
            match b[j] {
                q @ (b'"' | b'\'') if quote == 0 => quote = q,
                q if q == quote => quote = 0,
                b'>' if quote == 0 => break,
                _ => {}
            }
            j += 1;
        }
        let t = tag(&xml[s + 1..j.min(xml.len())]);
        i = (j + 1).min(xml.len());
        let attr = |n: &str| {
            t.attrs
                .iter()
                .find(|(k, _)| *k == n)
                .map(|(_, v)| v.clone())
        };
        if skip > 0 {
            if t.end {
                skip -= 1;
            } else if !t.empty {
                skip += 1;
            }
            continue;
        }
        if t.end {
            // Close up to the matching element.
            if let Some(k) = stack.iter().rposition(|(n, _)| n == t.name) {
                while stack.len() > k {
                    let (n, close) = stack.pop().unwrap_or_default();
                    out.buf().push_str(&close);
                    if n == "ul" || n == "ol" {
                        lists.pop();
                    }
                    if n == "notes" {
                        out.in_notes = false;
                    }
                }
            }
            continue;
        }
        let parent = stack.last().map(|(n, _)| n.as_str()).unwrap_or("");
        let in_cell = inside(&stack, "td") || inside(&stack, "th");
        let id = attr("id")
            .filter(|v| !v.is_empty())
            .map(|v| format!(" id=\"{}\"", esc(&v)))
            .unwrap_or_default();
        let (open, close): (String, String) = match t.name {
            "fb3-body" => (String::new(), String::new()),
            "fb3-relations" | "fb3-classification" | "clipped" | "paper-page-break" | "marker" => {
                if !t.empty {
                    skip = 1;
                }
                continue;
            }
            "notes" => {
                out.notes.push(String::new());
                out.in_notes = true;
                (String::new(), String::new())
            }
            "section" | "notebody" => (format!("<section{id}>"), "</section>".into()),
            "title"
                if matches!(
                    parent,
                    "section" | "notebody" | "notes" | "fb3-body" | "poem"
                ) =>
            {
                ("<title>".into(), "</title>".into())
            }
            // Titles of lists, tables and blocks: bold paragraphs.
            "title" => (String::new(), String::new()),
            "epigraph" => ("<epigraph>".into(), "</epigraph>".into()),
            "annotation" => ("<annotation>".into(), "</annotation>".into()),
            "poem" => ("<poem>".into(), "</poem>".into()),
            "stanza" => ("<stanza>".into(), "</stanza>".into()),
            "blockquote" | "pre" => ("<cite>".into(), "</cite>".into()),
            "subtitle" if !in_cell => (format!("<subtitle{id}>"), "</subtitle>".into()),
            "subscription" | "div" | "ul" | "ol" => {
                if t.name == "ul" {
                    lists.push(None)
                } else if t.name == "ol" {
                    lists.push(Some(0))
                }
                (String::new(), String::new())
            }
            "li" => {
                let mark = match lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{n}. ")
                    }
                    _ => "• ".into(),
                };
                let pad = "\u{a0}\u{a0}".repeat(lists.len().saturating_sub(1));
                (format!("<p{id}>{pad}{mark}"), "</p>".into())
            }
            "p" | "subtitle" if in_cell => (" ".into(), String::new()),
            "p" => {
                let in_title = stack
                    .last()
                    .is_some_and(|(n, c)| n == "title" && c.is_empty());
                if parent == "stanza" {
                    (format!("<v{id}>"), "</v>".into())
                } else if inside(&stack, "subscription") {
                    (format!("<text-author{id}>"), "</text-author>".into())
                } else if in_title {
                    (format!("<p{id}><strong>"), "</strong></p>".into())
                } else {
                    (format!("<p{id}>"), "</p>".into())
                }
            }
            "br" if in_cell => (" ".into(), String::new()),
            "br" => ("<empty-line/>".into(), String::new()),
            "table" => ("<table>".into(), "</table>".into()),
            "tr" => ("<tr>".into(), "</tr>".into()),
            "td" | "th" => {
                let mut a = String::new();
                for k in ["colspan", "rowspan", "align"] {
                    if let Some(v) = attr(k) {
                        let _ = write!(a, " {k}=\"{}\"", esc(&v));
                    }
                }
                (format!("<{}{a}>", t.name), format!("</{}>", t.name))
            }
            "strong" => ("<strong>".into(), "</strong>".into()),
            "em" => ("<emphasis>".into(), "</emphasis>".into()),
            "strikethrough" => ("<strikethrough>".into(), "</strikethrough>".into()),
            "sub" => ("<sub>".into(), "</sub>".into()),
            "sup" => ("<sup>".into(), "</sup>".into()),
            "code" => ("<code>".into(), "</code>".into()),
            "a" => {
                let href = attr("href").unwrap_or_default();
                (format!("<a l:href=\"{}\">", esc(&href)), "</a>".into())
            }
            "note" => {
                notes_seen += 1;
                let href = attr("href").unwrap_or_default();
                let open = format!("<a l:href=\"#{}\" type=\"note\">", esc(&href));
                // An empty note link shows its number.
                let next = &xml[i..];
                let empty_link = t.empty || next.trim_start().starts_with("</");
                if t.empty {
                    out.buf().push_str(&format!("{open}{notes_seen}</a>"));
                    continue;
                }
                if empty_link {
                    (format!("{open}{notes_seen}"), "</a>".into())
                } else {
                    (open, "</a>".into())
                }
            }
            "img" => {
                let src = attr("src").unwrap_or_default();
                if let Some(binid) = image(&src) {
                    let alt = attr("alt")
                        .map(|a| format!(" alt=\"{}\"", esc(&a)))
                        .unwrap_or_default();
                    out.buf()
                        .push_str(&format!("<image l:href=\"#{binid}\"{alt}/>"));
                }
                if !t.empty {
                    skip = 1;
                }
                continue;
            }
            // underline, spacing, span, smallcaps and unknown elements keep
            // only their text.
            _ => (String::new(), String::new()),
        };
        out.buf().push_str(&open);
        if t.empty {
            out.buf().push_str(&close);
            if t.name == "ul" || t.name == "ol" {
                lists.pop();
            }
            if t.name == "notes" {
                out.in_notes = false;
            }
        } else {
            stack.push((t.name.to_string(), close));
        }
        if stack.len() > 200 {
            break;
        }
    }
    while let Some((_, close)) = stack.pop() {
        out.buf().push_str(&close);
    }
    (out.main, out.notes)
}

/// The FB2 document made from an FB3 book.
fn fb2(b: &Book, with_body: bool) -> String {
    let mut binaries: Vec<(String, String, Vec<u8>)> = vec![]; // id, media, bytes
    let mut by_path: HashMap<String, String> = HashMap::new();
    let mut add =
        |z: &Zip, path: &str, binaries: &mut Vec<(String, String, Vec<u8>)>| -> Option<String> {
            if let Some(id) = by_path.get(path) {
                return Some(id.clone());
            }
            let bytes = z.read(path)?;
            let (media, _) = crate::mobi::sniff(&bytes)?;
            let id = format!("img{}", binaries.len());
            binaries.push((id.clone(), media.to_string(), bytes));
            by_path.insert(path.to_string(), id.clone());
            Some(id)
        };
    let root = rels(&b.zip, "");
    let cover = rel_of(&root, THUMB_REL).and_then(|p| add(&b.zip, &p, &mut binaries));
    let mut bodies = String::new();
    if with_body {
        let drels = rels(&b.zip, &b.desc_path);
        let body_path = rel_of(&drels, BODY_REL).unwrap_or_else(|| "fb3/body.xml".into());
        if let Some(xml) = b.zip.text(&body_path) {
            let brels = rels(&b.zip, &body_path);
            let dir = body_path
                .rfind('/')
                .map_or("", |k| &body_path[..k + 1])
                .to_string();
            let z = &b.zip;
            let bins = &mut binaries;
            let mut image = |src: &str| -> Option<String> {
                let path = brels
                    .iter()
                    .find(|r| r.0 == src)
                    .map(|r| r.2.clone())
                    .unwrap_or_else(|| epub::resolve(&dir, src));
                add(z, &path, bins)
            };
            let (main, notes) = body(&xml, &mut image);
            let _ = write!(bodies, "<body>{main}</body>");
            for n in notes {
                let _ = write!(bodies, "<body name=\"notes\">{n}</body>");
            }
        }
    }
    if bodies.is_empty() {
        bodies.push_str("<body><section><p></p></section></body>");
    }
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<FictionBook xmlns=\"http://www.gribuser.ru/xml/fictionbook/2.0\" xmlns:l=\"http://www.w3.org/1999/xlink\">{}{bodies}",
        description(&b.desc, cover.as_deref())
    );
    for (id, media, bytes) in &binaries {
        let _ = write!(
            out,
            "<binary id=\"{id}\" content-type=\"{media}\">{}</binary>",
            base64(bytes)
        );
    }
    out.push_str("</FictionBook>\n");
    out
}

pub fn convert(d: &[u8], modified: &str, ru: bool) -> Result<Vec<u8>, Error> {
    let b = open(d, ru)?;
    crate::fb2::convert(fb2(&b, true).as_bytes(), modified, ru)
}
/// The metadata without converting the text.
pub fn describe(d: &[u8], ru: bool) -> Result<Meta, Error> {
    let b = open(d, ru)?;
    crate::fb2::describe(fb2(&b, false).as_bytes(), ru)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample() -> Vec<u8> {
        let png: Vec<u8> = {
            let mut p = b"\x89PNG\r\n\x1a\n".to_vec();
            p.extend([0; 16]);
            p
        };
        let desc = r#"<?xml version="1.0" encoding="UTF-8"?>
<fb3-description xmlns="http://www.fictionbook.org/FictionBook3/description" id="x" version="1.0">
<title><main>Белый &amp; город</main></title>
<sequence id="s1" number="2"><title><main>Хроники</main></title></sequence>
<fb3-relations>
<subject id="a1" link="author"><title><main>Вера Смирнова</main></title><first-name>Вера</first-name><last-name>Смирнова</last-name></subject>
<subject id="a2" link="translator"><title><main>Переводчик</main></title><last-name>Иванов</last-name></subject>
</fb3-relations>
<fb3-classification><subject>Фэнтези</subject></fb3-classification>
<lang>ru</lang>
<written><date value="2019-03-01">2019</date></written>
<document-info created="2020-01-01T00:00:00" updated="2020-01-01T00:00:00"/>
<paper-publish-info title="Белый город" publisher="Эксмо" year="2020"><isbn>978-5-04-089932-8</isbn></paper-publish-info>
<annotation><p>Про <strong>город</strong>.</p></annotation>
</fb3-description>"#;
        let body = r#"<?xml version="1.0" encoding="UTF-8"?>
<fb3-body xmlns="http://www.fictionbook.org/FictionBook3/body" xmlns:l="http://www.w3.org/1999/xlink" id="b">
<title><p>Белый город</p></title>
<section id="c1"><title><p>Глава 1</p></title>
<p>Первый <em>абзац</em> со сноской<note href="n1" autotext="1"/>.</p>
<ul><li>один</li><li>два</li></ul>
<p><img src="img1" alt="карта"/></p>
<poem><stanza><p>Строка</p></stanza></poem>
</section>
<section id="c2"><title><p>Глава 2</p></title><p>Конец <a l:href="https://example.com">ссылка</a>.</p>
<table><tr><td><p>А</p></td><td><p>Б</p></td></tr></table></section>
<notes><title><p>Примечания</p></title><notebody id="n1"><p>Текст сноски.</p></notebody></notes>
</fb3-body>"#;
        let ct = r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#;
        let root = format!(
            r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="{BOOK_REL}" Target="fb3/description.xml"/><Relationship Id="r2" Type="{THUMB_REL}" Target="fb3/img/cover.png"/></Relationships>"#
        );
        let drel = format!(
            r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="{BODY_REL}" Target="body.xml"/></Relationships>"#
        );
        let brel = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="img1" Type="http://www.fictionbook.org/FictionBook3/relationships/image" Target="img/map.png"/></Relationships>"#;
        epub::zip_new(&[
            ("[Content_Types].xml", ct.as_bytes()),
            ("_rels/.rels", root.as_bytes()),
            ("fb3/description.xml", desc.as_bytes()),
            ("fb3/_rels/description.xml.rels", drel.as_bytes()),
            ("fb3/body.xml", body.as_bytes()),
            ("fb3/_rels/body.xml.rels", brel.as_bytes()),
            ("fb3/img/cover.png", &png),
            ("fb3/img/map.png", &png[..20]),
        ])
        .unwrap()
    }

    #[test]
    fn converts_an_fb3() {
        let d = sample();
        assert_eq!(crate::pack::source_kind(&d, "x.fb3"), Some("FB3"));
        let m = describe(&d, true).unwrap();
        assert_eq!(m.title, "Белый & город");
        assert_eq!(m.authors, vec!["Вера Смирнова".to_string()]);
        assert_eq!(m.series, "Хроники");
        assert_eq!(m.series_index, "2");
        assert_eq!(m.language, "ru");
        assert_eq!(m.publisher, "Эксмо");
        assert_eq!(m.isbn, "978-5-04-089932-8");
        assert_eq!(m.subjects, vec!["Фэнтези".to_string()]);
        assert_eq!(m.description, "Про город.");
        let out = convert(&d, "2026-01-01T00:00:00Z", true).unwrap();
        let book = epub::open(&out).unwrap();
        assert_eq!(book.meta.title, "Белый & город");
        assert!(book.cover.is_some());
        let titles: Vec<_> = book.toc.iter().map(|t| t.title.clone()).collect();
        assert!(
            titles.contains(&"Глава 1".to_string()) && titles.contains(&"Глава 2".to_string()),
            "{titles:?}"
        );
        let es = epub::entries(&out).unwrap();
        let all: String = es
            .iter()
            .filter(|e| e.name.ends_with(".xhtml"))
            .map(|e| String::from_utf8(epub::read(&out, e).unwrap()).unwrap())
            .collect();
        for want in [
            "абзац",
            "• один",
            "Строка",
            "Текст сноски.",
            "https://example.com",
            "<td> А</td><td> Б</td>",
            "Конец",
        ] {
            assert!(
                all.contains(want) || all.replace("</td><td>", " ").contains(want),
                "{want}\n{all}"
            );
        }
        assert!(
            es.iter()
                .filter(|e| e.name.contains("img") || e.name.ends_with(".png"))
                .count()
                >= 2
        );
    }

    #[test]
    fn garbage_is_refused() {
        let d = sample();
        for cut in [10, 100, d.len() / 2, d.len() - 3] {
            let _ = convert(&d[..cut], "", false);
        }
        let mut x = d.clone();
        let mut seed = 3u32;
        for _ in 0..300 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let i = (seed as usize >> 4) % x.len();
            x[i] ^= (seed >> 20) as u8 | 1;
            let _ = convert(&x, "", false);
        }
        assert!(convert(b"PK\x03\x04garbage", "", false).is_err());
    }

    #[test]
    fn base64_encodes() {
        let got: Vec<String> = [&b""[..], b"a", b"ab", b"abc", b"abcd"]
            .iter()
            .map(|s| base64(s))
            .collect();
        assert_eq!(got, ["", "YQ==", "YWI=", "YWJj", "YWJjZA=="]);
    }
}
