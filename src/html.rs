// Tag soup to well-formed XHTML for converted books. HTML inside Kindle
// files is often not XML: unclosed tags, HTML entities, upper case, legacy
// attributes. The output keeps the structure and the text, drops what EPUB
// readers do not need (scripts, forms, unknown tags keep only their text)
// and turns legacy attributes into CSS.
use std::collections::HashSet;

/// A converted document.
#[derive(Default)]
pub struct Html {
    pub title: String,
    /// Stylesheet hrefs from the head, after the hook.
    pub links: Vec<String>,
    /// CSS from style elements.
    pub styles: Vec<String>,
    /// Attributes of the body element, serialised with a leading space.
    pub body_attrs: String,
    /// The body content, split between top-level elements once a piece is
    /// longer than the limit.
    pub pieces: Vec<String>,
    /// The ids in each piece.
    pub ids: Vec<Vec<String>>,
}

/// Called with each element name and its attributes before they are
/// checked, to rewrite links and pictures.
pub type Hook<'a> = &'a mut dyn FnMut(&str, &mut Vec<(String, String)>);

const HTML: &[&str] = &[
    "a",
    "abbr",
    "address",
    "article",
    "aside",
    "b",
    "bdi",
    "bdo",
    "blockquote",
    "br",
    "caption",
    "cite",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "main",
    "mark",
    "nav",
    "ol",
    "p",
    "pre",
    "q",
    "rp",
    "rt",
    "ruby",
    "s",
    "samp",
    "section",
    "small",
    "span",
    "strong",
    "sub",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "time",
    "tr",
    "u",
    "ul",
    "var",
    "wbr",
];
const VOID: &[&str] = &["br", "col", "hr", "img", "wbr"];
const SVG: &[&str] = &[
    "svg",
    "g",
    "defs",
    "image",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "path",
    "text",
    "tspan",
    "title",
    "desc",
    "use",
    "symbol",
    "clipPath",
    "linearGradient",
    "radialGradient",
    "stop",
    "mask",
    "pattern",
];
// Phrasing elements: a block start closes an open paragraph through them.
const INLINE: &[&str] = &[
    "a", "abbr", "b", "bdi", "bdo", "br", "cite", "code", "del", "dfn", "em", "i", "img", "ins",
    "kbd", "mark", "q", "rp", "rt", "ruby", "s", "samp", "small", "span", "strong", "sub", "sup",
    "time", "u", "var", "wbr",
];
const BLOCK: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "div",
    "dl",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "ul",
];
// Elements dropped together with their content.
const SKIP: &[&str] = &[
    "head", "title", "script", "style", "noscript", "select", "textarea", "iframe", "object",
    "embed", "applet", "audio", "video", "canvas", "map", "template", "math",
];
const ATTRS: &[&str] = &[
    "id",
    "class",
    "style",
    "href",
    "src",
    "alt",
    "title",
    "lang",
    "xml:lang",
    "dir",
    "colspan",
    "rowspan",
    "width",
    "height",
    "start",
    "type",
    "value",
    "reversed",
    "cite",
    "datetime",
    "epub:type",
    "span",
    "headers",
    "scope",
];

