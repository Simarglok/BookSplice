// A quick check of an EPUB before it is saved: strict XML, files the package
// lists but lacks, links between its files, the table of contents and the
// cover. It is not EPUBCheck; it looks for what makes readers fail or show a
// book badly. Shared by the desktop app, the MCP server and epub.wasm.
use crate::epub::{self, Book};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    /// "xml", "missing", "links", "toc" or "cover".
    pub kind: &'static str,
    pub ru: String,
    pub en: String,
}
impl Issue {
    pub fn text(&self, ru: bool) -> &str {
        if ru {
            &self.ru
        } else {
            &self.en
        }
    }
}

// What is wrong with a document, in both languages.
#[derive(Debug, PartialEq)]
enum Bad {
    Char,
    Encoding,
    Unterminated(&'static str, &'static str),
    Name,
    Attr(String),
    Duplicate(String),
    Entity(String),
    Mismatch(String, String),
    Stray(String),
    Unclosed(String),
    Outside,
    Roots,
    Empty,
}
impl Bad {
    fn say(&self, ru: bool) -> String {
        match (self, ru) {
            (Bad::Char, true) => "недопустимый управляющий символ".into(),
            (Bad::Char, false) => "a control character that XML forbids".into(),
            (Bad::Encoding, true) => "текст не в UTF-8".into(),
            (Bad::Encoding, false) => "the text is not UTF-8".into(),
            (Bad::Unterminated(w, _), true) => format!("не закончен {w}"),
            (Bad::Unterminated(_, w), false) => format!("an unfinished {w}"),
            (Bad::Name, true) => "неправильное имя тега".into(),
            (Bad::Name, false) => "a bad tag name".into(),
            (Bad::Attr(t), true) => format!("неправильный атрибут в <{t}>"),
            (Bad::Attr(t), false) => format!("a bad attribute in <{t}>"),
            (Bad::Duplicate(a), true) => format!("атрибут {a} повторяется"),
            (Bad::Duplicate(a), false) => format!("the attribute {a} repeats"),
            (Bad::Entity(e), true) => format!("неизвестная сущность {e}"),
            (Bad::Entity(e), false) => format!("an unknown entity {e}"),
            (Bad::Mismatch(a, b), true) => format!("<{a}> закрыт тегом </{b}>"),
            (Bad::Mismatch(a, b), false) => format!("<{a}> is closed by </{b}>"),
            (Bad::Stray(t), true) => format!("лишний </{t}>"),
            (Bad::Stray(t), false) => format!("a stray </{t}>"),
            (Bad::Unclosed(t), true) => format!("<{t}> не закрыт"),
            (Bad::Unclosed(t), false) => format!("<{t}> is never closed"),
            (Bad::Outside, true) => "текст вне корневого элемента".into(),
            (Bad::Outside, false) => "text outside the root element".into(),
            (Bad::Roots, true) => "несколько корневых элементов".into(),
            (Bad::Roots, false) => "several root elements".into(),
            (Bad::Empty, true) => "документ пустой".into(),
            (Bad::Empty, false) => "the document is empty".into(),
        }
    }
}

/// Ids and outgoing links of a well-formed document.
#[derive(Default, Debug)]
pub(crate) struct Doc {
    pub ids: HashSet<String>,
    pub links: Vec<String>,
}

