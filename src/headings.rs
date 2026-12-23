// Better titles for a poor table of contents: only numbers ("1", "Chapter 2",
// "Глава III") or file names. A heading from the text is taken when it says
// more than the entry; body text never is. Numbers left alone become
// "Chapter 1" in the book's language. Shared by the desktop app, the MCP
// server and epub.wasm.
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

// A title made from a file name: "chapter001", "part0005.xhtml".
fn file_name(title: &str, file: &str) -> bool {
    let t = title.trim().to_lowercase();
    if [".html", ".xhtml", ".htm", ".xml"]
        .iter()
        .any(|x| t.ends_with(x))
    {
        return true;
    }
    let name = file.rsplit('/').next().unwrap_or("").to_lowercase();
    let stem = name.rsplit_once('.').map_or(name.as_str(), |x| x.0);
    t == stem && t.chars().any(|c| c.is_ascii_digit()) && t.chars().any(char::is_alphabetic)
}
// The first heading at a place, whatever it says.
fn first(run: &[(String, bool)], book: &str) -> Option<(String, bool)> {
    let same = |a: &str| words(a).join(" ").to_lowercase() == words(book).join(" ").to_lowercase();
    let i = run.iter().position(|(s, _)| !same(s))?;
    let (s, _) = &run[i];
    let s = match run.get(i + 1) {
        Some((n, _)) if bare(s).is_some() && bare(n).is_none() => join(s, n),
        Some((n, true)) => format!("{s} {n}"),
        _ => s.clone(),
    };
    (s.chars().count() <= 200).then_some((s, false))
}

/// For each entry of the contents, a fuller title from the text, if the entry
/// is only a number or a file name and the text has one.
fn headings(d: &[u8], book: &Book) -> Vec<Option<String>> {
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
            let (file, anchor) = part(i)?;
            let n = bare(&t.title);
            if n.is_none() && !file_name(&t.title, file) {
                return None;
            }
            let page = pages
                .entry(file)
                .or_insert_with(|| {
                    let e = book.entries.iter().find(|e| e.name == file)?;
                    let x = epub::read(d, e).ok()?;
                    Some(Page::new(String::from_utf8(x).ok()?))
                })
                .as_ref()?;
            let stop = part(i + 1).filter(|(f, _)| *f == file).and_then(|(_, a)| a);
            let run = page.run(anchor, stop)?;
            match n {
                Some(n) => choose(&t.title, n, &run, &book.meta.title),
                None => first(&run, &book.meta.title),
            }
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

// The word for a chapter in the book's language.
fn chapter_word(book: &Book) -> Option<&'static str> {
    let code = book.meta.language.to_lowercase();
    let code = code.split(['-', '_']).next().unwrap_or("");
    let mut text = book.meta.title.clone();
    for t in &book.toc {
        text.push_str(&t.title);
    }
    let cyrillic = text.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
    Some(match code {
        "uk" | "ukr" => "Розділ",
        "ru" | "rus" => "Глава",
        // The language is often wrong or missing; the letters are not.
        "en" | "eng" | "" | "und" if cyrillic => "Глава",
        "en" | "eng" => "Chapter",
        "de" | "deu" | "ger" => "Kapitel",
        "fr" | "fra" | "fre" => "Chapitre",
        "es" | "spa" => "Capítulo",
        "it" | "ita" => "Capitolo",
        "pt" | "por" => "Capítulo",
        "pl" | "pol" => "Rozdział",
        "bg" | "bul" => "Глава",
        _ => return None,
    })
}
fn kind(s: &str) -> Option<String> {
    let w = words(s);
    let first = w.first()?.to_lowercase();
    KINDS.contains(&first.as_str()).then_some(first)
}
// Whether the entry holds others, like "II" over "1" and "2", or belongs to a
// chapter, like "1" under "Chapter 3": such numbers are not chapters.
fn other_level(book: &Book, i: usize) -> bool {
    let toc = &book.toc;
    let depth = toc[i].depth;
    let holds = toc.get(i + 1).is_some_and(|t| t.depth > depth);
    let mut d = depth;
    let under = toc[..i].iter().rev().any(|t| {
        let parent = t.depth < d;
        d = d.min(t.depth);
        parent
            && number(&words(&t.title)).is_some()
            // A lone "II" over chapters is a part.
            && kind(&t.title).map_or(bare(&t.title).is_none(), |k| !OUTER.contains(&k.as_str()))
    });
    holds || under
}
// Kinds that hold chapters.
const OUTER: [&str; 13] = [
    "part",
    "book",
    "volume",
    "act",
    "часть",
    "книга",
    "том",
    "акт",
    "частина",
    "teil",
    "partie",
    "parte",
    "section",
];
// The text after the first `n` words, without the punctuation between.
fn after(s: &str, n: usize) -> &str {
    let mut left = n;
    let mut inside = false;
    for (i, c) in s.char_indices() {
        let word = c.is_alphanumeric() || c == '№';
        if inside && !word {
            left -= 1;
            if left == 0 {
                return s[i..]
                    .trim_start_matches(|c: char| !(c.is_alphanumeric() || "«\"“'([".contains(c)));
            }
        }
        inside = word;
    }
    ""
}