// HTML entities beyond the XML ones. Latin-1 names run from U+00A0.
const LATIN1: [&str; 96] = [
    "nbsp", "iexcl", "cent", "pound", "curren", "yen", "brvbar", "sect", "uml", "copy", "ordf",
    "laquo", "not", "shy", "reg", "macr", "deg", "plusmn", "sup2", "sup3", "acute", "micro",
    "para", "middot", "cedil", "sup1", "ordm", "raquo", "frac14", "frac12", "frac34", "iquest",
    "Agrave", "Aacute", "Acirc", "Atilde", "Auml", "Aring", "AElig", "Ccedil", "Egrave", "Eacute",
    "Ecirc", "Euml", "Igrave", "Iacute", "Icirc", "Iuml", "ETH", "Ntilde", "Ograve", "Oacute",
    "Ocirc", "Otilde", "Ouml", "times", "Oslash", "Ugrave", "Uacute", "Ucirc", "Uuml", "Yacute",
    "THORN", "szlig", "agrave", "aacute", "acirc", "atilde", "auml", "aring", "aelig", "ccedil",
    "egrave", "eacute", "ecirc", "euml", "igrave", "iacute", "icirc", "iuml", "eth", "ntilde",
    "ograve", "oacute", "ocirc", "otilde", "ouml", "divide", "oslash", "ugrave", "uacute", "ucirc",
    "uuml", "yacute", "thorn", "yuml",
];
const ENTITIES: &[(&str, char)] = &[
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("OElig", 'Œ'),
    ("oelig", 'œ'),
    ("Scaron", 'Š'),
    ("scaron", 'š'),
    ("Yuml", 'Ÿ'),
    ("fnof", 'ƒ'),
    ("circ", 'ˆ'),
    ("tilde", '˜'),
    ("ensp", '\u{2002}'),
    ("emsp", '\u{2003}'),
    ("thinsp", '\u{2009}'),
    ("zwnj", '\u{200c}'),
    ("zwj", '\u{200d}'),
    ("lrm", '\u{200e}'),
    ("rlm", '\u{200f}'),
    ("ndash", '–'),
    ("mdash", '—'),
    ("lsquo", '‘'),
    ("rsquo", '’'),
    ("sbquo", '‚'),
    ("ldquo", '“'),
    ("rdquo", '”'),
    ("bdquo", '„'),
    ("dagger", '†'),
    ("Dagger", '‡'),
    ("bull", '•'),
    ("hellip", '…'),
    ("permil", '‰'),
    ("prime", '′'),
    ("Prime", '″'),
    ("lsaquo", '‹'),
    ("rsaquo", '›'),
    ("oline", '‾'),
    ("euro", '€'),
    ("trade", '™'),
    ("larr", '←'),
    ("uarr", '↑'),
    ("rarr", '→'),
    ("darr", '↓'),
    ("harr", '↔'),
    ("minus", '−'),
    ("infin", '∞'),
    ("ne", '≠'),
    ("le", '≤'),
    ("ge", '≥'),
    ("asymp", '≈'),
    ("loz", '◊'),
    ("spades", '♠'),
    ("clubs", '♣'),
    ("hearts", '♥'),
    ("diams", '♦'),
    ("alpha", 'α'),
    ("beta", 'β'),
    ("gamma", 'γ'),
    ("delta", 'δ'),
    ("epsilon", 'ε'),
    ("lambda", 'λ'),
    ("mu", 'μ'),
    ("pi", 'π'),
    ("sigma", 'σ'),
    ("omega", 'ω'),
    ("Omega", 'Ω'),
];
/// Windows-1252 for 0x80..0x9F; the rest is Latin-1.
pub const CP1252: [u16; 32] = [
    0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
];
pub fn cp1252(d: &[u8]) -> String {
    d.iter()
        .map(|&b| match b {
            0x80..=0x9f => char::from_u32(CP1252[(b - 0x80) as usize] as u32).unwrap_or(' '),
            _ => b as char,
        })
        .collect()
}

fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let v = match n.strip_prefix(['x', 'X']) {
            Some(h) => u32::from_str_radix(h, 16).ok()?,
            None => n.parse().ok()?,
        };
        // Windows-1252 numbers, as browsers read them.
        let v = if (0x80..0xa0).contains(&v) {
            CP1252[(v - 0x80) as usize] as u32
        } else {
            v
        };
        return char::from_u32(v);
    }
    if let Some(i) = LATIN1.iter().position(|&x| x == name) {
        return char::from_u32(0xa0 + i as u32);
    }
    ENTITIES.iter().find(|(n, _)| *n == name).map(|&(_, c)| c)
}
fn xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..)
}
/// Text with HTML entities decoded and characters XML does not allow
/// removed.
pub fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.extend(rest[..i].chars().filter(|&c| xml_char(c)));
        rest = &rest[i..];
        let end = rest[1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '#'))
            .map_or(rest.len(), |j| j + 1);
        let name = &rest[1..end];
        let semi = rest[end..].starts_with(';');
        // Without a semicolon only the common old forms count.
        let known = if semi || matches!(name, "amp" | "lt" | "gt" | "quot" | "nbsp") {
            entity(name).filter(|&c| xml_char(c))
        } else {
            None
        };
        match known {
            Some(c) => {
                out.push(c);
                rest = &rest[end + usize::from(semi)..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.extend(rest.chars().filter(|&c| xml_char(c)));
    out
}
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// Plain text of an HTML fragment, paragraphs separated by blank lines.
pub fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let end = rest[i..].find('>').map_or(rest.len(), |j| i + j + 1);
        let tag = rest[i..end].to_ascii_lowercase();
        let name: String = tag
            .trim_start_matches(['<', '/'])
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        if matches!(
            name.as_str(),
            "p" | "div" | "br" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote"
        ) {
            out.push('\n');
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    decode(&out)
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Position of a case-insensitive needle (ASCII) at or after from.
pub fn find_ci(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    (from..=hay.len() - needle.len())
        .find(|&i| hay[i..i + needle.len()].eq_ignore_ascii_case(needle))
}

fn valid_name(n: &str) -> bool {
    let mut cs = n.chars();
    cs.next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && cs.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
        && n.matches(':').count() <= 1
}

pub(crate) struct Tag {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub closed: bool,
}
// The start tag at s[0] == '<', or None when it is not one; and its end.
pub(crate) fn start_tag(s: &str, keep_case: bool) -> Option<(Tag, usize)> {
    let b = s.as_bytes();
    if b.len() < 2 || !b[1].is_ascii_alphabetic() {
        return None;
    }
    let mut i = 1;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' && b[i] != b'/' {
        i += 1;
    }
    let raw = &s[1..i];
    let name = if keep_case {
        raw.to_string()
    } else {
        raw.to_ascii_lowercase()
    };
    let mut attrs: Vec<(String, String)> = vec![];
    let mut closed = false;
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            return Some((
                Tag {
                    name,
                    attrs,
                    closed,
                },
                b.len(),
            ));
        }
        match b[i] {
            b'>' => {
                return Some((
                    Tag {
                        name,
                        attrs,
                        closed,
                    },
                    i + 1,
                ))
            }
            b'/' => {
                closed = b.get(i + 1) == Some(&b'>');
                i += 1;
                continue;
            }
            _ => {}
        }
        closed = false;
        let a = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>') {
            if b[i] == b'/' && b.get(i + 1) == Some(&b'>') {
                break;
            }
            i += 1;
        }
        if i == a {
            i += 1;
            continue;
        }
        let an = &s[a..i];
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = an.to_string();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                let v0 = i + 1;
                let v1 = b[v0..]
                    .iter()
                    .position(|&c| c == q)
                    .map_or(b.len(), |p| v0 + p);
                value = s[v0..v1].to_string();
                i = (v1 + 1).min(b.len());
            } else {
                let v0 = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                value = s[v0..i].to_string();
            }
        }
        let an = if keep_case {
            an.to_string()
        } else {
            an.to_ascii_lowercase()
        };
        if !attrs.iter().any(|(n, _)| *n == an) {
            attrs.push((an, decode(&value)));
        }
    }
}

fn font_size(v: &str) -> Option<&'static str> {
    Some(match v.trim() {
        "1" => "x-small",
        "2" => "small",
        "3" => "medium",
        "4" => "large",
        "5" => "x-large",
        "6" | "7" => "xx-large",
        "+1" => "larger",
        "+2" | "+3" | "+4" => "x-large",
        "-1" | "-2" | "-3" => "smaller",
        _ => return None,
    })
}
fn css_length(v: &str) -> Option<String> {
    let v = v.trim();
    if v.is_empty() {
        return None;
    }
    let num_end = v
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))
        .unwrap_or(v.len());
    let (n, unit) = v.split_at(num_end);
    if n.is_empty() || n.parse::<f64>().is_err() {
        return None;
    }
    let unit = unit.trim();
    if unit.is_empty() {
        return Some(if n.trim_start_matches(['-', '+']) == "0" {
            "0".into()
        } else {
            format!("{n}px")
        });
    }
    if matches!(
        unit,
        "%" | "em" | "ex" | "pt" | "px" | "pc" | "cm" | "mm" | "in" | "rem"
    ) {
        return Some(format!("{n}{unit}"));
    }
    None
}

