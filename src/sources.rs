// Metadata sources outside ChatGPT. detect, align and the Audible helpers
// mirror web/sources.js; the catalog searches run only on the desktop because
// those services do not allow browser requests.
use serde_json::{json, Value};

fn names(s: &str) -> Option<&'static str> {
    Some(match s {
        "eng" | "english" | "английский" => "en",
        "rus" | "russian" | "русский" => "ru",
        "ukr" | "ukrainian" | "українська" | "украинский" => "uk",
        "ger" | "deu" | "german" | "deutsch" => "de",
        "fre" | "fra" | "french" | "français" => "fr",
        "spa" | "spanish" | "español" => "es",
        "ita" | "italian" | "italiano" => "it",
        "jpn" | "japanese" => "ja",
        "por" | "portuguese" => "pt",
        "pol" | "polish" => "pl",
        _ => return None,
    })
}

// Language of the book: a tag code wins, otherwise the script of the title
// and author. Returns a two-letter code or "" when unknown.
pub fn detect(tag: &str, title: &str, author: &str) -> String {
    let code = tag.trim().to_lowercase();
    let code = code.split(['-', '_']).next().unwrap_or("");
    if code.len() == 2 && code.bytes().all(|b| b.is_ascii_lowercase()) {
        return code.into();
    }
    if let Some(c) = names(code) {
        return c.into();
    }
    let text = format!("{title} {author}");
    let count = |f: fn(char) -> bool| text.chars().filter(|&c| f(c)).count();
    let cyrillic = count(|c| ('\u{400}'..='\u{4ff}').contains(&c));
    let latin = count(|c| c.is_ascii_alphabetic());
    let has = |set: &str| text.to_lowercase().chars().any(|c| set.contains(c));
    if cyrillic > latin {
        return if has("іїєґ") { "uk" } else { "ru" }.into();
    }
    if count(|c| ('\u{3040}'..='\u{30ff}').contains(&c)) > 0 {
        return "ja".into();
    }
    if count(|c| ('\u{ac00}'..='\u{d7af}').contains(&c)) > 0 {
        return "ko".into();
    }
    if count(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) > 0 {
        return "zh".into();
    }
    if latin == 0 {
        return String::new();
    }
    if has("äöüß") {
        "de"
    } else if has("ñ¿¡") {
        "es"
    } else if has("çœæèêëîïôûù") {
        "fr"
    } else {
        "en"
    }
    .into()
}

