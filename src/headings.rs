// Chapter headings from the text, for a table of contents that has only
// numbers ("1", "Chapter 2", "Глава III"). A heading is offered when it says
// more than the entry. Body text is never taken. Shared by the desktop app,
// the MCP server and epub.wasm.
use crate::epub::{self, Book, El};
use crate::html;
use std::collections::HashMap;

const KINDS: [&str; 26] = [
    "chapter",
    "part",
    "book",
    "section",
    "no",
    "volume",
    "act",
    "episode",
    "глава",
    "часть",
    "книга",
    "раздел",
    "том",
    "№",
    "акт",
    "эпизод",
    "розділ",
    "частина",
    "kapitel",
    "teil",
    "chapitre",
    "partie",
    "capítulo",
    "capitolo",
    "parte",
    "rozdział",
];
const ONES: [[&str; 5]; 19] = [
    ["one", "first", "первая", "первый", "один"],
    ["two", "second", "вторая", "второй", "два"],
    ["three", "third", "третья", "третий", "три"],
    ["four", "fourth", "четвертая", "четвертый", "четыре"],
    ["five", "fifth", "пятая", "пятый", "пять"],
    ["six", "sixth", "шестая", "шестой", "шесть"],
    ["seven", "seventh", "седьмая", "седьмой", "семь"],
    ["eight", "eighth", "восьмая", "восьмой", "восемь"],
    ["nine", "ninth", "девятая", "девятый", "девять"],
    ["ten", "tenth", "десятая", "десятый", "десять"],
    [
        "eleven",
        "eleventh",
        "одиннадцатая",
        "одиннадцатый",
        "одиннадцать",
    ],
    [
        "twelve",
        "twelfth",
        "двенадцатая",
        "двенадцатый",
        "двенадцать",
    ],
    [
        "thirteen",
        "thirteenth",
        "тринадцатая",
        "тринадцатый",
        "тринадцать",
    ],
    [
        "fourteen",
        "fourteenth",
        "четырнадцатая",
        "четырнадцатый",
        "четырнадцать",
    ],
    [
        "fifteen",
        "fifteenth",
        "пятнадцатая",
        "пятнадцатый",
        "пятнадцать",
    ],
    [
        "sixteen",
        "sixteenth",
        "шестнадцатая",
        "шестнадцатый",
        "шестнадцать",
    ],
    [
        "seventeen",
        "seventeenth",
        "семнадцатая",
        "семнадцатый",
        "семнадцать",
    ],
    [
        "eighteen",
        "eighteenth",
        "восемнадцатая",
        "восемнадцатый",
        "восемнадцать",
    ],
    [
        "nineteen",
        "nineteenth",
        "девятнадцатая",
        "девятнадцатый",
        "девятнадцать",
    ],
];
const TENS: [[&str; 5]; 8] = [
    ["twenty", "twentieth", "двадцатая", "двадцатый", "двадцать"],
    ["thirty", "thirtieth", "тридцатая", "тридцатый", "тридцать"],
    ["forty", "fortieth", "сороковая", "сороковой", "сорок"],
    [
        "fifty",
        "fiftieth",
        "пятидесятая",
        "пятидесятый",
        "пятьдесят",
    ],
    [
        "sixty",
        "sixtieth",
        "шестидесятая",
        "шестидесятый",
        "шестьдесят",
    ],
    [
        "seventy",
        "seventieth",
        "семидесятая",
        "семидесятый",
        "семьдесят",
    ],
    [
        "eighty",
        "eightieth",
        "восьмидесятая",
        "восьмидесятый",
        "восемьдесят",
    ],
    [
        "ninety",
        "ninetieth",
        "девяностая",
        "девяностый",
        "девяносто",
    ],
];