// Legacy presentation attributes as CSS, and renamed elements.
fn legacy(name: &str, attrs: &mut Vec<(String, String)>) -> &'static str {
    let mut css = String::new();
    let get = |attrs: &Vec<(String, String)>, k: &str| {
        attrs
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.trim().to_string())
    };
    let out = match name {
        "center" => {
            css.push_str("text-align:center;");
            "div"
        }
        "font" | "basefont" | "nobr" | "blink" | "marquee" => "span",
        "big" => {
            css.push_str("font-size:larger;");
            "span"
        }
        "tt" => {
            css.push_str("font-family:monospace;");
            "span"
        }
        "strike" => "s",
        "acronym" => "abbr",
        "listing" | "xmp" | "plaintext" => "pre",
        "dir" | "menu" => "ul",
        _ => "",
    };
    if name == "font" {
        if let Some(c) =
            get(attrs, "color").filter(|c| c.chars().all(|c| c.is_ascii_alphanumeric() || c == '#'))
        {
            css.push_str(&format!("color:{c};"));
        }
        if let Some(s) = get(attrs, "size").and_then(|s| font_size(&s)) {
            css.push_str(&format!("font-size:{s};"));
        }
    }
    if let Some(a) = get(attrs, "align").map(|a| a.to_ascii_lowercase()) {
        match (name, a.as_str()) {
            ("img", "left" | "right") => css.push_str(&format!("float:{a};")),
            ("img", "middle" | "top" | "bottom") => css.push_str(&format!("vertical-align:{a};")),
            (_, "left" | "right" | "center" | "justify") => {
                css.push_str(&format!("text-align:{a};"))
            }
            _ => {}
        }
    }
    if let Some(a) = get(attrs, "valign").map(|a| a.to_ascii_lowercase()) {
        if matches!(a.as_str(), "top" | "middle" | "bottom" | "baseline") {
            css.push_str(&format!("vertical-align:{a};"));
        }
    }
    if let Some(c) =
        get(attrs, "bgcolor").filter(|c| c.chars().all(|c| c.is_ascii_alphanumeric() || c == '#'))
    {
        css.push_str(&format!("background-color:{c};"));
    }
    // Old Kindle books: width is the first-line indent and height the space
    // above a paragraph.
    let paragraph = matches!(
        name,
        "p" | "div" | "blockquote" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
    );
    let sized = matches!(name, "img" | "table" | "td" | "th" | "col" | "colgroup");
    for k in ["width", "height"] {
        let Some(v) = get(attrs, k) else { continue };
        if paragraph {
            if let Some(l) = css_length(&v) {
                css.push_str(&format!(
                    "{}:{l};",
                    if k == "width" {
                        "text-indent"
                    } else {
                        "margin-top"
                    }
                ));
            }
            attrs.retain(|(n, _)| n != k);
        } else if sized {
            if !v.chars().all(|c| c.is_ascii_digit()) || v.is_empty() {
                if let Some(l) = css_length(&v).filter(|l| !l.starts_with('-')) {
                    css.push_str(&format!("{k}:{l};"));
                }
                attrs.retain(|(n, _)| n != k);
            }
        } else {
            attrs.retain(|(n, _)| n != k);
        }
    }
    if name == "a" && !attrs.iter().any(|(n, _)| n == "id") {
        if let Some(v) = get(attrs, "name").filter(|v| !v.is_empty()) {
            attrs.push(("id".into(), v));
        }
    }
    if !css.is_empty() {
        match attrs.iter_mut().find(|(n, _)| n == "style") {
            Some((_, s)) => {
                let t = s.trim().trim_end_matches(';').to_string();
                *s = if t.is_empty() {
                    css
                } else {
                    format!("{t};{css}")
                };
            }
            None => attrs.push(("style".into(), css)),
        }
    }
    out
}

