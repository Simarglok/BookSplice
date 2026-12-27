//! Checks finished M4B files: covers, chapter titles, credits, and, against
//! the books they were made from, the length and the details.
use crate::media::{self, Track};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const LIMIT: usize = 100;
const DEPTH: usize = 12;

fn m4b(p: &Path) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("m4b"))
}
fn hidden(p: &Path) -> bool {
    p.file_name()
        .is_none_or(|n| n.to_string_lossy().starts_with('.'))
}
/// Audio files under a folder in natural order, without hidden files and links.
pub fn files(dir: &Path, wanted: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, wanted: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let (Ok(kind), p) = (e.file_type(), e.path()) else {
                continue;
            };
            if kind.is_symlink() || hidden(&p) {
                continue;
            }
            if kind.is_dir() && depth > 0 {
                walk(&p, depth - 1, wanted, out)
            } else if kind.is_file() && wanted(&p) {
                out.push(p)
            }
        }
    }
    let mut out = vec![];
    walk(dir, DEPTH, wanted, &mut out);
    out.sort_by(|a, b| natord::compare(&a.to_string_lossy(), &b.to_string_lossy()));
    out
}
/// A file that is only in iCloud: reading it would download it.
pub fn offline(p: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        const SF_DATALESS: u32 = 0x4000_0000;
        p.metadata().is_ok_and(|m| m.st_flags() & SF_DATALESS != 0)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = p;
        false
    }
}
/// "Chapter 5", "005" or "Chapter Five": a number and no name.
pub fn number_only(title: &str) -> bool {
    const WORDS: &[&str] = &[
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
        "thirty",
        "forty",
        "fifty",
        "sixty",
        "seventy",
        "eighty",
        "ninety",
        "hundred",
        "and",
    ];
    // "01_020" is a file name, not a title.
    let digits = |c: char| c.is_ascii_digit();
    if crate::sources::generic(title)
        || (title.contains(digits) && !title.contains(char::is_alphabetic))
    {
        return true;
    }
    let t = title.to_lowercase();
    let mut words = t
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty());
    let rest = matches!(words.next(), Some("chapter" | "part")).then(|| words.collect::<Vec<_>>());
    rest.is_some_and(|r| !r.is_empty() && r.iter().all(|w| WORDS.contains(w)))
}
#[test]
fn tells_numbers_from_names() {
    for t in [
        "Chapter 5",
        "005",
        "Глава 12",
        "Chapter Twenty-One",
        "Part Two",
        "01_020",
    ] {
        assert!(number_only(t), "{t}");
    }
    for t in [
        "Chapter One: Dawn",
        "One",
        "Пролог",
        "12. Сантид",
        "Chapter",
    ] {
        assert!(!number_only(t), "{t}");
    }
}
pub fn numbered(titles: &[(f64, String)]) -> usize {
    titles.iter().filter(|c| number_only(&c.1)).count()
}
pub fn size(cover: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(cover))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}
fn cover(t: &Track) -> Option<(u32, u32)> {
    size(&media::art(&t.path, t.cover?, &Default::default()).ok()?)
}
/// What a finished file holds, in a few words.
pub fn describe(t: &Track, cover: Option<(u32, u32)>) -> Value {
    let mut v = json!({
        "duration": media::clock(t.seconds),
        "chapters": t.chapters.len(),
        "cover": cover.map(|(w, h)| format!("{w}×{h}")),
    });
    let n = numbered(&t.chapters);
    if n > 0 {
        v["numbered_chapters"] = json!(n)
    }
    v
}
/// A saved file read back for the build status.
pub fn saved(p: &Path) -> Option<Value> {
    let t = media::probe(p, &Default::default()).ok()?;
    let c = cover(&t);
    Some(describe(&t, c))
}