pub fn region(language: &str) -> &'static str {
    match language {
        "de" => "de",
        "fr" => "fr",
        "es" => "es",
        "it" => "it",
        "ja" => "jp",
        _ => "us",
    }
}
pub fn valid_asin(s: &str) -> bool {
    s.len() == 10
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}
pub fn chapters_url(asin: &str, region: &str) -> String {
    let q = if region == "us" {
        String::new()
    } else {
        format!("?region={region}")
    };
    format!("https://api.audnex.us/books/{asin}/chapters{q}")
}
pub fn clean(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|&e| e <= 10);
        let decoded = end.and_then(|e| {
            let name = &rest[1..e];
            let ch = if let Some(h) = name.strip_prefix("#x").or(name.strip_prefix("#X")) {
                u32::from_str_radix(h, 16).ok().and_then(char::from_u32)
            } else if let Some(d) = name.strip_prefix('#') {
                d.parse().ok().and_then(char::from_u32)
            } else {
                match name.to_ascii_lowercase().as_str() {
                    "amp" => Some('&'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    "lt" | "gt" => Some('\0'),
                    _ => None,
                }
            };
            ch.map(|c| (c, e))
        });
        match decoded {
            Some((c, e)) => {
                if c != '\0' {
                    out.push(c)
                }
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    let out: String = out
        .chars()
        .filter(|&c| {
            !(c.is_control()
                || matches!(c, '<' | '>' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        })
        .collect();
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut units = 0;
    out.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= 250
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub seconds: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Aligned {
    pub title: String,
    pub seconds: f64,
    pub timed: bool,
    pub first: usize,
    pub last: usize,
    // Every real chapter of the group; `title` is only the longest one.
    pub all: Vec<String>,
}
pub fn tolerance(t: f64) -> f64 {
    (t * 0.01).max(3.)
}
fn loose(t: f64) -> f64 {
    (t * 0.05).max(10.)
}
fn credits(title: &str) -> bool {
    let t = title.to_lowercase();
    ["credits", "disclaimer", "copyright", "титры"]
        .iter()
        .any(|w| t.contains(w))
}
// One consecutive group of chapters per track, matched by duration. Credits
// and part headings merge into a neighbour and the longest chapter names the
// track. Same rules as alignChapters in web/sources.js.
pub fn align(tracks: &[f64], chapters: &[Chapter]) -> Option<Vec<Aligned>> {
    const GROUP: usize = 8;
    const PENALTY: f64 = 1e6;
    let (n, m) = (tracks.len(), chapters.len());
    if n == 0 || m < n || m > 2000 || n > 2000 {
        return None;
    }
    let mut sums = vec![0.];
    for c in chapters {
        sums.push(sums.last().unwrap() + c.seconds);
    }
    let mut cost = vec![vec![f64::INFINITY; m + 1]; n + 1];
    let mut from = vec![vec![0usize; m + 1]; n + 1];
    cost[0][0] = 0.;
    for i in 1..=n {
        for j in i..=m - (n - i) {
            for k in 1..=GROUP.min(j + 1 - i) {
                let prev = cost[i - 1][j - k];
                if prev.is_infinite() {
                    continue;
                }
                let t = tracks[i - 1];
                let d = (sums[j] - sums[j - k] - t).abs();
                if d > loose(t) {
                    continue;
                }
                let c = prev + d + if d > tolerance(t) { PENALTY } else { 0. };
                if c < cost[i][j] {
                    cost[i][j] = c;
                    from[i][j] = j - k;
                }
            }
        }
    }
    if cost[n][m].is_infinite() {
        return None;
    }
    let mut out = vec![];
    let mut j = m;
    for i in (1..=n).rev() {
        let start = from[i][j];
        let group = &chapters[start..j];
        let main = group
            .iter()
            .fold(&group[0], |a, b| if b.seconds > a.seconds { b } else { a });
        let seconds = sums[j] - sums[start];
        out.push(Aligned {
            title: main.title.clone(),
            seconds,
            timed: (seconds - tracks[i - 1]).abs() <= tolerance(tracks[i - 1]),
            first: start + 1,
            last: j,
            all: group
                .iter()
                .filter(|c| std::ptr::eq(*c, main) || (c.seconds >= 60. && !credits(&c.title)))
                .map(|c| c.title.clone())
                .collect(),
        });
        j = start;
    }
    out.reverse();
    let untimed = out.iter().filter(|a| !a.timed).count();
    (untimed <= (n / 10).max(1)).then_some(out)
}

// Chapter suggestions for one request, in the reply format.
pub fn aligned_changes(
    request: &Value,
    aligned: &[Aligned],
    source: &str,
    describe: impl Fn(&Aligned) -> String,
) -> Vec<Value> {
    request["chapters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let p = c["position"].as_u64()? as usize;
            let a = aligned.get(p.checked_sub(1)?)?;
            let place = describe(a);
            Some(if a.timed {
                json!({"id":c["id"],"position":p,"value":a.title,"duration":a.seconds.round() as u64,
                    "source":source,"reason":format!("{place}.")})
            } else {
                let own = c["seconds"].as_f64().unwrap_or(a.seconds);
                json!({"id":c["id"],"position":p,"value":a.title,"source":source,"basis":"order",
                    "reason":format!("{place}. Its duration differs by {} s, so the order is the only evidence.",
                        (a.seconds - own).abs().round())})
            })
        })
        .collect()
}
fn span(a: &Aligned, one: &str, many: &str) -> String {
    if a.first == a.last {
        format!(", {one} {}", a.first)
    } else {
        format!(", {many} {}–{} merged by duration", a.first, a.last)
    }
}
pub fn changes(request: &Value, aligned: &[Aligned], asin: &str, region: &str) -> Vec<Value> {
    aligned_changes(request, aligned, &chapters_url(asin, region), |a| {
        format!(
            "Audible chapter list for ASIN {asin}{}",
            span(a, "chapter", "chapters")
        )
    })
}

fn get(url: &str) -> Option<Value> {
    let (data, _) = crate::covers::request(url, 4 << 20)?;
    serde_json::from_slice(&data).ok()
}
fn search_url(base: &str, params: &[(&str, &str)]) -> String {
    let mut u = url::Url::parse(base).unwrap();
    u.query_pairs_mut().extend_pairs(params);
    u.into()
}

pub fn audible_chapters(asin: &str, region: &str) -> Option<Vec<Chapter>> {
    if !valid_asin(asin) {
        return None;
    }
    let data = get(&chapters_url(asin, region))?;
    let list: Vec<Chapter> = data["chapters"]
        .as_array()?
        .iter()
        .filter_map(|c| {
            Some(Chapter {
                title: clean(c["title"].as_str()?),
                seconds: c["lengthMs"].as_f64()? / 1000.,
            })
        })
        .filter(|c| !c.title.is_empty() && c.seconds > 0.)
        .collect();
    (!list.is_empty()).then_some(list)
}

fn audible_host(region: &str) -> &'static str {
    match region {
        "uk" => "api.audible.co.uk",
        "de" => "api.audible.de",
        "fr" => "api.audible.fr",
        "es" => "api.audible.es",
        "it" => "api.audible.it",
        "jp" => "api.audible.co.jp",
        "ca" => "api.audible.ca",
        "au" => "api.audible.com.au",
        _ => "api.audible.com",
    }
}
/// Lower-case words only, for comparing names.
pub fn plain(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
/// Audiobooks by this author in the book's language, with the store's region.
fn audiobooks(title: &str, author: &str, language: &str) -> Option<(&'static str, Vec<Value>)> {
    let lang = detect(language, title, author);
    let name = match lang.as_str() {
        "en" => "english",
        "de" => "german",
        "fr" => "french",
        "es" => "spanish",
        "it" => "italian",
        _ => return None,
    };
    if title.trim().is_empty() || author.trim().is_empty() {
        return None;
    }
    let region = region(&lang);
    let url = search_url(
        &format!("https://{}/1.0/catalog/products", audible_host(region)),
        &[
            ("title", title),
            ("author", author),
            ("num_results", "10"),
            ("products_sort_by", "Relevance"),
            (
                "response_groups",
                "product_attrs,contributors,product_desc,series",
            ),
        ],
    );
    let surname = plain(author.split_whitespace().last().unwrap_or(""));
    let mut data = get(&url)?;
    let mut list = std::mem::take(data["products"].as_array_mut()?);
    list.retain(|p| {
        p["language"].as_str() == Some(name)
            && p["authors"].as_array().is_some_and(|a| {
                a.iter()
                    .any(|x| plain(x["name"].as_str().unwrap_or("")).ends_with(&surname))
            })
    });
    Some((region, list))
}
/// Chapter lists of the audiobook editions of a book, best match first. Only
/// for languages with an Audible store.
pub fn audio_titles(title: &str, author: &str, language: &str) -> Vec<Vec<String>> {
    let Some((region, list)) = audiobooks(title, author, language) else {
        return vec![];
    };
    // "Mistborn: The Final Empire" and "Mistborn" name the same book.
    let main = |s: &str| plain(s.split([':', '(']).next().unwrap_or(s));
    list.iter()
        .filter(|p| {
            let t = p["title"].as_str().unwrap_or("");
            plain(t) == plain(title) || main(t) == main(title)
        })
        .filter_map(|p| p["asin"].as_str())
        .take(3)
        .filter_map(|asin| audible_chapters(asin, region))
        .map(|l| l.into_iter().map(|c| c.title).collect())
        .collect()
}
/// How well a catalog title names the book: 0 is the same title, 1 the part
/// after a colon ("Mistborn: The Final Empire"), 2 the part before it.
pub fn title_rank(book: &str, found: &str) -> Option<u8> {
    let bare = |s: &str| {
        let cut = s.split('(').next().unwrap_or(s);
        plain(if plain(cut).is_empty() { s } else { cut })
    };
    let f = bare(found);
    if f.is_empty() {
        return None;
    }
    if f == bare(book) {
        return Some(0);
    }
    let (before, after) = book.split_once(':')?;
    if f == bare(after) {
        Some(1)
    } else {
        (f == bare(before)).then_some(2)
    }
}
/// The series and number most editions agree on. A book can be in several
/// series; one that numbers it wins over one that does not.
fn series_of(title: &str, list: &[Value]) -> Option<(String, String)> {
    let ranked: Vec<(u8, &Value)> = list
        .iter()
        .filter_map(|p| Some((title_rank(title, p["title"].as_str()?)?, p)))
        .collect();
    let best = ranked.iter().map(|x| x.0).min()?;
    let mut all: Vec<(String, String, usize)> = vec![];
    for (_, p) in ranked.iter().filter(|x| x.0 == best) {
        for s in p["series"].as_array().into_iter().flatten() {
            // "Harry Potter (Narrated by Stephen Fry)"
            let name = clean(s["title"].as_str().unwrap_or(""));
            let name = name.split(" (").next().unwrap_or("").trim().to_string();
            // "1-3" is a set of books, not a number.
            let n = s["sequence"].as_str().unwrap_or("").trim();
            let number = n.starts_with(|c: char| c.is_ascii_digit()) && n.parse::<f64>().is_ok();
            let n = if number { n } else { "" };
            if name.is_empty() {
                continue;
            }
            match all.iter_mut().find(|x| x.0 == name && x.1 == n) {
                Some(x) => x.2 += 1,
                None => all.push((name, n.into(), 1)),
            }
        }
    }
    let top = all.iter().filter(|x| !x.1.is_empty()).map(|x| x.2).max();
    let pick = match top {
        Some(top) => all.iter().find(|x| !x.1.is_empty() && x.2 == top),
        None => all.first().filter(|_| all.len() == 1),
    };
    pick.map(|x| (x.0.clone(), x.1.clone()))
}
/// The series of a book and its number there, from Audible.
pub fn audio_series(title: &str, author: &str, language: &str) -> Option<(String, String)> {
    series_of(title, &audiobooks(title, author, language)?.1)
}
// Whether a catalog title can be this book. Audible fills its answer with
// other books, and one of them often lasts as long.
fn related(book: &str, found: &str) -> bool {
    const COMMON: &[&str] = &[
        "book",
        "books",
        "part",
        "volume",
        "series",
        "audiobook",
        "unabridged",
        "edition",
        "with",
        "from",
        "that",
        "this",
        "книга",
        "часть",
        "цикл",
        "серия",
        "аудиокнига",
    ];
    let words = |s: &str| -> Vec<String> {
        plain(s)
            .split_whitespace()
            .filter(|w| w.chars().count() > 3 && !COMMON.contains(w))
            .map(str::to_string)
            .collect()
    };
    let known = words(found);
    crate::litres::same_title(book, found)
        || crate::litres::same_title(found, book)
        || words(book).iter().any(|w| known.contains(w))
}
// The catalog edition whose runtime matches the book, searched by title and
// author. Runtime is rounded to minutes, so allow 1% or two minutes.
pub fn find_asin(title: &str, author: &str, seconds: f64, region: &str) -> Option<String> {
    let url = search_url(
        &format!("https://{}/1.0/catalog/products", audible_host(region)),
        &[
            ("keywords", &format!("{title} {author}")),
            ("num_results", "20"),
            ("products_sort_by", "Relevance"),
            ("response_groups", "product_attrs,product_desc,contributors"),
        ],
    );
    let data = get(&url)?;
    let minutes = seconds / 60.;
    data["products"]
        .as_array()?
        .iter()
        .filter(|p| p["title"].as_str().is_none_or(|t| related(title, t)))
        .filter_map(|p| Some((p["asin"].as_str()?, p["runtime_length_min"].as_f64()?)))
        .filter(|(asin, _)| valid_asin(asin))
        .map(|(asin, m)| (asin, (m - minutes).abs()))
        .filter(|(_, d)| *d <= (minutes * 0.01).max(2.))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(asin, _)| asin.to_string())
}

pub struct Fields {
    pub title: String,
    pub author: String,
    pub narrator: String,
    pub publisher: String,
    pub year: String,
    pub runtime: f64,
    // The rest is for the MCP server.
    pub details: crate::media::Details,
    pub cover: String,
}
pub fn product_url(asin: &str, region: &str) -> String {
    let store = match region {
        "uk" => "co.uk",
        "de" => "de",
        "fr" => "fr",
        "es" => "es",
        "it" => "it",
        "jp" => "co.jp",
        "ca" => "ca",
        "au" => "com.au",
        _ => "com",
    };
    format!("https://www.audible.{store}/pd/{asin}")
}
// "The Goblet of Fire (Narrated by Stephen Fry)": the narrator has a field.
fn bare_title(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let cut = ["(narrated by ", "(unabridged", "[unabridged"]
        .iter()
        .filter_map(|w| lower.find(w))
        .min()
        .filter(|&i| i > 0 && s.trim_end().ends_with([')', ']']));
    cut.map_or(s, |i| &s[..i]).trim().to_string()
}
pub fn audible_book(asin: &str, region: &str) -> Option<Fields> {
    if !valid_asin(asin) {
        return None;
    }
    let q = if region == "us" {
        String::new()
    } else {
        format!("?region={region}")
    };
    let d = get(&format!("https://api.audnex.us/books/{asin}{q}"))?;
    let names = |k: &str| {
        d[k].as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x["name"].as_str().map(clean))
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    };
    Some(Fields {
        title: bare_title(&clean(d["title"].as_str()?)),
        author: names("authors"),
        narrator: names("narrators"),
        publisher: clean(d["publisherName"].as_str().unwrap_or("")),
        year: d["releaseDate"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(4)
            .collect(),
        runtime: d["runtimeLengthMin"].as_f64().unwrap_or(0.),
        cover: d["image"].as_str().unwrap_or("").into(),
        details: crate::media::Details {
            series: clean(d["seriesPrimary"]["name"].as_str().unwrap_or("")),
            series_index: clean(d["seriesPrimary"]["position"].as_str().unwrap_or("")),
            language: match d["language"].as_str().unwrap_or("") {
                "english" => "en",
                "german" => "de",
                "french" => "fr",
                "spanish" => "es",
                "italian" => "it",
                "russian" => "ru",
                "japanese" => "ja",
                _ => "",
            }
            .into(),
            publisher: clean(d["publisherName"].as_str().unwrap_or("")),
            date: d["releaseDate"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(10)
                .collect(),
            isbn: crate::epub::isbn(d["isbn"].as_str().unwrap_or("")).unwrap_or_default(),
            asin: asin.into(),
            copyright: String::new(),
            description: crate::catalog::plain(d["summary"].as_str().unwrap_or("")),
        },
    })
}
// Runtime rounded to minutes within 1.5% or two minutes of the book.
pub fn same_runtime(minutes: f64, seconds: f64) -> bool {
    minutes == 0. || (minutes - seconds / 60.).abs() <= (seconds / 60. * 0.015).max(2.)
}
fn hours(seconds: f64) -> String {
    let m = (seconds / 60.).round() as u64;
    format!("{} h {} min", m / 60, m % 60)
}
pub fn fields(a: &Audible, total: f64) -> Vec<Value> {
    let Some(b) = &a.book else { return vec![] };
    let mut reason = format!("Audible edition {}", a.asin);
    for x in [&b.publisher, &b.year] {
        if !x.is_empty() {
            reason += &format!(", {x}");
        }
    }
    if b.runtime > 0. {
        reason += &format!(", {} (this book {})", hours(b.runtime * 60.), hours(total));
    }
    reason.push('.');
    let source = product_url(&a.asin, a.region);
    [
        ("title", &b.title),
        ("author", &b.author),
        ("narrator", &b.narrator),
    ]
    .into_iter()
    .filter(|(_, v)| !v.is_empty())
    .map(|(id, v)| json!({"id":id,"value":v,"reason":reason,"source":source}))
    .collect()
}

pub struct Audible {
    pub asin: String,
    pub region: &'static str,
    pub aligned: Option<Vec<Aligned>>,
    pub book: Option<Fields>,
}
pub struct Release {
    pub id: String,
    pub title: String,
    pub date: String,
    pub aligned: Vec<Aligned>,
}
pub struct Direct {
    pub audible: Option<Audible>,
    pub release: Option<Release>,
    pub messages: Vec<String>,
    // MusicBrainz did not answer, so "not found" is not final.
    pub busy: bool,
}
pub(crate) fn generic(s: &str) -> bool {
    let s = s.trim().to_lowercase();
    let words = [
        "track",
        "трек",
        "part",
        "часть",
        "chapter",
        "глава",
        "cd",
        "disc",
        "диск",
        "файл",
        "file",
    ];
    let rest = words
        .iter()
        .find_map(|w| s.strip_prefix(w))
        .unwrap_or(&s)
        .trim();
    let rest = rest
        .split_once(" of ")
        .or_else(|| rest.split_once(" из "))
        .map_or(rest, |(a, _)| a.trim());
    !rest.is_empty()
        && (rest.bytes().all(|b| b.is_ascii_digit()) || rest.chars().all(|c| "ivxlc".contains(c)))
}
// What MusicBrainz gave: a matching release, a match with only numbered
// titles, or no answer at all (the service is often busy).
#[derive(Default)]
pub struct Musicbrainz {
    pub release: Option<Release>,
    pub numbered: bool,
    pub unavailable: bool,
}
// MusicBrainz audiobook releases with track titles and durations. One request
// per second, as the service asks.
pub fn musicbrainz(title: &str, tracks: &[f64]) -> Musicbrainz {
    let mut out = Musicbrainz::default();
    if title.trim().is_empty() {
        return out;
    }
    let base = "https://musicbrainz.org/ws/2/release";
    let query = format!(
        "release:\"{}\" AND secondarytype:audiobook",
        title.replace(['"', '\\'], " ")
    );
    let url = search_url(base, &[("query", &query), ("fmt", "json"), ("limit", "10")]);
    // MusicBrainz often answers "busy" (503) for a while: retry with backoff.
    let retry = |url: &str| {
        (0..5u64).find_map(|attempt| {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(1500 * attempt));
            }
            get(url)
        })
    };
    let Some(found) = retry(&url).filter(|d| d["releases"].is_array()) else {
        out.unavailable = true;
        return out;
    };
    let (mut tried, mut answered) = (0, 0);
    for r in found["releases"].as_array().into_iter().flatten().take(10) {
        let count = r["track-count"].as_u64().unwrap_or(0) as usize;
        let Some(id) = r["id"].as_str() else { continue };
        if count < tracks.len() || count > tracks.len() * 8 {
            continue;
        }
        std::thread::sleep(std::time::Duration::from_millis(1100));
        tried += 1;
        let Some(d) = retry(&format!("{base}/{id}?inc=recordings&fmt=json")) else {
            continue;
        };
        answered += 1;
        let list: Vec<Chapter> = d["media"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|m| m["tracks"].as_array().cloned().unwrap_or_default())
            .map(|t| Chapter {
                title: clean(t["title"].as_str().unwrap_or("")),
                seconds: t["length"].as_f64().unwrap_or(0.) / 1000.,
            })
            .collect();
        if list.is_empty() || list.iter().any(|t| t.seconds <= 0.) {
            continue;
        }
        let Some(aligned) = align(tracks, &list) else {
            continue;
        };
        if aligned.iter().all(|a| generic(&a.title)) {
            out.numbered = true;
            continue;
        }
        out.release = Some(Release {
            id: id.into(),
            title: clean(d["title"].as_str().unwrap_or("")),
            date: d["date"].as_str().unwrap_or("").into(),
            aligned,
        });
        out.numbered = false;
        return out;
    }
    out.unavailable = answered < tried;
    out
}
pub fn release_url(id: &str) -> String {
    format!("https://musicbrainz.org/release/{id}")
}

// Search without ChatGPT: the Audible edition (known ASIN or the catalog
// edition with the same runtime), then a MusicBrainz release.
pub fn direct(
    asin: Option<&str>,
    language: &str,
    title: &str,
    author: &str,
    tracks: &[f64],
) -> Direct {
    direct_with(asin, language, title, author, tracks, true)
}
/// The same; MusicBrainz can be left out when it does not answer.
pub fn direct_with(
    asin: Option<&str>,
    language: &str,
    title: &str,
    author: &str,
    tracks: &[f64],
    brainz: bool,
) -> Direct {
    let first = region(language);
    let regions: Vec<&'static str> = if first == "us" {
        vec!["us", "uk", "ca", "au"]
    } else {
        vec![first]
    };
    let total: f64 = tracks.iter().sum();
    let mut out = Direct {
        audible: None,
        release: None,
        messages: vec![],
        busy: false,
    };
    for &r in &regions {
        let code = match asin {
            Some(a) => a.to_string(),
            None => match find_asin(title, author, total, r) {
                Some(a) => a,
                None => continue,
            },
        };
        let book = audible_book(&code, r);
        if let Some(b) = &book {
            if !same_runtime(b.runtime, total) {
                out.messages.push(crate::trf!(
                    "Издание Audible {} длится {}, а эта книга — {}. Это другое издание, оно не использовано.",
                    "Audible edition {} lasts {}, this book {}. It is a different edition, so it was not used.",
                    code,
                    hours(b.runtime * 60.),
                    hours(total)
                ));
                break;
            }
        }
        let list = audible_chapters(&code, r);
        if book.is_none() && list.is_none() {
            continue;
        }
        let chapters = list.as_ref().map_or(0, Vec::len);
        let aligned = list.and_then(|l| align(tracks, &l));
        if aligned.is_none() && chapters > 0 {
            out.messages.push(crate::trf!(
                "У Audible глав — {}. Их длительности не сходятся с {} дорожками, взяты только поля книги.",
                "Audible lists {} chapters. Their durations do not fit the {} tracks, so only book fields are used.",
                chapters,
                tracks.len()
            ));
        }
        out.audible = Some(Audible {
            asin: code,
            region: r,
            aligned,
            book,
        });
        break;
    }
    if out.audible.as_ref().is_none_or(|a| a.aligned.is_none()) {
        let name = out
            .audible
            .as_ref()
            .and_then(|a| a.book.as_ref())
            .map_or(title, |b| b.title.as_str())
            .to_string();
        let mb = if brainz {
            musicbrainz(&name, tracks)
        } else {
            Musicbrainz {
                unavailable: true,
                ..Default::default()
            }
        };
        if mb.numbered {
            out.messages.push(crate::tr!(
                "Издание MusicBrainz совпадает по длительностям дорожек, но названия там только номера.",
                "A MusicBrainz release matches the track durations but has only numbered titles."
            ).into());
        }
        out.busy = mb.unavailable && mb.release.is_none();
        out.release = mb.release;
    }
    out
}

// LitRes lists the files of an audiobook with exact durations but without
// chapter titles. A matching file list confirms the edition.
pub fn litres(title: &str, author: &str, tracks: &[f64]) -> String {
    let url = search_url(
        "https://api.litres.ru/foundation/api/search",
        &[
            ("q", &format!("{title} {author}")),
            ("types", "audiobook"),
            ("limit", "10"),
        ],
    );
    let Some(found) = get(&url) else {
        return crate::tr!("ЛитРес не ответил.", "LitRes did not respond.").into();
    };
    let mut nearest: Option<(String, String, usize)> = None;
    for item in found["payload"]["data"]
        .as_array()
        .into_iter()
        .flatten()
        .take(6)
    {
        let art = &item["instance"];
        let (Some(id), Some(name), Some(path)) = (
            art["id"].as_u64(),
            art["title"].as_str(),
            art["url"].as_str(),
        ) else {
            continue;
        };
        let link = format!("https://www.litres.ru{path}");
        let Some(files) = get(&format!(
            "https://api.litres.ru/foundation/api/arts/{id}/files/grouped"
        )) else {
            continue;
        };
        let groups = files["payload"]["data"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for g in groups
            .iter()
            .filter(|g| g["file_type"].as_str().is_some_and(|t| t.contains("mp3")))
        {
            let seconds: Vec<f64> = g["files"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|f| f["is_additional"] != json!(true))
                .filter_map(|f| f["seconds"].as_f64())
                .collect();
            if seconds.len() == tracks.len()
                && seconds
                    .iter()
                    .zip(tracks)
                    .all(|(a, b)| (a - b).abs() <= tolerance(*b))
            {
                return crate::trf!(
                    "Издание ЛитРес совпадает по всем {} файлам: «{}» {}. Названия глав ЛитРес не публикует — берите их из оглавления.",
                    "The LitRes edition matches all {} files: “{}” {}. LitRes does not publish chapter titles, take them from the table of contents.",
                    seconds.len(),
                    name,
                    link
                );
            }
            if nearest.is_none() && !seconds.is_empty() {
                nearest = Some((name.into(), link.clone(), seconds.len()));
            }
        }
    }
    match nearest {
        Some((name, link, n)) => crate::trf!(
            "Точного совпадения на ЛитРес нет. Ближайшее издание «{}» состоит из {} файлов, у вас дорожек — {}. {}",
            "No exact LitRes match. The nearest edition “{}” has {} files, this book has {} tracks. {}",
            name,
            n,
            tracks.len(),
            link
        ),
        None => crate::tr!("На ЛитРес это издание не найдено.", "This edition was not found on LitRes.").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Live services. BOOKSPLICE_TRACKS names a JSON request with chapter seconds.
    #[test]
    #[ignore]
    fn live_sources() {
        let q: Value = serde_json::from_str(
            &std::fs::read_to_string(std::env::var("BOOKSPLICE_TRACKS").unwrap()).unwrap(),
        )
        .unwrap();
        let tracks: Vec<f64> = q["chapters"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["seconds"].as_f64().unwrap())
            .collect();
        let d = direct(
            None,
            "en",
            "Words of Radiance",
            "Brandon Sanderson",
            &tracks,
        );
        let a = d.audible.unwrap();
        let aligned = a.aligned.clone().unwrap();
        println!(
            "asin {} region {} untimed {}",
            a.asin,
            a.region,
            aligned.iter().filter(|x| !x.timed).count()
        );
        let f = fields(&a, tracks.iter().sum());
        println!("{}", f[2]);
        assert_eq!(f[2]["value"], "Michael Kramer, Kate Reading");
        assert_eq!(aligned[93].title, "79. Toward the Center");
        assert!(generic("Часть 12") && generic("Track 3 of 40") && !generic("Prologue"));
        let files = get("https://api.litres.ru/foundation/api/arts/282202/files/grouped").unwrap();
        let secs: Vec<f64> = files["payload"]["data"][0]["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["is_additional"] != json!(true))
            .filter_map(|f| f["seconds"].as_f64())
            .collect();
        let text = litres("Мастер и Маргарита", "Михаил Булгаков", &secs);
        println!("{text}");
        assert!(text.contains("282202"));
        println!(
            "{}",
            litres("Мастер и Маргарита", "Михаил Булгаков", &secs[1..])
        );
    }
    #[test]
    #[ignore = "live public catalogs"]
    fn live_audio_titles() {
        let l = audio_titles("The Name of the Wind", "Patrick Rothfuss", "en");
        assert!(
            l.iter().flatten().any(|t| t.contains("A Place for Demons")),
            "{l:?}"
        );
        assert!(!audio_titles("Edgedancer", "Brandon Sanderson", "en").is_empty());
        assert!(audio_titles("Тёмный лес", "Лю Цысинь", "ru").is_empty());
    }
    #[test]
    fn series_from_audiobooks() {
        let p = |t: &str, s: &[(&str, &str)]| {
            json!({"title": t, "series": s.iter()
                .map(|(t, n)| json!({"title": t, "sequence": n})).collect::<Vec<_>>()})
        };
        let is = |t: &str, l: &[Value], want: Option<(&str, &str)>| {
            assert_eq!(
                series_of(t, l),
                want.map(|(a, b)| (a.to_string(), b.to_string())),
                "{t}"
            )
        };
        let saga = "The Stormlight Archive";
        is(
            "Edgedancer",
            &[p("Edgedancer", &[(saga, "2.5")])],
            Some((saga, "2.5")),
        );
        let kings = [p("The Way of Kings", &[("The Cosmere", ""), (saga, "1")])];
        is("The Way of Kings", &kings, Some((saga, "1")));
        is(
            "The Way of Kings: Book One of the Archive",
            &kings,
            Some((saga, "1")),
        );
        let dune = [
            p("Dune Messiah", &[("Dune", "2")]),
            p("Dune", &[("The Dune Sequence", "12"), ("Dune", "1")]),
            p("Dune", &[("Dune", "1")]),
            p("Dune: The Machine Crusade", &[("Legends of Dune", "2")]),
        ];
        is("Dune", &dune, Some(("Dune", "1")));
        is(
            "Dune: The Machine Crusade",
            &dune,
            Some(("Legends of Dune", "2")),
        );
        is("Children of Dune", &dune, None);
        let potter = [p("Potter", &[("Harry Potter (Narrated by X)", "1")])];
        is("Potter", &potter, Some(("Harry Potter", "1")));
        is("Set", &[p("Set", &[("Saga", "1-3")])], Some(("Saga", "")));
        is("Two", &[p("Two", &[("A", ""), ("B", "")])], None);
        is("Alone", &[p("Alone", &[])], None);
    }
    #[test]
    #[ignore = "live public catalogs"]
    fn live_audio_series() {
        for (t, a, s, n) in [
            (
                "Edgedancer",
                "Brandon Sanderson",
                "The Stormlight Archive",
                "2.5",
            ),
            ("Leviathan Wakes", "James S. A. Corey", "The Expanse", "1"),
            ("Dune", "Frank Herbert", "Dune", "1"),
        ] {
            assert_eq!(audio_series(t, a, "en"), Some((s.into(), n.into())), "{t}");
        }
        assert_eq!(audio_series("Project Hail Mary", "Andy Weir", "en"), None);
    }
    #[test]
    fn language_and_titles() {
        assert_eq!(detect("rus", "Words", "Author"), "ru");
        assert_eq!(detect("en-US", "Мастер и Маргарита", ""), "en");
        assert_eq!(detect("Russian", "", ""), "ru");
        assert_eq!(detect("", "Мастер и Маргарита", "Михаил Булгаков"), "ru");
        assert_eq!(detect("", "Кобзар", "Тарас Шевченко, її"), "uk");
        assert_eq!(detect("", "Words of Radiance", "Brandon Sanderson"), "en");
        assert_eq!(detect("", "Die Straße", "Autor"), "de");
        assert_eq!(detect("", "", ""), "");
        assert_eq!(
            clean("8. Knives &#x2022; Field &amp; <b>x</b>"),
            "8. Knives • Field & bx/b"
        );
        assert_eq!(
            chapters_url("B00HWF0MHW", "uk"),
            "https://api.audnex.us/books/B00HWF0MHW/chapters?region=uk"
        );
    }
    #[test]
    fn only_editions_of_this_book() {
        assert!(related("Четвёртое крыло", "Четвертое крыло"));
        assert!(related("01 - The Stand [2012]", "The Stand"));
        assert!(related("It", "It: A Novel"));
        assert!(related("The Way of Kings", "The Way of Kings, Part 1"));
        assert!(!related("Четвёртое крыло", "קיצור תולדות האנושות"));
        assert!(!related("Полночный Прилив", "Идиот"));
        assert!(!related("Book One: Dawn", "Book Two: Night"));
        assert!(!related("Dawn", ""));
        assert_eq!(
            bare_title("Harry Potter and the Goblet of Fire (Narrated by Stephen Fry)"),
            "Harry Potter and the Goblet of Fire"
        );
        assert_eq!(bare_title("Fire (Book 2)"), "Fire (Book 2)");
    }
    #[test]
    fn credits_merge_and_counts_never_shift() {
        let ch = |t: &str, s: f64| Chapter {
            title: t.into(),
            seconds: s,
        };
        let chapters = [
            ch("Opening Credits", 46.),
            ch("Prologue", 2339.),
            ch("Part One", 8.),
            ch("1. Start", 3469.),
            ch("2. Middle", 2158.),
            ch("Epilogue", 781.),
            ch("End Credits", 59.),
        ];
        let a = align(&[2384., 3476., 2157., 841.], &chapters).unwrap();
        let got: Vec<_> = a
            .iter()
            .map(|x| (x.title.as_str(), x.first, x.last, x.timed))
            .collect();
        assert_eq!(
            got,
            [
                ("Prologue", 1, 2, true),
                ("1. Start", 3, 4, true),
                ("2. Middle", 5, 5, true),
                ("Epilogue", 6, 7, true)
            ]
        );
        // Two chapters in one file keep both names; headings and credits do not.
        let a = align(&[2384., 5634., 841.], &chapters).unwrap();
        assert_eq!(a[1].all, ["1. Start", "2. Middle"]);
        assert_eq!(
            (&a[0].all[..], &a[2].all[..]),
            (&["Prologue".to_string()][..], &["Epilogue".to_string()][..])
        );
        assert!(align(&[2384., 3476., 2157.], &chapters).is_none());
        assert!(align(&[600.; 4], &chapters).is_none());
        let off = align(&[2384., 3476., 2157., 870.], &chapters).unwrap();
        assert!(!off[3].timed);
        let q = json!({"chapters":[{"id":"c3","position":3,"seconds":2157},{"id":"c4","position":4,"seconds":870}]});
        let c = changes(&q, &off, "B00HWF0MHW", "us");
        assert_eq!(c[0]["duration"], 2158);
        assert_eq!(c[1]["basis"], "order");
        assert!(c[1].get("duration").is_none());
    }
}

// BOOKSPLICE_MB="title|s1:s2:..." cargo test live_musicbrainz -- --ignored --nocapture
#[test]
#[ignore]
fn live_musicbrainz() {
    let spec = std::env::var("BOOKSPLICE_MB").unwrap();
    let (title, secs) = spec.split_once('|').unwrap();
    let tracks: Vec<f64> = secs.split(':').map(|s| s.parse().unwrap()).collect();
    let r = musicbrainz(title, &tracks).release.expect("release");
    println!(
        "{} {} {} aligned {}",
        r.id,
        r.title,
        r.date,
        r.aligned.len()
    );
    for a in r.aligned.iter().take(4) {
        println!("{} {}", a.title, a.timed);
    }
    assert_eq!(r.aligned.len(), tracks.len());
}
