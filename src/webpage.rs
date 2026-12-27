// HTML files to EPUB 3, without dependencies, shared by the desktop app and
// the web app: saved pages, books in one file, and downloads from the
// Archive of Our Own with their title, author, tags and summary. Only the
// file itself is read: pictures count when they are inside it.
use crate::epub::{self, El, Error, Meta};
use crate::html;
use crate::pack;
use crate::txt::{self, Block, Book};
use std::collections::HashMap;

const PAGE: usize = 200_000;
const DEPTH: usize = 60;
const HEADS: [&str; 6] = ["h1", "h2", "h3", "h4", "h5", "h6"];
/// Elements taken apart when they hold headings or are longer than a page.
const BOXES: &[&str] = &[
    "div", "section", "article", "main", "header", "footer", "aside", "table", "thead", "tbody",
    "tfoot", "tr", "td", "th",
];
const INLINE: &[&str] = &[
    "a", "abbr", "b", "bdi", "bdo", "cite", "code", "del", "dfn", "em", "i", "img", "ins", "kbd",
    "mark", "q", "ruby", "s", "samp", "small", "span", "strong", "sub", "sup", "time", "u", "var",
    "wbr", "svg",
];
/// What a page's own styles may change: the look of the text, not the
/// layout, fonts or colours, which belong to the reader.
const PROPS: &[&str] = &[
    "text-align",
    "text-indent",
    "text-transform",
    "text-decoration",
    "font-style",
    "font-weight",
    "font-variant",
    "vertical-align",
    "white-space",
];
const TAGS_CSS: &str =
    "dl.tags{margin:1.5em 0}dl.tags dt{font-weight:bold}dl.tags dd{margin:0 0 .4em 1em}
blockquote{margin:1em 5%}
";

/// An HTML document, from its first bytes.
pub fn is_html(d: &[u8]) -> bool {
    let d = d.strip_prefix(b"\xef\xbb\xbf").unwrap_or(d);
    let at = d.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(0);
    let head = &d[at..d.len().min(at + 1000)];
    let starts = |s: &[u8]| head.len() >= s.len() && head[..s.len()].eq_ignore_ascii_case(s);
    starts(b"<!doctype html")
        || starts(b"<html")
        || (starts(b"<?xml") && html::find_ci(head, 0, b"<html").is_some())
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// The allowed declarations of a style.
fn declarations(s: &str) -> String {
    s.split(';')
        .filter_map(|d| {
            let (k, v) = d.split_once(':')?;
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            let ok = PROPS.contains(&k.as_str())
                && !v.is_empty()
                && v.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '-' | '%' | '!'));
            ok.then(|| format!("{k}:{v}"))
        })
        .collect::<Vec<_>>()
        .join(";")
}
/// The rules of a style sheet that only change the look of the text.
/// Rules for media and fonts are left out whole.
fn sheet(css: &str) -> String {
    let mut clean = String::new();
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        clean.push_str(&rest[..i]);
        rest = rest[i..].find("*/").map_or("", |j| &rest[i + j + 2..]);
    }
    clean.push_str(rest);
    let clean = clean.replace("<!--", "").replace("-->", "");
    let (mut out, mut rest) = (String::new(), clean.as_str());
    while let Some(open) = rest.find('{') {
        // "@import …;" and the like stand before the selector.
        let selector = rest[..open].rsplit(';').next().unwrap_or("").trim();
        let mut level = 0usize;
        let end = rest[open..]
            .char_indices()
            .find(|&(_, c)| {
                match c {
                    '{' => level += 1,
                    '}' => level -= 1,
                    _ => {}
                }
                level == 0
            })
            .map_or(rest.len(), |(j, _)| open + j);
        let body = &rest[open + 1..end];
        let plain = !selector.is_empty()
            && !body.contains('{')
            && selector
                .chars()
                .all(|c| c.is_alphanumeric() || " .#,>+~:*-_\n\r\t".contains(c));
        // Ids are renamed in the book, so rules for them would not work.
        if plain && !selector.contains('#') {
            let d = declarations(body);
            if !d.is_empty() {
                out.push_str(&format!("{}{{{d}}}\n", squash(selector)));
            }
        }
        rest = rest.get(end + 1..).unwrap_or("");
    }
    out
}