struct Checked {
    problems: Vec<String>,
    notes: Vec<&'static str>,
    about: Value,
}
fn check(p: &Path, source: Option<Vec<PathBuf>>) -> Checked {
    let mut out = Checked {
        problems: vec![],
        notes: vec![],
        about: Value::Null,
    };
    if offline(p) {
        out.notes.push("only in iCloud, not checked");
        return out;
    }
    let t = match media::probe(p, &Default::default()) {
        Ok(t) => t,
        Err(e) => {
            out.problems.push(format!("cannot be read: {e}"));
            return out;
        }
    };
    let cover = cover(&t);
    out.about = describe(&t, cover);
    match cover {
        None => out.problems.push("no cover".into()),
        Some((w, h)) if w.min(h) < 1000 => out.notes.push("cover smaller than 1000 pixels"),
        _ => {}
    }
    if t.title.is_empty() {
        out.problems.push("no title".into())
    }
    if t.author.is_empty() {
        out.problems.push("no author".into())
    }
    if t.chapters.len() < 2 && t.seconds > 5400. {
        out.problems.push("no chapters".into())
    } else if numbered(&t.chapters) * 2 > t.chapters.len() {
        out.notes.push("most chapters are only numbered")
    }
    if t.narrator.is_empty() {
        out.notes.push("no narrator")
    }
    if t.details.description.is_empty() {
        out.notes.push("no description")
    }
    if let Some(files) = source {
        compare(&t, &files, &mut out)
    }
    out
}
fn compare(t: &Track, files: &[PathBuf], out: &mut Checked) {
    if files.is_empty() {
        out.notes.push("no source found to compare");
        return;
    }
    if files.iter().any(|f| offline(f)) {
        out.notes.push("source is only in iCloud, not compared");
        return;
    }
    let mut parts = vec![];
    for f in files {
        match media::probe(f, &Default::default()) {
            Ok(x) => parts.push(x),
            Err(e) => {
                out.problems
                    .push(format!("source {} cannot be read: {e}", media::name(f)));
                return;
            }
        }
    }
    let total: f64 = parts.iter().map(|x| x.seconds).sum();
    // MP3 lengths are estimates; every part may be off a little.
    if (t.seconds - total).abs() > 2. + parts.len() as f64 * 0.1 {
        out.problems.push(format!(
            "lasts {}, the source {}",
            media::clock(t.seconds),
            media::clock(total)
        ))
    }
    let marks: usize = parts.iter().map(|x| x.chapters.len().max(1)).sum();
    if t.chapters.len() < marks {
        out.problems.push(format!(
            "{} chapters, the source has {marks}",
            t.chapters.len()
        ))
    }
    let first = &parts[0];
    let lost: Vec<&str> = [
        ("author", &t.author, &first.author),
        ("narrator", &t.narrator, &first.narrator),
        ("series", &t.details.series, &first.details.series),
        (
            "series number",
            &t.details.series_index,
            &first.details.series_index,
        ),
        ("publisher", &t.details.publisher, &first.details.publisher),
        ("date", &t.details.date, &first.details.date),
        ("isbn", &t.details.isbn, &first.details.isbn),
        ("asin", &t.details.asin, &first.details.asin),
        (
            "description",
            &t.details.description,
            &first.details.description,
        ),
    ]
    .into_iter()
    .filter(|x| x.1.is_empty() && !x.2.is_empty())
    .map(|x| x.0)
    .collect();
    if !lost.is_empty() {
        out.problems.push(format!(
            "the source has, this file not: {}",
            lost.join(", ")
        ))
    }
    if t.cover.is_none() && parts.iter().any(|x| x.cover.is_some()) {
        out.problems.push("the source has a cover".into())
    }
}
/// The book in the source tree at the same place: the same file, or every
/// audio file of the same folder.
fn twin(root: &Path, other: &Path, p: &Path, alone: bool) -> Vec<PathBuf> {
    if other.is_file() {
        return vec![other.to_path_buf()];
    }
    let Ok(rel) = p.strip_prefix(root) else {
        return vec![];
    };
    let same = other.join(rel);
    if same.is_file() {
        return vec![same];
    }
    let dir = same.parent().unwrap_or(other);
    // The top folder holds the whole library, not one book.
    if !alone || !dir.is_dir() || (dir == other && root != p.parent().unwrap_or(root)) {
        return vec![];
    }
    files(dir, &crate::mcp::audio)
}
pub fn run(
    paths: &[PathBuf],
    other: Option<&Path>,
    start: usize,
    limit: usize,
    all: bool,
) -> Result<Value, String> {
    // Every file with the folder it was found in.
    let mut list: Vec<(PathBuf, PathBuf)> = vec![];
    for p in paths {
        if p.is_dir() {
            list.extend(files(p, &m4b).into_iter().map(|f| (p.clone(), f)))
        } else if p.is_file() {
            list.push((p.parent().unwrap_or(p).to_path_buf(), p.clone()))
        } else {
            return Err(format!("{} does not exist", p.display()));
        }
    }
    if other.is_some_and(Path::is_file) && list.len() != 1 {
        return Err("compare_with is one file, so paths must give one M4B".into());
    }
    let found = list.len();
    let mut missing = vec![];
    if let (Some(o), [root]) = (other.filter(|o| o.is_dir()), paths) {
        if root.is_dir() {
            missing = files(o, &m4b)
                .into_iter()
                .filter_map(|f| f.strip_prefix(o).ok().map(Path::to_path_buf))
                .filter(|r| !root.join(r).exists())
                // Parts of a joined book: its folder has a result.
                .filter(|r| {
                    let dir = r.parent().unwrap_or(Path::new(""));
                    dir == Path::new("") || !list.iter().any(|(_, f)| f.starts_with(root.join(dir)))
                })
                .collect();
        }
    }
    let part: Vec<_> = list.iter().skip(start).take(limit).collect();
    let mut results = vec![];
    for batch in part.chunks(4) {
        results.extend(std::thread::scope(|s| {
            let jobs: Vec<_> = batch
                .iter()
                .map(|(root, f)| {
                    let source = other.map(|o| {
                        let alone = list.iter().filter(|x| x.1.parent() == f.parent()).count() == 1;
                        twin(root, o, f, alone)
                    });
                    s.spawn(move || check(f, source))
                })
                .collect();
            jobs.into_iter()
                .map(|j| {
                    j.join().unwrap_or_else(|_| Checked {
                        problems: vec!["the check failed".into()],
                        notes: vec![],
                        about: Value::Null,
                    })
                })
                .collect::<Vec<_>>()
        }))
    }
    // A folder with one file is named by the folder: half as long.
    let short = |root: &Path, f: &Path| {
        let dir = f.parent().filter(|d| *d != root);
        let alone = list.iter().filter(|x| x.1.parent() == dir).count() == 1;
        dir.filter(|_| alone)
            .unwrap_or(f)
            .strip_prefix(root)
            .unwrap_or(f)
            .to_string_lossy()
            .into_owned()
    };
    let mut notes: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let (mut problems, mut rows) = (vec![], vec![]);
    for ((root, f), r) in part.iter().zip(results) {
        for n in &r.notes {
            notes.entry(n).or_default().push(short(root, f))
        }
        if !r.problems.is_empty() {
            problems.push(json!({"file": short(root, f), "problems": r.problems}))
        }
        if all {
            let mut about = r.about;
            if about.is_object() {
                about["file"] = json!(short(root, f));
                rows.push(about)
            }
        }
    }
    let mut v = json!({
        "files_found": found,
        "checked": part.len(),
        "ok": part.len() - problems.len(),
        "problems": problems,
        "notes": notes,
    });
    if all {
        v["files"] = json!(rows)
    }
    // Parts of one book share a folder: name it once.
    let mut books: Vec<&Path> = missing
        .iter()
        .map(|r| {
            r.parent()
                .filter(|p| *p != Path::new(""))
                .unwrap_or(r.as_path())
        })
        .collect();
    books.dedup();
    if !books.is_empty() {
        v["missing_results"] = json!({"count": books.len(),
            "books": books[..books.len().min(50)]})
    }
    if start + part.len() < found {
        v["next_start"] = json!(start + part.len())
    }
    Ok(v)
}