struct Writer<'h, 'a> {
    hook: &'h mut Hook<'a>,
    limit: usize,
    pieces: Vec<String>,
    ids: Vec<Vec<String>>,
    cur: String,
    cur_ids: Vec<String>,
    seen: HashSet<String>,
    stack: Vec<(String, bool)>, // name as written, inside svg
}
impl Writer<'_, '_> {
    fn in_svg(&self) -> bool {
        self.stack.last().is_some_and(|x| x.1)
    }
    fn close_to(&mut self, k: usize) {
        while self.stack.len() > k {
            let (n, _) = self.stack.pop().unwrap();
            self.cur.push_str("</");
            self.cur.push_str(&n);
            self.cur.push('>');
        }
    }
    // Closes an open element of the names below phrasing elements, as HTML
    // parsers do: a new paragraph ends the previous one, a new list item
    // the previous item.
    fn implied(&mut self, names: &[&str], through: &[&str]) {
        for k in (0..self.stack.len()).rev() {
            let n = self.stack[k].0.as_str();
            if names.contains(&n) {
                self.close_to(k);
                return;
            }
            if !through.contains(&n) {
                return;
            }
        }
    }
    fn attrs(&mut self, name: &str, svg: bool, attrs: Vec<(String, String)>) -> String {
        let mut out = String::new();
        if name == "svg" {
            out.push_str(" xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"");
        }
        for (n, v) in attrs {
            let ok = if svg {
                valid_name(&n)
                    && !n.starts_with("on")
                    && !n.starts_with("xmlns")
                    && (!n.contains(':') || n == "xlink:href" || n == "xml:lang")
            } else {
                ATTRS.contains(&n.as_str())
            };
            if !ok {
                continue;
            }
            let v = if n == "id" {
                let v: String = v.split_whitespace().collect::<Vec<_>>().join("_");
                if v.is_empty() || !self.seen.insert(v.clone()) {
                    continue;
                }
                self.cur_ids.push(v.clone());
                v
            } else {
                v
            };
            if (n == "href" || n == "src" || n == "xlink:href")
                && v.trim_start()
                    .to_ascii_lowercase()
                    .starts_with("javascript:")
            {
                continue;
            }
            out.push(' ');
            out.push_str(&n);
            out.push_str("=\"");
            out.push_str(&escape(&v));
            out.push('"');
        }
        out
    }
    fn start(&mut self, mut tag: Tag) {
        let svg = self.in_svg() || tag.name.eq_ignore_ascii_case("svg");
        let name = if svg {
            match SVG.iter().find(|s| s.eq_ignore_ascii_case(&tag.name)) {
                Some(s) => s.to_string(),
                None => return,
            }
        } else {
            tag.name.clone()
        };
        (self.hook)(&name, &mut tag.attrs);
        let name = if svg {
            name
        } else {
            let renamed = legacy(&name, &mut tag.attrs);
            let n = if renamed.is_empty() {
                name
            } else {
                renamed.to_string()
            };
            if !HTML.contains(&n.as_str()) {
                return;
            }
            n
        };
        if !svg {
            let n = name.as_str();
            if BLOCK.contains(&n) {
                self.implied(&["p"], INLINE);
            }
            if n.len() == 2 && n.starts_with('h') && n.as_bytes()[1].is_ascii_digit() {
                self.implied(&["h1", "h2", "h3", "h4", "h5", "h6"], INLINE);
            }
            match n {
                "li" => self.implied(&["li"], &[&["p"], INLINE].concat()),
                "dt" | "dd" => self.implied(&["dt", "dd"], &[&["p"], INLINE].concat()),
                "tr" => self.implied(
                    &["tr"],
                    &[
                        "td", "th", "p", "div", "span", "b", "i", "em", "strong", "a",
                    ],
                ),
                "td" | "th" => self.implied(&["td", "th"], &[&["p"], INLINE].concat()),
                "a" => self.implied(&["a"], INLINE),
                _ => {}
            }
        }
        // A new piece starts between top-level elements.
        if self.stack.is_empty() && self.cur.len() > self.limit {
            self.pieces.push(std::mem::take(&mut self.cur));
            self.ids.push(std::mem::take(&mut self.cur_ids));
        }
        let attrs = self.attrs(&name, svg, tag.attrs);
        self.cur.push('<');
        self.cur.push_str(&name);
        self.cur.push_str(&attrs);
        if !svg && VOID.contains(&name.as_str()) {
            self.cur.push_str("/>");
        } else if tag.closed {
            if svg {
                self.cur.push_str("/>");
            } else {
                self.cur.push_str("></");
                self.cur.push_str(&name);
                self.cur.push('>');
            }
        } else {
            self.cur.push('>');
            self.stack.push((name, svg));
        }
    }
    fn end(&mut self, raw: &str) {
        let lower = raw.to_ascii_lowercase();
        let name = match lower.as_str() {
            "center" => "div",
            "font" | "basefont" | "nobr" | "blink" | "marquee" | "big" | "tt" => "span",
            "strike" => "s",
            "acronym" => "abbr",
            "listing" | "xmp" | "plaintext" => "pre",
            "dir" | "menu" => "ul",
            n => n,
        };
        if name == "br" {
            self.cur.push_str("<br/>");
            return;
        }
        if let Some(k) = self
            .stack
            .iter()
            .rposition(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            self.close_to(k);
        }
    }
    fn text(&mut self, t: &str) {
        self.cur.push_str(&escape(t));
    }
}

/// Well-formed XHTML from tag soup. A document with a body element gives
/// its head links, styles and title too; without one, all of it is body.
pub fn xhtml(src: &str, limit: usize, mut hook: Hook) -> Html {
    let mut html = Html::default();
    let body_at = find_ci(src.as_bytes(), 0, b"<body");
    let mut w = Writer {
        hook: &mut hook,
        limit,
        pieces: vec![],
        ids: vec![],
        cur: String::new(),
        cur_ids: vec![],
        seen: HashSet::new(),
        stack: vec![],
    };
    let b = src.as_bytes();
    let mut in_body = body_at.is_none();
    let mut i = 0;
    let mut skip: Option<(String, usize)> = None;
    while i < b.len() {
        let Some(lt) = src[i..].find('<').map(|j| i + j) else {
            if in_body && skip.is_none() {
                w.text(&decode(&src[i..]));
            }
            break;
        };
        if lt > i && in_body && skip.is_none() {
            w.text(&decode(&src[i..lt]));
        }
        let rest = &src[lt..];
        if rest.starts_with("<!--") {
            i = rest.find("-->").map_or(b.len(), |j| lt + j + 3);
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            let end = rest.find("]]>").map_or(b.len(), |j| lt + j);
            if in_body && skip.is_none() {
                let t: String = src[lt + 9..end].chars().filter(|&c| xml_char(c)).collect();
                w.text(&t);
            }
            i = (end + 3).min(b.len());
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            i = rest.find('>').map_or(b.len(), |j| lt + j + 1);
            continue;
        }
        if let Some(r) = rest.strip_prefix("</") {
            let n: String = r
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_'))
                .collect();
            i = rest.find('>').map_or(b.len(), |j| lt + j + 1);
            if let Some((s, depth)) = &mut skip {
                if n.eq_ignore_ascii_case(s) {
                    if *depth == 0 {
                        skip = None;
                    } else {
                        *depth -= 1;
                    }
                }
                continue;
            }
            if in_body && !matches!(n.to_ascii_lowercase().as_str(), "body" | "html" | "head") {
                w.end(&n);
            }
            continue;
        }
        // SVG names are case-sensitive (viewBox), the svg tag included.
        let keep_case = w.in_svg()
            || rest
                .get(1..4)
                .is_some_and(|x| x.eq_ignore_ascii_case("svg"));
        let Some((mut tag, len)) = start_tag(rest, keep_case) else {
            if in_body && skip.is_none() {
                w.text("<");
            }
            i = lt + 1;
            continue;
        };
        i = lt + len;
        let lower = tag.name.to_ascii_lowercase();
        if let Some((s, depth)) = &mut skip {
            if lower.eq_ignore_ascii_case(s) && !tag.closed {
                *depth += 1;
            }
            continue;
        }
        // Raw text elements.
        if matches!(lower.as_str(), "script" | "style") && !tag.closed {
            let end = find_ci(b, i, format!("</{lower}").as_bytes()).unwrap_or(b.len());
            if lower == "style" {
                html.styles.push(src[i..end].to_string());
            }
            i = src[end..].find('>').map_or(b.len(), |j| end + j + 1);
            continue;
        }
        if !in_body {
            match lower.as_str() {
                "body" => {
                    in_body = true;
                    (w.hook)("body", &mut tag.attrs);
                    legacy("body", &mut tag.attrs);
                    tag.attrs.retain(|(n, _)| {
                        matches!(
                            n.as_str(),
                            "class" | "id" | "style" | "dir" | "lang" | "xml:lang"
                        )
                    });
                    html.body_attrs = w.attrs("body", false, tag.attrs);
                }
                "link" => {
                    let css = tag
                        .attrs
                        .iter()
                        .any(|(n, v)| n == "rel" && v.to_ascii_lowercase().contains("stylesheet"));
                    if css {
                        (w.hook)("link", &mut tag.attrs);
                        if let Some((_, h)) = tag.attrs.iter().find(|(n, _)| n == "href") {
                            html.links.push(h.clone());
                        }
                    }
                }
                "title" if !tag.closed => {
                    let end = find_ci(b, i, b"</title").unwrap_or(b.len());
                    html.title = decode(&src[i..end])
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    i = src[end..].find('>').map_or(b.len(), |j| end + j + 1);
                }
                _ => {}
            }
            continue;
        }
        if matches!(lower.as_str(), "html" | "body" | "head") {
            continue;
        }
        if SKIP.contains(&lower.as_str()) && !(lower == "title" && w.in_svg()) {
            if !tag.closed {
                skip = Some((lower, 0));
            }
            continue;
        }
        w.start(tag);
    }
    w.close_to(0);
    let Writer {
        mut pieces,
        mut ids,
        cur,
        cur_ids,
        ..
    } = w;
    if !cur.trim().is_empty() || pieces.is_empty() {
        pieces.push(cur);
        ids.push(cur_ids);
    } else if let Some(last) = ids.last_mut() {
        last.extend(cur_ids);
    }
    html.pieces = pieces;
    html.ids = ids;
    html
}

#[cfg(test)]
mod tests {
    use super::*;
    fn body(s: &str) -> String {
        let mut hook = |_: &str, _: &mut Vec<(String, String)>| {};
        xhtml(s, usize::MAX, &mut hook).pieces.concat()
    }
    #[test]
    fn soup_becomes_xml() {
        assert_eq!(
            body("<P ALIGN=center>One<p>Two &amp; &nbsp;three&mdash;<br>x"),
            "<p style=\"text-align:center;\">One</p><p>Two &amp; \u{a0}three—<br/>x</p>"
        );
        assert_eq!(body("<b><i>x</b>y</i>"), "<b><i>x</i></b>y");
        assert_eq!(body("<ul><li>a<li>b</ul>"), "<ul><li>a</li><li>b</li></ul>");
        assert_eq!(
            body("<font size=\"+1\" color=red>Big</font><center>c</center>"),
            "<span style=\"color:red;font-size:larger;\">Big</span><div style=\"text-align:center;\">c</div>"
        );
        assert_eq!(
            body("<p width=\"-15pt\" height=\"1em\">Indented</p>"),
            "<p style=\"text-indent:-15pt;margin-top:1em;\">Indented</p>"
        );
        assert_eq!(
            body("<a name=\"n1\"/>x<script>bad()</script><mbp:nu>y</mbp:nu>"),
            "<a id=\"n1\"></a>xy"
        );
        assert_eq!(
            body("a < b && c &foo; <!-- c --> \u{1}"),
            "a &lt; b &amp;&amp; c &amp;foo;  "
        );
        assert_eq!(
            body("<p id=x>1</p><p id=x>2</p>"),
            "<p id=\"x\">1</p><p>2</p>"
        );
        assert_eq!(
            body("<svg viewBox=\"0 0 1 1\"><image xlink:href=\"c.jpg\"/></svg>"),
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 1 1\"><image xlink:href=\"c.jpg\"/></svg>"
        );
        let mut hook = |_: &str, _: &mut Vec<(String, String)>| {};
        let h = xhtml(
            "<html><head><title>T &amp; t</title><link rel=stylesheet href=s.css><style>p{}</style></head><body class=b onload=x><p>1</p><p>2</p><p>3</p></body></html>",
            10,
            &mut hook,
        );
        assert_eq!(h.title, "T & t");
        assert_eq!(h.links, ["s.css"]);
        assert_eq!(h.styles, ["p{}"]);
        assert_eq!(h.body_attrs, " class=\"b\"");
        assert_eq!(h.pieces, ["<p>1</p><p>2</p>", "<p>3</p>"]);
        assert_eq!(
            plain("<p>One &amp; two</p><p> Three<br>four </p>"),
            "One & two\n\nThree\n\nfour"
        );
    }
}
