// Plain text to EPUB 3, without dependencies, shared by the desktop app and the
// web app (web/epub.rs). The encoding is guessed (BOMs, UTF-8, UTF-16, the
// Russian single-byte code pages, Windows-1252), paragraphs are rebuilt from
// blank lines, indents or hard-wrapped lines, chapter headings are found by
// their words and the blank lines around them, and Markdown emphasis is kept.
// The page assembly at the end is shared with the RTF converter.
use crate::epub::{self, Error, Meta};
use crate::html;
use crate::pack::{self, Toc};
use std::collections::HashMap;
use std::fmt::Write as _;

fn broken(ru: bool, en: &str, ruf: &str) -> Error {
    Error::Broken(if ru { ruf.into() } else { en.into() })
}

// ---------------------------------------------------------------- encodings

/// KOI8-R, 0x80..0xFF.
pub(crate) const KOI8R: [u16; 128] = [
    0x2500, 0x2502, 0x250c, 0x2510, 0x2514, 0x2518, 0x251c, 0x2524, 0x252c, 0x2534, 0x253c, 0x2580,
    0x2584, 0x2588, 0x258c, 0x2590, 0x2591, 0x2592, 0x2593, 0x2320, 0x25a0, 0x2219, 0x221a, 0x2248,
    0x2264, 0x2265, 0xa0, 0x2321, 0xb0, 0xb2, 0xb7, 0xf7, 0x2550, 0x2551, 0x2552, 0x451, 0x2553,
    0x2554, 0x2555, 0x2556, 0x2557, 0x2558, 0x2559, 0x255a, 0x255b, 0x255c, 0x255d, 0x255e, 0x255f,
    0x2560, 0x2561, 0x401, 0x2562, 0x2563, 0x2564, 0x2565, 0x2566, 0x2567, 0x2568, 0x2569, 0x256a,
    0x256b, 0x256c, 0xa9, 0x44e, 0x430, 0x431, 0x446, 0x434, 0x435, 0x444, 0x433, 0x445, 0x438,
    0x439, 0x43a, 0x43b, 0x43c, 0x43d, 0x43e, 0x43f, 0x44f, 0x440, 0x441, 0x442, 0x443, 0x436,
    0x432, 0x44c, 0x44b, 0x437, 0x448, 0x44d, 0x449, 0x447, 0x44a, 0x42e, 0x410, 0x411, 0x426,
    0x414, 0x415, 0x424, 0x413, 0x425, 0x418, 0x419, 0x41a, 0x41b, 0x41c, 0x41d, 0x41e, 0x41f,
    0x42f, 0x420, 0x421, 0x422, 0x423, 0x416, 0x412, 0x42c, 0x42b, 0x417, 0x428, 0x42d, 0x429,
    0x427, 0x42a,
];
/// DOS code page 866, 0x80..0xFF.
pub(crate) const CP866: [u16; 128] = [
    0x410, 0x411, 0x412, 0x413, 0x414, 0x415, 0x416, 0x417, 0x418, 0x419, 0x41a, 0x41b, 0x41c,
    0x41d, 0x41e, 0x41f, 0x420, 0x421, 0x422, 0x423, 0x424, 0x425, 0x426, 0x427, 0x428, 0x429,
    0x42a, 0x42b, 0x42c, 0x42d, 0x42e, 0x42f, 0x430, 0x431, 0x432, 0x433, 0x434, 0x435, 0x436,
    0x437, 0x438, 0x439, 0x43a, 0x43b, 0x43c, 0x43d, 0x43e, 0x43f, 0x2591, 0x2592, 0x2593, 0x2502,
    0x2524, 0x2561, 0x2562, 0x2556, 0x2555, 0x2563, 0x2551, 0x2557, 0x255d, 0x255c, 0x255b, 0x2510,
    0x2514, 0x2534, 0x252c, 0x251c, 0x2500, 0x253c, 0x255e, 0x255f, 0x255a, 0x2554, 0x2569, 0x2566,
    0x2560, 0x2550, 0x256c, 0x2567, 0x2568, 0x2564, 0x2565, 0x2559, 0x2558, 0x2552, 0x2553, 0x256b,
    0x256a, 0x2518, 0x250c, 0x2588, 0x2584, 0x258c, 0x2590, 0x2580, 0x440, 0x441, 0x442, 0x443,
    0x444, 0x445, 0x446, 0x447, 0x448, 0x449, 0x44a, 0x44b, 0x44c, 0x44d, 0x44e, 0x44f, 0x401,
    0x451, 0x404, 0x454, 0x407, 0x457, 0x40e, 0x45e, 0xb0, 0x2219, 0xb7, 0x221a, 0x2116, 0xa4,
    0x25a0, 0xa0,
];
/// Bytes in a single-byte code page given by its upper half.
pub(crate) fn single_byte(d: &[u8], upper: &[u16; 128]) -> String {
    d.iter()
        .map(|&b| {
            if b < 0x80 {
                b as char
            } else {
                char::from_u32(upper[(b - 0x80) as usize] as u32).unwrap_or('\u{fffd}')
            }
        })
        .collect()
}

// How often each lowercase Russian letter appears, per mille: the right code
// page turns the high bytes into frequent lowercase letters, a wrong one into
// capitals, rare letters or box drawing.
fn letter_weight(c: char) -> u32 {
    match c {
        'о' => 110,
        'е' => 85,
        'а' => 80,
        'и' => 74,
        'н' => 67,
        'т' => 63,
        'с' => 55,
        'р' => 47,
        'в' => 45,
        'л' => 44,
        'к' => 35,
        'м' => 32,
        'д' => 30,
        'п' => 28,
        'у' => 26,
        'я' => 20,
        'ы' => 19,
        'ь' | 'г' => 17,
        'з' | 'б' => 16,
        'ч' => 14,
        'й' => 12,
        'х' => 10,
        'ж' => 9,
        'ш' => 7,
        'ю' => 6,
        'ц' => 5,
        'щ' => 4,
        'э' | 'ф' => 3,
        'ё' | 'ъ' | 'і' | 'ї' | 'є' | 'ґ' | 'ў' => 2,
        _ => 0,
    }
}

/// Valid UTF-8, or UTF-8 with a few damaged bytes among many good ones.
fn utf8(d: &[u8]) -> Option<String> {
    let mut rest = d;
    let (mut good, mut bad) = (0usize, 0usize);
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                good += s.bytes().filter(|&b| b >= 0xc0).count();
                break;
            }
            Err(e) => {
                let ok = e.valid_up_to();
                good += rest[..ok].iter().filter(|&&b| b >= 0xc0).count();
                match e.error_len() {
                    // Cut in the middle of a character at the very end.
                    None => break,
                    Some(n) => {
                        bad += 1;
                        rest = &rest[ok + n..];
                    }
                }
                if bad > 64 && bad * 16 > good {
                    return None;
                }
            }
        }
    }
    if bad == 0 || (good >= bad * 16 && bad * 500 <= d.len()) {
        Some(String::from_utf8_lossy(d).into_owned())
    } else {
        None
    }
}

/// UTF-16 without a byte order mark, told by where the zero bytes are.
fn utf16_guess(d: &[u8]) -> Option<bool> {
    let n = d.len().min(1 << 16) / 2;
    if n < 2 {
        return None;
    }
    let (mut even, mut odd) = (0usize, 0usize);
    for k in 0..n {
        even += usize::from(d[2 * k] == 0);
        odd += usize::from(d[2 * k + 1] == 0);
    }
    if odd * 20 >= n && even * 8 <= odd {
        Some(true)
    } else if even * 20 >= n && odd * 8 <= even {
        Some(false)
    } else {
        None
    }
}

