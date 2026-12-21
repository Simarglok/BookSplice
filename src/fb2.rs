// FB2 to EPUB 3, without dependencies, shared by the desktop app and the web
// app (web/epub.rs). The FB2 text becomes XHTML chapters, its pictures stay
// as they are, notes go to their own page, and the metadata is written by
// epub::save so it reads back like any edited book.
use crate::epub::{self, El, Error, Meta};
use std::collections::HashMap;
use std::fmt::Write as _;

/// An FB2 file or a ZIP archive with one.
pub fn is_fb2(d: &[u8]) -> bool {
    if d.starts_with(b"PK") {
        return epub::entries(d).is_ok_and(|e| {
            !e.iter().any(|x| x.name == "mimetype")
                && e.iter().any(|x| x.name.to_lowercase().ends_with(".fb2"))
        });
    }
    let head = String::from_utf8_lossy(&d[..d.len().min(1024)]).replace('\0', "");
    head.contains("<FictionBook")
}

fn broken(ru: bool, en: &str, ruf: &str) -> Error {
    Error::Broken(if ru { ruf.into() } else { en.into() })
}

// Windows-1251, the usual encoding of older Russian FB2 files.
const CP1251: [u16; 64] = [
    0x402, 0x403, 0x201a, 0x453, 0x201e, 0x2026, 0x2020, 0x2021, 0x20ac, 0x2030, 0x409, 0x2039,
    0x40a, 0x40c, 0x40b, 0x40f, 0x452, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014,
    0xfffd, 0x2122, 0x459, 0x203a, 0x45a, 0x45c, 0x45b, 0x45f, 0xa0, 0x40e, 0x45e, 0x408, 0xa4,
    0x490, 0xa6, 0xa7, 0x401, 0xa9, 0x404, 0xab, 0xac, 0xad, 0xae, 0x407, 0xb0, 0xb1, 0x406, 0x456,
    0x491, 0xb5, 0xb6, 0xb7, 0x451, 0x2116, 0x454, 0xbb, 0x458, 0x405, 0x455, 0x457,
];
fn cp1251(d: &[u8]) -> String {
    d.iter()
        .map(|&b| match b {
            0..=0x7f => b as char,
            0x80..=0xbf => char::from_u32(CP1251[(b - 0x80) as usize] as u32).unwrap_or('\u{fffd}'),
            _ => char::from_u32(0x410 + (b - 0xc0) as u32).unwrap(),
        })
        .collect()
}
fn utf16(d: &[u8], le: bool) -> String {
    let units: Vec<u16> = d
        .chunks_exact(2)
        .map(|c| {
            if le {
                u16::from_le_bytes([c[0], c[1]])
            } else {
                u16::from_be_bytes([c[0], c[1]])
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}
/// The FB2 text, unpacked and decoded.
pub fn text(d: &[u8], ru: bool) -> Result<String, Error> {
    let owned;
    let mut d = d;
    if d.starts_with(b"PK") {
        let entries = epub::entries(d)?;
        let e = entries
            .iter()
            .find(|e| e.name.to_lowercase().ends_with(".fb2"))
            .ok_or_else(|| broken(ru, "the archive has no FB2 file", "в архиве нет файла FB2"))?;
        owned = epub::read(d, e)?;
        d = &owned;
    }
    if let Some(r) = d.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return Ok(String::from_utf8_lossy(r).into_owned());
    }
    if let Some(r) = d.strip_prefix(&[0xff, 0xfe]) {
        return Ok(utf16(r, true));
    }
    if let Some(r) = d.strip_prefix(&[0xfe, 0xff]) {
        return Ok(utf16(r, false));
    }
    let head = String::from_utf8_lossy(&d[..d.len().min(200)]).to_lowercase();
    let decl = head.split("?>").next().unwrap_or("");
    let encoding = decl
        .split("encoding=")
        .nth(1)
        .map(|s| {
            s.trim_start_matches(['"', '\''])
                .split(['"', '\''])
                .next()
                .unwrap_or("")
        })
        .unwrap_or("utf-8");
    match encoding {
        "utf-8" | "utf8" | "" => Ok(String::from_utf8_lossy(d).into_owned()),
        "windows-1251" | "cp1251" | "cp-1251" => Ok(cp1251(d)),
        "iso-8859-1" | "latin1" | "us-ascii" | "ascii" => {
            Ok(d.iter().map(|&b| b as char).collect())
        }
        other => Err(Error::Broken(if ru {
            format!("кодировка {other} не поддерживается")
        } else {
            format!("the {other} encoding is not supported")
        })),
    }
}

// ---------------------------------------------------------------- tree

struct Tree<'a> {
    xml: &'a str,
    els: Vec<El>,
    kids: Vec<Vec<usize>>,
    parent: Vec<Option<usize>>,
}
impl<'a> Tree<'a> {
    fn new(xml: &'a str) -> Self {
        let els = epub::parse(xml);
        let mut kids = vec![vec![]; els.len()];
        let mut parent = vec![None; els.len()];
        let mut stack: Vec<usize> = vec![];
        for (i, e) in els.iter().enumerate() {
            while stack
                .last()
                .is_some_and(|&p| els[p].end <= e.start || els[p].depth >= e.depth)
            {
                stack.pop();
            }
            if let Some(&p) = stack.last() {
                kids[p].push(i);
                parent[i] = Some(p);
            }
            stack.push(i);
        }
        Tree {
            xml,
            els,
            kids,
            parent,
        }
    }
    fn name(&self, i: usize) -> &str {
        self.els[i].local()
    }
    fn child(&self, i: usize, name: &str) -> Option<usize> {
        self.kids[i].iter().copied().find(|&c| self.name(c) == name)
    }
    fn all(&self, i: usize, name: &'a str) -> impl Iterator<Item = usize> + '_ {
        self.kids[i]
            .iter()
            .copied()
            .filter(move |&c| self.name(c) == name)
    }
    fn text(&self, i: usize) -> String {
        epub::text(self.xml, &self.els[i])
    }
    fn get(&self, i: usize, path: &[&str]) -> Option<usize> {
        path.iter().try_fold(i, |at, n| self.child(at, n))
    }
    fn value(&self, i: usize, path: &[&str]) -> String {
        self.get(i, path).map(|e| self.text(e)).unwrap_or_default()
    }
    // Text between the children, decoded and re-escaped for XHTML.
    fn gap(&self, from: usize, to: usize) -> String {
        let raw = &self.xml[from..to];
        let raw = if let Some(c) = raw.strip_prefix("<![CDATA[") {
            c.trim_end_matches("]]>")
        } else {
            raw
        };
        let mut out = String::new();
        // Comments and processing instructions between tags are dropped.
        let mut rest = raw;
        while let Some(i) = rest.find("<!--") {
            out.push_str(&rest[..i]);
            rest = rest[i..].find("-->").map_or("", |j| &rest[i + j + 3..]);
        }
        out.push_str(rest);
        let t = epub::unescape(&out);
        epub::escape(&t).replace('\u{0}', "")
    }
}

// ---------------------------------------------------------------- metadata

fn person(t: &Tree, a: usize) -> String {
    let parts: Vec<String> = ["first-name", "middle-name", "last-name"]
        .iter()
        .map(|n| t.value(a, &[n]))
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        t.value(a, &["nickname"])
    } else {
        parts.join(" ")
    }
}
fn paragraphs(t: &Tree, i: usize) -> String {
    let mut out = vec![];
    fn walk(t: &Tree, i: usize, out: &mut Vec<String>) {
        for &c in &t.kids[i] {
            match t.name(c) {
                "p" | "v" | "subtitle" | "text-author" => {
                    let s = t.text(c);
                    if !s.is_empty() {
                        out.push(s)
                    }
                }
                _ => walk(t, c, out),
            }
        }
    }
    walk(t, i, &mut out);
    if out.is_empty() {
        t.text(i)
    } else {
        out.join("\n\n")
    }
}
// FB2 genre codes and their names.
const GENRES: &[(&str, &str, &str)] = &[
    ("sf", "Science fiction", "Научная фантастика"),
    ("sf_fantasy", "Fantasy", "Фэнтези"),
    ("sf_history", "Alternate history", "Альтернативная история"),
    ("sf_action", "Action science fiction", "Боевая фантастика"),
    ("sf_epic", "Epic fantasy", "Эпическая фантастика"),
    ("sf_heroic", "Heroic fantasy", "Героическая фантастика"),
    (
        "sf_detective",
        "Science fiction mystery",
        "Детективная фантастика",
    ),
    ("sf_cyberpunk", "Cyberpunk", "Киберпанк"),
    ("sf_space", "Space fiction", "Космическая фантастика"),
    (
        "sf_social",
        "Social science fiction",
        "Социальная фантастика",
    ),
    ("sf_horror", "Horror", "Ужасы и мистика"),
    ("sf_humor", "Humorous fantasy", "Юмористическая фантастика"),
    ("sf_postapocalyptic", "Post-apocalyptic", "Постапокалипсис"),
    ("det_classic", "Classic mystery", "Классический детектив"),
    ("det_police", "Police procedural", "Полицейский детектив"),
    ("det_action", "Action", "Боевик"),
    ("det_irony", "Ironic mystery", "Иронический детектив"),
    ("det_history", "Historical mystery", "Исторический детектив"),
    ("det_espionage", "Espionage", "Шпионский детектив"),
    ("det_crime", "Crime", "Криминальный детектив"),
    (
        "det_political",
        "Political thriller",
        "Политический детектив",
    ),
    ("det_maniac", "Thriller", "Маньяки"),
    ("detective", "Mystery", "Детектив"),
    ("thriller", "Thriller", "Триллер"),
    ("prose_classic", "Classics", "Классическая проза"),
    ("prose_history", "Historical fiction", "Историческая проза"),
    (
        "prose_contemporary",
        "Contemporary fiction",
        "Современная проза",
    ),
    ("prose_counter", "Counterculture", "Контркультура"),
    ("prose_rus_classic", "Russian classics", "Русская классика"),
    ("prose_su_classics", "Soviet classics", "Советская классика"),
    ("prose_military", "War fiction", "Военная проза"),
    (
        "love_contemporary",
        "Contemporary romance",
        "Современные любовные романы",
    ),
    (
        "love_history",
        "Historical romance",
        "Исторические любовные романы",
    ),
    (
        "love_detective",
        "Romantic suspense",
        "Остросюжетные любовные романы",
    ),
    ("love_short", "Short romance", "Короткие любовные романы"),
    ("love_erotica", "Erotica", "Эротика"),
    ("adv_western", "Western", "Вестерн"),
    (
        "adv_history",
        "Historical adventure",
        "Исторические приключения",
    ),
    ("adv_indian", "Adventure", "Приключения про индейцев"),
    ("adv_maritime", "Sea adventure", "Морские приключения"),
    ("adv_geo", "Travel", "Путешествия и география"),
    ("adv_animal", "Nature and animals", "Природа и животные"),
    ("adventure", "Adventure", "Приключения"),
    ("child_tale", "Fairy tales", "Сказки"),
    ("child_verse", "Children's poetry", "Детские стихи"),
    ("child_prose", "Children's fiction", "Детская проза"),
    (
        "child_sf",
        "Children's science fiction",
        "Детская фантастика",
    ),
    ("child_det", "Children's mystery", "Детские остросюжетные"),
    ("child_adv", "Children's adventure", "Детские приключения"),
    (
        "child_education",
        "Children's education",
        "Детская образовательная литература",
    ),
    ("children", "Children's books", "Детская литература"),
    ("poetry", "Poetry", "Поэзия"),
    ("dramaturgy", "Drama", "Драматургия"),
    ("antique", "Antique literature", "Старинная литература"),
    ("sci_history", "History", "История"),
    ("sci_psychology", "Psychology", "Психология"),
    ("sci_culture", "Culture", "Культурология"),
    ("sci_religion", "Religious studies", "Религиоведение"),
    ("sci_philosophy", "Philosophy", "Философия"),
    ("sci_politics", "Politics", "Политика"),
    ("sci_business", "Business", "Деловая литература"),
    ("sci_juris", "Law", "Юриспруденция"),
    ("sci_linguistic", "Linguistics", "Языкознание"),
    ("sci_medicine", "Medicine", "Медицина"),
    ("sci_phys", "Physics", "Физика"),
    ("sci_math", "Mathematics", "Математика"),
    ("sci_chem", "Chemistry", "Химия"),
    ("sci_biology", "Biology", "Биология"),
    ("sci_tech", "Technology", "Технические науки"),
    (
        "sci_popular",
        "Popular science",
        "Научно-популярная литература",
    ),
    ("science", "Science", "Научная литература"),
    ("comp_www", "Internet", "Интернет"),
    ("comp_programming", "Programming", "Программирование"),
    ("comp_hard", "Computer hardware", "Компьютерное железо"),
    ("comp_soft", "Software", "Программы"),
    ("comp_db", "Databases", "Базы данных"),
    ("comp_osnet", "Operating systems and networks", "ОС и сети"),
    ("computers", "Computers", "Компьютеры"),
    ("ref_encyc", "Encyclopedias", "Энциклопедии"),
    ("ref_dict", "Dictionaries", "Словари"),
    ("ref_ref", "Reference", "Справочники"),
    ("ref_guide", "Guides", "Руководства"),
    ("reference", "Reference", "Справочная литература"),
    ("nonf_biography", "Biography", "Биографии и мемуары"),
    ("nonf_publicism", "Essays", "Публицистика"),
    ("nonf_criticism", "Criticism", "Критика"),
    ("design", "Art and design", "Искусство и дизайн"),
    ("nonfiction", "Nonfiction", "Документальная литература"),
    ("religion_rel", "Religion", "Религия"),
    ("religion_esoterics", "Esoterics", "Эзотерика"),
    ("religion_self", "Self-improvement", "Самосовершенствование"),
    ("religion", "Religion", "Религия"),
    ("humor_anecdote", "Jokes", "Анекдоты"),
    ("humor_prose", "Humorous fiction", "Юмористическая проза"),
    ("humor_verse", "Humorous poetry", "Юмористические стихи"),
    ("humor", "Humor", "Юмор"),
    ("home_cooking", "Cooking", "Кулинария"),
    ("home_pets", "Pets", "Домашние животные"),
    ("home_crafts", "Crafts", "Хобби и ремёсла"),
    ("home_entertain", "Entertainment", "Развлечения"),
    ("home_health", "Health", "Здоровье"),
    ("home_garden", "Gardening", "Сад и огород"),
    ("home_diy", "Do it yourself", "Сделай сам"),
    ("home_sport", "Sports", "Спорт"),
    ("home_sex", "Sex and family", "Семейные отношения"),
    ("home", "Home and family", "Дом и семья"),
];
fn genre(code: &str, ru: bool) -> String {
    match GENRES.iter().find(|g| g.0 == code) {
        Some(g) => (if ru { g.2 } else { g.1 }).into(),
        None => code.replace('_', " "),
    }
}
fn year_or_date(s: &str) -> String {
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() >= 10 && b[4] == b'-' && b[7] == b'-' && s[..4].bytes().all(|c| c.is_ascii_digit()) {
        return s[..10].into();
    }
    s.split(|c: char| !c.is_ascii_digit())
        .find(|w| w.len() == 4)
        .unwrap_or("")
        .into()
}
/// The book's metadata from its description.
fn meta(t: &Tree, desc: usize) -> Meta {
    let info = t.child(desc, "title-info").unwrap_or(desc);
    let publish = t.child(desc, "publish-info");
    let language = t.value(info, &["lang"]).to_lowercase();
    let ru = language.starts_with("ru") || language.is_empty();
    // The series of the book itself; publish-info holds the publisher's.
    let seq = t.child(info, "sequence");
    let date_el = t.child(info, "date");
    let mut date = publish.map(|p| t.value(p, &["year"])).unwrap_or_default();
    if date.trim().is_empty() {
        date = date_el
            .map(|d| {
                t.els[d]
                    .attr("value")
                    .map(str::to_string)
                    .unwrap_or_else(|| t.text(d))
            })
            .unwrap_or_default();
    }
    let mut subjects: Vec<String> = vec![];
    for g in t.all(info, "genre") {
        let name = genre(&t.text(g), ru);
        if !name.is_empty() && !subjects.contains(&name) {
            subjects.push(name)
        }
    }
    Meta {
        title: t.value(info, &["book-title"]),
        authors: t
            .all(info, "author")
            .map(|a| person(t, a))
            .filter(|a| !a.is_empty())
            .collect(),
        series: seq
            .and_then(|s| t.els[s].attr("name"))
            .unwrap_or("")
            .trim()
            .into(),
        series_index: seq
            .and_then(|s| t.els[s].attr("number"))
            .map(str::trim)
            // "0" means no number.
            .filter(|n| n.chars().any(|c| c.is_ascii_digit() && c != '0'))
            .unwrap_or("")
            .into(),
        language,
        publisher: publish
            .map(|p| t.value(p, &["publisher"]))
            .unwrap_or_default(),
        date: year_or_date(&date),
        isbn: publish.map(|p| t.value(p, &["isbn"])).unwrap_or_default(),
        description: t
            .child(info, "annotation")
            .map(|a| paragraphs(t, a))
            .filter(|d| !placeholder(d))
            .unwrap_or_default(),
        subjects,
    }
}

/// FB2 editors leave their template text in an empty annotation.
fn placeholder(d: &str) -> bool {
    let d = d.trim().trim_end_matches('.').to_lowercase();
    [
        "введите сюда краткую аннотацию",
        "краткая аннотация",
        "аннотация",
        "annotation",
        "enter a short annotation here",
    ]
    .contains(&d.as_str())
}

// ---------------------------------------------------------------- pictures

fn base64(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut n) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        acc = acc << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((acc >> n) as u8);
        }
    }
    out
}
fn sniff(b: &[u8]) -> Option<(&'static str, &'static str)> {
    match b {
        [0xff, 0xd8, ..] => Some(("image/jpeg", "jpg")),
        [0x89, b'P', b'N', b'G', ..] => Some(("image/png", "png")),
        [b'G', b'I', b'F', ..] => Some(("image/gif", "gif")),
        _ if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" => {
            Some(("image/webp", "webp"))
        }
        _ => None,
    }
}
struct Picture {
    path: String, // inside OEBPS
    media: &'static str,
    bytes: Vec<u8>,
}
fn safe(id: &str) -> String {
    let s: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim_matches('_').to_string();
    if s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
        format!("i{s}")
    } else {
        s
    }
}

