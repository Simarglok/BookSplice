// Book details from catalogs for the Ebooks tab: Open Library for every
// language, LitRes and FantLab for Russian books, and Audible for the series of
// books in other languages. LitRes has no CORS headers,
// so only the desktop app can ask it; the web app uses the others
// (web/catalog.js).
use crate::epub::{self, Meta};
use crate::sources;
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub source: &'static str,
    pub link: String,
    pub meta: Meta,
    /// The address of the edition's cover picture, or nothing.
    pub cover: String,
}
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub title: String,
    pub author: String,
    pub isbn: String,
    pub language: String,
}

fn get(url: &str) -> Option<Value> {
    let (data, next) = crate::covers::request(url, 4 << 20)?;
    if !next.is_empty() {
        return None;
    }
    serde_json::from_slice(&data).ok()
}
fn url(base: &str, params: &[(&str, &str)]) -> String {
    let mut u = url::Url::parse(base).unwrap();
    u.query_pairs_mut().extend_pairs(params);
    u.into()
}
fn tidy(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn strs(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str())
        .map(tidy)
        .filter(|x| !x.is_empty())
        .collect()
}
fn russian(q: &Query) -> bool {
    q.language.to_ascii_lowercase().starts_with("ru")
        || format!("{}{}", q.title, q.author)
            .chars()
            .any(|c| ('\u{400}'..='\u{4ff}').contains(&c))
}