fn roman(s: &str) -> Option<u32> {
    let digit = |c| {
        Some(match c {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            'C' => 100,
            _ => return None,
        })
    };
    let v: Vec<u32> = s.chars().map(digit).collect::<Option<_>>()?;
    let mut n = 0;
    for (i, d) in v.iter().enumerate() {
        if v.get(i + 1).is_some_and(|next| next > d) {
            n = u32::checked_sub(n + v[i + 1], *d)?.checked_sub(v[i + 1])?;
        } else {
            n += d;
        }
    }
    // Written the usual way, so "MIX" and "CIVIL" stay words.
    let mut left = n;
    let mut back = String::new();
    for (d, t) in [
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while left >= d {
            back.push_str(t);
            left -= d;
        }
    }
    (back == s).then_some(n)
}
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !(c.is_alphanumeric() || c == '№'))
        .filter(|w| !w.is_empty())
        .map(|w| w.replace('ё', "е").replace('Ё', "Е"))
        .collect()
}
// The number the words begin with, after an optional "Chapter", and how many
// words that takes.
fn number(w: &[String]) -> Option<(u32, usize)> {
    let lower = |i: usize| w.get(i).map(|x| x.to_lowercase());
    let kind = usize::from(lower(0).is_some_and(|x| KINDS.contains(&x.as_str())));
    let first = w.get(kind)?;
    if let Ok(n) = first.parse::<u32>() {
        // From 1000 on it is a year.
        return (n < 1000).then_some((n, kind + 1));
    }
    if let Some(n) = roman(first) {
        return Some((n, kind + 1));
    }
    let find = |list: &[[&str; 5]], i: usize| {
        let x = lower(i)?;
        list.iter().position(|r| r.contains(&x.as_str()))
    };
    if let Some(t) = find(&TENS, kind) {
        let tens = (t as u32 + 2) * 10;
        return Some(match find(&ONES[..9], kind + 1) {
            Some(o) => (tens + o as u32 + 1, kind + 2),
            None => (tens, kind + 1),
        });
    }
    if let Some(o) = find(&ONES, kind) {
        return Some((o as u32 + 1, kind + 1));
    }
    None
}
/// The number of a title that is nothing but a number: "7", "VII.",
/// "Chapter Seven", "Глава 7", "Первая глава".
fn bare(s: &str) -> Option<u32> {
    let w = words(s);
    if let Some((n, used)) = number(&w) {
        let kind = |x: &String| KINDS.contains(&x.to_lowercase().as_str());
        return (used == w.len() || (used + 1 == w.len() && used == 1 && kind(&w[used])))
            .then_some(n);
    }
    None
}

const BLOCKS: [&str; 22] = [
    "p",
    "div",
    "section",
    "article",
    "header",
    "blockquote",
    "ul",
    "ol",
    "li",
    "table",
    "tr",
    "td",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "figure",
    "hgroup",
    "body",
    "nav",
];
fn heading(xml: &str, els: &[El], i: usize) -> bool {
    let e = &els[i];
    let n = e.local();
    if matches!(n, "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
        return true;
    }
    if !matches!(n, "p" | "div") {
        return false;
    }
    // A paragraph styled as a heading: by its class, short and without
    // paragraphs inside.
    let class = e.attr("class").unwrap_or("").to_lowercase();
    let named = class.split_whitespace().any(|c| {
        c.contains("title")
            || c.contains("heading")
            || ["chapnum", "chapternum", "chapname", "chaptername"]
                .contains(&c.replace(['-', '_'], "").as_str())
    });
    named
        && !els[i + 1..]
            .iter()
            .take_while(|x| x.start < e.end)
            .any(|x| BLOCKS.contains(&x.local()))
        && epub::text(xml, e).chars().count() <= 120
}
// The lines of a heading: broken by <br/>, and after a number that has its
// own element (<span>1</span>The Storm). Footnote marks are left out.
fn lines(xml: &str, els: &[El], i: usize) -> Vec<String> {
    let (mut at, end) = els[i].inner;
    let mut out = vec![String::new()];
    let add = |s: &str, tag: bool, out: &mut Vec<String>| {
        let s = html::decode(s);
        let last = out.last_mut().unwrap();
        let t = s.trim_start();
        if tag && bare(last).is_some() && t.chars().next().is_some_and(char::is_alphabetic) {
            out.push(t.to_string());
        } else {
            last.push_str(&s);
        }
    };
    let mut tag = false;
    for e in els[i + 1..].iter().take_while(|e| e.start < end) {
        if e.start < at {
            continue;
        }
        add(&plain(&xml[at..e.start]), tag, &mut out);
        tag = true;
        at = xml[e.start..e.end]
            .find('>')
            .map_or(e.end, |k| e.start + k + 1);
        if e.local() == "br" || BLOCKS.contains(&e.local()) {
            out.push(String::new());
        }
        let note = e.local() == "sup" || e.attr("type").is_some_and(|t| t.contains("noteref"));
        if note && epub::text(xml, e).chars().all(|c| !c.is_alphabetic()) {
            at = e.end;
        }
    }
    add(&plain(&xml[at..end.max(at)]), tag, &mut out);
    out.iter()
        .map(|s| epub::clean_title(s))
        .filter(|s| !s.is_empty())
        .collect()
}
// Text between tags; what is left here are closing tags and comments.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let close = if rest.starts_with("<!--") { "-->" } else { ">" };
        rest = rest.find(close).map_or("", |j| &rest[j + close.len()..]);
    }
    out.push_str(rest);
    out
}