/// The name and value of each meta element of the head.
fn metas(head: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut i = 0;
    while let Some(at) = html::find_ci(head.as_bytes(), i, b"<meta") {
        let Some((tag, len)) = html::start_tag(&head[at..], false) else {
            break;
        };
        i = at + len;
        let get = |k: &str| {
            tag.attrs
                .iter()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.trim())
        };
        if let (Some(k), Some(v)) = (get("name").or(get("property")), get("content")) {
            if !v.is_empty() {
                out.entry(k.to_ascii_lowercase())
                    .or_insert_with(|| v.to_string());
            }
        }
    }
    out
}
fn iso_date(s: &str) -> String {
    let d: String = s.trim().chars().take(10).collect();
    let shape = |s: &str| {
        s.chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect::<String>()
    };
    match shape(&d).as_str() {
        "0000-00-00" | "0000-00" | "0000" => d,
        _ => String::new(),
    }
}

/// The document as well-formed XHTML with its elements.
struct Doc {
    xml: String,
    els: Vec<El>,
    /// How many headings come before each element.
    heads: Vec<usize>,
    /// A download from the Archive of Our Own.
    ao3: bool,
}
impl Doc {
    /// The index after an element's last descendant.
    fn next(&self, i: usize) -> usize {
        let end = self.els[i].end;
        self.els.partition_point(|e| e.start < end).max(i + 1)
    }
    fn heads_in(&self, a: usize, b: usize) -> usize {
        self.heads[b] - self.heads[a]
    }
    fn raw(&self, i: usize) -> &str {
        &self.xml[self.els[i].start..self.els[i].end]
    }
    fn inner(&self, i: usize) -> &str {
        &self.xml[self.els[i].inner.0..self.els[i].inner.1]
    }
    fn text(&self, i: usize) -> String {
        squash(&html::plain(self.inner(i)))
    }
    fn class(&self, i: usize, c: &str) -> bool {
        self.els[i]
            .attr("class")
            .is_some_and(|x| x.split_whitespace().any(|x| x == c))
    }
    fn id(&self, id: &str) -> Option<usize> {
        self.els.iter().position(|e| e.attr("id") == Some(id))
    }
    fn within(&self, i: usize, f: impl Fn(usize) -> bool) -> Option<usize> {
        (i + 1..self.next(i)).find(|&k| f(k))
    }
    fn anchor(&self, i: usize) -> Option<String> {
        let id = self.els[i].attr("id")?;
        Some(format!("<div id=\"{}\"></div>", html::escape(id)))
    }

