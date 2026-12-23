// CBZ comics to EPUB 3, without dependencies, shared by the desktop app and
// the web app (web/epub.rs). A CBZ is a ZIP of pictures, one per page, in
// file name order, sometimes with a ComicInfo.xml describing the issue.
// Every picture becomes a page; the first one is the cover.
use crate::epub::{self, Error, Meta};
use crate::pack::{self, Item, Toc};

fn broken(ru: bool, en: &str, ruf: &str) -> Error {
    Error::Broken(if ru { ruf.into() } else { en.into() })
}

/// Natural order: "page2" before "page10".
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let mut n = String::new();
                while let Some(c) = x.peek().copied().filter(char::is_ascii_digit) {
                    n.push(c);
                    x.next();
                }
                let mut m = String::new();
                while let Some(d) = y.peek().copied().filter(char::is_ascii_digit) {
                    m.push(d);
                    y.next();
                }
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// The name without folders and extension, underscores as spaces.
fn stem(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let base = base.rsplit_once('.').map_or(base, |(s, _)| s);
    base.replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn meta(d: &[u8], entries: &[epub::Entry], name: &str) -> Meta {
    let mut m = Meta {
        title: stem(name),
        ..Meta::default()
    };
    let Some(e) = entries.iter().find(|e| {
        e.name
            .rsplit('/')
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case("ComicInfo.xml"))
    }) else {
        return m;
    };
    let Ok(bytes) = epub::read(d, e) else {
        return m;
    };
    let xml =
        String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).into_owned();
    let els = epub::parse(&xml);
    let get = |n: &str| {
        els.iter()
            .find(|e| e.local() == n)
            .map(|e| epub::text(&xml, e))
            .unwrap_or_default()
    };
    let list = |n: &str| -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for x in get(n).split([',', ';']) {
            let x = x.trim().to_string();
            if !x.is_empty() && !out.contains(&x) {
                out.push(x);
            }
        }
        out
    };
    let title = get("Title");
    let series = get("Series");
    let number = get("Number");
    if !title.is_empty() {
        m.title = title;
    } else if !series.is_empty() {
        m.title = if number.is_empty() {
            series.clone()
        } else {
            format!("{series} #{number}")
        };
    }
    m.series = series;
    if !m.series.is_empty() {
        m.series_index = number;
    }
    m.authors = list("Writer");
    for a in list("Penciller") {
        if !m.authors.contains(&a) {
            m.authors.push(a);
        }
    }
    m.publisher = get("Publisher");
    m.description = get("Summary");
    m.subjects = list("Genre");
    m.language = get("LanguageISO").to_lowercase();
    let year = get("Year");
    if year.len() == 4 && year.parse::<u32>().is_ok() {
        let two = |s: String| {
            s.parse::<u32>()
                .ok()
                .filter(|n| (1..=31).contains(n))
                .map(|n| format!("{n:02}"))
        };
        m.date = match (two(get("Month")), two(get("Day"))) {
            (Some(mo), Some(da)) => format!("{year}-{mo}-{da}"),
            _ => year,
        };
    }
    m
}

/// The pictures of a comic in reading order.
fn pages(entries: &[epub::Entry]) -> Vec<&epub::Entry> {
    let mut p: Vec<&epub::Entry> = entries
        .iter()
        .filter(|e| {
            let n = e.name.to_lowercase();
            !n.ends_with('/')
                && !n.starts_with("__macosx/")
                && !n.rsplit('/').next().unwrap_or("").starts_with('.')
                && [".jpg", ".jpeg", ".png", ".gif", ".webp"]
                    .iter()
                    .any(|x| n.ends_with(x))
        })
        .collect();
    p.sort_by(|a, b| natural(&a.name, &b.name));
    p
}