/// The text and the name of its encoding.
pub(crate) fn decode(d: &[u8]) -> (String, &'static str) {
    if let Some(r) = d.strip_prefix(b"\xef\xbb\xbf") {
        return (String::from_utf8_lossy(r).into_owned(), "UTF-8");
    }
    if let Some(r) = d.strip_prefix(b"\xff\xfe") {
        return (crate::fb2::utf16(r, true), "UTF-16LE");
    }
    if let Some(r) = d.strip_prefix(b"\xfe\xff") {
        return (crate::fb2::utf16(r, false), "UTF-16BE");
    }
    if d.contains(&0) {
        if let Some(le) = utf16_guess(d) {
            return (
                crate::fb2::utf16(d, le),
                if le { "UTF-16LE" } else { "UTF-16BE" },
            );
        }
    }
    if let Some(s) = utf8(d) {
        return (s, "UTF-8");
    }
    // A single-byte code page. Russian text is mostly high bytes; Western
    // text has a few among ASCII letters.
    let high = d.iter().filter(|&&b| b >= 0x80).count();
    let ascii = d.iter().filter(|b| b.is_ascii_alphabetic()).count();
    if high * 2 > ascii {
        let cp1251: Vec<char> = crate::fb2::cp1251(&(0x80..=0xffu8).collect::<Vec<_>>())
            .chars()
            .collect();
        let tables: [(&'static str, Vec<char>); 3] = [
            ("CP1251", cp1251),
            (
                "KOI8-R",
                KOI8R
                    .iter()
                    .map(|&u| char::from_u32(u as u32).unwrap_or(' '))
                    .collect(),
            ),
            (
                "CP866",
                CP866
                    .iter()
                    .map(|&u| char::from_u32(u as u32).unwrap_or(' '))
                    .collect(),
            ),
        ];
        let mut counts = [0u32; 128];
        for &b in d {
            if b >= 0x80 {
                counts[(b - 0x80) as usize] += 1;
            }
        }
        let score = |t: &[char]| -> u64 {
            (0..128)
                .map(|k| counts[k] as u64 * letter_weight(t.get(k).copied().unwrap_or(' ')) as u64)
                .sum()
        };
        let best = tables
            .iter()
            .max_by_key(|(_, t)| score(t))
            .map(|(n, _)| *n)
            .unwrap_or("CP1251");
        // Some lowercase letters at all, or it is not Russian.
        let s = tables.iter().map(|(_, t)| score(t)).max().unwrap_or(0);
        if s >= high as u64 * 15 {
            return (
                match best {
                    "KOI8-R" => single_byte(d, &KOI8R),
                    "CP866" => single_byte(d, &CP866),
                    _ => crate::fb2::cp1251(d),
                },
                best,
            );
        }
    }
    (html::cp1252(d), "CP1252")
}

/// Text that XML allows, with one kind of line end.
fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut cr = false;
    for c in s.chars() {
        match c {
            '\r' => out.push('\n'),
            '\n' if cr => {}
            '\n' | '\u{85}' | '\u{2028}' => out.push('\n'),
            '\u{c}' | '\u{2029}' => out.push_str("\n\n"),
            '\t' => out.push('\t'),
            '\u{feff}' | '\u{fffe}' | '\u{ffff}' => {}
            c if (c as u32) < 0x20 || (0x7f..0xa0).contains(&(c as u32)) => {}
            c => out.push(c),
        }
        cr = c == '\r';
    }
    out
}

/// "ru", "uk" or "en" from the letters.
pub(crate) fn language(s: &str) -> String {
    let (mut cyr, mut lat, mut uk) = (0usize, 0usize, 0usize);
    for c in s.chars().take(400_000) {
        match c {
            'і' | 'ї' | 'є' | 'ґ' | 'І' | 'Ї' | 'Є' => {
                cyr += 1;
                uk += 1
            }
            '\u{400}'..='\u{4ff}' => cyr += 1,
            'a'..='z' | 'A'..='Z' => lat += 1,
            _ => {}
        }
    }
    if cyr > lat {
        if uk * 100 > cyr {
            "uk".into()
        } else {
            "ru".into()
        }
    } else {
        "en".into()
    }
}

// ---------------------------------------------------------------- headings

const PART_WORDS: &[&str] = &["часть", "книга", "том", "part", "book", "volume"];
const TOP_WORDS: &[&str] = &[
    "пролог",
    "эпилог",
    "интерлюдия",
    "предисловие",
    "послесловие",
    "введение",
    "вступление",
    "заключение",
    "от автора",
    "приложение",
    "благодарности",
    "prologue",
    "epilogue",
    "interlude",
    "preface",
    "foreword",
    "afterword",
    "introduction",
    "acknowledgments",
    "acknowledgements",
    "appendix",
    "author's note",
    "примечания",
    "комментарии",
    "notes",
    "endnotes",
];
const CHAPTER_WORDS: &[&str] = &["глава", "chapter"];

fn roman(s: &str) -> bool {
    !s.is_empty() && s.len() <= 8 && s.chars().all(|c| matches!(c, 'I' | 'V' | 'X' | 'L' | 'C'))
}

/// The rank of a line that names a chapter by its words: 1 for parts,
/// prologues and the like, 2 for chapters and numbers.
pub(crate) fn heading_pattern(s: &str) -> Option<u8> {
    let s = s.trim();
    let n = s.chars().count();
    if n == 0 || n > 80 {
        return None;
    }
    // Headings start with a capital letter or a number.
    if s.chars().next().is_some_and(|c| c.is_lowercase()) {
        return None;
    }
    let lower = s.to_lowercase();
    let starts = |w: &str| {
        lower.starts_with(w)
            && lower[w.len()..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric())
    };
    let words = s.split_whitespace().count();
    if PART_WORDS.iter().any(|w| starts(w)) && words <= 8 {
        // "Book" and "Part" need something after them: a number or a word.
        return (words >= 2).then_some(1);
    }
    if TOP_WORDS.iter().any(|w| starts(w)) && words <= 10 {
        return Some(1);
    }
    if CHAPTER_WORDS.iter().any(|w| starts(w)) && words <= 12 {
        return Some(2);
    }
    number_heading(s).then_some(2)
}

/// A line that is only a number: "12", "IV.", "§ 3".
pub(crate) fn number_heading(s: &str) -> bool {
    let bare = s
        .trim()
        .trim_end_matches(['.', ')'])
        .trim_start_matches('§')
        .trim();
    (!bare.is_empty() && bare.len() <= 3 && bare.chars().all(|c| c.is_ascii_digit())) || roman(bare)
}

/// A line that separates scenes: "* * *", "***", "---" and the like.
pub(crate) fn scene_break(s: &str) -> bool {
    let s = s.trim();
    !s.is_empty()
        && s.chars().count() <= 24
        && s.chars().all(|c| {
            matches!(
                c,
                '*' | '#'
                    | '~'
                    | '-'
                    | '–'
                    | '—'
                    | '='
                    | '_'
                    | '•'
                    | '·'
                    | '◊'
                    | '◆'
                    | '◇'
                    | '●'
                    | '○'
                    | '⁂'
                    | '❖'
                    | '✻'
                    | '✽'
                    | '❦'
                    | ' '
                    | '\u{a0}'
            )
        })
}

// ---------------------------------------------------------------- markdown

const STRONG: u8 = 1;
const EM: u8 = 2;