fn name_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == ':' || (c as u32) > 0x7f
}
fn name_char(c: char) -> bool {
    name_start(c) || c.is_ascii_digit() || c == '-' || c == '.' || c == '\u{b7}'
}
fn name_at(s: &str, i: usize) -> usize {
    let mut end = i;
    for (k, c) in s[i..].char_indices() {
        if if k == 0 { name_start(c) } else { name_char(c) } {
            end = i + k + c.len_utf8();
        } else {
            break;
        }
    }
    end
}
fn space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}
// The entity at s[i] ('&'), its length if it is valid here.
fn entity(s: &str, i: usize, named: &dyn Fn(&str) -> bool) -> Result<usize, Bad> {
    let rest = &s[i + 1..];
    let semi = rest.bytes().take(40).position(|b| b == b';');
    let bad = || {
        let shown: String = match semi {
            Some(k) => s[i..i + k + 2].into(),
            None => s[i..]
                .chars()
                .take(8)
                .take_while(|c| !c.is_whitespace() && *c != '<')
                .collect(),
        };
        Bad::Entity(shown)
    };
    let Some(semi) = semi else { return Err(bad()) };
    let name = &rest[..semi];
    let ok = if let Some(n) = name.strip_prefix('#') {
        let v = match n.strip_prefix('x') {
            Some(h) => u32::from_str_radix(h, 16).ok(),
            None => n.parse().ok(),
        };
        v.and_then(char::from_u32)
            .is_some_and(|c| (c as u32) >= 0x20 || matches!(c, '\t' | '\n' | '\r'))
    } else {
        matches!(name, "amp" | "lt" | "gt" | "quot" | "apos")
            || (!name.is_empty() && name.chars().all(|c| c.is_alphanumeric()) && named(name))
    };
    if ok {
        Ok(semi + 2)
    } else {
        Err(bad())
    }
}

