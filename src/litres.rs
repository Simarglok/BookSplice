//! LitRes audiobooks for Russian books: the edition with the same runtime, and
//! chapter titles from the contents of its ebook. LitRes gives every contents
//! entry a paragraph number, so the length of a chapter's text can be compared
//! with the length of its audio.
use crate::catalog::{self, Found};
use crate::sources::{same_runtime, tolerance};
use serde_json::{json, Value};

const API: &str = "https://api.litres.ru/foundation/api";

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    pub depth: u32,
    pub at: f64,
}
pub struct Edition {
    pub found: Found,
    pub narrator: String,
    pub files: usize,
    pub seconds: f64,
    // Every file has the length of the chapter at the same place.
    pub exact: bool,
}
pub struct Contents {
    pub link: String,
    pub entries: Vec<Entry>,
    // A title for every chapter, and how well the lengths agree (1 is best).
    pub titles: Option<(Vec<String>, f64)>,
}
#[derive(Default)]
pub struct Result {
    pub answered: bool,
    pub edition: Option<Edition>,
    // The nearest edition by title when the runtime differs.
    pub other: Option<Edition>,
    pub contents: Option<Contents>,
}

fn get(url: &str) -> Option<Value> {
    let (data, _) = crate::covers::request(url, 4 << 20)?;
    serde_json::from_slice(&data).ok()
}
fn data(path: &str) -> Option<Value> {
    get(&format!("{API}/{path}")).map(|mut v| v["payload"]["data"].take())
}
fn search(kind: &str, title: &str, author: &str) -> Option<Vec<Value>> {
    let mut u = url::Url::parse(&format!("{API}/search")).unwrap();
    u.query_pairs_mut().extend_pairs([
        ("q", format!("{title} {author}").as_str()),
        ("types", kind),
        ("limit", "12"),
    ]);
    Some(
        get(u.as_str())?["payload"]["data"]
            .as_array()?
            .iter()
            .map(|x| x["instance"].clone())
            .filter(|x| x["id"].is_u64())
            .collect(),
    )
}
fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}
/// The catalog title holds the whole title of the book: series and volume
/// names around it are fine.
pub fn same_title(book: &str, found: &str) -> bool {
    let (a, b) = (words(book), words(found));
    !a.is_empty() && b.windows(a.len()).any(|w| w == a)
}
fn by_author(item: &Value, author: &str) -> bool {
    let a = words(author);
    a.is_empty()
        || item["persons"].as_array().into_iter().flatten().any(|p| {
            p["role"] == "author"
                && words(p["full_name"].as_str().unwrap_or(""))
                    .last()
                    .is_some_and(|x| a.contains(x))
        })
}
fn lengths(groups: &Value) -> Vec<f64> {
    groups
        .as_array()
        .into_iter()
        .flatten()
        .find(|g| g["file_type"].as_str().is_some_and(|t| t.contains("mp3")))
        .and_then(|g| g["files"].as_array())
        .into_iter()
        .flatten()
        .filter(|f| f["is_additional"] != json!(true))
        .filter_map(|f| f["seconds"].as_f64())
        .collect()
}
fn edition(id: u64, tracks: &[f64]) -> Option<(Edition, Option<u64>)> {
    let (art, files) = std::thread::scope(|s| {
        let files = s.spawn(|| data(&format!("arts/{id}/files/grouped")));
        (data(&format!("arts/{id}")), files.join().ok().flatten())
    });
    let art = art?;
    let list = lengths(&files.unwrap_or_default());
    let narrator = art["persons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["role"] == "reader")
        .filter_map(|p| p["full_name"].as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let ebook = ["alternative_versions", "linked_arts"]
        .iter()
        .flat_map(|k| art[*k].as_array().into_iter().flatten())
        .find(|x| x["art_type"] == json!(0))
        .and_then(|x| x["id"].as_u64());
    Some((
        Edition {
            found: catalog::litres_found(&art)?,
            narrator,
            files: list.len(),
            seconds: list.iter().sum(),
            exact: list.len() == tracks.len()
                && list
                    .iter()
                    .zip(tracks)
                    .all(|(a, b)| (a - b).abs() <= tolerance(*b)),
        },
        ebook,
    ))
}
fn attribute(tag: &str, name: &str) -> Option<f64> {
    let rest = tag.split_once(&format!(" {name}=\""))?.1;
    rest.split_once('"')?.0.parse().ok()
}
/// The contents of an ebook as LitRes publishes it for its reader.
pub fn contents(xml: &str) -> Vec<Entry> {
    xml.split("<toc-item")
        .skip(1)
        .take(3000)
        .filter_map(|x| {
            let (tag, rest) = x.split_once('>')?;
            let title = catalog::plain(rest.split_once("</toc-item>")?.0);
            Some(Entry {
                title: title.split_whitespace().collect::<Vec<_>>().join(" "),
                depth: attribute(tag, "deep").unwrap_or(1.) as u32,
                at: attribute(tag, "id")?,
            })
        })
        .filter(|e| !e.title.is_empty() && e.title.chars().count() <= 250)
        .collect()
}
// Pages that are not read aloud as chapters.
fn aside(title: &str) -> bool {
    let t = title.to_lowercase();
    [
        "благодарност",
        "выражение признательности",
        "об авторе",
        "примечани",
        "сноски",
        "содержание",
        "оглавление",
        "глоссарий",
        "комментарии",
        "действующие лица",
        "список персонажей",
    ]
    .iter()
    .any(|w| t.starts_with(w))
}
/// One title per chapter of the audio. Entries are shared out in order: a
/// chapter may hold several, and the longest one names it. Returns nothing
/// when the lengths do not agree.
pub fn fit(entries: &[Entry], seconds: &[f64]) -> Option<(Vec<String>, f64)> {
    let n = seconds.len();
    // Extras for readers follow the acknowledgements.
    let thanks = entries.iter().rposition(|e| {
        let t = e.title.to_lowercase();
        t.starts_with("благодарност") || t.starts_with("выражение признательности")
    });
    let end = thanks
        .filter(|i| i * 3 > entries.len() * 2)
        .unwrap_or(entries.len());
    // Lengths of the text; headings of parts have next to none.
    let mut items: Vec<(&str, f64)> = vec![];
    for (i, e) in entries.iter().enumerate().take(end) {
        if e.depth == 0 || aside(&e.title) {
            continue;
        }
        let next = entries.get(i + 1);
        let size = next.map_or(f64::NAN, |x| x.at - e.at);
        if next.is_some_and(|x| x.depth > e.depth) && size < 12. {
            continue;
        }
        items.push((&e.title, size));
    }
    // The end of the last entry is unknown; take a usual length.
    let mut known: Vec<f64> = items.iter().map(|x| x.1).filter(|x| *x > 0.).collect();
    known.sort_by(f64::total_cmp);
    let usual = *known.get(known.len() / 2)?;
    for x in &mut items {
        if x.1.is_nan() {
            x.1 = usual
        }
        x.1 = x.1.max(1.);
    }
    let m = items.len();
    // Too few chapters prove nothing, and half the entries cannot be hidden.
    if n < 5 || m < n || m > n + n / 3 + 1 || seconds.iter().any(|s| *s <= 0.) {
        return None;
    }
    let rate = (seconds.iter().sum::<f64>() / items.iter().map(|x| x.1).sum::<f64>()).ln();
    let mut sums = vec![0.; m + 1];
    for i in 0..m {
        sums[i + 1] = sums[i] + items[i].1;
    }
    // best[c][i]: the first c chapters hold the first i entries.
    let mut best = vec![vec![f64::INFINITY; m + 1]; n + 1];
    let mut from = vec![vec![0usize; m + 1]; n + 1];
    best[0][0] = 0.;
    for c in 1..=n {
        for i in c..=(m - (n - c)) {
            for j in (c - 1..i).rev().take(6) {
                let off = seconds[c - 1].ln() - (sums[i] - sums[j]).ln() - rate;
                let cost = best[c - 1][j] + off * off + 0.05 * (i - j - 1) as f64;
                if cost < best[c][i] {
                    best[c][i] = cost;
                    from[c][i] = j;
                }
            }
        }
    }
    if !best[n][m].is_finite() {
        return None;
    }
    let (mut titles, mut sizes, mut i) = (vec![], vec![], m);
    for c in (1..=n).rev() {
        let j = from[c][i];
        let main = items[j..i].iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        titles.push(main.0.to_string());
        sizes.push(sums[i] - sums[j]);
        i = j;
    }
    titles.reverse();
    sizes.reverse();
    let score = correlation(&sizes, seconds);
    // Chapters of one size say little; then the same count has to do.
    if score < if m == n { 0.2 } else { 0.7 } {
        return None;
    }
    for t in &mut titles {
        if t.bytes().all(|b| b.is_ascii_digit()) {
            *t = format!("Глава {t}")
        }
    }
    Some((titles, score))
}
fn correlation(a: &[f64], b: &[f64]) -> f64 {
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let (ma, mb) = (mean(a), mean(b));
    let sum = |f: &dyn Fn(f64, f64) -> f64| -> f64 {
        a.iter().zip(b).map(|(x, y)| f(x - ma, y - mb)).sum()
    };
    let all = (sum(&|x, _| x * x) * sum(&|_, y| y * y)).sqrt();
    if all > 0. {
        sum(&|x, y| x * y) / all
    } else {
        0.
    }
}
fn read_contents(id: u64, tracks: &[f64]) -> Option<Contents> {
    let mut u = url::Url::parse(&format!("https://www.litres.ru/pub/c/cover/{id}.xml")).ok()?;
    for _ in 0..4 {
        let host = u.host_str().unwrap_or("");
        if u.scheme() != "https" || !(host == "litres.ru" || host.ends_with(".litres.ru")) {
            return None;
        }
        let (body, next) = crate::covers::request(u.as_str(), 2 << 20)?;
        if next.is_empty() {
            let entries = contents(&String::from_utf8_lossy(&body));
            return (entries.len() > 1).then(|| Contents {
                link: u.to_string(),
                titles: fit(&entries, tracks),
                entries,
            });
        }
        u = u.join(&next).ok()?;
    }
    None
}

/// Looks a Russian audiobook up. `tracks` are the lengths of its chapters.
pub fn find(title: &str, author: &str, tracks: &[f64]) -> Result {
    let total: f64 = tracks.iter().sum();
    let (audio, books) = std::thread::scope(|s| {
        let books = s.spawn(|| search("text_book", title, author));
        (
            search("audiobook", title, author),
            books.join().ok().flatten(),
        )
    });
    let mut out = Result {
        answered: audio.is_some() || books.is_some(),
        ..Default::default()
    };
    let ids = |list: Option<Vec<Value>>, max: usize| -> Vec<u64> {
        list.into_iter()
            .flatten()
            .filter(|x| same_title(title, x["title"].as_str().unwrap_or("")))
            .filter(|x| by_author(x, author))
            .filter_map(|x| x["id"].as_u64())
            .take(max)
            .collect()
    };
    let mut ebooks: Vec<u64> = vec![];
    let found: Vec<_> = std::thread::scope(|s| {
        let jobs: Vec<_> = ids(audio, 5)
            .into_iter()
            .map(|id| s.spawn(move || edition(id, tracks)))
            .collect();
        jobs.into_iter()
            .filter_map(|j| j.join().ok().flatten())
            .collect()
    });
    for (e, ebook) in found {
        let fits = e.exact || (e.seconds > 0. && same_runtime(e.seconds / 60., total));
        if fits {
            // The ebook of the matching edition comes first.
            ebooks.splice(0..0, ebook);
        } else {
            ebooks.extend(ebook);
        }
        let place = if fits {
            &mut out.edition
        } else {
            &mut out.other
        };
        if place.as_ref().is_none_or(|p| e.exact && !p.exact) {
            *place = Some(e)
        }
    }
    for id in ids(books, 3) {
        if !ebooks.contains(&id) {
            ebooks.push(id)
        }
    }
    let lists: Vec<_> = std::thread::scope(|s| {
        let jobs: Vec<_> = ebooks
            .iter()
            .take(4)
            .map(|&id| s.spawn(move || read_contents(id, tracks)))
            .collect();
        jobs.into_iter()
            .filter_map(|j| j.join().ok().flatten())
            .collect()
    });
    for c in lists {
        let score = |c: &Contents| c.titles.as_ref().map_or(0., |t| t.1);
        if out.contents.as_ref().is_none_or(|o| score(&c) > score(o)) {
            out.contents = Some(c)
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn book() -> (String, Vec<f64>) {
        let sizes = [90., 40., 130., 60., 200., 75., 110.];
        let mut xml = String::from("<toc><toc-item n=\"0\" deep=\"0\" id=\"5\">Автор. Книга</toc-item>\n<toc-item n=\"0\" deep=\"1\" id=\"8\">Часть I</toc-item>");
        let mut at = 12.;
        for (i, s) in sizes.iter().enumerate() {
            xml += &format!(
                "<toc-item n=\"1\" deep=\"2\" id=\"{at}\">{}</toc-item>\n",
                if i == 1 {
                    "Сны &amp; явь".into()
                } else {
                    format!("{}", i + 1)
                }
            );
            at += s;
        }
        xml += &format!("<toc-item n=\"9\" deep=\"1\" id=\"{at}\">Благодарности</toc-item></toc>");
        (xml, sizes.iter().map(|s| s * 9. + 20.).collect())
    }
    #[test]
    fn titles_follow_the_lengths() {
        let (xml, secs) = book();
        let list = contents(&xml);
        assert_eq!(list.len(), 10);
        let (t, score) = fit(&list, &secs).unwrap();
        assert_eq!(t[0], "Глава 1");
        assert_eq!(t[1], "Сны & явь");
        assert_eq!(t[6], "Глава 7");
        assert!(score > 0.99);
        // Two entries in one file: the longer one names it, the rest stay put.
        let mut joined = secs.clone();
        let short = joined.remove(1);
        joined[1] += short;
        let (t, _) = fit(&list, &joined).unwrap();
        assert_eq!(
            t,
            [
                "Глава 1",
                "Глава 3",
                "Глава 4",
                "Глава 5",
                "Глава 6",
                "Глава 7"
            ]
        );
        // Other lengths, more files than entries, too few files: nothing.
        let other: Vec<f64> = secs.iter().map(|s| 2000. - s).collect();
        assert!(fit(&list, &other).is_none());
        assert!(fit(&list, &[secs.clone(), secs.clone()].concat()).is_none());
        assert!(fit(&list, &secs[..3]).is_none());
        assert!(fit(&[], &secs).is_none());
    }
    #[test]
    fn matches_titles() {
        assert!(same_title(
            "Слова сияния",
            "Архив Буресвета. Книга 2. Слова сияния"
        ));
        assert!(same_title("Четвёртое крыло", "Четвертое крыло"));
        assert!(!same_title("Полкороля", "Полмира"));
        assert!(!same_title("", "Полмира"));
        let v = json!({"persons": [{"role": "author", "full_name": "Джо Аберкромби"},
            {"role": "reader", "full_name": "Иван Петров"}]});
        assert!(by_author(&v, "Аберкромби Джо") && !by_author(&v, "Иван Петров"));
    }
    // Known books. BOOKSPLICE_FIT is a JSON list of {title, xml, seconds, want}.
    #[test]
    #[ignore = "needs a file with real contents lists"]
    fn accuracy() {
        let plain = |s: &str| words(&s.replace("Глава ", "")).concat();
        let list: Vec<Value> = serde_json::from_str(
            &std::fs::read_to_string(std::env::var("BOOKSPLICE_FIT").unwrap()).unwrap(),
        )
        .unwrap();
        for b in list {
            let secs: Vec<f64> = b["seconds"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_f64)
                .collect();
            let entries = contents(b["xml"].as_str().unwrap());
            let Some((t, score)) = fit(&entries, &secs) else {
                println!(
                    "{} — none, {} entries for {}",
                    b["title"],
                    entries.len(),
                    secs.len()
                );
                continue;
            };
            let want: Vec<&str> = b["want"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .collect();
            let bad: Vec<String> = t
                .iter()
                .zip(&want)
                .filter(|(a, b)| !plain(b).contains(&plain(a)) && !plain(a).contains(&plain(b)))
                .map(|(a, b)| format!("{a} ≠ {b}"))
                .collect();
            println!(
                "{} — {score:.3}, {} of {} differ: {:?}",
                b["title"],
                bad.len(),
                t.len(),
                &bad[..bad.len().min(9)]
            );
        }
    }
    // Real services. BOOKSPLICE_LITRES is a JSON list of {title, author, seconds}.
    #[test]
    #[ignore = "live LitRes"]
    fn live() {
        let list: Vec<Value> = serde_json::from_str(
            &std::fs::read_to_string(std::env::var("BOOKSPLICE_LITRES").unwrap()).unwrap(),
        )
        .unwrap();
        for b in list {
            let secs: Vec<f64> = b["seconds"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_f64)
                .collect();
            let r = find(
                b["title"].as_str().unwrap(),
                b["author"].as_str().unwrap(),
                &secs,
            );
            println!(
                "{}\n  edition {:?}\n  other {:?}\n  contents {:?}",
                b["title"],
                r.edition.map(|e| (e.found.link, e.narrator, e.exact)),
                r.other.map(|e| (e.found.link, e.files, e.seconds)),
                r.contents.map(|c| (c.link, c.entries.len(), c.titles)),
            );
        }
    }
}