/// HTML and plain text of a line of Markdown-ish text: `**strong**`,
/// `*em*`, `_em_`, `[text](http…)` and backslash escapes. Unpaired marks
/// stay as they are, so the result is always well-formed.
fn inline_md(s: &str) -> (String, String) {
    #[derive(Clone, Copy, PartialEq)]
    enum T {
        Text(usize, usize),
        Open(u8),
        Lit(char),
    }
    let chars: Vec<char> = s.chars().collect();
    let mut toks: Vec<(T, usize, char)> = vec![]; // token, count of marks, mark char
    let mut i = 0;
    let mut text_start = 0;
    let byte_at: Vec<usize> = {
        let mut v = Vec::with_capacity(chars.len() + 1);
        let mut b = 0;
        for c in &chars {
            v.push(b);
            b += c.len_utf8();
        }
        v.push(b);
        v
    };
    let flush = |toks: &mut Vec<(T, usize, char)>, a: usize, b: usize| {
        if b > a {
            toks.push((T::Text(byte_at[a], byte_at[b]), 0, ' '));
        }
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_punctuation() {
            flush(&mut toks, text_start, i);
            toks.push((T::Lit(chars[i + 1]), 0, ' '));
            i += 2;
            text_start = i;
            continue;
        }
        if c == '*' || c == '_' {
            let mut j = i;
            while j < chars.len() && chars[j] == c {
                j += 1;
            }
            let prev = if i > 0 { chars[i - 1] } else { ' ' };
            let next = chars.get(j).copied().unwrap_or(' ');
            let mut open = !next.is_whitespace();
            let mut close = !prev.is_whitespace();
            if c == '_' {
                // Underscores inside words are not emphasis.
                open &= !prev.is_alphanumeric();
                close &= !next.is_alphanumeric();
            }
            if (open || close) && j - i <= 3 {
                flush(&mut toks, text_start, i);
                let kind = if open && close {
                    3
                } else if open {
                    1
                } else {
                    2
                };
                toks.push((T::Open(kind), j - i, c));
                i = j;
                text_start = i;
                continue;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    flush(&mut toks, text_start, chars.len());

    // Pair the delimiter runs: a closer takes the nearest opener of the
    // same mark and length; whatever sits between unpaired stays literal.
    let n = toks.len();
    let mut role: Vec<Option<(bool, usize)>> = vec![None; n]; // (is opener, partner)
    let mut stack: Vec<usize> = vec![];
    for k in 0..n {
        if let (T::Open(kind), cnt, ch) = toks[k] {
            let mut paired = false;
            if kind & 2 != 0 {
                if let Some(pos) = stack
                    .iter()
                    .rposition(|&o| toks[o].1 == cnt && toks[o].2 == ch)
                {
                    let o = stack[pos];
                    stack.truncate(pos);
                    role[o] = Some((true, k));
                    role[k] = Some((false, o));
                    paired = true;
                }
            }
            if !paired && kind & 1 != 0 {
                stack.push(k);
            }
        }
    }
    let mut out = String::new();
    let mut plain = String::new();
    let tags = |cnt: usize, open: bool| -> &'static str {
        match (cnt, open) {
            (1, true) => "<em>",
            (1, false) => "</em>",
            (2, true) => "<strong>",
            (2, false) => "</strong>",
            (_, true) => "<strong><em>",
            (_, false) => "</em></strong>",
        }
    };
    for k in 0..n {
        match toks[k] {
            (T::Text(a, b), _, _) => {
                out.push_str(&html::escape(&s[a..b]));
                plain.push_str(&s[a..b]);
            }
            (T::Lit(c), _, _) => {
                out.push_str(&html::escape(&c.to_string()));
                plain.push(c);
            }
            (T::Open(_), cnt, ch) => match role[k] {
                Some((open, _)) => out.push_str(tags(cnt, open)),
                None => {
                    let lit: String = std::iter::repeat_n(ch, cnt).collect();
                    out.push_str(&lit);
                    plain.push_str(&lit);
                }
            },
        }
    }
    (links_md(&out), plain)
}

/// `[text](http…)` in already escaped HTML: links; `![alt](…)`: the alt text.
fn links_md(s: &str) -> String {
    if !s.contains("](") {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('[') {
        let tail = &rest[i + 1..];
        let found = tail.find("](").and_then(|j| {
            let label = &tail[..j];
            let after = &tail[j + 2..];
            let end = after.find(')')?;
            let url = &after[..end];
            (!label.contains('[') && !label.contains('<') && !url.contains(char::is_whitespace))
                .then_some((label, url, i + 1 + j + 2 + end + 1))
        });
        match found {
            Some((label, url, end)) => {
                let image = rest[..i].ends_with('!');
                out.push_str(if image { &rest[..i - 1] } else { &rest[..i] });
                let external = ["http://", "https://", "mailto:"]
                    .iter()
                    .any(|p| url.starts_with(p));
                if external && !image {
                    let _ = write!(out, "<a href=\"{url}\">{label}</a>");
                } else {
                    out.push_str(label);
                }
                rest = &rest[end..];
            }
            None => {
                out.push_str(&rest[..=i]);
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------- paragraphs

struct Line<'a> {
    text: &'a str,
    indent: usize,
    len: usize,
    style: u8,
    /// A Markdown line of only `**` or `*`: ends a paragraph, not a blank.
    marker: bool,
}

struct Para {
    lines: Vec<String>,
    /// For each line after the first: joined to the one before as one line.
    soft: Vec<bool>,
    before: usize,
    after: usize,
    style: u8,
    atx: u8,
}
impl Para {
    fn one_line(&self) -> bool {
        self.lines.len() == 1
    }
    fn raw(&self) -> String {
        let mut s = String::new();
        for (k, l) in self.lines.iter().enumerate() {
            if k > 0 {
                let soft = self.soft.get(k - 1).copied().unwrap_or(false);
                if soft {
                    if s.ends_with('\u{ad}') {
                        s.pop();
                    } else if !(s.ends_with('-') && !s.ends_with(" -") && starts_lower(l)) {
                        s.push(' ');
                    }
                } else {
                    s.push('\n');
                }
            }
            s.push_str(l);
        }
        s
    }
}
fn starts_lower(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_lowercase())
}

/// Markdown, judged by its usual marks.
fn is_markdown(lines: &[&str]) -> bool {
    let mut marks = 0;
    let mut atx = 0;
    let mut escapes = 0;
    for l in lines.iter().take(20_000) {
        let t = l.trim();
        if matches!(t, "*" | "**" | "***" | "_" | "__") {
            marks += 1;
        }
        if t.starts_with('#') && t.trim_start_matches('#').starts_with(' ') && t.len() < 200 {
            atx += 1;
        }
        escapes += [
            "\\[", "\\]", "\\*", "\\_", "\\.", "\\(", "\\)", "\\-", "\\#",
        ]
        .iter()
        .filter(|e| t.contains(*e))
        .count();
    }
    marks >= 2 || atx >= 3 || escapes >= 5
}

struct Text {
    paras: Vec<Para>,
    md: bool,
    /// Blank lines between ordinary paragraphs.
    gap: usize,
}

fn paragraphs(text: &str) -> Text {
    let raw: Vec<&str> = text.split('\n').collect();
    let md = is_markdown(&raw);
    let mut style = 0u8;
    let mut lines: Vec<Line> = Vec::with_capacity(raw.len());
    for r in &raw {
        let r = r.trim_end();
        let t = r.trim_start();
        if md && matches!(t, "*" | "**" | "***" | "_" | "__") {
            style ^= match t.len() {
                1 => EM,
                2 => STRONG,
                _ => STRONG | EM,
            };
            lines.push(Line {
                text: "",
                indent: 0,
                len: 0,
                style,
                marker: true,
            });
            continue;
        }
        let lead = &r[..r.len() - t.len()];
        let indent = lead.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
        lines.push(Line {
            text: t,
            indent,
            len: indent + t.chars().count(),
            style,
            marker: false,
        });
    }

    // Shape of the file.
    let full: Vec<&Line> = lines.iter().filter(|l| !l.text.is_empty()).collect();
    let n = full.len();
    let blank = lines
        .iter()
        .filter(|l| l.text.is_empty() && !l.marker)
        .count();
    let mut lens: Vec<usize> = full.iter().map(|l| l.len).collect();
    lens.sort_unstable();
    let w = lens.get(n * 9 / 10).copied().unwrap_or(0);
    let wrapped = n >= 8
        && (30..=130).contains(&w)
        && lens
            .iter()
            .filter(|&&x| x * 10 >= w * 7 && x <= w + 4)
            .count()
            * 2
            >= n;
    // Blank lines between paragraphs: about one per line in unwrapped
    // text, one per few lines in wrapped text.
    let blank_sep = blank >= 3
        && if wrapped {
            blank * 20 >= n
        } else {
            blank * 10 >= n * 3
        };
    let base = full.iter().map(|l| l.indent).min().unwrap_or(0);
    // Indented first lines with plain continuation lines.
    let (mut after_full, mut indented) = (0usize, 0usize);
    for k in 1..lines.len() {
        if !lines[k].text.is_empty() && !lines[k - 1].text.is_empty() {
            after_full += 1;
            indented += usize::from(lines[k].indent > base);
        }
    }
    let indent_marks = wrapped && indented * 50 >= after_full && indented * 10 <= after_full * 8;

    let mut paras: Vec<Para> = vec![];
    let mut cur: Option<Para> = None;
    let mut blanks = 0usize;
    let mut prev_len = 0usize;
    let mut prev_heading = false;
    for l in &lines {
        if l.text.is_empty() {
            if let Some(p) = cur.take() {
                paras.push(p);
            }
            blanks += usize::from(!l.marker);
            continue;
        }
        let mut text = l.text;
        let mut atx = 0u8;
        if md {
            if let Some(h) = text.strip_prefix('#') {
                let level = 1 + h.chars().take_while(|&c| c == '#').count();
                let rest = h.trim_start_matches('#');
                if level <= 6 && rest.starts_with(' ') {
                    atx = level as u8;
                    text = rest.trim();
                    text = text.trim_end_matches('#').trim_end();
                }
            }
            if let Some(q) = text.strip_prefix("> ") {
                text = q;
            }
        }
        let start_new = match &cur {
            None => true,
            Some(p) => {
                atx > 0
                    || p.atx > 0
                    || p.style != l.style
                    || (!wrapped && !blank_sep)
                    || (indent_marks && l.indent > base)
                    || (wrapped && !blank_sep && prev_len * 4 < w * 3)
                    || scene_break(text)
                    || p.lines.last().is_some_and(|x| scene_break(x))
                    || (!blank_sep && !wrapped && heading_pattern(text).is_some())
                    || (heading_pattern(text).is_some()
                        && (prev_len * 10 < w * 6 || (wrapped && l.len * 10 < w * 6)))
                    || prev_heading
            }
        };
        if start_new {
            if let Some(p) = cur.take() {
                paras.push(p);
            }
            cur = Some(Para {
                lines: vec![text.to_string()],
                soft: vec![],
                before: if paras.is_empty() && blanks == 0 {
                    0
                } else {
                    blanks
                },
                after: 0,
                style: l.style,
                atx,
            });
        } else if let Some(p) = cur.as_mut() {
            p.soft.push(wrapped && prev_len * 10 >= w * 6);
            p.lines.push(text.to_string());
        }
        blanks = 0;
        prev_len = l.len;
        prev_heading = heading_pattern(text).is_some() && l.len * 10 < w * 6;
    }
    if let Some(p) = cur.take() {
        paras.push(p);
    }
    for k in 0..paras.len() {
        paras[k].after = paras.get(k + 1).map_or(99, |p| p.before);
    }
    if let Some(p) = paras.first_mut() {
        p.before = 99;
    }
    let mut gaps: Vec<usize> = paras.iter().skip(1).map(|p| p.before).collect();
    gaps.sort_unstable();
    let gap = gaps.get(gaps.len() / 2).copied().unwrap_or(0);
    Text { paras, md, gap }
}

// ---------------------------------------------------------------- metadata

pub(crate) fn camel_split(w: &str) -> String {
    // "БрендонСандерсон" → "Брендон Сандерсон".
    let mut out = String::new();
    let mut prev_lower = false;
    for c in w.chars() {
        if c.is_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = c.is_lowercase();
        out.push(c);
    }
    out
}

/// A line that reads like a person's name: two to four capitalized words.
pub(crate) fn name_like(s: &str) -> Option<String> {
    let s = s.trim().trim_end_matches(['.', ',']);
    if s.is_empty() || s.chars().count() > 60 {
        return None;
    }
    let joined: Vec<String> = s.split_whitespace().map(camel_split).collect();
    let joined = joined.join(" ");
    let words: Vec<&str> = joined.split_whitespace().collect();
    if !(2..=4).contains(&words.len()) {
        return None;
    }
    let ok = words.iter().all(|w| {
        let initial = w.chars().count() == 2 && w.ends_with('.');
        let capital = w.chars().next().is_some_and(|c| c.is_uppercase());
        let letters = w
            .chars()
            .all(|c| c.is_alphabetic() || matches!(c, '.' | '-' | '\'' | '’'));
        // Not "CHAPTER" or "II".
        let shouting = w.chars().skip(1).all(|c| c.is_uppercase() || c == '.');
        capital && letters && (initial || !shouting)
    });
    let long = words.iter().any(|w| w.chars().count() >= 3);
    // "The Forest", "Of Mice": a title, not a name.
    let article = words.iter().any(|w| {
        matches!(
            w.to_lowercase().as_str(),
            "the" | "a" | "an" | "of" | "and" | "in" | "on" | "at" | "to" | "for" | "with" | "my"
        )
    });
    let ok = ok && !article;
    (ok && long).then_some(joined)
}

/// "(Series - 3)" → ("Series", "3").
fn series_line(s: &str) -> Option<(String, String)> {
    let inner = s.trim().strip_prefix('(')?.strip_suffix(')')?.trim();
    let (name, num) = inner
        .rsplit_once(" - ")
        .or_else(|| inner.rsplit_once(" №"))?;
    let num = num.trim();
    if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    // "Stars of fantasy , Mistborn": the last name is the series.
    let name = name.rsplit(',').next().unwrap_or(name).trim();
    (!name.is_empty()).then(|| (name.to_string(), num.to_string()))
}

/// Title and authors from a file name: "Author - Title", "Title (Author)",
/// "Author_Title"; otherwise the name is the title.
pub(crate) fn from_name(name: &str) -> (String, Vec<String>) {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let mut stem = base;
    for exts in [[".txt", ".rtf", ".text"], [".fb2", ".epub", ".doc"], [".html", ".htm", ".xhtml"]] {
        for ext in exts {
            let cut = stem.len().saturating_sub(ext.len());
            if cut > 0 && stem.is_char_boundary(cut) && stem[cut..].eq_ignore_ascii_case(ext) {
                stem = &stem[..cut];
            }
        }
    }
    let underscored = stem.contains('_') && !stem.contains(' ');
    let clean = |s: &str| {
        s.replace('_', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    for sep in [" - ", " — ", " – "] {
        if let Some((a, t)) = stem.split_once(sep) {
            let (a, t) = (clean(a), clean(t));
            if !a.is_empty() && !t.is_empty() {
                let authors = a
                    .split([',', ';'])
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect();
                return (t, authors);
            }
        }
    }
    let all = clean(stem);
    if let Some(open) = all.rfind(" (") {
        if let Some(inner) = all[open + 2..].strip_suffix(')') {
            if let Some(n) = name_like(inner) {
                return (all[..open].trim().to_string(), vec![n]);
            }
        }
    }
    if underscored {
        if let Some((a, t)) = stem.split_once('_') {
            let cap = |s: &str| s.chars().next().is_some_and(|c| c.is_uppercase());
            if cap(a) && cap(t) && a.chars().all(char::is_alphabetic) && t.contains('_') {
                return (clean(t), vec![clean(a)]);
            }
        }
    }
    (all, vec![])
}

struct Head {
    /// Paragraphs of the title block at the start.
    count: usize,
    title: Option<usize>,
    authors: Vec<(usize, String)>,
    series: Option<(String, String)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Series,
    Title,
    Name,
    Other,
}

fn find_head(t: &Text, plains: &[String]) -> Head {
    let mut head = Head {
        count: 0,
        title: None,
        authors: vec![],
        series: None,
    };
    let n = t.paras.len();
    let big = |g: usize| if t.gap == 0 { g >= 1 } else { g >= t.gap + 2 };
    let short = |k: usize| {
        k < n
            && t.paras[k].one_line()
            && plains[k].chars().count() <= 120
            && heading_pattern(&plains[k]).is_none()
            && !scene_break(&plains[k])
            && !plains[k].ends_with([',', ':', ';'])
            && !["For ", "To ", "Посвящ", "Памяти "]
                .iter()
                .any(|w| plains[k].starts_with(w))
    };
    let role = |k: usize| {
        if series_line(&plains[k]).is_some() {
            Role::Series
        } else if k + 1 < n && series_line(&plains[k + 1]).is_some() {
            Role::Title
        } else if name_like(&plains[k]).is_some() {
            Role::Name
        } else {
            Role::Other
        }
    };
    let mut count = 0;
    while count < 4 && short(count) {
        count += 1;
        if big(t.paras[count - 1].after) {
            break;
        }
    }
    if count == 0 || count >= n {
        return head;
    }
    let closes = big(t.paras[count - 1].after) || heading_pattern(&plains[count]).is_some();
    if !closes {
        return head;
    }
    // Lines set apart one by one: take a name, a title or a series line.
    let mut roles: Vec<Role> = (0..count).map(role).collect();
    while count < 4 && short(count) && count + 1 < n {
        let r = role(count);
        let names = roles.iter().filter(|&&x| x == Role::Name).count();
        let titles = roles
            .iter()
            .filter(|&&x| matches!(x, Role::Title | Role::Other))
            .count();
        let takes = match r {
            Role::Series => true,
            Role::Name => names == 0,
            _ => titles == 0,
        };
        if !takes {
            break;
        }
        roles.push(r);
        count += 1;
    }
    for (k, r) in roles.iter().enumerate() {
        match r {
            Role::Series => head.series = series_line(&plains[k]),
            Role::Title | Role::Other => {
                if head.title.is_none() {
                    head.title = Some(k);
                }
            }
            Role::Name => head
                .authors
                .push((k, name_like(&plains[k]).unwrap_or_default())),
        }
    }
    if head.title.is_none() && head.authors.len() >= 2 {
        // Two names: the author comes first.
        head.title = Some(head.authors.remove(1).0);
    }
    if head.title.is_none() && head.authors.len() == 1 && count == 1 {
        head.title = Some(head.authors.remove(0).0);
    }
    head.count = count;
    head
}

/// Heading candidates, settled: numbers close to each other are notes, not
/// chapters, and a weak heading needs text after it unless it sits close
/// under another one ("Part One" / "Its name"). `rank` is 0 for text.
pub(crate) fn settle(
    plains: &[String],
    rank: &mut [u8],
    strong: &[bool],
    number: &[bool],
    close: &dyn Fn(usize) -> bool,
    from: usize,
) {
    let n = plains
        .len()
        .min(rank.len())
        .min(strong.len())
        .min(number.len());
    let size_after = |rank: &[u8], k: usize| -> usize {
        let mut size = 0;
        for j in k + 1..n {
            if rank[j] > 0 {
                break;
            }
            size += plains[j].len();
        }
        size
    };
    // Four or more headings in a row with nothing between: a list of
    // contents, not chapters.
    let mut k = from;
    while k < n {
        if rank[k] == 0 {
            k += 1;
            continue;
        }
        let mut j = k + 1;
        while j < n && (rank[j] > 0 || plains[j].is_empty()) {
            j += 1;
        }
        if (k..j).filter(|&x| rank[x] > 0).count() >= 4 {
            for r in rank.iter_mut().take(j).skip(k) {
                *r = 0;
            }
        }
        k = j;
    }
    let mut k = from;
    while k < n {
        if !number[k] || rank[k] == 0 {
            k += 1;
            continue;
        }
        let mut run = vec![];
        let mut j = k;
        while j < n && !(rank[j] > 0 && strong[j]) {
            if number[j] && rank[j] > 0 {
                run.push(j);
            }
            j += 1;
        }
        let mut sizes: Vec<usize> = run.iter().map(|&r| size_after(rank, r)).collect();
        sizes.sort_unstable();
        if sizes.get(sizes.len() / 2).is_some_and(|&m| m < 2000) {
            for r in run {
                rank[r] = 0;
            }
        }
        k = j;
    }
    for k in from..n {
        if rank[k] == 0 || strong[k] {
            continue;
        }
        let mut text = 0;
        for j in k + 1..n {
            if rank[j] > 0 {
                break;
            }
            text += plains[j].len();
            if text >= 400 {
                break;
            }
        }
        let joins = k > 0 && rank[k - 1] > 0 && close(k);
        if text < 400 && !joins {
            rank[k] = 0;
        }
    }
}

// ---------------------------------------------------------------- the book

/// A block of a converted text.
pub(crate) enum Block {
    /// Finished XHTML.
    Html(String),
    /// A heading: level 1..6, its inner XHTML, plain text, class.
    Head(u8, String, String, &'static str),
}

/// A converted text ready to become pages.
pub(crate) struct Book {
    pub meta: Meta,
    pub lang: String,
    pub uid: String,
    pub blocks: Vec<Block>,
    /// Footnotes: finished XHTML, each with its id.
    pub notes: Vec<String>,
    pub files: Vec<pack::Item>,
    pub cover: Option<String>,
    /// Styles of the source, after the common ones.
    pub css: String,
}

pub(crate) const CSS: &str = "body{margin:0 4%;line-height:1.45}
p{margin:0;text-indent:1.4em;text-align:justify}
h1,h2,h3,h4,h5,h6{text-align:center;text-indent:0;margin:1.4em 0 .8em;line-height:1.25;page-break-after:avoid}
h1{font-size:1.6em}h2{font-size:1.35em}h3{font-size:1.2em}h4,h5,h6{font-size:1.05em}
h1.book-title{font-size:1.8em;margin-top:20%}
p.author{text-align:center;text-indent:0;font-size:1.2em;margin:.6em 0}
p.break{text-align:center;text-indent:0;margin:1em 0}
p.v{text-indent:0;text-align:left;margin:.6em 0 .6em 8%}
p.c{text-align:center;text-indent:0}p.r{text-align:right;text-indent:0}p.l{text-align:left}
div.image{text-align:center;margin:1em 0;text-indent:0}
img{max-width:100%}
.cover{margin:0;padding:0;text-align:center}.cover img{height:100%;max-width:100%}
a.note{vertical-align:super;font-size:.75em;line-height:0;text-decoration:none}
table{border-collapse:collapse;margin:1em auto}td,th{border:1px solid #888;padding:.2em .4em;text-indent:0;vertical-align:top}
td p{text-indent:0}
div.note{margin:.6em 0}div.note p{text-indent:0}
";

pub(crate) fn page(title: &str, lang: &str, body: &str, class: &str) -> String {
    let class = if class.is_empty() {
        String::new()
    } else {
        format!(" class=\"{class}\"")
    };
    let lang = epub::escape(lang);
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{lang}\" lang=\"{lang}\">\n<head><meta charset=\"utf-8\"/><title>{}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/></head>\n<body{class}>\n{body}\n</body>\n</html>\n",
        epub::escape(title)
    )
}

/// Links inside the book are written as \x01id\x02 in an href and become
/// "file#id" once the pages are cut.
pub(crate) fn target(id: &str) -> String {
    format!("\u{1}{id}\u{2}")
}
fn ids_in(body: &str, file: &str, map: &mut HashMap<String, String>) {
    let mut rest = body;
    while let Some(i) = rest.find(" id=\"") {
        let tail = &rest[i + 5..];
        let end = tail.find('"').unwrap_or(tail.len());
        map.entry(tail[..end].to_string())
            .or_insert_with(|| file.to_string());
        rest = &tail[end..];
    }
}
fn fill(s: &str, map: &HashMap<String, String>, here: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('\u{1}') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let end = tail.find('\u{2}').unwrap_or(tail.len());
        let id = &tail[..end];
        match map.get(id) {
            Some(f) => {
                let _ = write!(out, "{f}#{id}");
            }
            None => out.push_str(here),
        }
        rest = tail.get(end + 1..).unwrap_or("");
    }
    out.push_str(rest);
    out
}

const PAGE: usize = 200_000;

/// Pages, contents and package of a converted text.
pub(crate) fn assemble(b: Book, modified: &str, ru: bool) -> Result<Vec<u8>, Error> {
    let Book {
        mut meta,
        lang,
        uid,
        blocks,
        notes,
        files,
        cover,
        css,
    } = b;
    let has_text = blocks.iter().any(|b| match b {
        Block::Html(h) => h.contains("<img") || !html::plain(h).trim().is_empty(),
        Block::Head(_, _, t, _) => !t.trim().is_empty(),
    });
    if !has_text && cover.is_none() {
        return Err(broken(ru, "the file has no text", "в файле нет текста"));
    }
    if meta.title.trim().is_empty() {
        meta.title = if lang == "ru" {
            "Без названия"
        } else {
            "Untitled"
        }
        .into();
    }
    if meta.language.is_empty() {
        meta.language = lang.clone();
    }
    let title = meta.title.clone();
    let top = blocks
        .iter()
        .filter_map(|b| match b {
            Block::Head(l, _, _, c) if *c != "book-title" => Some(*l),
            _ => None,
        })
        .min()
        .unwrap_or(2);

    let mut pages: Vec<(String, String)> = vec![];
    let mut body = String::new();
    let mut only_heads = true;
    let mut toc: Vec<Toc> = vec![];
    let mut first_in_page = true;
    let name = |k: usize| format!("part{k:04}.xhtml");
    for (k, b) in blocks.into_iter().enumerate() {
        let split = match &b {
            Block::Head(l, _, _, c) => *l <= top + 1 && *c != "book-title" && !only_heads,
            Block::Html(_) => body.len() >= PAGE,
        };
        if split && !body.is_empty() {
            pages.push((name(pages.len()), std::mem::take(&mut body)));
            only_heads = true;
            first_in_page = true;
        }
        match b {
            Block::Html(h) => {
                body.push_str(&h);
                body.push('\n');
                only_heads = false;
            }
            Block::Head(l, inner, text, class) => {
                let id = format!("h{k}");
                let _ = writeln!(
                    body,
                    "<h{l} id=\"{id}\"{}>{inner}</h{l}>",
                    if class.is_empty() {
                        String::new()
                    } else {
                        format!(" class=\"{class}\"")
                    }
                );
                if class != "book-title" && l <= top + 3 {
                    let file = name(pages.len());
                    toc.push(Toc {
                        title: text.chars().take(200).collect(),
                        href: if first_in_page {
                            file
                        } else {
                            format!("{file}#{id}")
                        },
                        depth: (l - top) as usize,
                    });
                }
            }
        }
        first_in_page = false;
    }
    if !body.is_empty() || pages.is_empty() {
        pages.push((name(pages.len()), body));
    }
    // Each entry at most one level below the one before it, the first at
    // the top: the navigation lists nest properly.
    let mut prev: Option<usize> = None;
    for t in &mut toc {
        t.depth = t.depth.min(prev.map_or(0, |p| p + 1));
        prev = Some(t.depth);
    }
    if toc.is_empty() {
        toc.push(Toc {
            title: title.clone(),
            href: pages[0].0.clone(),
            depth: 0,
        });
    }
    if !notes.is_empty() {
        let head = if lang == "ru" {
            "Примечания"
        } else {
            "Notes"
        };
        let mut s = format!("<h2>{head}</h2>\n");
        for n in &notes {
            s.push_str(n);
            s.push('\n');
        }
        toc.push(Toc {
            title: head.into(),
            href: "notes.xhtml".into(),
            depth: 0,
        });
        pages.push(("notes.xhtml".into(), s));
    }
    let mut map = HashMap::new();
    for (f, b) in &pages {
        ids_in(b, f, &mut map);
    }
    let pages: Vec<pack::Item> = pages
        .into_iter()
        .map(|(path, b)| {
            let b = if b.contains('\u{1}') {
                fill(&b, &map, &path)
            } else {
                b
            };
            pack::Item {
                bytes: page(
                    &title,
                    &lang,
                    &b,
                    if path == "notes.xhtml" { "notes" } else { "" },
                )
                .into_bytes(),
                path,
                media: "application/xhtml+xml".into(),
            }
        })
        .collect();
    let cover_page = cover.as_ref().map(|c| {
        let body = format!(
            "<div class=\"cover\"><img src=\"{}\" alt=\"\"/></div>",
            epub::escape(c)
        );
        page(&title, &lang, &body, "cover")
    });
    let mut files = files;
    files.push(pack::Item {
        path: "style.css".into(),
        media: "text/css".into(),
        bytes: format!("{CSS}{css}").into_bytes(),
    });
    pack::build(
        pack::Pack {
            uid,
            lang: lang.clone(),
            meta,
            modified: modified.to_string(),
            pages,
            files,
            cover,
            cover_page,
            toc,
        },
        &|body| page(&title, &lang, body, ""),
    )
}

// ---------------------------------------------------------------- TXT

struct Parsed {
    meta: Meta,
    lang: String,
    blocks: Vec<Block>,
}

fn parse(d: &[u8], name: &str, ru: bool) -> Result<Parsed, Error> {
    if d.is_empty() {
        return Err(broken(ru, "the file is empty", "файл пуст"));
    }
    let (s, _) = decode(d);
    let bad = s
        .chars()
        .filter(|&c| (c as u32) < 0x20 && !matches!(c, '\n' | '\r' | '\t' | '\u{c}'))
        .count()
        + s.chars().filter(|&c| c == '\u{fffd}').count();
    if bad * 10 > s.chars().count().max(1) {
        return Err(broken(
            ru,
            "this is not a text file",
            "это не текстовый файл",
        ));
    }
    let s = normalize(&s);
    let lang = language(&s);
    let t = paragraphs(&s);
    if t.paras.is_empty() {
        return Err(broken(ru, "the file has no text", "в файле нет текста"));
    }
    let rendered: Vec<(String, String)> = t
        .paras
        .iter()
        .map(|p| {
            let raw = p.raw();
            if t.md {
                // Line breaks survive inline parsing as \n.
                inline_md(&raw)
            } else {
                (html::escape(&raw), raw)
            }
        })
        .collect();
    let plains: Vec<String> = rendered
        .iter()
        .map(|(_, p)| p.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();

    // Metadata: clear title lines, else the file name, else the first line.
    let head = find_head(&t, &plains);
    let (name_title, name_authors) = from_name(name);
    let mut meta = Meta::default();
    let head_title = head.title.map(|k| plains[k].clone());
    let head_authors: Vec<String> = head.authors.iter().map(|(_, a)| a.clone()).collect();
    if head_title.is_some() && !head_authors.is_empty() {
        meta.title = head_title.clone().unwrap_or_default();
        meta.authors = head_authors;
    } else if !name_authors.is_empty() {
        meta.title = name_title;
        meta.authors = name_authors;
    } else if let Some(h) = head_title.clone() {
        meta.title = h;
    } else {
        meta.title = name_title;
    }
    if meta.title.is_empty() {
        meta.title = plains
            .first()
            .map(|p| p.chars().take(80).collect())
            .unwrap_or_default();
    }
    if let Some((s, n)) = head.series.clone() {
        meta.series = s;
        meta.series_index = n;
    }
    meta.language = lang.clone();

    // Headings: by their words, or a short line set apart by blank lines
    // and followed by text.
    let n = t.paras.len();
    let mut rank: Vec<u8> = vec![0; n]; // 0 none, else rank (1 part, 2 chapter)
    let mut strong = vec![false; n];
    let mut number = vec![false; n];
    for k in head.count..n {
        let p = &t.paras[k];
        let s = &plains[k];
        if !p.one_line() || s.is_empty() || scene_break(s) {
            continue;
        }
        if p.atx > 0 {
            rank[k] = p.atx.min(6);
            strong[k] = true;
            continue;
        }
        // More blank lines around it than around paragraphs; the first line of
        // a chapter has the usual gap after it.
        let set_apart = p.before > t.gap && p.after > t.gap;
        if let Some(r) = heading_pattern(s) {
            // In a file with no blank lines a pattern is enough; with
            // blank lines it needs one before it at least.
            if t.gap == 0 || p.before >= t.gap.max(1) || k == head.count {
                rank[k] = r;
                // A bare number may be a note number: it needs text after it.
                strong[k] = !number_heading(s);
                number[k] = !strong[k];
                continue;
            }
        }
        let words = s.split_whitespace().count();
        let first = s.chars().next().unwrap_or(' ');
        let bold = t.md && p.style & STRONG != 0;
        // A line in italics set apart is a quote or a message, not a heading.
        let italic = t.md
            && (p.style & EM != 0 || {
                let h = &rendered[k].0;
                h.starts_with("<em>") && h.ends_with("</em>")
            });
        if italic {
            continue;
        }
        if (set_apart || (bold && p.before > t.gap))
            && s.chars().count() <= 90
            && words <= 12
            && !s.ends_with([',', ';', ':', '-', '–', '—'])
            && !matches!(first, '-' | '–' | '—')
            && (first.is_alphanumeric() || matches!(first, '«' | '"' | '“' | '„' | '\''))
            && !first.is_lowercase()
            && !(s.ends_with(['.', '!', '?', '…']) && words > 6)
            && s.matches('(').count() == s.matches(')').count()
            && s.matches('«').count() == s.matches('»').count()
        {
            rank[k] = 2;
        }
    }
    let close = |k: usize| t.paras[k].before <= t.gap || t.paras[k].before < t.paras[k].after;
    settle(&plains, &mut rank, &strong, &number, &close, head.count);
    let has_parts = (head.count..n).any(|k| rank[k] == 1 && t.paras[k].atx == 0 && strong[k]);
    let level = |k: usize| -> u8 {
        if t.paras[k].atx > 0 {
            t.paras[k].atx.clamp(2, 6)
        } else if has_parts {
            rank[k] + 1
        } else {
            2
        }
    };

    let mut blocks: Vec<Block> = vec![];
    let mut k = 0;
    while k < n {
        let (h, _) = &rendered[k];
        let h = h.replace('\n', "<br/>");
        let p = &t.paras[k];
        let style_wrap = |s: String| -> String {
            if !t.md || p.atx > 0 {
                return s;
            }
            let mut s = s;
            if p.style & EM != 0 {
                s = format!("<em>{s}</em>");
            }
            if p.style & STRONG != 0 && rank[k] == 0 {
                s = format!("<strong>{s}</strong>");
            }
            s
        };
        if k < head.count {
            if Some(k) == head.title {
                blocks.push(Block::Head(1, h, plains[k].clone(), "book-title"));
            } else {
                let class = if head.authors.iter().any(|(i, _)| *i == k) {
                    "author"
                } else {
                    "c"
                };
                blocks.push(Block::Html(format!("<p class=\"{class}\">{h}</p>")));
            }
            k += 1;
            continue;
        }
        if scene_break(&plains[k]) && p.one_line() {
            blocks.push(Block::Html(format!(
                "<p class=\"break\">{}</p>",
                html::escape(&plains[k])
            )));
            k += 1;
            continue;
        }
        if rank[k] > 0 {
            // Consecutive heading lines make one heading.
            let mut inner = h;
            let mut text = plains[k].clone();
            let lv = level(k);
            while k + 1 < n
                && rank[k + 1] > 0
                && (!strong[k + 1]
                    || (t.paras[k + 1].atx > 0
                        && t.paras[k + 1].atx == t.paras[k].atx
                        && heading_pattern(&plains[k]).is_some()
                        && heading_pattern(&plains[k + 1]).is_none()))
                && (t.paras[k + 1].before <= t.gap || t.paras[k + 1].before < t.paras[k + 1].after)
                && text.chars().count() < 120
            {
                k += 1;
                inner.push_str("<br/>");
                inner.push_str(&rendered[k].0.replace('\n', "<br/>"));
                text.push_str(". ");
                text.push_str(&plains[k]);
            }
            blocks.push(Block::Head(lv, inner, text, ""));
            k += 1;
            continue;
        }
        let verse = p.lines.len() > 1 && p.soft.iter().all(|s| !s);
        let class = if verse { " class=\"v\"" } else { "" };
        blocks.push(Block::Html(format!("<p{class}>{}</p>", style_wrap(h))));
        k += 1;
    }
    Ok(Parsed { meta, lang, blocks })
}

/// An EPUB 3 made from a plain text file.
pub fn convert(d: &[u8], name: &str, modified: &str, ru: bool) -> Result<Vec<u8>, Error> {
    let p = parse(d, name, ru)?;
    assemble(
        Book {
            meta: p.meta,
            lang: p.lang,
            uid: format!("booksplice-txt:{:08x}", epub::crc32(d)),
            blocks: p.blocks,
            notes: vec![],
            files: vec![],
            cover: None,
            css: String::new(),
        },
        modified,
        ru,
    )
}
/// The metadata without converting the text.
pub fn describe(d: &[u8], name: &str, ru: bool) -> Result<Meta, Error> {
    Ok(parse(d, name, ru)?.meta)
}

// BOOKSPLICE_TXT_LIST: a file with one text file path per line;
// BOOKSPLICE_TXT_OUT: where the EPUBs go. Sources are only read.
#[test]
#[ignore]
fn corpus() {
    let (Some(list), Some(out)) = (
        std::env::var_os("BOOKSPLICE_TXT_LIST"),
        std::env::var_os("BOOKSPLICE_TXT_OUT"),
    ) else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    let mut failed = 0;
    for line in std::fs::read_to_string(list).unwrap().lines() {
        let data = std::fs::read(line).unwrap();
        let name = line.rsplit('/').next().unwrap_or(line);
        let t = std::time::Instant::now();
        match convert(&data, name, "2026-12-21T00:00:00Z", true) {
            Ok(e) => {
                let b = epub::open(&e).unwrap();
                eprintln!(
                    "{name:22} ok {:>5} ms {:>6} KB -> {:>6} KB {:8} toc {:>3} | {} — {} | {} {}",
                    t.elapsed().as_millis(),
                    data.len() / 1024,
                    e.len() / 1024,
                    decode(&data).1,
                    b.toc.len(),
                    b.meta.authors.join(", "),
                    b.meta.title,
                    b.meta.series,
                    b.meta.series_index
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
pub(crate) mod tests {
    use super::*;

    /// Well-formed XML, as far as a reader's strict parser cares: tags
    /// balanced, attributes quoted, entities known, no stray `<` or `&`.
    pub(crate) fn well_formed(s: &str) -> Result<(), String> {
        let mut stack: Vec<String> = vec![];
        let mut rest = s;
        while let Some(i) = rest.find(['<', '&']) {
            let text = &rest[..i];
            if text.contains('>') && !stack.is_empty() && text.contains("]]>") {
                return Err("]]> in text".into());
            }
            rest = &rest[i..];
            if rest.starts_with('&') {
                let end = rest.find(';').ok_or("& without ;")?;
                let name = &rest[1..end];
                let ok = matches!(name, "amp" | "lt" | "gt" | "quot" | "apos")
                    || (name.starts_with('#') && name.len() > 1);
                if !ok {
                    return Err(format!("entity {name}"));
                }
                rest = &rest[end + 1..];
                continue;
            }
            let end = rest.find('>').ok_or("< without >")?;
            let tag = &rest[1..end];
            rest = &rest[end + 1..];
            if tag.starts_with('?') || tag.starts_with('!') {
                continue;
            }
            if tag.contains('<') {
                return Err(format!("< inside tag {tag}"));
            }
            if let Some(name) = tag.strip_prefix('/') {
                match stack.pop() {
                    Some(open) if open == name.trim() => {}
                    other => return Err(format!("</{name}> closes {other:?}")),
                }
                continue;
            }
            let self_closing = tag.ends_with('/');
            let tag = tag.trim_end_matches('/');
            let name: String = tag.chars().take_while(|c| !c.is_whitespace()).collect();
            if name.is_empty() {
                return Err("empty tag".into());
            }
            // Attributes: name="value" pairs.
            let mut attrs = tag[name.len()..].trim();
            let mut seen = vec![];
            while !attrs.is_empty() {
                let eq = attrs
                    .find('=')
                    .ok_or(format!("attribute without = in {tag}"))?;
                let an = attrs[..eq].trim().to_string();
                if seen.contains(&an) {
                    return Err(format!("duplicate attribute {an}"));
                }
                seen.push(an);
                let v = attrs[eq + 1..].trim_start();
                let q = v.chars().next().ok_or("no value")?;
                if q != '"' && q != '\'' {
                    return Err(format!("unquoted attribute in {tag}"));
                }
                let close = v[1..].find(q).ok_or("unclosed attribute")?;
                if v[1..1 + close].contains('<') {
                    return Err("< in attribute".into());
                }
                attrs = v[close + 2..].trim_start();
            }
            if !self_closing {
                stack.push(name);
            }
        }
        if stack.is_empty() {
            Ok(())
        } else {
            Err(format!("unclosed {stack:?}"))
        }
    }

    /// Every XHTML file of an EPUB is well-formed, ids are unique and
    /// internal links point at files of the book.
    pub(crate) fn check_epub(e: &[u8]) -> Vec<(String, String)> {
        let entries = epub::entries(e).unwrap();
        let names: Vec<String> = entries.iter().map(|x| x.name.clone()).collect();
        let mut pages = vec![];
        for x in &entries {
            if x.name.ends_with(".xhtml") || x.name.ends_with(".opf") || x.name.ends_with(".ncx") {
                let s = String::from_utf8(epub::read(e, x).unwrap()).unwrap();
                if let Err(err) = well_formed(&s) {
                    panic!("{}: {err}\n{s}", x.name);
                }
                assert!(!s.contains('\u{1}') && !s.contains('\u{2}'), "{}", x.name);
                let mut ids = std::collections::HashSet::new();
                let mut rest = s.as_str();
                while let Some(i) = rest.find(" id=\"") {
                    let t = &rest[i + 5..];
                    let end = t.find('"').unwrap();
                    assert!(
                        ids.insert(t[..end].to_string()),
                        "duplicate id {}",
                        &t[..end]
                    );
                    rest = &t[end..];
                }
                let mut rest = s.as_str();
                while let Some(i) = rest.find(" href=\"") {
                    let t = &rest[i + 7..];
                    let end = t.find('"').unwrap();
                    let href = &t[..end];
                    if !href.contains("://") && !href.starts_with("mailto:") {
                        let file = href.split('#').next().unwrap();
                        assert!(
                            file.is_empty() || names.iter().any(|n| n.ends_with(file)),
                            "{}: broken link {href}",
                            x.name
                        );
                    }
                    rest = &t[end..];
                }
                pages.push((x.name.clone(), s));
            }
        }
        pages
    }

    fn page_text(pages: &[(String, String)]) -> String {
        pages
            .iter()
            .filter(|(n, _)| n.contains("part"))
            .map(|(_, s)| s.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    const RU: &str = "Анна Петрова\n\nТёмный лес\n\n\n\nГлава 1\n\n\n\nЛес стоял тёмный и тихий, & никто не знал, что <в нём> скрывается. Даже старый лесник, проживший рядом всю жизнь, не заходил дальше опушки и детям не велел.\n\nВторой абзац этой главы, достаточно длинный, чтобы быть обычным текстом книги, а не заголовком: в нём есть запятые, точки и всё остальное.\n\n* * *\n\nПосле разрыва сцены текст продолжается ещё одним длинным абзацем, чтобы у главы было достаточно текста после заголовка и всё сходилось.\n\n\n\nГлава 2\n\n\n\nВторая глава начинается здесь. Она тоже довольно длинная, чтобы её заголовок считался заголовком: здесь много слов и много букв, и много запятых, и даже точка с запятой; и снова слова.\n\nЕщё абзац второй главы, тоже не короткий, с разными словами, чтобы проверить сборку страниц и оглавления в целом.\n";

    fn koi8_encode(s: &str) -> Vec<u8> {
        s.chars()
            .map(|c| {
                if (c as u32) < 0x80 {
                    c as u8
                } else {
                    KOI8R
                        .iter()
                        .position(|&u| u as u32 == c as u32)
                        .map_or(b'?', |k| 0x80 + k as u8)
                }
            })
            .collect()
    }
    fn cp866_encode(s: &str) -> Vec<u8> {
        s.chars()
            .map(|c| {
                if (c as u32) < 0x80 {
                    c as u8
                } else {
                    CP866
                        .iter()
                        .position(|&u| u as u32 == c as u32)
                        .map_or(b'?', |k| 0x80 + k as u8)
                }
            })
            .collect()
    }
    fn utf16(s: &str, le: bool, bom: bool) -> Vec<u8> {
        let mut out = vec![];
        if bom {
            out.extend_from_slice(if le { &[0xff, 0xfe] } else { &[0xfe, 0xff] });
        }
        for u in s.encode_utf16() {
            out.extend_from_slice(&if le { u.to_le_bytes() } else { u.to_be_bytes() });
        }
        out
    }

    #[test]
    fn encodings() {
        let plain = RU.replace('ё', "е").replace('Ё', "Е");
        assert_eq!(decode(RU.as_bytes()), (RU.to_string(), "UTF-8"));
        let mut bom = b"\xef\xbb\xbf".to_vec();
        bom.extend_from_slice(RU.as_bytes());
        assert_eq!(decode(&bom).0, RU);
        for (le, b) in [(true, true), (false, true), (true, false), (false, false)] {
            let (s, name) = decode(&utf16(RU, le, b));
            assert_eq!(s, RU, "{name}");
            assert_eq!(name, if le { "UTF-16LE" } else { "UTF-16BE" });
        }
        let (s, name) = decode(&crate::fb2::tests::cp1251_encode(RU));
        assert_eq!((s.as_str(), name), (RU, "CP1251"));
        let (s, name) = decode(&koi8_encode(&plain));
        assert_eq!((s.as_str(), name), (plain.as_str(), "KOI8-R"));
        let (s, name) = decode(&cp866_encode(&plain));
        assert_eq!((s.as_str(), name), (plain.as_str(), "CP866"));
        // Western text in Windows-1252.
        let fr = b"Le caf\xe9 \xe9tait cr\xe8me, d\x92accord \x96 tr\xe8s bien.";
        assert_eq!(
            decode(fr),
            (
                "Le café était crème, d’accord – très bien.".into(),
                "CP1252"
            )
        );
        // A damaged byte in UTF-8 stays UTF-8.
        let mut bad = RU.as_bytes().to_vec();
        bad[200] = 0xff;
        assert_eq!(decode(&bad).1, "UTF-8");
        assert_eq!(normalize("a\r\nb\rc\u{0}d\u{c}e"), "a\nb\ncd\n\ne");
        assert_eq!(language(RU), "ru");
        assert_eq!(language("Hello, world"), "en");
    }

    #[test]
    fn book() {
        for data in [
            RU.as_bytes().to_vec(),
            crate::fb2::tests::cp1251_encode(RU),
            utf16(RU, true, false),
            RU.replace('\n', "\r\n").into_bytes(),
        ] {
            let e = convert(&data, "book.txt", "2026-12-21T10:00:00Z", true).unwrap();
            let pages = check_epub(&e);
            let b = epub::open(&e).unwrap();
            assert_eq!(b.meta.title, "Тёмный лес");
            assert_eq!(b.meta.authors, vec!["Анна Петрова".to_string()]);
            assert_eq!(b.meta.language, "ru");
            let titles: Vec<&str> = b.toc.iter().map(|t| t.title.as_str()).collect();
            assert_eq!(titles, ["Глава 1", "Глава 2"]);
            let text = page_text(&pages);
            assert!(text.contains("<h1 id=\"h1\" class=\"book-title\">Тёмный лес</h1>"));
            assert!(text.contains("<p class=\"author\">Анна Петрова</p>"));
            assert!(text.contains("тихий, &amp; никто не знал, что &lt;в нём&gt; скрывается"));
            assert!(text.contains("<p class=\"break\">* * *</p>"));
            // A page for the title and one for each chapter.
            assert!(pages.iter().any(|(n, _)| n == "OEBPS/part0002.xhtml"));
            let opf = &pages.iter().find(|(n, _)| n.ends_with(".opf")).unwrap().1;
            assert!(opf.contains("booksplice-txt:"));
            assert_eq!(describe(&data, "book.txt", true).unwrap(), b.meta);
        }
    }

    #[test]
    fn paragraphs_and_headings() {
        // Hard-wrapped with indented first lines and no blank lines.
        let mut wrapped = String::from("CHAPTER ONE\n");
        let para = "The quick brown fox jumps over the lazy dog and keeps running through the forest until night falls. ";
        for k in 0..6 {
            let text = para.repeat(3) + &format!("End {k}.");
            let mut line = String::from("    ");
            for w in text.split(' ') {
                if line.len() + w.len() > 70 {
                    wrapped.push_str(line.trim_end());
                    wrapped.push('\n');
                    line.clear();
                }
                line.push_str(w);
                line.push(' ');
            }
            wrapped.push_str(line.trim_end());
            wrapped.push('\n');
        }
        wrapped.push_str("CHAPTER TWO\n");
        wrapped.push_str(
            &"    Short indented line of the second chapter.\nIt goes on here.\n".repeat(4),
        );
        let e = convert(
            wrapped.as_bytes(),
            "Tolkien - The Hobbit.txt",
            "2026-12-21T10:00:00Z",
            false,
        )
        .unwrap();
        let pages = check_epub(&e);
        let text = page_text(&pages);
        assert_eq!(text.matches("End ").count(), 6);
        // Each paragraph joined into one.
        for k in 0..6 {
            let p = text
                .split("<p")
                .find(|p| p.contains(&format!("End {k}.")))
                .unwrap();
            assert_eq!(p.matches("The quick brown fox").count(), 3, "{p}");
            assert!(!p.contains("<br/>"));
        }
        let b = epub::open(&e).unwrap();
        assert_eq!(
            (b.meta.title.as_str(), b.meta.authors.clone()),
            ("The Hobbit", vec!["Tolkien".to_string()])
        );
        assert_eq!(b.meta.language, "en");
        let titles: Vec<&str> = b.toc.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["CHAPTER ONE", "CHAPTER TWO"]);

        // One paragraph per line, parts and chapters, notes at the end.
        let mut s = String::from("Часть первая\nГлава 1\n");
        let lines = "Строка текста.\nДругая строка, подлиннее, которая является абзацем и идёт дальше, и ещё дальше.\n– Реплика?\n";
        s.push_str(&lines.repeat(12));
        s.push_str("Глава 2\n");
        s.push_str(&lines.repeat(12));
        s.push_str("Часть вторая\nГлава 3\n");
        s.push_str(&lines.repeat(12));
        s.push_str("\n1\n\nПервая сноска.\n\n2\n\nВторая сноска.\n\n3\n\nТретья.\n");
        let e = convert(s.as_bytes(), "x.txt", "2026-12-21T10:00:00Z", true).unwrap();
        let b = epub::open(&e).unwrap();
        let toc: Vec<(&str, usize)> = b.toc.iter().map(|t| (t.title.as_str(), t.depth)).collect();
        assert_eq!(
            toc,
            [
                ("Часть первая", 0),
                ("Глава 1", 1),
                ("Глава 2", 1),
                ("Часть вторая", 0),
                ("Глава 3", 1)
            ]
        );
        let text = page_text(&check_epub(&e));
        assert!(text.contains("<h2 id=\"h0\">Часть первая</h2>"));
        assert!(text.contains("<h3 id=\"h1\">Глава 1</h3>"));
        assert!(text.contains("<p>1</p>"));
    }

    #[test]
    fn markdown() {
        let md = "**\nAnna Smith\n\n\n\nThe Forest\n**\n\n\n\n**\nCHAPTER 1\n**\n\nIt was **very** dark and *quiet*, and \\*nobody\\* knew [why](https://example.com/a?b=1&c=2). Some_snake_case stays, _this_ is em, and a lone * star stays too. More words here to make the chapter long enough to count as text, and then some more words.\n\nSecond paragraph ***strong em*** and an image ![alt](pic.png) and **unclosed bold.\n\n***\\* \\* \\****\n\n*\nAn italic block.\n\nOf two paragraphs.\n*\n";
        let e = convert(md.as_bytes(), "b1-md.txt", "2026-12-21T10:00:00Z", false).unwrap();
        let text = page_text(&check_epub(&e));
        assert!(text.contains("It was <strong>very</strong> dark and <em>quiet</em>, and *nobody* knew <a href=\"https://example.com/a?b=1&amp;c=2\">why</a>."), "{text}");
        assert!(text
            .contains("Some_snake_case stays, <em>this</em> is em, and a lone * star stays too."));
        assert!(text
            .contains("<strong><em>strong em</em></strong> and an image alt and **unclosed bold."));
        assert!(text.contains("<p class=\"break\">* * *</p>"));
        assert!(text.contains("<p><em>An italic block.</em></p>"));
        let b = epub::open(&e).unwrap();
        assert_eq!(
            (b.meta.title.as_str(), b.meta.authors.clone()),
            ("The Forest", vec!["Anna Smith".to_string()])
        );
        assert_eq!(
            b.toc.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
            ["CHAPTER 1"]
        );
        assert_eq!(
            inline_md("# not a heading inside").0,
            "# not a heading inside"
        );
        assert_eq!(inline_md("a ** b").0, "a ** b");
        assert_eq!(inline_md("*a **b* c**").1, "a **b c**");
    }

    #[test]
    fn names() {
        let n = |s: &str| from_name(s);
        assert_eq!(
            n("Лев Толстой - Война и мир.txt"),
            ("Война и мир".into(), vec!["Лев Толстой".into()])
        );
        assert_eq!(
            n("/a/b/Tolkien_The_Hobbit.TXT"),
            ("The Hobbit".into(), vec!["Tolkien".into()])
        );
        assert_eq!(n("War_and_Peace.txt"), ("War and Peace".into(), vec![]));
        assert_eq!(
            n("The Hobbit (John Tolkien).txt"),
            ("The Hobbit".into(), vec!["John Tolkien".into()])
        );
        assert_eq!(n("C:\\books\\book.fb2.txt"), ("book".into(), vec![]));
        assert_eq!(n("İİİ.TXT"), ("İİİ".into(), vec![]));
        assert_eq!(n(".txt"), (".txt".into(), vec![]));
        assert_eq!(
            name_like("БрендонСандерсон"),
            Some("Брендон Сандерсон".into())
        );
        assert_eq!(name_like("CHAPTER ONE"), None);
        assert_eq!(
            name_like("J. R. R. Tolkien"),
            Some("J. R. R. Tolkien".into())
        );
        assert_eq!(
            series_line("( Звезды , Рожденный туманом - 3 )"),
            Some(("Рожденный туманом".into(), "3".into()))
        );
        assert_eq!(heading_pattern("Глава первая"), Some(2));
        assert_eq!(heading_pattern("Главная мысль"), None);
        assert_eq!(heading_pattern("Part"), None);
        assert_eq!(heading_pattern("part of his bribe."), None);
        assert_eq!(heading_pattern("PART TWO"), Some(1));
        assert_eq!(heading_pattern("XIV."), Some(2));
        assert!(scene_break("* * *") && scene_break("---") && !scene_break("- Да."));
    }

    #[test]
    fn hostile() {
        assert!(convert(b"", "a.txt", "2026-12-21T10:00:00Z", false).is_err());
        assert!(convert(b"\n\n  \n", "a.txt", "2026-12-21T10:00:00Z", false).is_err());
        // Binary data is not text.
        let bin: Vec<u8> = (0..4000u32).map(|k| (k * 7919 % 251) as u8).collect();
        match convert(&bin, "a.txt", "2026-12-21T10:00:00Z", true) {
            Err(Error::Broken(s)) => assert_eq!(s, "это не текстовый файл"),
            other => panic!("{:?}", other.map(|v| v.len())),
        }
        // Cut anywhere, bits flipped, odd bytes: no panic, valid pages.
        let data = RU.as_bytes();
        let mut seed = 12345u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            seed >> 8
        };
        for cut in (0..data.len()).step_by(7) {
            if let Ok(e) = convert(&data[..cut], "a.txt", "2026-12-21T10:00:00Z", false) {
                check_epub(&e);
            }
        }
        for _ in 0..200 {
            let mut d = data.to_vec();
            for _ in 0..1 + rnd() % 8 {
                let i = rnd() as usize % d.len();
                d[i] ^= 1 << (rnd() % 8);
            }
            if let Ok(e) = convert(&d, "a.txt", "2026-12-21T10:00:00Z", false) {
                check_epub(&e);
            }
        }
        for _ in 0..50 {
            let d: Vec<u8> = (0..rnd() % 3000).map(|_| rnd() as u8).collect();
            if let Ok(e) = convert(&d, "a.txt", "2026-12-21T10:00:00Z", false) {
                check_epub(&e);
            }
        }
        // Markup-like text stays text.
        let e = convert(
            "<p>x</p> & <![CDATA[ ]]> \u{1}\u{2} done".as_bytes(),
            "t.txt",
            "2026-12-21T10:00:00Z",
            false,
        )
        .unwrap();
        assert!(page_text(&check_epub(&e))
            .contains("&lt;p&gt;x&lt;/p&gt; &amp; &lt;![CDATA[ ]]&gt;  done"));
        // A big file is cut into pages.
        let big = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod.\n\n"
            .repeat(12_000);
        let e = convert(big.as_bytes(), "t.txt", "2026-12-21T10:00:00Z", false).unwrap();
        let pages = check_epub(&e);
        assert!(pages.iter().filter(|(n, _)| n.contains("/part")).count() >= 4);
    }
}
