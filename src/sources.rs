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
}
pub fn tolerance(t: f64) -> f64 {
    (t * 0.01).max(3.)
}
fn loose(t: f64) -> f64 {
    (t * 0.05).max(10.)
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
        });
        j = start;
    }
    out.reverse();
    let untimed = out.iter().filter(|a| !a.timed).count();
    (untimed <= (n / 10).max(1)).then_some(out)
}

// Chapter suggestions for one request, in the reply format.
pub fn changes(request: &Value, aligned: &[Aligned], asin: &str, region: &str) -> Vec<Value> {
    let source = chapters_url(asin, region);
    request["chapters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let p = c["position"].as_u64()? as usize;
            let a = aligned.get(p.checked_sub(1)?)?;
            let span = if a.first == a.last {
                format!(", chapter {}", a.first)
            } else {
                format!(", chapters {}–{} merged by duration", a.first, a.last)
            };
            let place = format!("Audible chapter list for ASIN {asin}{span}");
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
// The catalog edition whose runtime matches the book, searched by title and
// author. Runtime is rounded to minutes, so allow 1% or two minutes.
pub fn find_asin(title: &str, author: &str, seconds: f64, region: &str) -> Option<String> {
    let url = search_url(
        &format!("https://{}/1.0/catalog/products", audible_host(region)),
        &[
            ("keywords", &format!("{title} {author}")),
            ("num_results", "20"),
            ("products_sort_by", "Relevance"),
            ("response_groups", "product_attrs,contributors"),
        ],
    );
    let data = get(&url)?;
    let minutes = seconds / 60.;
    data["products"]
        .as_array()?
        .iter()
        .filter_map(|p| Some((p["asin"].as_str()?, p["runtime_length_min"].as_f64()?)))
        .filter(|(asin, _)| valid_asin(asin))
        .map(|(asin, m)| (asin, (m - minutes).abs()))
        .filter(|(_, d)| *d <= (minutes * 0.01).max(2.))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(asin, _)| asin.to_string())
}

pub struct Audible {
    pub asin: String,
    pub region: &'static str,
    pub chapters: usize,
    pub aligned: Vec<Aligned>,
}
// Chapters for a known ASIN, or for the catalog edition with the same runtime.
pub fn audible(
    asin: Option<&str>,
    language: &str,
    title: &str,
    author: &str,
    tracks: &[f64],
) -> Result<Audible, String> {
    let first = region(language);
    let regions: Vec<&'static str> = if first == "us" {
        vec!["us", "uk", "ca", "au"]
    } else {
        vec![first]
    };
    let total: f64 = tracks.iter().sum();
    for &r in &regions {
        let asin = match asin {
            Some(a) => a.to_string(),
            None => match find_asin(title, author, total, r) {
                Some(a) => a,
                None => continue,
            },
        };
        if let Some(list) = audible_chapters(&asin, r) {
            let chapters = list.len();
            return match align(tracks, &list) {
                Some(aligned) => Ok(Audible {
                    asin,
                    region: r,
                    chapters,
                    aligned,
                }),
                None => Err(crate::trf!(
                    "У Audible глав — {}. Их длительности не сходятся с {} дорожками книги, ничего не изменено.",
                    "Audible lists {} chapters. Their durations do not fit the {} tracks of this book, so nothing was changed.",
                    chapters,
                    tracks.len()
                )),
            };
        }
    }
    Err(crate::tr!(
        "Издание Audible с такой длительностью не найдено.",
        "No Audible edition with this runtime was found."
    )
    .into())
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
        let a = audible(
            None,
            "en",
            "Words of Radiance",
            "Brandon Sanderson",
            &tracks,
        )
        .unwrap();
        println!(
            "asin {} region {} chapters {} untimed {}",
            a.asin,
            a.region,
            a.chapters,
            a.aligned.iter().filter(|x| !x.timed).count()
        );
        assert_eq!(a.aligned[93].title, "79. Toward the Center");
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