/// Parses a document strictly. The error is the byte offset and what is
/// wrong there.
fn parse(s: &str, links: bool) -> Result<Doc, (usize, Bad)> {
    if let Some(p) = s
        .bytes()
        .position(|b| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r'))
    {
        return Err((p, Bad::Char));
    }
    let b = s.as_bytes();
    let mut doc = Doc::default();
    let mut stack: Vec<(&str, usize)> = vec![];
    let mut root = false;
    // Named entities a DOCTYPE brings: the XHTML DTDs (which readers know)
    // or an internal subset.
    let mut xhtml_dtd = false;
    let mut declared: HashSet<String> = HashSet::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'<' {
            let next = s[i..].find(['<', '&']).map_or(b.len(), |k| i + k);
            if stack.is_empty() && !s[i..next].bytes().all(space) {
                return Err((i, Bad::Outside));
            }
            if next < b.len() && b[next] == b'&' {
                let named = |n: &str| xhtml_dtd || declared.contains(n);
                i = next + entity(s, next, &named).map_err(|e| (next, e))?;
                if stack.is_empty() {
                    return Err((next, Bad::Outside));
                }
            } else {
                i = next;
            }
            continue;
        }
        let rest = &s[i..];
        if let Some(body) = rest.strip_prefix("<!--") {
            let end = body
                .find("-->")
                .ok_or((i, Bad::Unterminated("комментарий", "comment")))?;
            i += 4 + end + 3;
        } else if rest.starts_with("<![CDATA[") {
            if stack.is_empty() {
                return Err((i, Bad::Outside));
            }
            let end = rest
                .find("]]>")
                .ok_or((i, Bad::Unterminated("CDATA", "CDATA")))?;
            i += end + 3;
        } else if rest.starts_with("<!DOCTYPE") || rest.starts_with("<!doctype") {
            if root {
                return Err((i, Bad::Roots));
            }
            // The internal subset may hold '>' inside brackets.
            let mut k = 9;
            let mut depth = 0;
            let mut quote = 0u8;
            loop {
                let Some(&c) = rest.as_bytes().get(k) else {
                    return Err((i, Bad::Unterminated("DOCTYPE", "DOCTYPE")));
                };
                if quote != 0 {
                    if c == quote {
                        quote = 0
                    }
                } else if c == b'"' || c == b'\'' {
                    quote = c
                } else if c == b'[' {
                    depth += 1
                } else if c == b']' {
                    depth -= 1
                } else if c == b'>' && depth <= 0 {
                    break;
                }
                k += 1;
            }
            let dt = &rest[..k];
            xhtml_dtd = dt.contains("-//W3C//DTD XHTML") || dt.contains("-//W3C//ENTITIES");
            for part in dt.split("<!ENTITY").skip(1) {
                if let Some(n) = part.split_whitespace().next() {
                    declared.insert(n.to_string());
                }
            }
            i += k + 1;
        } else if rest.starts_with("<?") {
            let end = rest
                .find("?>")
                .ok_or((i, Bad::Unterminated("<?…?>", "<?…?>")))?;
            i += end + 2;
        } else if rest.starts_with("</") {
            let n = name_at(s, i + 2);
            if n == i + 2 {
                return Err((i, Bad::Name));
            }
            let name = &s[i + 2..n];
            let mut k = n;
            while k < b.len() && space(b[k]) {
                k += 1
            }
            if b.get(k) != Some(&b'>') {
                return Err((i, Bad::Unterminated("тег", "tag")));
            }
            match stack.pop() {
                Some((open, _)) if open == name => {}
                Some((open, _)) => return Err((i, Bad::Mismatch(open.into(), name.into()))),
                None => return Err((i, Bad::Stray(name.into()))),
            }
            i = k + 1;
        } else {
            let n = name_at(s, i + 1);
            if n == i + 1 {
                return Err((i, Bad::Name));
            }
            let name = &s[i + 1..n];
            if stack.is_empty() && root {
                return Err((i, Bad::Roots));
            }
            let local = name.rsplit(':').next().unwrap_or(name);
            let mut k = n;
            let mut seen: Vec<&str> = vec![];
            let empty;
            loop {
                let before = k;
                while k < b.len() && space(b[k]) {
                    k += 1
                }
                match b.get(k) {
                    None => return Err((i, Bad::Unterminated("тег", "tag"))),
                    Some(b'>') => {
                        empty = false;
                        k += 1;
                        break;
                    }
                    Some(b'/') if b.get(k + 1) == Some(&b'>') => {
                        empty = true;
                        k += 2;
                        break;
                    }
                    _ => {}
                }
                let an = name_at(s, k);
                if an == k || before == k {
                    return Err((i, Bad::Attr(name.into())));
                }
                let attr = &s[k..an];
                k = an;
                while k < b.len() && space(b[k]) {
                    k += 1
                }
                if b.get(k) != Some(&b'=') {
                    return Err((i, Bad::Attr(name.into())));
                }
                k += 1;
                while k < b.len() && space(b[k]) {
                    k += 1
                }
                let q = match b.get(k) {
                    Some(&q @ (b'"' | b'\'')) => q,
                    _ => return Err((i, Bad::Attr(name.into()))),
                };
                let close = s[k + 1..]
                    .find(q as char)
                    .map(|e| k + 1 + e)
                    .ok_or((i, Bad::Unterminated("тег", "tag")))?;
                let value = &s[k + 1..close];
                if value.contains('<') {
                    return Err((i, Bad::Attr(name.into())));
                }
                let mut v = 0;
                while let Some(a) = value[v..].find('&') {
                    let named = |n: &str| xhtml_dtd || declared.contains(n);
                    let at = k + 1 + v + a;
                    v += a + entity(s, at, &named).map_err(|e| (at, e))?;
                }
                if seen.contains(&attr) {
                    return Err((i, Bad::Duplicate(attr.into())));
                }
                seen.push(attr);
                let alocal = attr.rsplit(':').next().unwrap_or(attr);
                if attr == "id" || attr == "xml:id" || (local == "a" && attr == "name") {
                    doc.ids.insert(epub::unescape(value));
                }
                if links && matches!(alocal, "href" | "src" | "poster") && !matches!(local, "base")
                    || links && local == "object" && attr == "data"
                {
                    doc.links.push(epub::unescape(value));
                }
                k = close + 1;
            }
            root = true;
            if !empty {
                stack.push((name, i));
            }
            i = k;
        }
    }
    if let Some((t, at)) = stack.pop() {
        return Err((at, Bad::Unclosed(t.into())));
    }
    if !root {
        return Err((0, Bad::Empty));
    }
    Ok(doc)
}