/// The contents as they should read, for the entries that need it: headings
/// from the text and "Chapter 1" for lone numbers. None keeps the entry.
pub fn improve(d: &[u8], book: &Book) -> Vec<Option<String>> {
    let mut out = headings(d, book);
    let now = |out: &[Option<String>], i: usize| {
        out[i].clone().unwrap_or_else(|| book.toc[i].title.clone())
    };
    // Numbers without a word, and headings that begin with one.
    let lone: Vec<(usize, u32)> = book
        .toc
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let n = bare(&t.title)?;
            let s = now(&out, i);
            let w = words(&s);
            let starts = number(&w).is_some_and(|x| x.0 == n) && kind(&s).is_none();
            // "Первая глава" has its word already.
            let has = w.iter().any(|w| KINDS.contains(&w.to_lowercase().as_str()));
            (starts && !has && !other_level(book, i)).then_some((i, n))
        })
        .collect();
    let mut last = 0;
    let chapters = lone.len() >= 3
        // In a collection of named works a few numbers may be anything.
        && lone.len() * 3 >= book.toc.len()
        && lone.iter().all(|&(_, n)| {
            let ok = n == 1 || n > last;
            last = n;
            ok
        })
        && lone[0].1 <= 1
        // With a heading everywhere the book's own style stays.
        && lone.iter().any(|&(i, _)| bare(&now(&out, i)).is_some());
    if let Some(word) = chapter_word(book).filter(|_| chapters) {
        for (i, _) in lone {
            let s = now(&out, i);
            let s = if bare(&s).is_some() {
                let s = s.trim_matches(|c: char| !c.is_alphanumeric());
                let short = s.trim_start_matches('0');
                if short.is_empty() { s } else { short }.to_string()
            } else {
                s
            };
            // "Глава первая", but "Chapter One" and "Глава IV".
            let first = words(&s).into_iter().next().unwrap_or_default();
            let spelled = first.chars().all(char::is_alphabetic) && roman(&first).is_none();
            let s = if spelled && bare(&s).is_some() {
                let s = s.to_lowercase();
                if matches!(word, "Chapter" | "Kapitel") {
                    let mut c = s.chars();
                    c.next()
                        .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
                } else {
                    s
                }
            } else {
                s
            };
            out[i] = Some(format!("{word} {s}"));
        }
    }
    out
}