pub fn convert(d: &[u8], name: &str, modified: &str, ru: bool) -> Result<Vec<u8>, Error> {
    let entries = epub::entries(d)
        .map_err(|_| broken(ru, "the CBZ file is damaged", "файл CBZ повреждён"))?;
    let mut m = meta(d, &entries, name);
    let list = pages(&entries);
    if list.is_empty() {
        return Err(broken(
            ru,
            "the comic has no pictures",
            "в комиксе нет картинок",
        ));
    }
    if m.title.is_empty() {
        m.title = if ru {
            "Комикс".into()
        } else {
            "Comic".into()
        };
    }
    let lang = if m.language.is_empty() {
        if ru {
            "ru".to_string()
        } else {
            "en".to_string()
        }
    } else {
        m.language.clone()
    };
    if m.language.is_empty() {
        m.language = lang.clone();
    }
    let title = m.title.clone();
    let css = "body{margin:0;padding:0;text-align:center}img{max-width:100%;max-height:100vh}";
    let mut files = vec![];
    let mut out_pages = vec![];
    for (k, e) in list.iter().enumerate() {
        let bytes = epub::read(d, e)
            .map_err(|_| broken(ru, "the CBZ file is damaged", "файл CBZ повреждён"))?;
        let Some((media, ext)) = crate::mobi::sniff(&bytes) else {
            continue;
        };
        let path = format!("images/p{k:04}.{ext}");
        let page = crate::mobi::page(
            &lang,
            &title,
            &[],
            &[css.into()],
            "",
            &format!(
                "<div><img src=\"{}\" alt=\"{}\"/></div>",
                epub::escape(&path),
                k + 1
            ),
        );
        files.push(Item {
            path,
            media: media.into(),
            bytes,
        });
        out_pages.push(Item {
            path: format!("page{k:04}.xhtml"),
            media: "application/xhtml+xml".into(),
            bytes: page.into_bytes(),
        });
    }
    if out_pages.is_empty() {
        return Err(broken(
            ru,
            "the comic has no pictures",
            "в комиксе нет картинок",
        ));
    }
    let cover = files.first().map(|f| f.path.clone());
    let toc = vec![Toc {
        title: title.clone(),
        href: out_pages[0].path.clone(),
        depth: 0,
    }];
    let uid = format!(
        "booksplice-cbz:{:08x}",
        epub::crc32(d.get(..d.len().min(1 << 20)).unwrap_or(d))
    );
    pack::build(
        pack::Pack {
            uid,
            lang: lang.clone(),
            meta: m,
            modified: modified.to_string(),
            pages: out_pages,
            files,
            cover,
            cover_page: None,
            toc,
        },
        &|body| crate::mobi::page(&lang, &title, &[], &[], "", body),
    )
}
/// The metadata without converting the pictures.
pub fn describe(d: &[u8], name: &str, ru: bool) -> Result<Meta, Error> {
    let entries = epub::entries(d)
        .map_err(|_| broken(ru, "the CBZ file is damaged", "файл CBZ повреждён"))?;
    if pages(&entries).is_empty() {
        return Err(broken(
            ru,
            "the comic has no pictures",
            "в комиксе нет картинок",
        ));
    }
    Ok(meta(d, &entries, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(n: u8) -> Vec<u8> {
        let mut p = b"\x89PNG\r\n\x1a\n".to_vec();
        p.extend([n; 16]);
        p
    }

    #[test]
    fn converts_a_cbz() {
        let info = r#"<?xml version="1.0"?><ComicInfo><Series>Ночной город</Series><Number>3</Number><Writer>Анна Петрова, Иван Сидоров</Writer><Summary>Про ночь.</Summary><Year>2021</Year><Month>5</Month><LanguageISO>ru</LanguageISO><Genre>Нуар</Genre></ComicInfo>"#;
        let (a, b, c) = (png(1), png(2), png(3));
        let d = epub::zip_new(&[
            ("issue/page10.png", &c[..]),
            ("issue/page2.png", &b[..]),
            ("issue/page1.png", &a[..]),
            ("ComicInfo.xml", info.as_bytes()),
            ("__MACOSX/issue/._page1.png", b"junk"),
        ])
        .unwrap();
        // zip_new adds a mimetype entry; a real CBZ has none, so its name decides.
        assert_eq!(crate::pack::source_kind(&d, "night.cbz"), Some("CBZ"));
        let m = describe(&d, "night.cbz", true).unwrap();
        assert_eq!(m.title, "Ночной город #3");
        assert_eq!(m.authors, ["Анна Петрова", "Иван Сидоров"]);
        assert_eq!(m.series_index, "3");
        assert_eq!(m.date, "2021");
        let out = convert(&d, "night.cbz", "2026-01-01T00:00:00Z", true).unwrap();
        let book = epub::open(&out).unwrap();
        assert_eq!(book.meta.title, "Ночной город #3");
        assert!(book.cover.is_some());
        let es = epub::entries(&out).unwrap();
        let read = |n: &str| epub::read(&out, es.iter().find(|e| e.name == n).unwrap()).unwrap();
        assert_eq!(read("OEBPS/images/p0000.png"), a);
        assert_eq!(read("OEBPS/images/p0001.png"), b);
        assert_eq!(read("OEBPS/images/p0002.png"), c);
        assert!(String::from_utf8(read("OEBPS/page0002.xhtml"))
            .unwrap()
            .contains("images/p0002.png"));
    }

    #[test]
    fn names_and_order() {
        assert_eq!(stem("x/My_Comic 01.cbz"), "My Comic 01");
        let mut v = vec!["p10", "p2", "P1", "p02a"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["P1", "p2", "p02a", "p10"]);
        let empty = epub::zip_new(&[("readme.txt", b"x")]).unwrap();
        assert!(convert(&empty, "a.cbz", "", false).is_err());
        assert!(convert(b"PK\x03\x04junk", "a.cbz", "", false).is_err());
    }

    // Every CBZ listed in BOOKSPLICE_CBZ_LIST converts; EPUBs go to
    // BOOKSPLICE_CBZ_OUT when set.
    #[test]
    #[ignore]
    fn cbz_corpus() {
        let list = std::env::var("BOOKSPLICE_CBZ_LIST").expect("BOOKSPLICE_CBZ_LIST");
        let out = std::env::var("BOOKSPLICE_CBZ_OUT").ok();
        for (i, p) in std::fs::read_to_string(list).unwrap().lines().enumerate() {
            let d = std::fs::read(p).unwrap();
            let t = std::time::Instant::now();
            let e = convert(&d, p, "2026-01-01T00:00:00Z", false).unwrap();
            let pages = epub::entries(&e)
                .unwrap()
                .iter()
                .filter(|x| x.name.ends_with(".xhtml"))
                .count();
            println!("ok {:.2}s {pages} pages {p}", t.elapsed().as_secs_f64());
            if let Some(o) = &out {
                std::fs::write(format!("{o}/{i:03}.epub"), e).unwrap();
            }
        }
    }
}