/// Two-letter code for an Open Library language ("eng" → "en").
pub fn language(code: &str) -> String {
    match code {
        "eng" => "en",
        "rus" => "ru",
        "ger" => "de",
        "fre" => "fr",
        "spa" => "es",
        "ita" => "it",
        "por" => "pt",
        "ukr" => "uk",
        "pol" => "pl",
        "chi" => "zh",
        "jpn" => "ja",
        "dut" => "nl",
        "kor" => "ko",
        c => c,
    }
    .into()
}
/// A publication date as EPUB writes it: "2014-03-04" or "2014". Catalogs
/// that know only the year say "1940-01-01"; that becomes "1940".
pub fn date(s: &str) -> String {
    let s = s.trim();
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| {
        b.get(r.clone())
            .is_some_and(|x| x.iter().all(u8::is_ascii_digit))
    };
    if b.len() >= 10
        && digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
    {
        let d = &s[..10];
        return if d.ends_with("-01-01") {
            d[..4].into()
        } else {
            d.into()
        };
    }
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let words: Vec<String> = s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect();
    let Some(year) = words
        .iter()
        .find(|w| w.len() == 4 && w.bytes().all(|c| c.is_ascii_digit()))
    else {
        return String::new();
    };
    let month = words
        .iter()
        .find_map(|w| MONTHS.iter().position(|m| w.starts_with(m)));
    let day = words
        .iter()
        .find(|w| w.len() <= 2 && w.bytes().all(|c| c.is_ascii_digit()))
        .and_then(|w| w.parse::<u32>().ok())
        .filter(|d| (1..=31).contains(d));
    match (month, day) {
        (Some(m), Some(d)) => format!("{year}-{:02}-{d:02}", m + 1),
        (Some(m), None) => format!("{year}-{:02}", m + 1),
        _ => year.clone(),
    }
}
fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "laquo" => '«',
        "raquo" => '»',
        "mdash" => '—',
        "ndash" => '–',
        "hellip" => '…',
        n if n.starts_with("#x") || n.starts_with("#X") => {
            char::from_u32(u32::from_str_radix(&n[2..], 16).ok()?)?
        }
        n if n.starts_with('#') => char::from_u32(n[1..].parse().ok()?)?,
        _ => return None,
    })
}
/// Plain text of an HTML annotation, one blank line between paragraphs.
pub fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            let end = rest.find('>').map_or(rest.len(), |i| i + 1);
            let tag = rest[1..end.saturating_sub(1).max(1)].to_ascii_lowercase();
            let name = tag
                .trim_start_matches('/')
                .split([' ', '/'])
                .next()
                .unwrap_or("");
            if matches!(name, "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4")
                && tag.starts_with('/')
            {
                out.push_str("\n\n")
            } else if name == "br" {
                out.push('\n')
            }
            rest = &rest[end..];
        } else if c == '&' {
            let semi = rest.find(';').filter(|i| *i <= 12);
            match semi.and_then(|i| entity(&rest[1..i]).map(|ch| (i, ch))) {
                Some((i, ch)) => {
                    out.push(ch);
                    rest = &rest[i + 1..];
                }
                None => {
                    out.push('&');
                    rest = &rest[1..];
                }
            }
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    paragraphs(&out)
}
fn paragraphs(s: &str) -> String {
    s.replace("\r\n", "\n")
        .split("\n\n")
        .map(|p| {
            p.lines()
                .map(tidy)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}
/// An Open Library description without its source notes and Markdown links.
pub fn ol_description(v: &Value) -> String {
    let s = v.as_str().or_else(|| v["value"].as_str()).unwrap_or("");
    let s = s.replace("\r\n", "\n");
    let mut s = s.as_str();
    for cut in ["\n----------", "\n([source]", "\n(source:", "\n\nContains:"] {
        if let Some(i) = s.find(cut) {
            s = &s[..i]
        }
    }
    let mut out = String::new();
    let mut rest = s;
    // [text](url) → text
    while let Some(i) = rest.find('[') {
        let tail = &rest[i..];
        match (tail.find("]("), tail.find(')')) {
            (Some(a), Some(b)) if a < b && !tail[1..a].contains('[') => {
                out.push_str(&rest[..i]);
                out.push_str(&tail[1..a]);
                rest = &tail[b + 1..];
            }
            _ => {
                out.push_str(&rest[..=i]);
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    paragraphs(&out)
}
/// Catalog subjects worth keeping as genres: no codes, no long headings.
pub fn genres(list: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for s in list {
        if s.contains([':', ',', ';']) || s.contains("--") || s.chars().count() > 40 {
            continue;
        }
        if !out.iter().any(|x| x.eq_ignore_ascii_case(&s)) {
            out.push(s)
        }
        if out.len() == 6 {
            break;
        }
    }
    out
}
fn best_isbn(list: &[String]) -> String {
    list.iter()
        .find(|s| s.len() == 13 && epub::isbn(s).is_some())
        .or_else(|| list.iter().find(|s| epub::isbn(s).is_some()))
        .cloned()
        .unwrap_or_default()
}

/// An Open Library search result: the work with its best matching edition.
pub fn ol_found(doc: &Value) -> Option<Found> {
    let key = doc["key"].as_str()?;
    let edition = &doc["editions"]["docs"][0];
    let mut title = tidy(edition["title"].as_str().or(doc["title"].as_str())?);
    if title.is_empty() {
        title = tidy(doc["title"].as_str()?);
    }
    let first = |k: &str| strs(&edition[k]).into_iter().next().unwrap_or_default();
    let isbns = strs(&edition["isbn"]);
    let meta = Meta {
        title,
        authors: strs(&doc["author_name"]),
        language: language(&first("language")),
        publisher: first("publisher"),
        date: date(&first("publish_date")),
        isbn: best_isbn(&isbns),
        subjects: genres(strs(&doc["subject"])),
        ..Default::default()
    };
    let link = match edition["key"].as_str() {
        Some(e) => format!("https://openlibrary.org{e}"),
        None => format!("https://openlibrary.org{key}"),
    };
    let cover = edition["cover_i"]
        .as_u64()
        .or(doc["cover_i"].as_u64())
        .filter(|id| *id > 0)
        .map_or(String::new(), |id| {
            format!("https://covers.openlibrary.org/b/id/{id}-L.jpg?default=false")
        });
    Some(Found {
        source: "Open Library",
        link,
        meta,
        cover,
    })
}
fn open_library(q: &Query) -> Option<Vec<(Found, String)>> {
    let fields = "key,title,author_name,subject,cover_i,editions,editions.key,editions.title,editions.publisher,editions.isbn,editions.publish_date,editions.language,editions.cover_i";
    let code = crate::covers::code(&q.language);
    let mut params = vec![("fields", fields), ("limit", "5")];
    let isbn_q;
    if !q.isbn.is_empty() {
        isbn_q = format!("isbn:{}", q.isbn);
        params.push(("q", &isbn_q));
    } else {
        params.push(("title", &q.title));
        if !q.author.is_empty() {
            params.push(("author", &q.author));
        }
    }
    if !code.is_empty() {
        params.push(("lang", &code[..]));
    }
    let v = get(&url("https://openlibrary.org/search.json", &params))?;
    Some(
        v["docs"]
            .as_array()?
            .iter()
            .filter_map(|d| Some((ol_found(d)?, d["key"].as_str()?.to_string())))
            .collect(),
    )
}
// The work page has the description.
fn ol_work(key: &str) -> String {
    if !key.starts_with("/works/OL") || !key[9..].bytes().all(|b| b.is_ascii_alphanumeric()) {
        return String::new();
    }
    get(&format!("https://openlibrary.org{key}.json"))
        .map(|v| ol_description(&v["description"]))
        .unwrap_or_default()
}

/// A LitRes book page. Its title often begins with the series:
/// "Архив Буресвета. Книга 2. Слова сияния".
pub fn litres_found(d: &Value) -> Option<Found> {
    let mut title = tidy(d["title"].as_str()?);
    let authors: Vec<String> = d["persons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["role"] == "author")
        .filter_map(|p| p["full_name"].as_str())
        .map(tidy)
        .collect();
    let series = &d["series"][0];
    let (mut name, mut index) = (String::new(), String::new());
    if let Some(n) = series["name"].as_str() {
        name = tidy(n);
        if let Some(i) = series["art_order"].as_u64().filter(|i| *i > 0) {
            index = i.to_string()
        }
        if let Some(rest) = title.strip_prefix(&format!("{name}. ")) {
            let mut rest = rest.to_string();
            for word in ["Книга ", "Том ", "Часть "] {
                if let Some(r) = rest.strip_prefix(word) {
                    if let Some((n, after)) = r.split_once(". ") {
                        if n.chars().all(|c| c.is_ascii_digit()) {
                            if index.is_empty() {
                                index = n.into()
                            }
                            rest = after.into()
                        }
                    }
                }
            }
            if !rest.is_empty() {
                title = rest
            }
        }
    }
    let meta = Meta {
        title,
        authors,
        series: name,
        series_index: index,
        language: d["language_code"].as_str().unwrap_or("").into(),
        publisher: d["publisher"]["name"]
            .as_str()
            .map(tidy)
            .unwrap_or_default(),
        date: date(d["publication_date"].as_str().unwrap_or("")),
        isbn: d["isbn"].as_str().map(tidy).unwrap_or_default(),
        description: plain(d["html_annotation"].as_str().unwrap_or("")),
        subjects: genres(
            d["genres"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|g| g["name"].as_str())
                .map(tidy)
                .collect(),
        ),
    };
    let link = format!("https://www.litres.ru{}", d["url"].as_str().unwrap_or("/"));
    // The largest size LitRes serves: up to 1500 pixels high.
    let cover = d["cover_url"]
        .as_str()
        .filter(|c| c.starts_with('/') && !c.starts_with("//"))
        .map_or(String::new(), |c| {
            let c = c.replacen("/pub/c/cover/", "/pub/c/cover_max1500/", 1);
            format!("https://cdn.litres.ru{c}")
        });
    Some(Found {
        source: "ЛитРес",
        link,
        meta,
        cover,
    })
}
fn litres_ids(text: &str) -> Option<Vec<u64>> {
    let v = get(&url(
        "https://api.litres.ru/foundation/api/search",
        &[("q", text), ("types", "text_book"), ("limit", "5")],
    ))?;
    Some(
        v["payload"]["data"]
            .as_array()?
            .iter()
            .filter_map(|x| x["instance"]["id"].as_u64())
            .collect(),
    )
}
/// LitRes books with a cover for a free-text search, if it is Russian.
pub fn litres_covers(text: &str, russian_book: bool) -> Vec<Found> {
    let q = Query {
        title: text.into(),
        ..Default::default()
    };
    if !russian_book && !russian(&q) {
        return vec![];
    }
    let mut list = litres(&q).unwrap_or_default();
    list.retain(|f| !f.cover.is_empty());
    list
}
fn litres(q: &Query) -> Option<Vec<Found>> {
    let mut ids = vec![];
    if !q.isbn.is_empty() {
        ids = litres_ids(&q.isbn)?;
    }
    if ids.is_empty() {
        ids = litres_ids(&format!("{} {}", q.title, q.author))?;
    }
    let found: Vec<Option<Found>> = std::thread::scope(|s| {
        let jobs: Vec<_> = ids
            .iter()
            .take(4)
            .map(|id| {
                s.spawn(move || {
                    get(&format!("https://api.litres.ru/foundation/api/arts/{id}"))
                        .and_then(|v| litres_found(&v["payload"]["data"]))
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
    });
    Some(found.into_iter().flatten().collect())
}
const FANTLAB: &str = "https://api.fantlab.ru";
fn key(s: &str) -> String {
    s.to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
// "[pub=14]Азбука[/pub]" without the markup. Other brackets stay.
fn unmark(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('[') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let tag = rest.find(']').filter(|&j| {
            let name = rest[1..j].trim_start_matches('/').split('=').next();
            name.is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_alphabetic()))
        });
        let skip = tag.map_or(1, |j| j + 1);
        if tag.is_none() {
            out.push('[');
        }
        rest = &rest[skip..];
    }
    out + rest
}
/// Search results that are the book asked for, by title and author.
fn fl_matches(list: &Value, q: &Query) -> Vec<u64> {
    let title = key(&q.title);
    let author = key(&q.author);
    let author = author.rsplit(' ').next().unwrap_or("");
    let s = |w: &Value, k: &str| w[k].as_str().unwrap_or("").to_string();
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|w| w["work_type_id"] != 4)
        .filter(|w| {
            let alt = s(w, "altname");
            [s(w, "rusname"), s(w, "name")]
                .iter()
                .map(|n| n.as_str())
                .chain(alt.split(';'))
                .any(|n| key(n) == title)
                && (author.is_empty()
                    || key(&format!(
                        "{} {}",
                        s(w, "all_autor_rusname"),
                        s(w, "all_autor_name")
                    ))
                    .split(' ')
                    .any(|n| n == author))
        })
        .filter_map(|w| w["work_id"].as_u64())
        .take(3)
        .collect()
}
// The series a work belongs to: the innermost cycle.
fn fl_series(d: &Value) -> Option<&Value> {
    d["parents"]["cycles"][0]
        .as_array()?
        .iter()
        .rfind(|c| c["work_type_id"] == 4)
}
// The number among the main books of a series; stories do not count.
fn fl_number(series: &Value, id: &Value) -> Option<usize> {
    series["children"]
        .as_array()?
        .iter()
        .filter(|c| {
            c["deep"] == 1
                && c["plus"].as_u64().unwrap_or(0) == 0
                && matches!(c["work_type"].as_str(), Some("роман" | "сборник"))
        })
        .position(|c| c["work_id"] == *id)
        .map(|i| i + 1)
}
/// A FantLab work. An edition's own data is taken only if the edition is
/// known.
fn fl_found(d: &Value, series: &Value, q: &Query) -> Option<Found> {
    let title = tidy(d["work_name"].as_str()?);
    if title.is_empty() {
        return None;
    }
    let editions: Vec<&Value> = d["editions_blocks"]
        .as_object()
        .into_iter()
        .flat_map(|o| o.values())
        .filter(|b| matches!(b["block"].as_str(), Some("paper" | "digital")))
        .filter_map(|b| b["list"].as_array())
        .flatten()
        .filter(|e| e["lang_code"] == "ru" && key(e["name"].as_str().unwrap_or("")) == key(&title))
        .collect();
    let isbns = |e: &Value| -> Vec<String> {
        let s = e["isbn"].as_str().unwrap_or("");
        s.split(',').filter_map(epub::isbn).collect()
    };
    let edition = if let Some(want) = epub::isbn(&q.isbn) {
        editions.iter().find(|e| isbns(e).contains(&want)).copied()
    } else {
        let digital: Vec<&&Value> = editions.iter().filter(|e| e["ebook"] == 1).collect();
        match (&digital[..], &editions[..]) {
            ([e], _) => Some(**e),
            (_, [e]) => Some(*e),
            _ => None,
        }
    };
    let saga = fl_series(d);
    let mut labels = vec![];
    let often = |g: &&Value| g["percent"].as_f64().unwrap_or(0.) >= 0.5;
    let groups = d["classificatory"]["genre_group"].as_array();
    for g in groups
        .into_iter()
        .flatten()
        .filter(|g| g["genre_group_id"] == 1)
        .filter_map(|g| g["genre"].as_array())
        .flatten()
        .filter(often)
    {
        let inner = g["genre"].as_array().into_iter().flatten().filter(often);
        labels.extend(
            std::iter::once(g)
                .chain(inner)
                .filter_map(|x| x["label"].as_str())
                .map(tidy),
        );
    }
    let about = unmark(d["work_description"].as_str().unwrap_or(""));
    let meta = Meta {
        title,
        authors: d["authors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a["type"] == "autor")
            .filter_map(|a| a["name"].as_str())
            .map(tidy)
            .collect(),
        series: saga
            .and_then(|s| s["work_name"].as_str())
            .map(tidy)
            .unwrap_or_default(),
        series_index: saga
            .and_then(|_| fl_number(series, &d["work_id"]))
            .map_or(String::new(), |n| n.to_string()),
        language: "ru".into(),
        publisher: edition.map_or(String::new(), |e| {
            let p = tidy(&unmark(e["publisher"].as_str().unwrap_or("")));
            p.split(", ").next().unwrap_or("").to_string()
        }),
        date: edition
            .and_then(|e| e["year"].as_u64())
            .filter(|y| *y > 0)
            .map_or(String::new(), |y| y.to_string()),
        isbn: edition.map_or(String::new(), |e| best_isbn(&isbns(e))),
        description: plain(&about.replace("\r\n", "\n").replace('\n', "\n\n")),
        subjects: genres(labels),
    };
    Some(Found {
        source: "FantLab",
        link: format!("https://fantlab.ru/work{}", d["work_id"].as_u64()?),
        meta,
        // Its pictures are 200 pixels wide.
        cover: String::new(),
    })
}
fn fantlab(q: &Query) -> Option<Vec<Found>> {
    if q.title.trim().is_empty() {
        return Some(vec![]);
    }
    let surname = q.author.split_whitespace().last().unwrap_or("");
    let list = get(&url(
        &format!("{FANTLAB}/search-works"),
        &[
            ("q", tidy(&format!("{} {surname}", q.title)).as_str()),
            ("page", "1"),
            ("onlymatches", "1"),
        ],
    ))?;
    let work = |id: u64| get(&format!("{FANTLAB}/work/{id}/extended"));
    let work = &work;
    Some(std::thread::scope(|s| {
        let jobs: Vec<_> = fl_matches(&list, q)
            .into_iter()
            .map(|id| {
                s.spawn(move || {
                    let d = work(id)?;
                    let series = fl_series(&d)
                        .and_then(|c| work(c["work_id"].as_u64()?))
                        .unwrap_or_default();
                    fl_found(&d, &series, q)
                })
            })
            .collect();
        jobs.into_iter()
            .filter_map(|j| j.join().ok().flatten())
            .collect()
    }))
}
// Hosts that serve catalog covers.
fn cover_host(u: &url::Url) -> bool {
    let host = u.host_str().unwrap_or("");
    u.scheme() == "https"
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none()
        && (host == "covers.openlibrary.org"
            || host == "archive.org"
            || host.ends_with(".archive.org")
            || host == "m.media-amazon.com"
            || host.ends_with(".mzstatic.com")
            || host == "cdn.litres.ru"
            || host == "www.litres.ru")
}
/// A cover picture from a catalog address (JPEG or PNG), following redirects
/// only to the catalogs' picture hosts.
pub fn cover(address: &str) -> Option<Vec<u8>> {
    // Open Library's "-L" copy ends at 500 pixels; take the original.
    if let Some(id) = address
        .strip_prefix("https://covers.openlibrary.org/b/id/")
        .and_then(|a| a.split_once("-L.jpg")?.0.parse().ok())
    {
        return crate::covers::image_bytes(id);
    }
    let mut u = url::Url::parse(address).ok()?;
    for _ in 0..4 {
        if !cover_host(&u) {
            return None;
        }
        let (data, next) = crate::covers::request(u.as_str(), 12 << 20)?;
        if next.is_empty() {
            let picture =
                data.starts_with(&[255, 216, 255]) || data.starts_with(b"\x89PNG\r\n\x1a\n");
            return picture.then_some(data);
        }
        u = u.join(&next).ok()?;
    }
    None
}
fn same(a: &Found, b: &Found) -> bool {
    let key = |f: &Found| (f.meta.title.to_lowercase(), f.meta.isbn.replace('-', ""));
    a.source == b.source && key(a) == key(b)
}

/// Results from all catalogs, the one for the book's language first. `None`
/// when no catalog answered.
pub fn search(q: &Query) -> Option<Vec<Found>> {
    let mut q = q.clone();
    q.isbn = epub::isbn(&q.isbn)
        .map(|_| tidy(&q.isbn))
        .unwrap_or_default();
    if q.isbn.is_empty() && q.title.trim().is_empty() {
        return Some(vec![]);
    }
    let ru = russian(&q);
    let (ol, lr, fl, saga) = std::thread::scope(|s| {
        // Open Library has no series.
        let saga =
            (!ru).then(|| s.spawn(|| sources::audio_series(&q.title, &q.author, &q.language)));
        let fl = ru.then(|| s.spawn(|| fantlab(&q)));
        let lr = ru.then(|| s.spawn(|| litres(&q)));
        let ol = s.spawn(|| {
            let mut list = open_library(&q)?;
            // An ISBN unknown to Open Library: try the title.
            if list.is_empty() && !q.isbn.is_empty() && !q.title.trim().is_empty() {
                let by_title = Query {
                    isbn: String::new(),
                    ..q.clone()
                };
                list = open_library(&by_title)?;
            }
            let descriptions: Vec<String> = std::thread::scope(|s| {
                let jobs: Vec<_> = list
                    .iter()
                    .take(3)
                    .map(|(_, key)| s.spawn(move || ol_work(key)))
                    .collect();
                jobs.into_iter()
                    .map(|j| j.join().unwrap_or_default())
                    .collect()
            });
            for ((f, _), d) in list.iter_mut().zip(descriptions) {
                f.meta.description = d
            }
            Some(list.into_iter().map(|(f, _)| f).collect::<Vec<_>>())
        });
        (
            ol.join().ok().flatten(),
            lr.and_then(|h| h.join().ok().flatten()),
            fl.and_then(|h| h.join().ok().flatten()),
            saga.and_then(|h| h.join().ok().flatten()),
        )
    });
    if ol.is_none() && lr.is_none() && fl.is_none() && saga.is_none() {
        return None;
    }
    let [ol, lr, fl] = [ol, lr, fl].map(|x| x.unwrap_or_default());
    let mut out: Vec<Found> = vec![];
    let all = if ru { [lr, fl, ol] } else { [ol, lr, fl] };
    for f in all.into_iter().flatten() {
        if !out.iter().any(|x| same(x, &f)) {
            out.push(f)
        }
    }
    if let Some(saga) = saga {
        add_series(&mut out, &q, saga)
    }
    Some(out)
}
// Puts the series from Audible into the results that are this very book, or
// into a result of its own when there are none.
fn add_series(out: &mut Vec<Found>, q: &Query, (series, series_index): (String, String)) {
    let surname = |s: &str| sources::plain(s.split_whitespace().last().unwrap_or(""));
    let mut put = false;
    for f in out.iter_mut() {
        let m = &mut f.meta;
        let same = sources::title_rank(&q.title, &m.title).is_some()
            && m.authors.iter().any(|a| surname(a) == surname(&q.author));
        if same && m.series.is_empty() {
            m.series = series.clone();
            m.series_index = series_index.clone();
            f.source = "Open Library + Audible";
        }
        put |= same;
    }
    if !put {
        out.insert(
            0,
            Found {
                source: "Audible",
                link: url(
                    "https://www.audible.com/search",
                    &[("title", &q.title), ("author_author", &q.author)],
                ),
                meta: Meta {
                    title: tidy(&q.title),
                    authors: vec![tidy(&q.author)],
                    series,
                    series_index,
                    ..Default::default()
                },
                cover: String::new(),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn series_joins_the_same_book() {
        let f = |title: &str, author: &str| Found {
            source: "Open Library",
            meta: Meta {
                title: title.into(),
                authors: vec![author.into()],
                ..Default::default()
            },
            ..Default::default()
        };
        let q = Query {
            title: "Edgedancer".into(),
            author: "Brandon Sanderson".into(),
            ..Default::default()
        };
        let saga = ("The Stormlight Archive".to_string(), "2.5".to_string());
        let mut l = vec![
            f("Edgedancer (eBook)", "Brandon Sanderson"),
            f("Oathbringer", "Brandon Sanderson"),
            f("Edgedancer", "Other Writer"),
        ];
        add_series(&mut l, &q, saga.clone());
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].source, "Open Library + Audible");
        assert_eq!(l[0].meta.series_index, "2.5");
        assert!(l[1].meta.series.is_empty() && l[2].meta.series.is_empty());
        let mut l = vec![];
        add_series(&mut l, &q, saga);
        assert_eq!(l[0].source, "Audible");
        assert_eq!(l[0].meta.series, "The Stormlight Archive");
    }
    #[test]
    fn dates_and_text() {
        assert_eq!(date("2014"), "2014");
        assert_eq!(date("March 4, 2014"), "2014-03-04");
        assert_eq!(date("Mar 2014"), "2014-03");
        assert_eq!(date("1940-01-01"), "1940");
        assert_eq!(date("2014-03-04T00:00:00"), "2014-03-04");
        assert_eq!(date("unknown"), "");
        assert_eq!(
            plain("<p>Один &laquo;два&raquo;&nbsp;три</p>\n<p>Четыре<br/>пять &amp; &#1096;</p>"),
            "Один «два» три\n\nЧетыре\nпять & ш"
        );
        assert_eq!(
            ol_description(
                &json!({"value": "Text with [a link](https://x.y) here.\r\n\r\nMore.\r\n\r\n----------\r\nAlso contained in: x"})
            ),
            "Text with a link here.\n\nMore."
        );
        assert_eq!(
            genres(vec![
                "Fiction".into(),
                "fiction".into(),
                "nyt:combined=2014".into(),
                "Wars -- Fiction".into(),
                "Fantasy".into()
            ]),
            ["Fiction", "Fantasy"]
        );
    }
    #[test]
    fn open_library_result() {
        let doc = json!({"author_name":["Brandon Sanderson"],"key":"/works/OL16813053W","title":"Words of Radiance",
            "subject":["Fiction","nyt:x","Magic"],
            "editions":{"docs":[{"key":"/books/OL25438720M","title":"Words of Radiance","language":["eng"],
                "publisher":["Tor Fantasy"],"publish_date":["March 4, 2014"],"isbn":["0765326361","9780765326362"]}]}});
        let f = ol_found(&doc).unwrap();
        assert_eq!(f.link, "https://openlibrary.org/books/OL25438720M");
        assert_eq!(f.cover, "");
        let mut with = doc.clone();
        with["cover_i"] = json!(14658334);
        assert_eq!(
            ol_found(&with).unwrap().cover,
            "https://covers.openlibrary.org/b/id/14658334-L.jpg?default=false"
        );
        assert_eq!(
            f.meta,
            Meta {
                title: "Words of Radiance".into(),
                authors: vec!["Brandon Sanderson".into()],
                language: "en".into(),
                publisher: "Tor Fantasy".into(),
                date: "2014-03-04".into(),
                isbn: "9780765326362".into(),
                subjects: vec!["Fiction".into(), "Magic".into()],
                ..Default::default()
            }
        );
    }
    #[test]
    fn litres_result() {
        let d = json!({"title":"Архив Буресвета. Книга 2. Слова сияния","url":"/book/x/slova-24830568/",
            "persons":[{"full_name":"Брендон Сандерсон","role":"author"},{"full_name":"Наталия Осояну","role":"translator"}],
            "series":[{"name":"Архив Буресвета","art_order":2},{"name":"Звезды новой фэнтези","art_order":7}],
            "isbn":"978-5-389-13562-8","publication_date":"2014-01-01","publisher":null,"language_code":"ru",
            "genres":[{"name":"боевое фэнтези"}],"html_annotation":"<p>Каладин&nbsp;жив.</p>",
            "cover_url":"/pub/c/cover/24830568.jpg"});
        let f = litres_found(&d).unwrap();
        assert_eq!(
            f.cover,
            "https://cdn.litres.ru/pub/c/cover_max1500/24830568.jpg"
        );
        assert!(cover_host(&url::Url::parse(&f.cover).unwrap()));
        assert!(!cover_host(
            &url::Url::parse("https://litres.ru.evil.com/x.jpg").unwrap()
        ));
        assert!(!cover_host(
            &url::Url::parse("http://cdn.litres.ru/x.jpg").unwrap()
        ));
        assert_eq!(f.link, "https://www.litres.ru/book/x/slova-24830568/");
        assert_eq!(
            f.meta,
            Meta {
                title: "Слова сияния".into(),
                authors: vec!["Брендон Сандерсон".into()],
                series: "Архив Буресвета".into(),
                series_index: "2".into(),
                language: "ru".into(),
                date: "2014".into(),
                isbn: "978-5-389-13562-8".into(),
                description: "Каладин жив.".into(),
                subjects: vec!["боевое фэнтези".into()],
                ..Default::default()
            }
        );
    }
    // The same sample as in web/catalog.test.mjs.
    #[test]
    fn fantlab_result() {
        let v: Value = serde_json::from_str(include_str!("../web/fantlab.sample.json")).unwrap();
        let q = Query {
            title: "Слова  сияния".into(),
            author: "Брэндон Сандерсон".into(),
            ..Default::default()
        };
        assert_eq!(fl_matches(&v["search"], &q), [370916]);
        let f = fl_found(&v["work"], &v["series"], &q).unwrap();
        assert_eq!(f.link, "https://fantlab.ru/work370916");
        let want = Meta {
            title: "Слова сияния".into(),
            authors: vec!["Брендон Сандерсон".into()],
            series: "Архив Буресвета".into(),
            series_index: "2".into(),
            language: "ru".into(),
            publisher: "Азбука".into(),
            date: "2017".into(),
            isbn: "9785389135628".into(),
            description: "Каладин [жив].\n\nШаллан едет.".into(),
            subjects: vec!["Фэнтези".into(), "Эпическое фэнтези".into()],
        };
        assert_eq!(f.meta, want);
        // Another ISBN: the edition is unknown, so nothing of it is taken.
        let other = Query {
            isbn: "978-5-389-09942-5".into(),
            ..q
        };
        let f = fl_found(&v["work"], &v["series"], &other).unwrap();
        assert_eq!((f.meta.isbn, f.meta.date), (String::new(), String::new()));
    }
    #[test]
    #[ignore = "live public catalog"]
    fn live_fantlab() {
        for (title, author, series, n) in [
            ("Путь королей", "Брендон Сандерсон", "Архив Буресвета", "1"),
            ("Давший клятву", "Брендон Сандерсон", "Архив Буресвета", "3"),
            ("Сто лет одиночества", "Габриэль Гарсиа Маркес", "", ""),
        ] {
            let l = fantlab(&Query {
                title: title.into(),
                author: author.into(),
                ..Default::default()
            })
            .unwrap();
            eprintln!("{l:#?}");
            assert_eq!(
                (l[0].meta.series.as_str(), l[0].meta.series_index.as_str()),
                (series, n)
            );
            assert!(!l[0].meta.description.is_empty());
        }
    }
    #[test]
    #[ignore]
    fn live() {
        let q = Query {
            title: "Words of Radiance".into(),
            author: "Brandon Sanderson".into(),
            isbn: "978-0-7653-2636-2".into(),
            language: "en".into(),
        };
        let found = search(&q).unwrap();
        assert!(found.iter().any(|f| f.meta.title == "Words of Radiance"));
        let f = found.iter().find(|f| !f.cover.is_empty()).unwrap();
        assert!(cover(&f.cover).is_some());
        eprintln!("{found:#?}");
        let ru = Query {
            isbn: "978-5-389-13562-8".into(),
            title: "Слова сияния".into(),
            ..Default::default()
        };
        let found = search(&ru).unwrap();
        assert_eq!(found[0].source, "ЛитРес");
        let picture = cover(&found[0].cover).unwrap();
        assert!(image::load_from_memory(&picture).unwrap().height() >= 1000);
        assert_eq!(found[0].meta.series, "Архив Буресвета");
        eprintln!("{:#?}", &found[0]);
    }
}