// ---------------------------------------------------------------- text

struct Out<'a> {
    t: &'a Tree<'a>,
    pictures: &'a HashMap<String, String>, // FB2 id → path in OEBPS
    targets: &'a HashMap<String, String>,  // element id → "file.xhtml#id"
    file: String,                          // the file being written
    ids: &'a mut Vec<String>,              // ids used, to keep them unique
}
impl Out<'_> {
    fn id(&mut self, i: usize, s: &mut String) {
        if let Some(id) = self.t.els[i].attr("id") {
            let id = safe(id);
            if !self.ids.contains(&id) {
                let _ = write!(s, " id=\"{}\"", epub::escape(&id));
                self.ids.push(id);
            }
        }
    }
    fn href(&self, i: usize) -> Option<String> {
        let h = self.t.els[i].attr("href")?;
        if let Some(id) = h.strip_prefix('#') {
            let target = self.targets.get(&safe(id))?;
            Some(match target.strip_prefix(&format!("{}#", self.file)) {
                Some(frag) => format!("#{frag}"),
                None => target.clone(),
            })
        } else if h.starts_with("http://") || h.starts_with("https://") || h.starts_with("mailto:")
        {
            Some(h.into())
        } else {
            None
        }
    }
    fn img(&self, i: usize, s: &mut String) {
        let h = self.t.els[i].attr("href").unwrap_or("");
        if let Some(p) = self.pictures.get(h.trim_start_matches('#')) {
            let alt = self.t.els[i].attr("alt").unwrap_or("");
            let _ = write!(
                s,
                "<img src=\"{}\" alt=\"{}\"/>",
                epub::escape(p),
                epub::escape(alt)
            );
        }
    }
    // The content of element i: text and children.
    fn inner(&mut self, i: usize, s: &mut String, depth: usize) {
        let e = &self.t.els[i];
        let mut pos = e.inner.0;
        for &c in &self.t.kids[i].clone() {
            let ce = &self.t.els[c];
            if ce.start > pos {
                s.push_str(&self.t.gap(pos, ce.start))
            }
            self.el(c, s, depth);
            pos = ce.end.max(pos);
        }
        if e.inner.1 > pos {
            s.push_str(&self.t.gap(pos, e.inner.1))
        }
    }
    fn wrap(&mut self, i: usize, s: &mut String, tag: &str, class: &str, depth: usize) {
        let _ = write!(s, "<{tag}");
        self.id(i, s);
        if !class.is_empty() {
            let _ = write!(s, " class=\"{class}\"");
        }
        s.push('>');
        self.inner(i, s, depth);
        let _ = write!(s, "</{tag}>");
    }
    // A title: its paragraphs as lines of one heading.
    fn title(&mut self, i: usize, s: &mut String, level: usize, class: &str) {
        let level = level.clamp(1, 6);
        let _ = write!(s, "<h{level}");
        if !class.is_empty() {
            let _ = write!(s, " class=\"{class}\"");
        }
        s.push('>');
        let mut first = true;
        for &c in &self.t.kids[i].clone() {
            if self.t.name(c) == "p" {
                if !first {
                    s.push_str("<br/>");
                }
                first = false;
                self.inner(c, s, 0);
            }
        }
        if first {
            self.inner(i, s, 0);
        }
        let _ = writeln!(s, "</h{level}>");
    }
    fn el(&mut self, i: usize, s: &mut String, depth: usize) {
        let name = self.t.name(i).to_string();
        match name.as_str() {
            "section" => {
                s.push_str("<section");
                self.id(i, s);
                s.push_str(">\n");
                for &c in &self.t.kids[i].clone() {
                    if self.t.name(c) == "title" {
                        self.title(c, s, depth + 1, "")
                    } else {
                        self.el(c, s, depth + 1);
                        s.push('\n');
                    }
                }
                s.push_str("</section>");
            }
            "title" => self.title(i, s, depth + 1, ""),
            "p" => self.wrap(i, s, "p", "", depth),
            "subtitle" => self.wrap(i, s, "p", "subtitle", depth),
            "text-author" => self.wrap(i, s, "p", "text-author", depth),
            "v" => self.wrap(i, s, "p", "v", depth),
            "date" => self.wrap(i, s, "p", "date", depth),
            "empty-line" => s.push_str("<p class=\"empty\">\u{a0}</p>"),
            "epigraph" => self.block(i, s, "blockquote", "epigraph", depth),
            "cite" => self.block(i, s, "blockquote", "cite", depth),
            "annotation" => self.block(i, s, "div", "annotation", depth),
            "poem" => self.block(i, s, "div", "poem", depth),
            "stanza" => self.block(i, s, "div", "stanza", depth),
            "emphasis" => self.wrap(i, s, "em", "", depth),
            "strong" => self.wrap(i, s, "strong", "", depth),
            "strikethrough" => self.wrap(i, s, "del", "", depth),
            "sub" => self.wrap(i, s, "sub", "", depth),
            "sup" => self.wrap(i, s, "sup", "", depth),
            "code" => self.wrap(i, s, "code", "", depth),
            "style" => self.wrap(i, s, "span", "", depth),
            "a" => match self.href(i) {
                Some(h) => {
                    let note = self.t.els[i].attr("type") == Some("note");
                    let _ = write!(
                        s,
                        "<a href=\"{}\"{}>",
                        epub::escape(&h),
                        if note {
                            " class=\"note\" epub:type=\"noteref\""
                        } else {
                            ""
                        }
                    );
                    self.inner(i, s, depth);
                    s.push_str("</a>");
                }
                None => self.inner(i, s, depth),
            },
            "image" => {
                // A picture between paragraphs stands on its own line.
                let block = !matches!(
                    self.t.parent[i].map(|p| self.t.name(p)),
                    Some(
                        "p" | "v"
                            | "subtitle"
                            | "text-author"
                            | "td"
                            | "th"
                            | "a"
                            | "emphasis"
                            | "strong"
                            | "style"
                    )
                );
                if block {
                    s.push_str("<div class=\"image\">");
                    self.img(i, s);
                    s.push_str("</div>");
                } else {
                    self.img(i, s)
                }
            }
            "table" => {
                s.push_str("<table");
                self.id(i, s);
                s.push('>');
                for &r in &self.t.kids[i].clone() {
                    if self.t.name(r) != "tr" {
                        continue;
                    }
                    s.push_str("<tr>");
                    for &c in &self.t.kids[r].clone() {
                        let tag = if self.t.name(c) == "th" { "th" } else { "td" };
                        let _ = write!(s, "<{tag}");
                        for a in ["colspan", "rowspan"] {
                            if let Some(v) = self.t.els[c]
                                .attr(a)
                                .filter(|v| v.bytes().all(|b| b.is_ascii_digit()) && !v.is_empty())
                            {
                                let _ = write!(s, " {a}=\"{v}\"");
                            }
                        }
                        s.push('>');
                        self.inner(c, s, depth);
                        let _ = write!(s, "</{tag}>");
                    }
                    s.push_str("</tr>");
                }
                s.push_str("</table>");
            }
            _ => self.inner(i, s, depth),
        }
    }
    fn block(&mut self, i: usize, s: &mut String, tag: &str, class: &str, depth: usize) {
        let _ = write!(s, "<{tag} class=\"{class}\"");
        self.id(i, s);
        s.push('>');
        for &c in &self.t.kids[i].clone() {
            if self.t.name(c) == "title" {
                s.push_str("<p class=\"subtitle\"><strong>");
                let mut first = true;
                for &p in &self.t.kids[c].clone() {
                    if self.t.name(p) == "p" {
                        if !first {
                            s.push_str("<br/>")
                        }
                        first = false;
                        self.inner(p, s, depth);
                    }
                }
                s.push_str("</strong></p>");
            } else {
                self.el(c, s, depth);
            }
        }
        let _ = write!(s, "</{tag}>");
    }
}