    /// The blocks inside an element, or of the whole document.
    fn walk(&self, root: Option<usize>, depth: usize, out: &mut Vec<Block>) {
        let (mut pos, end, mut i, last) = match root {
            Some(r) => {
                let e = &self.els[r];
                (e.inner.0, e.inner.1, r + 1, self.next(r))
            }
            None => (0, self.xml.len(), 0, self.els.len()),
        };
        // Text outside paragraphs; two line breaks in a row start a new one.
        let mut loose = String::new();
        let flush = |loose: &mut String, out: &mut Vec<Block>| {
            let mut t = loose.trim();
            while let Some(x) = t.strip_suffix("<br/>") {
                t = x.trim_end();
            }
            if has_content(t) || t.contains(" id=\"") {
                out.push(Block::Html(format!("<p>{t}</p>")));
            }
            loose.clear();
        };
        while i < last {
            let e = &self.els[i];
            let next = self.next(i);
            loose.push_str(&self.xml[pos..e.start.max(pos)]);
            pos = e.end;
            let name = e.name.as_str();
            let heads = self.heads_in(i, next);
            if name == "br" {
                if loose.trim_end().ends_with("<br/>") {
                    flush(&mut loose, out);
                } else if !loose.trim().is_empty() {
                    loose.push_str("<br/>");
                }
            } else if INLINE.contains(&name) && heads == 0 {
                loose.push_str(self.raw(i));
            } else {
                flush(&mut loose, out);
                self.block(i, heads, depth, out);
            }
            i = next;
        }
        loose.push_str(&self.xml[pos.min(end)..end]);
        flush(&mut loose, out);
    }
    fn block(&self, i: usize, heads: usize, depth: usize, out: &mut Vec<Block>) {
        let name = self.els[i].name.as_str();
        // The contents are made again from the headings.
        if name == "nav" {
            return;
        }
        if let Some(l) = HEADS.iter().position(|h| *h == name) {
            let text = self.text(i);
            if text.is_empty() {
                if self.raw(i).contains("<img") {
                    out.push(Block::Html(format!(
                        "<div class=\"image\">{}</div>",
                        self.inner(i)
                    )));
                } else if let Some(a) = self.anchor(i) {
                    out.push(Block::Html(a));
                }
                return;
            }
            let mut level = l as u8 + 1;
            if self.ao3 {
                // Chapters are marked; other headings belong to their text.
                level = if self.class(i, "heading") || self.class(i, "toc-heading") {
                    2
                } else {
                    level.max(4)
                };
            }
            let mut inner = self.inner(i).trim().to_string();
            if let Some(id) = self.els[i].attr("id") {
                inner = format!("<span id=\"{}\"></span>{inner}", html::escape(id));
            }
            out.push(Block::Head(level, inner, text, ""));
            return;
        }
        let long = self.els[i].end - self.els[i].start > PAGE;
        let open = BOXES.contains(&name) || INLINE.contains(&name);
        if open && depth < DEPTH && (heads > 0 || long) {
            out.extend(self.anchor(i).map(Block::Html));
            self.walk(Some(i), depth + 1, out);
        } else if has_content(self.raw(i)) || name == "hr" {
            out.push(Block::Html(self.raw(i).to_string()));
        } else {
            out.extend(self.anchor(i).map(Block::Html));
        }
    }
}
fn has_content(s: &str) -> bool {
    s.contains("<img") || s.contains("<svg") || s.contains("<hr") || !html::plain(s).is_empty()
}
/// Pictures that are not in the file leave their description.
fn drop_pictures(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(i) = rest.find("<img") {
        out.push_str(&rest[..i]);
        let end = rest[i..].find("/>").map_or(rest.len(), |j| i + j + 2);
        let tag = &rest[i..end];
        if tag.contains(" src=\"images/") {
            out.push_str(tag);
        } else if let Some(a) = tag.split(" alt=\"").nth(1) {
            out.push_str(a.split('"').next().unwrap_or(""));
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

struct Parsed {
    meta: Meta,
    lang: String,
    blocks: Vec<Block>,
    files: Vec<pack::Item>,
    css: String,
}

/// The language code for a name on the Archive of Our Own.
fn language_code(name: &str) -> Option<&'static str> {
    const NAMES: &[(&str, &str)] = &[
        ("English", "en"),
        ("Русский", "ru"),
        ("Українська", "uk"),
        ("Беларуская", "be"),
        ("Français", "fr"),
        ("Deutsch", "de"),
        ("Español", "es"),
        ("Italiano", "it"),
        ("Polski", "pl"),
        ("Português brasileiro", "pt-BR"),
        ("Português europeu", "pt-PT"),
        ("Nederlands", "nl"),
        ("Svenska", "sv"),
        ("Suomi", "fi"),
        ("Dansk", "da"),
        ("Norsk", "no"),
        ("Čeština", "cs"),
        ("Magyar", "hu"),
        ("Türkçe", "tr"),
        ("Ελληνικά", "el"),
        ("Български", "bg"),
        ("Română", "ro"),
        ("Bahasa Indonesia", "id"),
        ("Tiếng Việt", "vi"),
        ("日本語", "ja"),
        ("한국어", "ko"),
        ("עברית", "he"),
        ("العربية", "ar"),
    ];
    if name.starts_with("中文") {
        return Some("zh");
    }
    NAMES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

/// The title page of a download from the Archive of Our Own, and its
/// details. None when the page is not built like one.
fn archive(d: &Doc) -> Option<(Meta, Vec<Block>)> {
    let preface = d.id("x-preface")?;
    let chapters = d.id("x-chapters")?;
    let info = d.within(preface, |k| d.class(k, "meta"))?;
    let h1 = d.within(info, |k| d.els[k].name == "h1")?;
    let mut m = Meta {
        title: d.text(h1),
        publisher: "Archive of Our Own".into(),
        ..Meta::default()
    };
    let byline = d.within(info, |k| d.class(k, "byline"));
    let links = |i: usize| -> Vec<usize> {
        (i + 1..d.next(i))
            .filter(|&k| d.els[k].name == "a")
            .collect()
    };
    if let Some(b) = byline {
        m.authors = links(b)
            .into_iter()
            .filter(|&k| d.els[k].attr("href").is_some_and(|h| h.contains("/users/")))
            .map(|k| d.text(k))
            .filter(|a| !a.is_empty())
            .collect();
        if m.authors.is_empty() {
            let t = d.text(b);
            let a = t.strip_prefix("by ").unwrap_or(&t);
            m.authors.extend((!a.is_empty()).then(|| a.to_string()));
        }
    }
    let list = d.within(info, |k| d.els[k].name == "dl");
    let mut label = String::new();
    for k in list.map_or(0..0, |l| l + 1..d.next(l)) {
        match d.els[k].name.as_str() {
            "dt" => label = d.text(k).trim_end_matches(':').to_string(),
            "dd" => match label.as_str() {
                "Fandom" | "Fandoms" | "Relationship" | "Relationships" | "Additional Tag"
                | "Additional Tags" => {
                    for a in links(k) {
                        let t = d.text(a);
                        if !t.is_empty() && !m.subjects.contains(&t) {
                            m.subjects.push(t);
                        }
                    }
                }
                "Series" => {
                    // "Part 2 of Name", the first of them.
                    let t = d.text(k);
                    if let Some(&a) = links(k).first() {
                        m.series = d.text(a);
                        m.series_index = t
                            .strip_prefix("Part ")
                            .map(|n| n.chars().take_while(char::is_ascii_digit).collect())
                            .unwrap_or_default();
                    }
                }
                "Language" => {
                    m.language = language_code(&d.text(k)).unwrap_or_default().into();
                }
                "Stats" => {
                    if let Some((_, r)) = d.text(k).split_once("Published: ") {
                        m.date = iso_date(r);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    let mut out = vec![Block::Head(
        1,
        d.inner(h1).trim().to_string(),
        m.title.clone(),
        "book-title",
    )];
    if let Some(b) = byline {
        out.push(Block::Html(format!(
            "<p class=\"author\">{}</p>",
            d.inner(b).trim()
        )));
    }
    let mut k = info + 1;
    let mut summary = false;
    while k < d.next(info) {
        if k != h1 && Some(k) != byline && Some(k) != list {
            if d.els[k].name == "p" {
                summary = d.text(k) == "Summary";
                out.push(Block::Html(format!(
                    "<p class=\"l\"><strong>{}</strong></p>",
                    d.inner(k)
                )));
            } else {
                if summary && m.description.is_empty() {
                    m.description = html::plain(d.inner(k));
                }
                d.block(k, 0, DEPTH, &mut out);
            }
        }
        k = d.next(k);
    }
    out.extend(list.map(|l| Block::Html(d.raw(l).to_string())));
    let message = d.within(preface, |k| d.class(k, "message"));
    out.extend(message.map(|k| Block::Html(d.raw(k).to_string())));
    // What comes after the preface: chapters and the afterword.
    d.walk(Some(chapters), 0, &mut out);
    if let Some(a) = d.id("x-afterword") {
        d.walk(Some(a), 0, &mut out);
    }
    Some((m, out))
}

fn parse(data: &[u8], name: &str) -> Parsed {
    let (src, _) = txt::decode(data);
    let mut files: Vec<pack::Item> = vec![];
    let mut seen: HashMap<u32, String> = HashMap::new();
    let mut hook = |tag: &str, attrs: &mut Vec<(String, String)>| {
        // Named anchors and ids get a prefix, away from the ids of the book.
        if tag == "a" && !attrs.iter().any(|(n, _)| n == "id") {
            if let Some((n, _)) = attrs.iter_mut().find(|(n, v)| n == "name" && !v.is_empty()) {
                *n = "id".into();
            }
        }
        let id = |v: &str| format!("x-{}", v.split_whitespace().collect::<Vec<_>>().join("_"));
        for (n, v) in attrs.iter_mut() {
            match n.as_str() {
                "id" if !v.trim().is_empty() => *v = id(v),
                "href" => {
                    let l = v.trim().to_ascii_lowercase();
                    if let Some(to) = v.trim().strip_prefix('#').filter(|t| !t.is_empty()) {
                        *v = txt::target(&html::escape(&id(&epub::percent_decode(to))));
                    } else if !["http://", "https://", "mailto:"]
                        .iter()
                        .any(|p| l.starts_with(p))
                    {
                        // Other files are not in the book.
                        n.clear();
                    }
                }
                "src" | "xlink:href" => {
                    let found = v
                        .trim()
                        .strip_prefix("data:")
                        .and_then(|v| v.split_once(";base64,"))
                        .map(|(_, b)| crate::fb2::base64(&epub::percent_decode(b)))
                        .and_then(|b| crate::mobi::sniff(&b).map(|s| (b, s)));
                    if let Some((bytes, (media, ext))) = found {
                        let next = format!("images/img{:04}.{ext}", files.len() + 1);
                        let path = seen.entry(epub::crc32(&bytes)).or_insert_with(|| {
                            files.push(pack::Item {
                                path: next.clone(),
                                media: media.into(),
                                bytes,
                            });
                            next
                        });
                        *v = path.clone();
                    } else {
                        n.clear();
                    }
                }
                "style" => {
                    *v = declarations(v);
                    if v.is_empty() {
                        n.clear();
                    }
                }
                _ => {}
            }
        }
        attrs.retain(|(n, _)| !n.is_empty());
    };
    let page = html::xhtml(&src, usize::MAX, &mut hook);
    let head = &src[..html::find_ci(src.as_bytes(), 0, b"<body")
        .unwrap_or(src.len().min(50_000))
        .min(src.len())];
    let head_metas = metas(head_part(head));
    let xml = drop_pictures(&page.pieces.concat());
    let els = epub::parse(&xml);
    let mut heads = vec![0];
    for e in &els {
        heads.push(heads[heads.len() - 1] + usize::from(HEADS.contains(&e.name.as_str())));
    }
    let mut d = Doc {
        xml,
        els,
        heads,
        ao3: src.contains("archiveofourown.org"),
    };
    let all = squash(&html::plain(&d.xml));
    let from_text = txt::language(&all.chars().take(100_000).collect::<String>());

    if d.ao3 {
        if let Some((mut meta, blocks)) = archive(&d) {
            if meta.language.is_empty() {
                meta.language = from_text;
            }
            return Parsed {
                lang: meta.language.clone(),
                meta,
                blocks,
                files,
                css: TAGS_CSS.into(),
            };
        }
        d.ao3 = false;
    }

    // The one main part of a page, when most of the text is in it.
    let root = ["main", "article"].into_iter().find_map(|n| {
        let mut found = (0..d.els.len()).filter(|&i| d.els[i].name == n);
        let i = found.next()?;
        (found.next().is_none() && d.text(i).len() * 5 >= all.len() * 2).then_some(i)
    });
    let mut blocks = vec![];
    d.walk(root, 0, &mut blocks);
    if !blocks.iter().any(|b| matches!(b, Block::Head(..))) {
        plain_headings(&mut blocks);
    }

    let get = |k: &[&str]| {
        k.iter()
            .find_map(|k| head_metas.get(*k))
            .map(|v| squash(v))
            .unwrap_or_default()
    };
    let (file_title, file_authors) = txt::from_name(name);
    let mut meta = Meta {
        title: page.title.clone(),
        description: get(&[
            "dc.description",
            "dcterms.description",
            "description",
            "og:description",
        ]),
        publisher: get(&["dc.publisher", "dcterms.publisher"]),
        date: iso_date(&get(&[
            "dc.date",
            "dcterms.date",
            "dcterms.issued",
            "article:published_time",
        ])),
        ..Meta::default()
    };
    let author = get(&["author", "dc.creator", "dcterms.creator", "article:author"]);
    if !author.contains("://") {
        meta.authors = author
            .split(';')
            .map(squash)
            .filter(|a| !a.is_empty())
            .collect();
    }
    if let Some(t) = [
        "The Project Gutenberg eBook of ",
        "The Project Gutenberg EBook of ",
    ]
    .iter()
    .find_map(|p| meta.title.strip_prefix(p))
    {
        let (t, a) = t.rsplit_once(", by ").unwrap_or((t, ""));
        if meta.authors.is_empty() && !a.is_empty() {
            meta.authors.push(a.trim_end_matches('.').to_string());
        }
        meta.title = t.trim_end_matches('.').to_string();
    }
    if let Some(t) = meta.title.strip_suffix(" | Project Gutenberg") {
        meta.title = t.to_string();
        // "Austen, Jane, 1775-1817"
        for a in &mut meta.authors {
            let p: Vec<&str> = a.split(", ").collect();
            if p.len() > 1
                && p[2..]
                    .iter()
                    .all(|x| x.contains(|c: char| c.is_ascii_digit()))
            {
                *a = format!("{} {}", p[1], p[0]);
            }
        }
    }
    if meta.title.is_empty() {
        let first = blocks.iter().find_map(|b| match b {
            Block::Head(1, _, t, _) => Some(t.clone()),
            _ => None,
        });
        meta.title = first.unwrap_or(file_title);
        if meta.authors.is_empty() {
            meta.authors = file_authors;
        }
    }
    let declared = html_lang(&src);
    // Editors often leave "en" in pages in other languages.
    let lang = match declared {
        Some(l) if !(l.starts_with("en") && from_text != "en") => l,
        _ => from_text,
    };
    meta.language = lang.clone();

    // The book's own title at the top is not a chapter.
    let ones = |b: &Block| matches!(b, Block::Head(1, ..));
    let count = blocks.iter().filter(|b| ones(b)).count();
    let total = blocks
        .iter()
        .filter(|b| matches!(b, Block::Head(..)))
        .count();
    if let Some(Block::Head(l, _, t, class)) =
        blocks.iter_mut().find(|b| matches!(b, Block::Head(..)))
    {
        if total > 1 && *l == 1 && (count == 1 || t.to_lowercase() == meta.title.to_lowercase()) {
            *class = "book-title";
        }
    }
    let css = page
        .styles
        .iter()
        .map(|s| sheet(s))
        .collect::<Vec<_>>()
        .concat();
    Parsed {
        meta,
        lang,
        blocks,
        files,
        css: format!("blockquote{{margin:1em 5%}}\n{css}"),
    }
}
/// The part before the first element of the text, when there is no body tag.
fn head_part(s: &str) -> &str {
    let end = html::find_ci(s.as_bytes(), 0, b"</head").unwrap_or(s.len());
    &s[..end]
}
fn html_lang(src: &str) -> Option<String> {
    let at = html::find_ci(&src.as_bytes()[..src.len().min(5000)], 0, b"<html")?;
    let (tag, _) = html::start_tag(&src[at..], false)?;
    let l = tag
        .attrs
        .iter()
        .find(|(n, v)| (n == "lang" || n == "xml:lang") && !v.trim().is_empty())?
        .1
        .trim()
        .to_string();
    (l.len() <= 12 && l.len() >= 2 && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .then_some(l)
}
/// A page without headings: short paragraphs like "Chapter 1" become ones.
fn plain_headings(blocks: &mut [Block]) {
    let plains: Vec<String> = blocks
        .iter()
        .map(|b| match b {
            Block::Html(h) => squash(&html::plain(h)),
            Block::Head(_, _, t, _) => t.clone(),
        })
        .collect();
    let mut rank: Vec<u8> = blocks
        .iter()
        .zip(&plains)
        .map(|(b, p)| match b {
            Block::Html(h) if h.starts_with("<p") && p.chars().count() <= 80 => {
                txt::heading_pattern(p).unwrap_or(0)
            }
            _ => 0,
        })
        .collect();
    let no = vec![false; plains.len()];
    txt::settle(&plains, &mut rank, &no, &no, &|_| false, 0);
    for ((b, p), r) in blocks.iter_mut().zip(plains).zip(rank) {
        if r > 0 {
            *b = Block::Head(r, html::escape(&p), p, "");
        }
    }
}

/// An EPUB 3 made from an HTML file.
pub fn convert(d: &[u8], name: &str, modified: &str, ru: bool) -> Result<Vec<u8>, Error> {
    let p = parse(d, name);
    txt::assemble(
        Book {
            meta: p.meta,
            lang: p.lang,
            uid: format!("booksplice-html:{:08x}", epub::crc32(d)),
            blocks: p.blocks,
            notes: vec![],
            files: p.files,
            cover: None,
            css: p.css,
        },
        modified,
        ru,
    )
}
/// The metadata without converting the text.
pub fn describe(d: &[u8], name: &str) -> Meta {
    parse(d, name).meta
}

// BOOKSPLICE_HTML_LIST: a file with one HTML path per line;
// BOOKSPLICE_HTML_OUT: where the EPUBs go. Sources are only read.
#[test]
#[ignore]
fn corpus() {
    let (Some(list), Some(out)) = (
        std::env::var_os("BOOKSPLICE_HTML_LIST"),
        std::env::var_os("BOOKSPLICE_HTML_OUT"),
    ) else {
        return;
    };
    let words = |s: &str| html::plain(s).split_whitespace().count();
    for line in std::fs::read_to_string(list).unwrap().lines() {
        let data = std::fs::read(line).unwrap();
        let name = line.rsplit('/').next().unwrap();
        let t = std::time::Instant::now();
        let e = convert(&data, name, "2026-12-27T00:00:00Z", true).unwrap();
        let ms = t.elapsed().as_millis();
        let pages = txt::tests::check_epub(&e);
        let b = epub::open(&e).unwrap();
        let (src, _) = txt::decode(&data);
        let body = html::xhtml(&src, usize::MAX, &mut |_, _| {})
            .pieces
            .concat();
        let kept: usize = pages
            .iter()
            .filter(|(n, _)| n.contains("part"))
            .map(|(_, s)| words(s.split("<body").nth(1).unwrap()))
            .sum();
        eprintln!(
            "{name}: {ms} ms, words {} -> {kept}, pages {}, {:?}\n  toc {:?}",
            words(&body),
            pages.len(),
            b.meta,
            b.toc
                .iter()
                .map(|t| (t.depth, &t.title))
                .collect::<Vec<_>>(),
        );
        std::fs::write(std::path::Path::new(&out).join(format!("{name}.epub")), e).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::txt::tests::check_epub;

    const NOW: &str = "2026-12-27T10:00:00Z";
    fn make(s: &str) -> (epub::Book, String) {
        let e = convert(s.as_bytes(), "Some Name.html", NOW, false).unwrap();
        let all = check_epub(&e)
            .into_iter()
            .filter(|(n, _)| n.contains("part"))
            .map(|(_, s)| s)
            .collect();
        (epub::open(&e).unwrap(), all)
    }
    fn titles(b: &epub::Book) -> Vec<(usize, &str)> {
        b.toc.iter().map(|t| (t.depth, t.title.as_str())).collect()
    }

    #[test]
    fn archive_download() {
        let s = r##"<!DOCTYPE html><html xml:lang="en" lang="en"><head><title>Work - Jane - Fandom</title>
<style>.toc-heading{display:none}</style></head><body><div id="preface"><h2 class="toc-heading">Preface</h2>
<p class="message"><b>Work</b><br />Posted at <a href="https://archiveofourown.org/works/1">https://archiveofourown.org/works/1</a>.</p>
<div class="meta"><dl class="tags"><dt>Rating:</dt><dd><a href="https://archiveofourown.org/tags/T">Teen</a></dd>
<dt>Fandoms:</dt><dd><a href="https://archiveofourown.org/tags/A">A &amp; B</a>, <a href="https://archiveofourown.org/tags/C">C</a></dd>
<dt>Characters:</dt><dd><a href="https://archiveofourown.org/tags/X">X</a></dd>
<dt>Additional Tags:</dt><dd><a href="https://archiveofourown.org/tags/F">Fluff</a></dd>
<dt>Language:</dt><dd>Русский</dd>
<dt>Series:</dt><dd>Part 2 of <a href="https://archiveofourown.org/series/5">Long Road</a></dd>
<dt>Stats:</dt><dd>Published: 2026-11-28 Words: 10</dd></dl>
<h1>Work</h1><div class="byline">by <a rel="author" href="https://archiveofourown.org/users/j/pseuds/Jane">Jane (j)</a></div>
<p>Summary</p><blockquote class="userstuff"><p>One.</p><p>Two.</p></blockquote></div></div>
<div id="chapters" class="userstuff"><div class="meta group"><h2 class="heading">Chapter 1: Start</h2>
<div class="endnote-link">See <a href="#endnotes1">notes</a></div></div>
<div class="userstuff"><h1>Shouted</h1><p>First text.</p><hr><p class="sms">Hi</p></div>
<div class="meta" id="endnotes1"><p>Chapter End Notes</p><blockquote><p>Bye</p></blockquote></div>
<div class="meta group"><h2 class="heading">Chapter 2</h2></div><div class="userstuff"><p>Second text.</p></div></div>
<div id="afterword"><h2 class="toc-heading">Afterword</h2><p class="message">Please comment</p></div></body></html>"##;
        let (b, all) = make(s);
        let m = &b.meta;
        assert_eq!(m.title, "Work");
        assert_eq!(m.authors, ["Jane (j)"]);
        assert_eq!(
            (m.series.as_str(), m.series_index.as_str()),
            ("Long Road", "2")
        );
        assert_eq!((m.language.as_str(), m.date.as_str()), ("ru", "2026-11-28"));
        assert_eq!(m.subjects, ["A & B", "C", "Fluff"]);
        assert_eq!(m.description, "One. Two.");
        assert_eq!(
            titles(&b),
            [
                (0, "Chapter 1: Start"),
                (1, "Shouted"),
                (0, "Chapter 2"),
                (0, "Afterword")
            ]
        );
        assert!(!all.contains("Preface") && !all.contains("display"));
        assert!(all.contains("part0001.xhtml#x-endnotes1") && all.contains("class=\"sms\""));
        for t in [
            "First text.",
            "Second text.",
            "Teen",
            "Please comment",
            "Bye",
        ] {
            assert_eq!(all.matches(t).count(), 1, "{t}");
        }
    }

    #[test]
    fn pages_and_books() {
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
        let s = format!(
            r##"<html lang="fr"><head><title>Mon livre</title><meta name="Author" content="Anne B; Karl D">
<meta name=description content="Une histoire"><style>@import url(x.css); @media print{{p{{text-align:left}}}}
p.i{{font-style:italic;color:red;position:fixed}} .b{{background:url(a.png)}}</style></head>
<body><nav><a href="#c1">Un</a></nav><div class="wrap"><h1>Mon livre</h1><div><h2 id="c1">Un</h2>
Loose <i>text</i><br><br>next<br>line<p class="i" style="color:red;text-align:center">Para &eacute;
<img src="data:image/png;base64,{png}" alt="dot"><img src="far.jpg" alt="far away"></div>
<section><h2>Deux</h2><p><a href="#c1">back</a> <a href="other.html">other</a> <a href="https://e.org/">web</a>
<script>alert(1)</script></section></div></body></html>"##
        );
        let (b, all) = make(&s);
        assert_eq!(b.meta.title, "Mon livre");
        assert_eq!(b.meta.authors, ["Anne B", "Karl D"]);
        assert_eq!(b.meta.language, "fr");
        assert_eq!(b.meta.description, "Une histoire");
        assert_eq!(titles(&b), [(0, "Un"), (0, "Deux")]);
        assert!(all.contains("<p>Loose <i>text</i></p>"), "{all}");
        assert!(all.contains("<p>next<br/>line</p>"));
        assert!(all.contains("src=\"images/img0001.png\"") && all.contains("far away"));
        assert!(all.contains("#x-c1") && !all.contains("other.html") && !all.contains("alert"));
        assert!(all.contains("style=\"text-align:center\""));
        assert_eq!(
            sheet("@import url(x); @media print{p{text-align:left}} /* { */ p.i{font-style:italic;color:red} .b{background:url(a)}"),
            "p.i{font-style:italic}\n"
        );
    }

    #[test]
    fn without_headings_or_title() {
        let text = "Слова и ещё слова. ".repeat(40);
        let s = format!("<p>Глава 1<p>{text}<p>Глава 2<p>{text}");
        let e = convert(s.as_bytes(), "Анна Петрова - Лес.html", NOW, true).unwrap();
        check_epub(&e);
        let b = epub::open(&e).unwrap();
        assert_eq!(
            (b.meta.title.as_str(), b.meta.language.as_str()),
            ("Лес", "ru")
        );
        assert_eq!(b.meta.authors, ["Анна Петрова"]);
        assert_eq!(titles(&b), [(0, "Глава 1"), (0, "Глава 2")]);
        let g = "<html><head><title>Emma | Project Gutenberg</title><meta name='dc.creator' content='Austen, Jane, 1775-1817'></head><body>x</body></html>";
        let m = describe(g.as_bytes(), "a.html");
        assert_eq!(
            (m.title.as_str(), m.authors[0].as_str()),
            ("Emma", "Jane Austen")
        );
        // An old page in Windows-1251.
        let mut old = b"<HTML><TITLE>".to_vec();
        old.extend([0xcb, 0xe5, 0xf1]);
        old.extend(b"</TITLE><BODY>");
        for _ in 0..20 {
            old.extend([0xcf, 0xf0, 0xe8, 0xe2, 0xe5, 0xf2, b' ']);
        }
        assert_eq!(describe(&old, "a.htm").title, "Лес");
    }

    #[test]
    fn hostile() {
        let deep = "<div>".repeat(20_000) + "<h1>x</h1>text";
        let long = format!("<div>{}</div>", "<p>word</p>".repeat(60_000));
        for s in [
            "<html><body>x</b></i><h1><h2>y",
            "<html><body><table><tr><td><h1>a</h1>b<tr>c</table>",
            "<html><body><a name='h1'>z</a><h1 id=h1>q</h1><a href='#a\"b<'>w</a>",
            "<html><body><b><h1>a</h1></b><img src='data:;base64,!!'>t",
            "<html><body><svg><image xlink:href='http://x/y.png'/></svg>text",
            deep.as_str(),
            long.as_str(),
        ] {
            check_epub(&convert(s.as_bytes(), "a.html", NOW, false).unwrap());
        }
        for s in ["{}}}{ a{", "/* {", "a{b{c}", "}{"] {
            sheet(s);
        }
        assert!(convert(b"<html></html>", "a.html", NOW, false).is_err());
        assert!(is_html(b"\xef\xbb\xbf \n<!DOCTYPE HTML>") && !is_html(b"<FictionBook>"));
    }
}