#[test]
fn compares_with_the_source() {
    let dir = tempfile::tempdir().unwrap();
    let make = |p: PathBuf, secs: u32, extra: &[&str]| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let ok = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg(format!("sine=duration={secs}"))
            .args(["-c:a", "aac", "-metadata", "title=T"])
            .args(extra)
            .args(["-f", "ipod"])
            .arg(&p)
            .status()
            .unwrap();
        assert!(ok.success());
    };
    let (new, old) = (dir.path().join("new"), dir.path().join("old"));
    let author = ["-metadata", "artist=A", "-metadata", "composer=N"];
    make(new.join("A/One/One.m4b"), 8, &author);
    make(old.join("A/One/1.m4a"), 4, &author);
    make(old.join("A/One/2.m4a"), 4, &author);
    make(new.join("A/Two/Two.m4b"), 3, &[]);
    make(old.join("A/Two/Two.m4b"), 9, &author);
    make(old.join("B/Three/Three.m4b"), 1, &author);
    let v = run(std::slice::from_ref(&new), Some(&old), 0, 100, true).unwrap();
    assert_eq!(v["checked"], 2);
    let list = v["problems"].to_string();
    let one = v["problems"][0]["problems"].to_string();
    assert!(
        one.contains("no cover") && one.contains("the source has 2"),
        "{v}"
    );
    assert!(!one.contains("lasts"), "{v}");
    assert!(list.contains("lasts 0:00:03, the source 0:00:09"), "{v}");
    assert!(list.contains("this file not: author, narrator"), "{v}");
    assert_eq!(v["missing_results"]["count"], 1);
    assert_eq!(v["notes"]["no description"].as_array().unwrap().len(), 2);
    assert_eq!(v["files"].as_array().unwrap().len(), 2);
    let v = run(std::slice::from_ref(&new), None, 1, 1, false).unwrap();
    assert!(v.get("next_start").is_none() && v.get("files").is_none());
    let one = old.join("A/One/1.m4a");
    assert!(run(&[new], Some(&one), 0, 1, false).is_err());
}