const CSS: &str = "body{margin:0 4%;line-height:1.45}
p{margin:0;text-indent:1.4em;text-align:justify}
h1,h2,h3,h4,h5,h6{text-align:center;text-indent:0;margin:1.4em 0 .8em;line-height:1.25;page-break-after:avoid}
h1{font-size:1.6em}h2{font-size:1.35em}h3{font-size:1.2em}h4,h5,h6{font-size:1.05em}
.book-title{font-size:1.8em;margin-top:30%}
p.empty{text-indent:0}
p.subtitle{text-align:center;text-indent:0;font-weight:bold;margin:.8em 0}
blockquote{margin:1em 0 1em 18%;font-size:.95em}
blockquote.cite{margin:1em 6%}
p.text-author{text-align:right;text-indent:0;font-style:italic}
.poem{margin:1em 0 1em 12%}.stanza{margin:.6em 0}
p.v{text-indent:0;text-align:left}
p.date{text-indent:0;text-align:right;font-size:.9em}
div.image{text-align:center;margin:1em 0;text-indent:0}
img{max-width:100%}
.cover{margin:0;padding:0;text-align:center}.cover img{height:100%;max-width:100%}
a.note{vertical-align:super;font-size:.75em;line-height:0;text-decoration:none}
table{border-collapse:collapse;margin:1em auto}td,th{border:1px solid #888;padding:.2em .4em;text-indent:0}
.notes h2{font-size:1.2em}
";
fn page(title: &str, lang: &str, body: &str, class: &str) -> String {
    let class = if class.is_empty() {
        String::new()
    } else {
        format!(" class=\"{class}\"")
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{lang}\" lang=\"{lang}\">\n<head><meta charset=\"utf-8\"/><title>{}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/></head>\n<body{class}>\n{body}\n</body>\n</html>\n",
        epub::escape(title)
    )
}

// A unit of text that gets its own file: a section, or the part of a large
// section before its subsections.
enum Unit {
    Whole(usize, usize),              // element, depth
    Head(usize, usize),               // section start: title, epigraphs, text before subsections
    Loose(Vec<usize>, usize),         // body-level elements that are not sections
    Part(usize, usize, usize, usize), // children a..b of a long section without subsections
}
const SPLIT: usize = 200_000;
const PIECE: usize = 150_000;
// Groups of consecutive children of about PIECE bytes each.
fn pieces(t: &Tree, kids: &[usize]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let (mut a, mut size) = (0, 0);
    for (k, &c) in kids.iter().enumerate() {
        let n = t.els[c].end - t.els[c].start;
        if size > 0 && size + n > PIECE {
            out.push((a, k));
            a = k;
            size = 0;
        }
        size += n;
    }
    out.push((a, kids.len()));
    out
}
// Long pages are slow in readers: sections without subsections and loose
// text over SPLIT bytes are cut between paragraphs.
fn chunk(t: &Tree, units: Vec<Unit>) -> Vec<Unit> {
    let mut out = vec![];
    for u in units {
        match u {
            Unit::Whole(c, d)
                if t.els[c].end - t.els[c].start > SPLIT && t.all(c, "section").count() == 0 =>
            {
                for (a, b) in pieces(t, &t.kids[c]) {
                    out.push(Unit::Part(c, a, b, d))
                }
            }
            Unit::Loose(v, d)
                if v.iter()
                    .map(|&c| t.els[c].end - t.els[c].start)
                    .sum::<usize>()
                    > SPLIT =>
            {
                for (a, b) in pieces(t, &v) {
                    out.push(Unit::Loose(v[a..b].to_vec(), d))
                }
            }
            u => out.push(u),
        }
    }
    out
}
fn units_inside(t: &Tree, section: usize, depth: usize, out: &mut Vec<Unit>) {
    // The head took everything before the first subsection.
    let first = t.kids[section]
        .iter()
        .position(|&c| t.name(c) == "section")
        .unwrap_or(0);
    let mut rest = vec![];
    for &c in &t.kids[section][first..] {
        if t.name(c) == "section" {
            if !rest.is_empty() {
                out.push(Unit::Loose(std::mem::take(&mut rest), depth));
            }
            let e = &t.els[c];
            if e.end - e.start > SPLIT && t.all(c, "section").count() > 0 && depth < 3 {
                out.push(Unit::Head(c, depth));
                units_inside(t, c, depth + 1, out);
            } else {
                out.push(Unit::Whole(c, depth));
            }
        } else {
            rest.push(c)
        }
    }
    if !rest.is_empty() {
        out.push(Unit::Loose(rest, depth));
    }
}
fn unit_range(t: &Tree, u: &Unit) -> Vec<(usize, usize)> {
    match u {
        Unit::Whole(i, _) => vec![(t.els[*i].start, t.els[*i].end)],
        Unit::Head(i, _) => {
            let first = t.kids[*i].iter().find(|&&c| t.name(c) == "section");
            vec![(
                t.els[*i].start,
                first.map_or(t.els[*i].end, |&c| t.els[c].start),
            )]
        }
        Unit::Loose(v, _) => v.iter().map(|&i| (t.els[i].start, t.els[i].end)).collect(),
        Unit::Part(c, a, b, _) => {
            let k = &t.kids[*c];
            let from = if *a == 0 {
                t.els[*c].start
            } else {
                t.els[k[*a]].start
            };
            let to = if *b == k.len() {
                t.els[*c].end
            } else {
                t.els[k[*b - 1]].end
            };
            vec![(from, to)]
        }
    }
}

// Note marks like "[26]" or "{3}" do not belong in the contents.
fn no_marks(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(['[', '{']) {
        let close = if rest[i..].starts_with('[') { ']' } else { '}' };
        match rest[i + 1..].find(close) {
            Some(j)
                if j > 0
                    && j <= 4
                    && rest[i + 1..i + 1 + j]
                        .bytes()
                        .all(|b| b.is_ascii_digit() || b == b'*') =>
            {
                out.push_str(&rest[..i]);
                rest = &rest[i + j + 2..];
            }
            _ => {
                out.push_str(&rest[..=i]);
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
struct Toc {
    title: String,
    href: String,
    depth: usize,
}
// Section titles inside a range, for the table of contents.
// Titled sections of the text pages, in reading order.
fn toc_all(
    t: &Tree,
    plan: &[(String, Vec<(usize, usize)>)],
    gen: &mut usize,
    ids: &mut HashMap<usize, String>,
    out: &mut Vec<Toc>,
) {
    let pages: Vec<&(String, Vec<(usize, usize)>)> =
        plan.iter().filter(|(f, _)| f.starts_with("part")).collect();
    let mut at = 0;
    for (i, e) in t.els.iter().enumerate() {
        if e.local() != "section" {
            continue;
        }
        // Sections come in document order, and so do the pages.
        let inside = |k: usize| pages[k].1.iter().any(|&(a, b)| e.start >= a && e.start < b);
        while at < pages.len() && !inside(at) && pages[at].1.iter().all(|&(_, b)| b <= e.start) {
            at += 1;
        }
        let Some(k) = (at..pages.len())
            .find(|&k| inside(k))
            .filter(|&k| k <= at + 1)
        else {
            continue;
        };
        let file = &pages[k].0;
        let Some(title) = t.child(i, "title") else {
            continue;
        };
        let lines: Vec<String> = t
            .all(title, "p")
            .map(|p| no_marks(&t.text(p)))
            .filter(|x| !x.is_empty())
            .collect();
        let text = if lines.is_empty() {
            t.text(title)
        } else {
            lines.join(" ")
        };
        if text.is_empty() {
            continue;
        }
        let id = match e.attr("id") {
            Some(id) => safe(id),
            None => {
                *gen += 1;
                let id = format!("toc-{gen}");
                ids.insert(i, id.clone());
                id
            }
        };
        // Depth among the sections, counted from the body.
        let mut depth = 0;
        let mut p = t.parent[i];
        while let Some(x) = p {
            depth += usize::from(t.name(x) == "section");
            p = t.parent[x];
        }
        out.push(Toc {
            title: text.chars().take(200).collect(),
            href: format!("{file}#{id}"),
            depth,
        });
    }
}

/// The metadata of an FB2 without converting the text. The cover is not
/// read.
pub fn describe(d: &[u8], ru: bool) -> Result<Meta, Error> {
    let xml = text(d, ru)?;
    // Only the description is needed.
    let end = xml.find("</description>").map_or(xml.len(), |i| i + 14);
    let head = format!("{}</FictionBook>", &xml[..end]);
    let t = Tree::new(&head);
    let root = t
        .els
        .iter()
        .position(|e| e.local() == "FictionBook")
        .ok_or_else(|| broken(ru, "this is not an FB2 file", "это не файл FB2"))?;
    Ok(t.child(root, "description")
        .map(|d| meta(&t, d))
        .unwrap_or_default())
}

/// Seconds since 1970 as an EPUB modification time.
pub fn iso_time(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    // Civil date from days (Howard Hinnant's algorithm).
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

/// An EPUB 3 made from FB2 bytes (or a ZIP with an FB2), metadata included.
pub fn convert(d: &[u8], modified: &str, ru: bool) -> Result<Vec<u8>, Error> {
    let xml = text(d, ru)?;
    let t = Tree::new(&xml);
    let root = t
        .els
        .iter()
        .position(|e| e.local() == "FictionBook")
        .ok_or_else(|| broken(ru, "this is not an FB2 file", "это не файл FB2"))?;
    let desc = t.child(root, "description");
    let mut m = desc.map(|d| meta(&t, d)).unwrap_or_default();
    let lang = if m.language.is_empty() {
        "ru".to_string()
    } else {
        m.language.clone()
    };
    let bodies: Vec<usize> = t.all(root, "body").collect();
    if bodies.is_empty() {
        return Err(broken(
            ru,
            "the FB2 file has no text",
            "в файле FB2 нет текста",
        ));
    }
    let main = bodies
        .iter()
        .copied()
        .find(|&b| {
            t.els[b]
                .attr("name")
                .is_none_or(|n| !n.contains("note") && !n.contains("comment"))
        })
        .unwrap_or(bodies[0]);
    if m.title.is_empty() {
        m.title = t
            .child(main, "title")
            .map(|x| t.text(x))
            .unwrap_or_default();
    }

    // Pictures.
    let mut pictures = HashMap::new();
    let mut files: Vec<Picture> = vec![];
    for b in t.all(root, "binary") {
        let Some(id) = t.els[b].attr("id") else {
            continue;
        };
        let e = &t.els[b];
        let bytes = base64(&xml[e.inner.0..e.inner.1]);
        let Some((media, ext)) = sniff(&bytes) else {
            continue;
        };
        let mut name = format!("images/{}.{ext}", safe(id));
        let mut n = 2;
        while files.iter().any(|f| f.path == name) {
            name = format!("images/{}-{n}.{ext}", safe(id));
            n += 1;
        }
        pictures.insert(id.to_string(), name.clone());
        files.push(Picture {
            path: name,
            media,
            bytes,
        });
    }
    let cover = desc
        .and_then(|d| t.get(d, &["title-info", "coverpage", "image"]))
        .and_then(|i| t.els[i].attr("href"))
        .and_then(|h| pictures.get(h.trim_start_matches('#')))
        .cloned();

    // Files: the main body in units, then the notes.
    let mut units_list = vec![];
    let mut head: Vec<usize> = vec![];
    for &c in &t.kids[main] {
        if matches!(t.name(c), "title" | "epigraph" | "image")
            && t.kids[main].iter().position(|&x| x == c)
                < t.kids[main].iter().position(|&x| t.name(x) == "section")
        {
            head.push(c)
        }
    }
    let main_rest: Vec<usize> = t.kids[main]
        .iter()
        .copied()
        .filter(|c| !head.contains(c))
        .collect();
    {
        // Units for the main body without its title page.
        let mut loose = vec![];
        for &c in &main_rest {
            if t.name(c) != "section" {
                loose.push(c);
                continue;
            }
            if !loose.is_empty() {
                units_list.push(Unit::Loose(std::mem::take(&mut loose), 0));
            }
            let e = &t.els[c];
            if e.end - e.start > SPLIT && t.all(c, "section").count() > 0 {
                units_list.push(Unit::Head(c, 0));
                units_inside(&t, c, 1, &mut units_list);
            } else {
                units_list.push(Unit::Whole(c, 0));
            }
        }
        if !loose.is_empty() {
            units_list.push(Unit::Loose(loose, 0));
        }
    }
    let units_list = chunk(&t, units_list);
    let notes: Vec<usize> = bodies.iter().copied().filter(|&b| b != main).collect();

    // Which file each element id lands in, for links.
    let mut plan: Vec<(String, Vec<(usize, usize)>)> = vec![];
    if !head.is_empty() {
        plan.push((
            "title.xhtml".into(),
            head.iter()
                .map(|&i| (t.els[i].start, t.els[i].end))
                .collect(),
        ));
    }
    for (k, u) in units_list.iter().enumerate() {
        plan.push((format!("part{:04}.xhtml", k + 1), unit_range(&t, u)));
    }
    if !notes.is_empty() {
        plan.push((
            "notes.xhtml".into(),
            notes
                .iter()
                .map(|&i| (t.els[i].start, t.els[i].end))
                .collect(),
        ));
    }
    let mut targets = HashMap::new();
    for e in &t.els {
        if let Some(id) = e.attr("id") {
            if e.local() == "binary" {
                continue;
            }
            if let Some((file, _)) = plan
                .iter()
                .find(|(_, r)| r.iter().any(|&(a, b)| e.start >= a && e.start < b))
            {
                targets
                    .entry(safe(id))
                    .or_insert_with(|| format!("{file}#{}", safe(id)));
            }
        }
    }

    // The table of contents, with ids for titled sections that have none.
    let mut toc = vec![];
    let mut gen = 0;
    let mut extra_ids: HashMap<usize, String> = HashMap::new();
    toc_all(&t, &plan, &mut gen, &mut extra_ids, &mut toc);
    if toc.is_empty() {
        if let Some((file, _)) = plan.iter().find(|(f, _)| f.starts_with("part")) {
            toc.push(Toc {
                title: m.title.clone(),
                href: file.clone(),
                depth: 0,
            });
        }
    }
    if !notes.is_empty() {
        toc.push(Toc {
            title: if lang.starts_with("ru") {
                "Примечания".into()
            } else {
                "Notes".into()
            },
            href: "notes.xhtml".into(),
            depth: 0,
        });
    }

    // XHTML.
    let mut pages: Vec<(String, String)> = vec![];
    let mut used: Vec<String> = vec![];
    // Generated ids go into the source order through a copy of the tree's
    // attributes: patch the elements before writing.
    let mut t = t;
    for (i, id) in &extra_ids {
        t.els[*i].attrs.push(("id".into(), id.clone()));
    }
    let t = &t;
    let title_text = m.title.clone();
    for (file, _) in &plan {
        let mut out = Out {
            t,
            pictures: &pictures,
            targets: &targets,
            file: file.clone(),
            ids: &mut used,
        };
        let mut s = String::new();
        if file == "title.xhtml" {
            for &c in &head {
                if t.name(c) == "title" {
                    out.title(c, &mut s, 1, "book-title")
                } else {
                    out.el(c, &mut s, 0);
                }
                s.push('\n');
            }
        } else if file == "notes.xhtml" {
            for &b in &notes {
                s.push_str("<div class=\"notes\">\n");
                for &c in &t.kids[b] {
                    if t.name(c) == "title" {
                        out.title(c, &mut s, 1, "")
                    } else {
                        out.el(c, &mut s, 1);
                    }
                    s.push('\n');
                }
                s.push_str("</div>\n");
            }
        } else {
            let k: usize = file[4..8].parse().unwrap();
            match &units_list[k - 1] {
                Unit::Whole(i, depth) => out.el(*i, &mut s, *depth),
                Unit::Head(i, depth) => {
                    s.push_str("<section");
                    out.id(*i, &mut s);
                    s.push_str(">\n");
                    for &c in &t.kids[*i] {
                        if t.name(c) == "section" {
                            break;
                        }
                        if t.name(c) == "title" {
                            out.title(c, &mut s, depth + 1, "")
                        } else {
                            out.el(c, &mut s, depth + 1);
                        }
                        s.push('\n');
                    }
                    s.push_str("</section>");
                }
                Unit::Part(c, a, b, depth) => {
                    s.push_str("<section");
                    if *a == 0 {
                        out.id(*c, &mut s);
                    }
                    s.push_str(">\n");
                    for &k in &t.kids[*c][*a..*b] {
                        if t.name(k) == "title" {
                            out.title(k, &mut s, depth + 1, "")
                        } else {
                            out.el(k, &mut s, depth + 1);
                        }
                        s.push('\n');
                    }
                    s.push_str("</section>");
                }
                Unit::Loose(v, depth) => {
                    for &c in v {
                        out.el(c, &mut s, *depth);
                        s.push('\n');
                    }
                }
            }
        }
        pages.push((file.clone(), page(&title_text, &lang, &s, "")));
    }

    // Package.
    let mut manifest = String::new();
    let mut spine = String::new();
    let mut entries: Vec<(String, Vec<u8>)> = vec![];
    if let Some(c) = &cover {
        let body = format!(
            "<div class=\"cover\"><img src=\"{}\" alt=\"\"/></div>",
            epub::escape(c)
        );
        entries.push((
            "OEBPS/cover.xhtml".into(),
            page(&title_text, &lang, &body, "cover").into_bytes(),
        ));
        manifest.push_str(
            "<item id=\"cover-page\" href=\"cover.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
        );
        spine.push_str("<itemref idref=\"cover-page\"/>\n");
    }
    for (k, (file, body)) in pages.iter().enumerate() {
        let id = format!("t{k}");
        let _ = writeln!(
            manifest,
            "<item id=\"{id}\" href=\"{file}\" media-type=\"application/xhtml+xml\"/>"
        );
        let _ = writeln!(spine, "<itemref idref=\"{id}\"/>");
        entries.push((format!("OEBPS/{file}"), body.clone().into_bytes()));
    }
    for (k, p) in files.iter().enumerate() {
        let is_cover = cover.as_deref() == Some(p.path.as_str());
        let _ = writeln!(
            manifest,
            "<item id=\"{}\" href=\"{}\" media-type=\"{}\"{}/>",
            if is_cover {
                "cover-image".to_string()
            } else {
                format!("img{k}")
            },
            epub::escape(&p.path),
            p.media,
            if is_cover {
                " properties=\"cover-image\""
            } else {
                ""
            }
        );
    }
    // Navigation: nav.xhtml for EPUB 3 readers, toc.ncx for older ones.
    let mut nav = String::from("<nav epub:type=\"toc\" id=\"toc\"><ol>\n");
    let mut ncx = String::new();
    let base = toc.iter().map(|x| x.depth).min().unwrap_or(0);
    let mut level = 0;
    let mut open_li = [false; 64];
    let mut n_open = 0;
    for (k, e) in toc.iter().enumerate() {
        let d = (e.depth - base).min(level + 1).min(8);
        // Close deeper levels.
        while level > d {
            nav.push_str("</li></ol>\n");
            level -= 1;
        }
        if d > level {
            nav.push_str("<ol>\n");
            level = d;
        } else if open_li[level] {
            nav.push_str("</li>\n");
        }
        let _ = write!(
            nav,
            "<li><a href=\"{}\">{}</a>",
            epub::escape(&e.href),
            epub::escape(&e.title)
        );
        open_li[level] = true;
        // NCX: flat order with depth by nesting.
        while n_open > d {
            ncx.push_str("</navPoint>\n");
            n_open -= 1;
        }
        if n_open == d + 1 {
            ncx.push_str("</navPoint>\n");
            n_open -= 1;
        }
        let _ = writeln!(
            ncx,
            "<navPoint id=\"n{k}\" playOrder=\"{}\"><navLabel><text>{}</text></navLabel><content src=\"{}\"/>",
            k + 1,
            epub::escape(&e.title),
            epub::escape(&e.href)
        );
        n_open += 1;
    }
    while level > 0 {
        nav.push_str("</li></ol>\n");
        level -= 1;
    }
    if open_li[0] {
        nav.push_str("</li>\n");
    }
    nav.push_str("</ol></nav>");
    while n_open > 0 {
        ncx.push_str("</navPoint>\n");
        n_open -= 1;
    }
    entries.push((
        "OEBPS/nav.xhtml".into(),
        page(&title_text, &lang, &nav, "").into_bytes(),
    ));
    manifest.push_str("<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n<item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>\n<item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>\n");
    let id = desc
        .map(|d| t.value(d, &["document-info", "id"]))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{:08x}", epub::crc32(xml.as_bytes())));
    let uid = if id.len() == 36 && id.bytes().filter(|&b| b == b'-').count() == 4 {
        format!("urn:uuid:{}", id.to_lowercase())
    } else {
        format!("booksplice-fb2:{id}")
    };
    let ncx = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"><head><meta name=\"dtb:uid\" content=\"{}\"/></head><docTitle><text>{}</text></docTitle><navMap>\n{ncx}</navMap></ncx>\n",
        epub::escape(&uid),
        epub::escape(&title_text)
    );
    entries.push(("OEBPS/toc.ncx".into(), ncx.into_bytes()));
    entries.push(("OEBPS/style.css".into(), CSS.as_bytes().to_vec()));
    let cover_meta = if cover.is_some() {
        "<meta name=\"cover\" content=\"cover-image\"/>\n"
    } else {
        ""
    };
    let opf = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"uid\" xml:lang=\"{lang}\">\n<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n<dc:identifier id=\"uid\">{}</dc:identifier>\n<dc:title>{}</dc:title>\n<dc:language>{}</dc:language>\n<meta property=\"dcterms:modified\">{modified}</meta>\n{cover_meta}</metadata>\n<manifest>\n{manifest}</manifest>\n<spine toc=\"ncx\">\n{spine}</spine>\n</package>\n",
        epub::escape(&uid),
        epub::escape(if title_text.is_empty() { "?" } else { &title_text }),
        epub::escape(&lang)
    );
    let container = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>\n";
    let mut all: Vec<(&str, &[u8])> = vec![
        ("META-INF/container.xml", container.as_bytes()),
        ("OEBPS/content.opf", opf.as_bytes()),
    ];
    for (n, b) in &entries {
        all.push((n, b));
    }
    let paths: Vec<String> = files.iter().map(|p| format!("OEBPS/{}", p.path)).collect();
    for (p, f) in paths.iter().zip(&files) {
        all.push((p, &f.bytes));
    }
    let skeleton = epub::zip_new(&all)?;
    // The metadata goes through the same writer as edits.
    let book = epub::open(&skeleton)?;
    if m.language.is_empty() {
        m.language = lang;
    }
    let out = epub::save(
        &skeleton,
        &book,
        &epub::Change {
            meta: &m,
            cover: None,
        },
    )?;
    epub::verify(&out, &m, &[])?;
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) const SAMPLE: &str = r##"<?xml version="1.0" encoding="windows-1251"?>
<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink">
<description><title-info><genre>sf_fantasy</genre><genre>adventure</genre>
<author><first-name>Анна</first-name><last-name>Петрова</last-name></author>
<book-title>Тёмный лес</book-title>
<annotation><p>Первый абзац.</p><p>Второй &amp; последний.</p></annotation>
<date value="2019-05-01">2019</date><coverpage><image l:href="#cover.jpg"/></coverpage><lang>ru</lang>
<sequence name="Лесные хроники" number="2"/></title-info>
<document-info><id>8b0a5f3c-1d2e-4f5a-9b8c-7d6e5f4a3b2c</id></document-info>
<publish-info><publisher>Мир</publisher><sequence name="Большие книги" number="0"/><year>2020</year><isbn>978-0-7653-2636-2</isbn></publish-info></description>
<body><title><p>Анна Петрова</p><p>Тёмный лес</p></title>
<section id="c1"><title><p>Глава 1</p><p>Начало</p></title><epigraph><p>Эпиграф</p><text-author>Автор</text-author></epigraph>
<p>Текст с <emphasis>курсивом</emphasis> и сноской<a l:href="#n1" type="note">[1]</a>.</p><empty-line/>
<image l:href="#pic.png"/><poem><stanza><v>Строка</v></stanza></poem></section>
<section><title><p>Глава 2</p></title><section><title><p>Часть 2.1</p></title><p>Ещё&nbsp;текст &lt;в скобках&gt;.</p></section></section>
</body>
<body name="notes"><title><p>Примечания</p></title><section id="n1"><title><p>1</p></title><p>Сноска.</p></section></body>
<binary id="cover.jpg" content-type="image/jpeg">/9j/4AAQSkZJRgABAQ==</binary>
<binary id="pic.png" content-type="image/png">iVBORw0KGgoAAAANSUhEUg==</binary>
</FictionBook>"##;
    pub(crate) fn cp1251_encode(s: &str) -> Vec<u8> {
        s.chars()
            .map(|c| match c as u32 {
                0..=0x7f => c as u8,
                0x410..=0x44f => (c as u32 - 0x410 + 0xc0) as u8,
                0x401 => 0xa8,
                0x451 => 0xb8,
                0xa0 => 0xa0,
                _ => b'?',
            })
            .collect()
    }
    #[test]
    fn converts_a_book() {
        assert!(placeholder("Введите сюда краткую аннотацию "));
        assert!(!placeholder("Аннотация к роману о драконах."));
        let data = cp1251_encode(SAMPLE);
        assert!(is_fb2(&data));
        let out = convert(&data, "2026-12-21T10:00:00Z", true).unwrap();
        let book = epub::open(&out).unwrap();
        let m = &book.meta;
        assert_eq!(m.title, "Тёмный лес");
        assert_eq!(m.authors, ["Анна Петрова"]);
        assert_eq!(
            (m.series.as_str(), m.series_index.as_str()),
            ("Лесные хроники", "2")
        );
        assert_eq!(m.language, "ru");
        assert_eq!(m.publisher, "Мир");
        assert_eq!(m.date, "2020");
        assert_eq!(m.isbn, "9780765326362");
        assert_eq!(m.subjects, ["Фэнтези", "Приключения"]);
        assert_eq!(m.description, "Первый абзац. Второй & последний.");
        assert_eq!(
            book.cover.as_ref().unwrap().path,
            "OEBPS/images/cover_jpg.jpg"
        );
        let titles: Vec<_> = book
            .toc
            .iter()
            .map(|t| (t.depth, t.title.as_str()))
            .collect();
        assert_eq!(
            titles,
            [
                (0, "Глава 1 Начало"),
                (0, "Глава 2"),
                (1, "Часть 2.1"),
                (0, "Примечания")
            ]
        );
        let file = |n: &str| {
            let e = book.entries.iter().find(|e| e.name == n).unwrap();
            String::from_utf8(epub::read(&out, e).unwrap()).unwrap()
        };
        let p1 = file("OEBPS/part0001.xhtml");
        assert!(p1.contains("<h1>Глава 1<br/>Начало</h1>"), "{p1}");
        assert!(p1.contains("<em>курсивом</em>"));
        assert!(
            p1.contains("<a href=\"notes.xhtml#n1\" class=\"note\" epub:type=\"noteref\">[1]</a>")
        );
        assert!(
            p1.contains("<div class=\"image\"><img src=\"images/pic_png.png\" alt=\"\"/></div>")
        );
        assert!(p1.contains("<p class=\"v\">Строка</p>"));
        let p2 = file("OEBPS/part0002.xhtml");
        assert!(p2.contains("Ещё\u{a0}текст &lt;в скобках&gt;."), "{p2}");
        assert!(p2.contains("<h2>Часть 2.1</h2>"));
        assert!(file("OEBPS/notes.xhtml").contains("<section id=\"n1\">"));
        assert!(file("OEBPS/title.xhtml")
            .contains("<h1 class=\"book-title\">Анна Петрова<br/>Тёмный лес</h1>"));
        // Every page is well-formed enough for the reader's own parser.
        for e in &book.entries {
            if e.name.ends_with(".xhtml") {
                let s = file(&e.name);
                let els = epub::parse(&s);
                assert!(els.iter().all(|x| x.end <= s.len()));
            }
        }
        assert_eq!(iso_time(1797835663), "2026-12-21T06:47:43Z");
        let quick = describe(&data, true).unwrap();
        assert_eq!(
            (quick.title.as_str(), quick.series.as_str()),
            ("Тёмный лес", "Лесные хроники")
        );
        assert_eq!(
            no_marks("Сельский доктор[26] и {3} [a]"),
            "Сельский доктор и [a]"
        );
        assert_eq!(iso_time(951782400), "2000-02-29T00:00:00Z");
        // A zipped FB2 converts too.
        let zipped = epub::tests::zip(&[("book.fb2", &data)]);
        assert!(is_fb2(&zipped));
        assert_eq!(
            epub::open(&convert(&zipped, "2026-12-21T10:00:00Z", true).unwrap())
                .unwrap()
                .meta,
            *m
        );
        assert!(!is_fb2(&out));
    }
}

// BOOKSPLICE_FB2_LIST: a file with one FB2 path per line;
// BOOKSPLICE_FB2_OUT: where the EPUBs go. Sources are only read.
#[test]
#[ignore]
fn corpus() {
    let (Some(list), Some(out)) = (
        std::env::var_os("BOOKSPLICE_FB2_LIST"),
        std::env::var_os("BOOKSPLICE_FB2_OUT"),
    ) else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    let mut failed = 0;
    for (k, line) in std::fs::read_to_string(list).unwrap().lines().enumerate() {
        let data = std::fs::read(line).unwrap();
        let t = std::time::Instant::now();
        match convert(&data, "2026-12-21T00:00:00Z", true) {
            Ok(e) => {
                let b = epub::open(&e).unwrap();
                eprintln!(
                    "{k:02} ok {:>5} ms {:>6} KB -> {:>6} KB toc {:>3} cover {} | {} — {} | {} {}",
                    t.elapsed().as_millis(),
                    data.len() / 1024,
                    e.len() / 1024,
                    b.toc.len(),
                    b.cover.is_some(),
                    b.meta.authors.join(", "),
                    b.meta.title,
                    b.meta.series,
                    b.meta.series_index
                );
                std::fs::write(out.join(format!("{k:02}.epub")), e).unwrap();
            }
            Err(e) => {
                failed += 1;
                eprintln!("{k:02} FAILED {}: {line}", e.message(false));
            }
        }
    }
    assert_eq!(failed, 0);
}