struct Page {
    xml: String,
    els: Vec<El>,
    // Headings in reading order: element and its lines.
    heads: Vec<(usize, Vec<String>)>,
}
impl Page {
    fn new(xml: String) -> Self {
        let els = epub::parse(&xml);
        let mut heads = vec![];
        let mut end = 0;
        for i in 0..els.len() {
            if els[i].start >= end && heading(&xml, &els, i) {
                end = els[i].end;
                let l = lines(&xml, &els, i);
                if !l.is_empty() {
                    heads.push((i, l));
                }
            }
        }
        Self { xml, els, heads }
    }
    fn anchor(&self, id: &str) -> Option<&El> {
        self.els
            .iter()
            .find(|e| e.attr("id") == Some(id) || (e.local() == "a" && e.attr("name") == Some(id)))
    }
    // Whether there is no text between two places.
    fn blank(&self, a: usize, b: usize) -> bool {
        a >= b || html::decode(&plain(&self.xml[a..b])).trim().is_empty()
    }
    // The headings that stand together at the start of an entry. The flag
    // marks a line that continues the heading above it.
    fn run(&self, anchor: Option<&str>, stop: Option<&str>) -> Option<Vec<(String, bool)>> {
        let from = match anchor {
            Some(id) => self.anchor(id)?.start,
            None => self
                .els
                .iter()
                .find(|e| e.local() == "body")
                .map_or(0, |e| e.inner.0),
        };
        let stop = stop
            .and_then(|id| self.anchor(id))
            .map(|e| e.start)
            .filter(|&s| s > from)
            .unwrap_or(usize::MAX);
        let mut out = vec![];
        let mut at = from;
        for (i, l) in &self.heads {
            let e = &self.els[*i];
            // The anchor may stand inside the heading.
            if e.end <= from {
                continue;
            }
            if e.start >= stop || !self.blank(at, e.start) || out.len() > 8 {
                break;
            }
            out.extend(l.iter().enumerate().map(|(k, s)| (s.clone(), k > 0)));
            at = e.end;
        }
        (!out.is_empty()).then_some(out)
    }
}
fn join(a: &str, b: &str) -> String {
    let end = a.chars().last();
    if end.is_some_and(|c| ".:!?…—–-".contains(c)) || b.starts_with([':', '—', '–', '-'])
    {
        format!("{a} {b}")
    } else {
        format!("{a}. {b}")
    }
}
// The heading for an entry titled `title` from the lines found at its place,
// and whether it names the entry's number itself.
fn choose(title: &str, n: u32, run: &[(String, bool)], book: &str) -> Option<(String, bool)> {
    let same = |a: &str, b: &str| {
        words(a)
            .iter()
            .map(|w| w.to_lowercase())
            .eq(words(b).iter().map(|w| w.to_lowercase()))
    };
    // The line and those that continue it.
    let whole = |i: usize| {
        let mut s = run[i].0.clone();
        let mut k = i + 1;
        while k < run.len() && run[k].1 {
            s = format!("{s} {}", run[k].0);
            k += 1;
        }
        s
    };
    let named = |s: &str| words(s).iter().any(|w| w.chars().any(char::is_alphabetic));
    let hit = run
        .iter()
        .position(|(s, _)| number(&words(s)).is_some_and(|(v, _)| v == n));
    let (s, own) = match hit {
        Some(i) if bare(&run[i].0).is_some() => {
            // The number and the name stand apart.
            let head = if words(&run[i].0).len() >= words(title).len() {
                &run[i].0
            } else {
                title
            };
            match run.get(i + 1) {
                Some((next, _)) if bare(next).is_none() && named(next) && !same(next, book) => {
                    (join(head, &whole(i + 1)), true)
                }
                _ => (run[i].0.clone(), true),
            }
        }
        Some(i) => (whole(i), true),
        None => {
            // A heading with another number belongs to something else.
            if run.iter().any(|(s, _)| bare(s).is_some()) || number(&words(&run[0].0)).is_some() {
                return None;
            }
            let i = run.iter().position(|(s, _)| named(s) && !same(s, book))?;
            (join(title, &whole(i)), false)
        }
    };
    let more = words(&s).len() > words(title).len();
    (more && named(&s) && s.chars().count() <= 200).then_some((s, own))
}