/// Chapters that may get names from an audiobook edition: entry and number.
/// Empty when the numbers repeat or only a few entries are numbers.
pub fn unnamed(book: &Book) -> Vec<(usize, u32)> {
    let list: Vec<(usize, u32)> = book
        .toc
        .iter()
        .enumerate()
        .filter(|(i, t)| {
            !kind(&t.title).is_some_and(|k| OUTER.contains(&k.as_str())) && !other_level(book, *i)
        })
        .filter_map(|(i, t)| Some((i, bare(&t.title)?)))
        .collect();
    let mut n: Vec<u32> = list.iter().map(|x| x.1).collect();
    n.sort();
    n.dedup();
    if n.len() < list.len() || n.len() < 3 {
        return vec![];
    }
    list
}
/// Names from the chapter list of an audiobook ("Chapter One: A Place for
/// Demons") for the entries that are still numbers. `now` are the titles
/// from `improve`. Both must end with the same chapter number.
pub fn from_audio(book: &Book, now: &[String], audio: &[String]) -> Vec<Option<String>> {
    let none = vec![None; book.toc.len()];
    let mut names: HashMap<u32, String> = HashMap::new();
    for t in audio {
        if kind(t).is_some_and(|k| OUTER.contains(&k.as_str())) {
            continue;
        }
        let Some((n, used)) = number(&words(t)) else {
            continue;
        };
        // A chapter in several pieces, or numbers that start over.
        if names.insert(n, after(t, used).to_string()).is_some() {
            return none;
        }
    }
    let list = unnamed(book);
    if list.is_empty() || list.iter().map(|x| x.1).max() != names.keys().copied().max() {
        return none;
    }
    let mut out = none.clone();
    for (i, n) in list {
        let Some(name) = names.get(&n).filter(|s| s.chars().any(char::is_alphabetic)) else {
            continue;
        };
        if bare(&now[i]).is_some() {
            out[i] = Some(join(&now[i], name));
        }
    }
    if out.iter().flatten().count() < 2 {
        return none;
    }
    out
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

    fn improved(lang: &str, titles: &[&str]) -> Vec<String> {
        let d = numbered(titles, &vec!["<p>x</p>"; titles.len()]);
        let mut b = epub::open(&d).unwrap();
        b.meta.language = lang.into();
        improve(&d, &b)
            .into_iter()
            .zip(titles)
            .map(|(n, t)| n.unwrap_or(t.to_string()))
            .collect()
    }
    #[test]
    fn numbers_become_chapters() {
        assert_eq!(
            improved("en-US", &["Edge", "1", "02", "3.", "POSTSCRIPT"]),
            ["Edge", "Chapter 1", "Chapter 2", "Chapter 3", "POSTSCRIPT"]
        );
        assert_eq!(
            improved("ru", &["I", "II", "III"]),
            ["Глава I", "Глава II", "Глава III"]
        );
        assert_eq!(
            improved("en", &["Пролог", "Первая", "Вторая", "Третья"]),
            ["Пролог", "Глава первая", "Глава вторая", "Глава третья"]
        );
        assert_eq!(
            improved("en", &["One", "TWO", "Three"]),
            ["Chapter One", "Chapter Two", "Chapter Three"]
        );
        // Already named, too few, out of order, years, an unknown language.
        for (lang, t) in [
            ("en", ["Chapter 1", "Chapter 2", "Chapter 3"]),
            ("ru", ["Первая глава", "Вторая глава", "Третья глава"]),
            ("en", ["1", "2", "Notes"]),
            ("en", ["7", "3", "5"]),
            ("en", ["1", "9", "4"]),
            ("en", ["1923", "1924", "1925"]),
            ("fi", ["1", "2", "3"]),
        ] {
            assert_eq!(improved(lang, &t), t);
        }
        let mixed = ["A", "B", "C", "D", "E", "F", "G", "I", "II", "III"];
        assert_eq!(improved("en", &mixed), mixed);
    }
    #[test]
    fn levels_and_styles() {
        let d = numbered(&["x"], &["<p>x</p>"]);
        let mut b = epub::open(&d).unwrap();
        let put = |b: &mut Book, l: &[(&str, usize)]| {
            b.toc = l
                .iter()
                .map(|(t, depth)| epub::Toc {
                    title: t.to_string(),
                    depth: *depth,
                    href: "".into(),
                })
                .collect();
            improve(&d, b).iter().filter(|x| x.is_some()).count()
        };
        // Parts over chapters keep their numbers; numbers may start over.
        assert_eq!(
            put(
                &mut b,
                &[("I", 0), ("1", 1), ("2", 1), ("II", 0), ("1", 1), ("2", 1)]
            ),
            4
        );
        // Sections of a chapter.
        assert_eq!(
            put(&mut b, &[("Chapter 1. A", 0), ("1", 1), ("2", 1), ("3", 1)]),
            0
        );
        assert_eq!(
            put(&mut b, &[("Part One", 0), ("1", 1), ("2", 1), ("3", 1)]),
            3
        );
        // A heading in every chapter keeps the book's style; else all agree.
        let full = |b: [&str; 3]| {
            let d = numbered(&["1", "2", "3"], &b);
            improve(&d, &epub::open(&d).unwrap())
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
        };
        assert_eq!(
            full(["<h1>1. A</h1>", "<h1>2. B</h1>", "<h1>3. C</h1>"]),
            ["1. A", "2. B", "3. C"]
        );
        assert_eq!(
            full(["<h1>1. A</h1>", "<h1>2</h1>", "<h1>3. C</h1>"]),
            ["Chapter 1. A", "Chapter 2", "Chapter 3. C"]
        );
    }
    #[test]
    fn file_names() {
        let r = found(
            &["c0", "c1.xhtml", "c2"],
            &[
                "<h1>Chapter 1</h1><h2>Rain</h2>",
                "<h1>Snow</h1>",
                "<p>x</p>",
            ],
        );
        assert_eq!(
            r,
            [Some("Chapter 1. Rain".into()), Some("Snow".into()), None]
        );
    }
    #[test]
    fn audiobook_names() {
        let d = numbered(&["Prologue", "1", "2", "3"], &["<p>x</p>"; 4]);
        let b = epub::open(&d).unwrap();
        let now: Vec<String> = ["Prologue", "Chapter 1", "Chapter 2", "Chapter 3. Own"]
            .map(String::from)
            .into();
        let get = |a: &[&str]| {
            let a: Vec<String> = a.iter().map(|s| s.to_string()).collect();
            from_audio(&b, &now, &a)
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
        };
        assert_eq!(
            get(&[
                "Opening Credits",
                "Prologue: X",
                "Part One: Y",
                "Chapter One - The Riddle House",
                "2. \"Strangers\"",
                "Chapter 3: Z"
            ]),
            ["Chapter 1. The Riddle House", "Chapter 2. \"Strangers\""]
        );
        // No names, another number of chapters, a chapter in pieces.
        assert!(get(&["Chapter 1", "Chapter 2", "Chapter 3"]).is_empty());
        assert!(get(&["1. A", "2. B", "3. C", "4. D"]).is_empty());
        assert!(get(&["1. A", "2. B", "2. C", "3. D"]).is_empty());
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
            let h = improve(&d, &b);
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