/// Text of a document file: UTF-8 or UTF-16 with a byte order mark.
fn decode(raw: &[u8]) -> Option<String> {
    if let Some(r) = raw.strip_prefix(b"\xef\xbb\xbf") {
        return String::from_utf8(r.to_vec()).ok();
    }
    if raw.starts_with(b"\xff\xfe") || raw.starts_with(b"\xfe\xff") {
        return Some(crate::fb2::utf16(&raw[2..], raw[0] == 0xff));
    }
    String::from_utf8(raw.to_vec()).ok()
}
fn short(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
fn line(s: &str, at: usize) -> usize {
    s.as_bytes()[..at.min(s.len())]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}
fn xml_kind(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".xhtml", ".html", ".htm", ".xml", ".opf", ".ncx", ".svg"]
        .iter()
        .any(|e| n.ends_with(e))
}
// Has a scheme like "http:" or "mailto:", so it leaves the book.
fn external(href: &str) -> bool {
    let cut = href.find(['/', '?', '#']).unwrap_or(href.len());
    href[..cut].contains(':') || href.starts_with("//")
}
fn examples(list: &[String]) -> String {
    let mut s = list.iter().take(3).cloned().collect::<Vec<_>>().join("; ");
    if list.len() > 3 {
        s.push_str("; …")
    }
    s
}
fn plural(n: usize, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
    let (d, h) = (n % 10, n % 100);
    if d == 1 && h != 11 {
        one
    } else if (2..=4).contains(&d) && !(12..=14).contains(&h) {
        few
    } else {
        many
    }
}