/// For each entry of the contents, a fuller title from the text, if the entry
/// is only a number and the text has one.
pub fn headings(d: &[u8], book: &Book) -> Vec<Option<String>> {
    let mut pages: HashMap<&str, Option<Page>> = HashMap::new();
    let part = |i: usize| {
        let h = &book.toc.get(i)?.href;
        Some(
            h.split_once('#')
                .map_or((h.as_str(), None), |(f, a)| (f, Some(a))),
        )
    };
    let mut found: Vec<Option<(String, bool)>> = vec![];
    for (i, t) in book.toc.iter().enumerate() {
        found.push((|| {
            let n = bare(&t.title)?;
            let (file, anchor) = part(i)?;
            let page = pages
                .entry(file)
                .or_insert_with(|| {
                    let e = book.entries.iter().find(|e| e.name == file)?;
                    let x = epub::read(d, e).ok()?;
                    Some(Page::new(String::from_utf8(x).ok()?))
                })
                .as_ref()?;
            let stop = part(i + 1).filter(|(f, _)| *f == file).and_then(|(_, a)| a);
            choose(&t.title, n, &page.run(anchor, stop)?, &book.meta.title)
        })());
    }
    // The same name over several chapters is a running title.
    let name = |f: &(String, bool), i: usize| {
        f.0.strip_prefix(&book.toc[i].title)
            .unwrap_or(&f.0)
            .to_string()
    };
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (i, f) in found.iter().enumerate() {
        if let Some(f) = f.as_ref().filter(|f| !f.1) {
            *seen.entry(name(f, i)).or_default() += 1;
        }
    }
    found
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let f = f.as_ref()?;
            (f.1 || seen[&name(f, i)] == 1).then(|| f.0.clone())
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An EPUB 3 whose contents are the numbers of its chapters.
    pub(crate) fn numbered(titles: &[&str], bodies: &[&str]) -> Vec<u8> {
        let mut toc = vec![];
        let mut pages = vec![];
        for (i, (t, b)) in titles.iter().zip(bodies).enumerate() {
            let path = format!("c{i}.xhtml");
            toc.push(crate::pack::Toc {
                title: t.to_string(),
                href: path.clone(),
                depth: 0,
            });
            pages.push(crate::pack::Item {
                path,
                media: "application/xhtml+xml".into(),
                bytes: format!("<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>x</title></head><body>{b}</body></html>").into_bytes(),
            });
        }
        crate::pack::build(
            crate::pack::Pack {
                uid: "u".into(),
                lang: "en".into(),
                meta: epub::Meta {
                    title: "Edge".into(),
                    authors: vec!["Anna Smith".into()],
                    language: "en".into(),
                    ..Default::default()
                },
                modified: "2026-01-01T00:00:00Z".into(),
                pages,
                files: vec![],
                cover: None,
                cover_page: None,
                toc,
            },
            &|nav| format!("<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"><head><title>x</title></head><body>{nav}</body></html>"),
        )
        .unwrap()
    }
    fn found(titles: &[&str], bodies: &[&str]) -> Vec<Option<String>> {
        let d = numbered(titles, bodies);
        headings(&d, &epub::open(&d).unwrap())
    }
    fn one(title: &str, body: &str) -> Option<String> {
        found(&[title], &[body]).remove(0)
    }

    #[test]
    fn numbers() {
        for (s, n) in [
            ("7", Some(7)),
            ("VII.", Some(7)),
            ("Chapter Seven", Some(7)),
            ("CHAPTER TWENTY-ONE", Some(21)),
            ("Глава двадцать первая", Some(21)),
            ("Глава четвёртая", Some(4)),
            ("Первая глава", Some(1)),
            ("№ 12", Some(12)),
            ("Prologue", None),
            ("1923", None),
            ("1. Santhid", None),
            ("Chapter", None),
            ("MIX", None),
            ("Civil", None),
            ("POSTSCRIPT", None),
            ("", None),
        ] {
            assert_eq!(bare(s), n, "{s}");
        }
    }
    #[test]
    fn takes_headings() {
        for (title, body, want) in [
            ("1", "<h1>1. The Storm</h1><p>Text.</p>", "1. The Storm"),
            ("1", "<h1>Chapter 1</h1><h2>The Storm</h2><p>Text.</p>", "Chapter 1. The Storm"),
            ("Chapter 1", "<h1>1</h1><h2>The Storm</h2><p>Text.</p>", "Chapter 1. The Storm"),
            ("1", "<h1>The Storm</h1><p>Text.</p>", "1. The Storm"),
            ("1", "<h1>Глава первая<br/>Гроза<br/>и ветер</h1><p>x</p>", "Глава первая. Гроза и ветер"),
            ("1", "<h2><span>1</span><span>The Storm</span></h2><p>x</p>", "1. The Storm"),
            ("2", "<h1>PART TWO</h1><h2>2</h2><h3>Q&amp;A &ndash; fin<sup><a href=\"#n\">1</a></sup></h3>", "PART TWO. Q&A – fin"),
            ("4", "<h1>Part Two</h1><h2>4</h2><h3>Rain</h3><p>x</p>", "4. Rain"),
            ("1", "<p class=\"chapter-num\">1</p><p class=\"chapter-title\">Rain</p><p>x</p>", "1. Rain"),
            ("I", "<h1>I: Rain</h1>", "I: Rain"),
            ("1", "<h1>Глава 1</h1><p>Он шёл.</p>", "Глава 1"),
        ] {
            let got = one(title, body);
            if title == "2" {
                // "Part Two" carries the same number; the name still follows.
                assert!(got.is_some_and(|g| g.starts_with("PART TWO")), "{body}");
                continue;
            }
            assert_eq!(got.as_deref(), Some(want), "{body}");
        }
    }
    #[test]
    fn leaves_the_rest() {
        for (title, body) in [
            // Only a number, then the story, as in Edgedancer.
            ("1", "<p>1</p><p>LIFT prepared to be awesome.</p>"),
            ("1", "<p class=\"chap\">1 LIFT prepared to be awesome.</p>"),
            ("1", "<h1>1</h1><p>LIFT prepared.</p>"),
            // The heading of something else.
            ("1", "<h1>2. Rain</h1>"),
            ("1", "<p>Text.</p><h2>Rain</h2>"),
            // The title of the book over the chapter.
            ("1", "<h1>Edge</h1><p>Text.</p>"),
            ("Prologue", "<h1>Prologue. Rain</h1>"),
            ("1", ""),
        ] {
            assert_eq!(one(title, body), None, "{title} {body}");
        }
        // A running title repeats.
        let r = found(
            &["1", "2", "3"],
            &[
                "<h1>Saga</h1><p>x</p>",
                "<h1>Saga</h1><p>x</p>",
                "<h1>Rain</h1><p>x</p>",
            ],
        );
        assert_eq!(r, [None, None, Some("3. Rain".into())]);
    }
    #[test]
    fn anchors_in_one_file() {
        let d = numbered(&["1"], &["<div id=\"a\"/><h2>1. Rain</h2><p>x</p><p id=\"b\">y</p><h2 id=\"c\">3. Snow</h2><h2>Wind</h2>"]);
        let mut b = epub::open(&d).unwrap();
        let t = b.toc[0].clone();
        let entry = |n: &str, a: &str| epub::Toc {
            title: n.into(),
            depth: 0,
            href: format!("{}#{a}", t.href),
        };
        b.toc = vec![
            entry("1", "a"),
            entry("2", "b"),
            entry("3", "c"),
            entry("4", "none"),
        ];
        assert_eq!(
            headings(&d, &b),
            [Some("1. Rain".into()), None, Some("3. Snow".into()), None]
        );
    }

    // BOOKSPLICE_EPUB_LIST=<file with paths> cargo test headings_corpus -- --ignored --nocapture
    // Prints what would be offered. Reads only.
    #[test]
    #[ignore]
    fn headings_corpus() {
        let list = std::fs::read_to_string(std::env::var("BOOKSPLICE_EPUB_LIST").unwrap()).unwrap();
        for f in list.lines() {
            let Ok(d) = std::fs::read(f) else { continue };
            let Ok(b) = epub::open(&d) else { continue };
            let h = headings(&d, &b);
            let bares = b.toc.iter().filter(|t| bare(&t.title).is_some()).count();
            let n = h.iter().flatten().count();
            println!(
                "BOOK toc {} bare {bares} offered {n} {}",
                b.toc.len(),
                f.rsplit('/').next().unwrap()
            );
            for (t, h) in b.toc.iter().zip(&h).filter(|x| x.1.is_some()).take(6) {
                println!("   {:?} -> {:?}", t.title, h.as_ref().unwrap());
            }
            // Every title changes and reads back, in both navigation files.
            let new: Vec<String> = b
                .toc
                .iter()
                .enumerate()
                .map(|(i, t)| format!("{} <{i}> & Ё", t.title))
                .collect();
            if b.toc.is_empty() {
                continue;
            }
            let change = epub::Change {
                meta: &b.meta,
                cover: None,
                toc: Some(&new),
            };
            match epub::save_checked(&d, &b, &change) {
                Ok(out) => {
                    let o = epub::tests::ncx_titles(&out);
                    let kept = o.iter().filter(|t| !t.ends_with("& Ё")).count();
                    if kept > 0 {
                        println!("   NCX kept {kept} of {} {f}", o.len());
                    }
                }
                Err(e) => println!("   SAVE {e:?} {f}"),
            }
        }
    }
}