/// What a reader may stumble on in this EPUB, worst first.
pub fn check(d: &[u8], book: &Book) -> Vec<Issue> {
    let names: HashSet<&str> = book.entries.iter().map(|e| e.name.as_str()).collect();
    let mut docs: HashMap<String, Doc> = HashMap::new();
    let mut xml_bad: Vec<(String, String, String)> = vec![];
    for e in &book.entries {
        if !xml_kind(&e.name) || book.damaged.contains(&e.name) {
            continue;
        }
        let Ok(raw) = epub::read(d, e) else { continue };
        let links = !e.name.to_ascii_lowercase().ends_with(".opf");
        let result = match decode(&raw) {
            Some(s) => parse(&s, links).map_err(|(at, bad)| (line(&s, at), bad)),
            None => Err((1, Bad::Encoding)),
        };
        match result {
            Ok(doc) => {
                docs.insert(e.name.clone(), doc);
            }
            Err((ln, bad)) => xml_bad.push((
                format!("{}, строка {ln}: {}", short(&e.name), bad.say(true)),
                format!("{}, line {ln}: {}", short(&e.name), bad.say(false)),
                e.name.clone(),
            )),
        }
    }
    let mut out = vec![];
    if !xml_bad.is_empty() {
        let n = xml_bad.len();
        let ru: Vec<String> = xml_bad.iter().map(|x| x.0.clone()).collect();
        let en: Vec<String> = xml_bad.iter().map(|x| x.1.clone()).collect();
        out.push(Issue {
            kind: "xml",
            ru: format!(
                "Ошибки XML в {n} {}: читалки могут не открыть эти страницы. {}",
                plural(n, "файле", "файлах", "файлах"),
                examples(&ru)
            ),
            en: format!(
                "XML errors in {n} file{}: readers may not open these pages. {}",
                if n == 1 { "" } else { "s" },
                examples(&en)
            ),
        });
    }
    // Files the package lists but the book lacks.
    let mut missing = vec![];
    for el in epub::parse(&book.opf) {
        if el.local() != "item" {
            continue;
        }
        let Some(href) = el.attr("href") else {
            continue;
        };
        if external(href) {
            continue;
        }
        let path = epub::resolve(&book.opf_path, href);
        if !names.contains(path.as_str()) {
            missing.push(path)
        }
    }
    if !missing.is_empty() {
        let n = missing.len();
        let list: Vec<String> = missing.iter().map(|p| short(p).to_string()).collect();
        out.push(Issue {
            kind: "missing",
            ru: format!(
                "В книге нет {n} {} из её списка: {}",
                plural(n, "файла", "файлов", "файлов"),
                examples(&list)
            ),
            en: format!(
                "{n} file{} listed in the book {} missing: {}",
                if n == 1 { "" } else { "s" },
                if n == 1 { "is" } else { "are" },
                examples(&list)
            ),
        });
    }
    // Links between the book's files, and anchors inside them.
    let mut broken: Vec<String> = vec![];
    let mut docs_sorted: Vec<_> = docs.iter().collect();
    docs_sorted.sort_by(|a, b| a.0.cmp(b.0));
    for (path, doc) in docs_sorted {
        for href in &doc.links {
            let href = href.trim();
            if href.is_empty() || external(href) {
                continue;
            }
            let href = href.split('?').next().unwrap_or("");
            let (file, frag) = href.split_once('#').unwrap_or((href, ""));
            let target = if file.is_empty() {
                path.clone()
            } else {
                epub::resolve(path, file)
            };
            let bad = if !names.contains(target.as_str()) {
                true
            } else if frag.is_empty() || frag.contains(['(', '=']) {
                false
            } else {
                docs.get(&target).is_some_and(|t| {
                    !t.ids.contains(frag) && !t.ids.contains(&epub::resolve("", frag))
                })
            };
            if bad {
                let shown = format!("{} → {href}", short(path));
                if !broken.contains(&shown) {
                    broken.push(shown)
                }
            }
        }
    }
    if !broken.is_empty() {
        let n = broken.len();
        out.push(Issue {
            kind: "links",
            ru: format!(
                "{n} {} ведут в никуда: {}",
                plural(n, "ссылка", "ссылки", "ссылок"),
                examples(&broken)
            ),
            en: format!(
                "{n} link{} lead{} nowhere: {}",
                if n == 1 { "" } else { "s" },
                if n == 1 { "s" } else { "" },
                examples(&broken)
            ),
        });
    }
    if book.toc.is_empty() {
        out.push(Issue {
            kind: "toc",
            ru: "Нет оглавления: в читалке не будет списка глав.".into(),
            en: "No table of contents: readers will show no chapter list.".into(),
        });
    }
    if book.cover.is_none() {
        out.push(Issue {
            kind: "cover",
            ru: "Нет обложки: найдите её в «Найти данные» или кнопкой «Найти обложку».".into(),
            en: "No cover: get one from Find details or the Find cover button.".into(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bad(s: &str) -> Bad {
        parse(s, true).unwrap_err().1
    }
    #[test]
    fn strict_xml() {
        let ok = parse(
            "<?xml version=\"1.0\"?>\n<!DOCTYPE html>\n<!-- c --><html xmlns=\"x\"><body id='b'>\
             <a href=\"ch2.xhtml#n1\" name=\"top\">a &amp; b &#1096; &#x44;</a><img src=\"i.jpg\"/>\
             <![CDATA[ <not a tag> ]]></body></html>\n",
            true,
        )
        .unwrap();
        assert!(ok.ids.contains("b") && ok.ids.contains("top"));
        assert_eq!(ok.links, ["ch2.xhtml#n1", "i.jpg"]);
        assert_eq!(bad("<a><b></a>"), Bad::Mismatch("b".into(), "a".into()));
        assert_eq!(bad("<a></a></b>"), Bad::Stray("b".into()));
        assert_eq!(bad("<a><b>"), Bad::Unclosed("b".into()));
        assert_eq!(bad("<a>&nbsp;</a>"), Bad::Entity("&nbsp;".into()));
        assert_eq!(bad("<a>AT&T</a>"), Bad::Entity("&T".into()));
        assert_eq!(bad("<a b=c/>"), Bad::Attr("a".into()));
        assert_eq!(bad("<a b='1' b='2'/>"), Bad::Duplicate("b".into()));
        assert_eq!(bad("<a/><b/>"), Bad::Roots);
        assert_eq!(bad("text<a/>"), Bad::Outside);
        assert_eq!(bad("<a>\u{1}</a>"), Bad::Char);
        assert_eq!(bad("<a b='1'c='2'/>"), Bad::Attr("a".into()));
        assert_eq!(bad(""), Bad::Empty);
        // XHTML DTDs and internal subsets define named entities.
        parse(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"x.dtd\"><html>&nbsp;</html>",
            false,
        )
        .unwrap();
        parse(
            "<!DOCTYPE a [<!ENTITY me \"x\"> <!ATTLIST a b CDATA '>'>]><a>&me;</a>",
            false,
        )
        .unwrap();
        assert_eq!(line("a\nb\nc", 4), 3);
    }

    #[test]
    fn finds_problems_in_a_book() {
        let opf = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>T</dc:title></metadata>
<manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/><item id="b" href="b.xhtml" media-type="application/xhtml+xml"/><item id="g" href="gone.jpg" media-type="image/jpeg"/><item id="w" href="https://example.com/x.css" media-type="text/css"/></manifest>
<spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#;
        let a = r##"<html><body><p id="p1">x</p><a href="b.xhtml#n1">1</a><a href="b.xhtml#zz">2</a><a href="#p1">3</a><a href="c.xhtml">4</a><a href="http://x.y/">5</a><img src="gone.jpg"/></body></html>"##;
        let b = r#"<html><body><p id="n1">x<p></body></html>"#;
        let d = epub::tests::zip(&[
            ("mimetype", b"application/epub+zip"),
            (
                "META-INF/container.xml",
                br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#,
            ),
            ("OEBPS/content.opf", opf.as_bytes()),
            ("OEBPS/a.xhtml", a.as_bytes()),
            ("OEBPS/b.xhtml", b.as_bytes()),
        ]);
        let book = epub::open(&d).unwrap();
        let issues = check(&d, &book);
        let kinds: Vec<_> = issues.iter().map(|i| i.kind).collect();
        assert_eq!(kinds, ["xml", "missing", "links", "toc", "cover"]);
        assert_eq!(
            issues[0].en,
            "XML errors in 1 file: readers may not open these pages. b.xhtml, line 1: <p> is closed by </body>"
        );
        assert!(issues[1]
            .ru
            .starts_with("В книге нет 1 файла из её списка: gone.jpg"));
        // b.xhtml is not well-formed, so its anchors are not judged.
        assert_eq!(
            issues[2].en,
            "2 links lead nowhere: a.xhtml → c.xhtml; a.xhtml → gone.jpg"
        );
    }

    #[test]
    fn converted_books_are_clean() {
        let bytes = crate::fb2::tests::cp1251_encode(crate::fb2::tests::SAMPLE);
        let d = crate::fb2::convert(&bytes, "2026-01-01T00:00:00Z", true).unwrap();
        let book = epub::open(&d).unwrap();
        let issues = check(&d, &book);
        assert!(issues.iter().all(|i| i.kind == "cover"), "{issues:#?}");
    }

    /// Checks real books: BOOKSPLICE_CHECK_LIST is a file with one path per
    /// line; other formats are converted first.
    #[test]
    #[ignore]
    fn check_corpus() {
        let list = std::env::var("BOOKSPLICE_CHECK_LIST").unwrap();
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for p in std::fs::read_to_string(list).unwrap().lines() {
            let Ok(raw) = std::fs::read(p) else { continue };
            let name = std::path::Path::new(p)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let d = match crate::pack::to_epub(&raw, &name, "2026-01-01T00:00:00Z", false) {
                Some(Ok((e, _))) => e,
                Some(Err(e)) => {
                    eprintln!("{p}: {e}");
                    continue;
                }
                None => raw,
            };
            let Ok(book) = epub::open(&d) else { continue };
            for i in check(&d, &book) {
                *counts.entry(i.kind).or_default() += 1;
                if i.kind != "cover" && i.kind != "toc" {
                    eprintln!("{p}: {}", i.en);
                }
            }
        }
        eprintln!("{counts:?}");
    }
}
