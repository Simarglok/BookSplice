// Many books to EPUB at once: every book in other formats found in the chosen
// folders and files becomes an EPUB next to it, or in another folder with the
// same subfolders. Sources are only read, existing files are never
// overwritten, and each new EPUB is checked like one saved by hand. Used by
// the Ebooks tab and the MCP server.
use crate::check::Issue;
use crate::epub;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

/// Formats that are converted, longest first so ".fb2.zip" wins over ".zip".
pub const FORMATS: [&str; 16] = [
    "fb2.zip", "fb2", "fb3", "mobi", "azw3", "azw", "prc", "kfx", "docx", "odt", "rtf", "txt",
    "html", "htm", "xhtml", "cbz",
];
const LIMIT: u64 = 300 << 20;
/// At most this many books are collected from folders.
pub const MAX_BOOKS: usize = 5000;

/// The format of a book to convert, from its name: "fb2", "kfx"…
pub fn format_of(p: &Path) -> Option<&'static str> {
    let n = p.file_name()?.to_string_lossy().to_lowercase();
    FORMATS
        .into_iter()
        .find(|e| n.len() > e.len() + 1 && n.ends_with(&format!(".{e}")))
}
fn stem(p: &Path) -> String {
    let n = p
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    match format_of(p) {
        Some(f) => n[..n.len() - f.len() - 1].to_string(),
        None => n,
    }
}

/// A book to convert and where its EPUB goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub source: PathBuf,
    pub out: PathBuf,
}
/// Books in the given folders (with subfolders) and files. Hidden files,
/// links, app bundles and, inside folders, text files under 16 KB are
/// skipped, and so are web pages: a saved site has hundreds. True when the list was cut short.
pub fn collect(paths: &[PathBuf]) -> (Vec<(PathBuf, PathBuf)>, bool) {
    fn walk(
        root: &Path,
        dir: &Path,
        depth: usize,
        out: &mut Vec<(PathBuf, PathBuf)>,
        cut: &mut bool,
    ) {
        let Ok(items) = std::fs::read_dir(dir) else {
            return;
        };
        let mut items: Vec<_> = items.flatten().collect();
        items.sort_by(|a, b| {
            natord::compare(
                &a.file_name().to_string_lossy(),
                &b.file_name().to_string_lossy(),
            )
        });
        for e in items {
            if out.len() >= MAX_BOOKS {
                *cut = true;
                return;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(kind) = e.file_type() else { continue };
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            let path = e.path();
            // Short text files in a folder are notes like Readme.txt, not books.
            let note = format_of(&path) == Some("txt")
                && e.metadata().map_or(true, |m| m.len() < 16 << 10);
            let page = matches!(format_of(&path), Some("html" | "htm" | "xhtml"));
            if kind.is_file() && format_of(&path).is_some() && !note && !page {
                out.push((root.to_path_buf(), path))
            } else if kind.is_dir() && !name.to_lowercase().ends_with(".app") {
                if depth == 0 {
                    *cut = true
                } else {
                    walk(root, &path, depth - 1, out, cut)
                }
            }
        }
    }
    let mut out = vec![];
    let mut cut = false;
    for p in paths {
        if p.is_dir() {
            walk(p, p, 12, &mut out, &mut cut)
        } else if p.is_file() && format_of(p).is_some() {
            out.push((p.parent().unwrap_or(Path::new("")).to_path_buf(), p.clone()))
        }
    }
    let mut seen = HashSet::new();
    out.retain(|(_, f)| seen.insert(f.clone()));
    (out, cut)
}
/// Where each EPUB goes: "name.epub" next to the book, or under `dest` in
/// the same subfolder as below the chosen folder. Two books with the same
/// name, like "x.fb2" and "x.mobi", get "x.epub" and "x (MOBI).epub".
pub fn plan(found: &[(PathBuf, PathBuf)], dest: Option<&Path>) -> Vec<Job> {
    let mut taken = HashSet::new();
    found
        .iter()
        .map(|(root, source)| {
            let dir = match dest {
                None => source.parent().unwrap_or(Path::new("")).to_path_buf(),
                Some(d) => {
                    let rel = source
                        .parent()
                        .and_then(|p| p.strip_prefix(root).ok())
                        .unwrap_or(Path::new(""));
                    d.join(rel)
                }
            };
            let name = stem(source);
            let mut out = dir.join(format!("{name}.epub"));
            if !taken.insert(out.clone()) {
                let f = format_of(source).unwrap_or("").to_uppercase();
                out = dir.join(format!("{name} ({f}).epub"));
                taken.insert(out.clone());
            }
            Job {
                source: source.clone(),
                out,
            }
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Converted and checked; the format it came from and what the check found.
    Done(&'static str, Vec<Issue>),
    /// A file with the EPUB's name is already there.
    Exists,
    /// Not converted: why, in Russian and English.
    Failed(String, String),
}
fn now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    crate::fb2::iso_time(secs)
}
/// Converts one book. The EPUB is written under a temporary name and renamed
/// at the end, so a failure leaves nothing behind.
pub fn convert(job: &Job) -> Outcome {
    if job.out.exists() {
        return Outcome::Exists;
    }
    let fail = |ru: String, en: String| Outcome::Failed(ru, en);
    if job.source.metadata().map_or(0, |m| m.len()) > LIMIT {
        return fail(
            "Файл больше 300 МБ".into(),
            "The file is larger than 300 MB".into(),
        );
    }
    let data = match std::fs::read(&job.source) {
        Ok(d) => d,
        Err(e) => {
            return fail(
                format!("Не удалось прочитать файл: {e}"),
                format!("Could not read the file: {e}"),
            )
        }
    };
    let name = job
        .source
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    let (bytes, from) = match crate::pack::to_epub(&data, &name, &now(), true) {
        Some(Ok(r)) => r,
        Some(Err(ru)) => {
            let en = crate::pack::to_epub(&data, &name, "", false)
                .and_then(|r| r.err())
                .unwrap_or_default();
            return fail(ru, en);
        }
        None if epub::open(&data).is_ok() => {
            return fail(
                "Это уже EPUB, конвертировать нечего".into(),
                "This is an EPUB already; nothing to convert".into(),
            )
        }
        None => {
            let f = format_of(&job.source).unwrap_or("").to_uppercase();
            return fail(
                format!("Файл не похож на книгу {f} или повреждён"),
                format!("The file does not look like a {f} book, or it is damaged"),
            );
        }
    };
    let issues = match epub::open(&bytes) {
        Ok(book) => crate::check::check(&bytes, &book),
        Err(e) => return fail(e.message(true), e.message(false)),
    };
    let written = (|| {
        if let Some(dir) = job.out.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = job.out.with_extension("epub.part");
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        let done = std::io::Write::write_all(&mut f, &bytes).and_then(|_| f.sync_all());
        drop(f);
        // Never replace a file that appeared meanwhile.
        let done = done.and_then(|_| {
            if job.out.exists() {
                Err(std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    "exists",
                ))
            } else {
                std::fs::rename(&tmp, &job.out)
            }
        });
        if done.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        done
    })();
    match written {
        Ok(()) => Outcome::Done(from, issues),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && job.out.exists() => {
            Outcome::Exists
        }
        Err(e) => fail(
            format!("Не удалось записать EPUB: {e}"),
            format!("Could not write the EPUB: {e}"),
        ),
    }
}
/// Converts the jobs on several threads; `done` gets each result as it
/// comes. Jobs not started before `stop` is set are left out.
pub fn run(jobs: &[Job], stop: &AtomicBool, done: &(dyn Fn(usize, Outcome) + Sync)) {
    let workers = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(1, 4);
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                if stop.load(Relaxed) {
                    break;
                }
                let i = next.fetch_add(1, Relaxed);
                let Some(job) = jobs.get(i) else { break };
                let outcome = std::panic::catch_unwind(|| convert(job)).unwrap_or_else(|_| {
                    Outcome::Failed(
                        "Сбой при конвертации".into(),
                        "The conversion crashed".into(),
                    )
                });
                done(i, outcome);
            });
        }
    });
}
/// Counts of converted, skipped and failed books.
pub fn counts(results: &[Option<Outcome>]) -> (usize, usize, usize) {
    let mut c = (0, 0, 0);
    for r in results.iter().flatten() {
        match r {
            Outcome::Done(..) => c.0 += 1,
            Outcome::Exists => c.1 += 1,
            Outcome::Failed(..) => c.2 += 1,
        }
    }
    c
}
/// A plain-text report: what failed and why, then what was converted with
/// the check's notes, then what was skipped.
pub fn report(jobs: &[Job], results: &[Option<Outcome>], ru: bool) -> String {
    let (done, skipped, failed) = counts(results);
    let mut s = if ru {
        format!("BookSplice: сконвертировано {done}, пропущено {skipped}, не удалось {failed}\n")
    } else {
        format!("BookSplice: converted {done}, skipped {skipped}, failed {failed}\n")
    };
    let mut part = |title: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            s.push_str(&format!("\n{title}\n"));
            for l in lines {
                s.push_str(&l);
                s.push('\n');
            }
        }
    };
    let pick = |want: fn(&Outcome) -> bool| {
        jobs.iter()
            .zip(results)
            .filter_map(|(j, r)| r.as_ref().filter(|r| want(r)).map(|r| (j, r)))
            .collect::<Vec<_>>()
    };
    part(
        if ru {
            "Не удалось:"
        } else {
            "Failed:"
        },
        pick(|r| matches!(r, Outcome::Failed(..)))
            .into_iter()
            .map(|(j, r)| match r {
                Outcome::Failed(a, b) => {
                    format!("{} — {}", j.source.display(), if ru { a } else { b })
                }
                _ => unreachable!(),
            })
            .collect(),
    );
    part(
        if ru {
            "Сконвертировано:"
        } else {
            "Converted:"
        },
        pick(|r| matches!(r, Outcome::Done(..)))
            .into_iter()
            .map(|(j, r)| {
                let Outcome::Done(from, issues) = r else {
                    unreachable!()
                };
                let mut l = format!("{} ({from}) → {}", j.source.display(), j.out.display());
                for i in issues {
                    l.push_str("\n    ");
                    l.push_str(i.text(ru));
                }
                l
            })
            .collect(),
    );
    part(
        if ru {
            "Пропущено, EPUB с таким именем уже есть:"
        } else {
            "Skipped, an EPUB with this name already exists:"
        },
        pick(|r| matches!(r, Outcome::Exists))
            .into_iter()
            .map(|(j, _)| j.out.display().to_string())
            .collect(),
    );
    s
}
/// Results in order, filled in by `run`.
pub fn slots(n: usize) -> Mutex<Vec<Option<Outcome>>> {
    Mutex::new(vec![None; n])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_places() {
        assert_eq!(format_of(Path::new("/a/B.FB2.zip")), Some("fb2.zip"));
        assert_eq!(format_of(Path::new("/a/b.epub")), None);
        assert_eq!(format_of(Path::new("/a/.txt")), None);
        assert_eq!(stem(Path::new("/a/Книга.fb2.zip")), "Книга");
        let root = PathBuf::from("/lib");
        let found = vec![
            (root.clone(), PathBuf::from("/lib/x/a.fb2")),
            (root.clone(), PathBuf::from("/lib/x/a.mobi")),
            (root.clone(), PathBuf::from("/lib/b.kfx")),
        ];
        let next: Vec<_> = plan(&found, None).into_iter().map(|j| j.out).collect();
        assert_eq!(
            next,
            [
                PathBuf::from("/lib/x/a.epub"),
                PathBuf::from("/lib/x/a (MOBI).epub"),
                PathBuf::from("/lib/b.epub")
            ]
        );
        let away: Vec<_> = plan(&found, Some(Path::new("/out")))
            .into_iter()
            .map(|j| j.out)
            .collect();
        assert_eq!(away[0], PathBuf::from("/out/x/a.epub"));
        assert_eq!(away[2], PathBuf::from("/out/b.epub"));
    }

    #[test]
    fn converts_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("lib");
        std::fs::create_dir_all(lib.join("sub")).unwrap();
        let fb2 = crate::fb2::tests::cp1251_encode(crate::fb2::tests::SAMPLE);
        std::fs::write(lib.join("sub/Лес.fb2"), &fb2).unwrap();
        std::fs::write(
            lib.join("broken.fb2"),
            b"<FictionBook><description/></FictionBook>",
        )
        .unwrap();
        std::fs::write(
            lib.join("notes.txt"),
            "Первая строка.\n\nВторая строка.\n\n".repeat(400),
        )
        .unwrap();
        std::fs::write(lib.join("Readme.txt"), "Short note").unwrap();
        std::fs::write(lib.join("page.html"), "<p>Text</p>".repeat(4000)).unwrap();
        assert_eq!(collect(&[lib.join("page.html")]).0.len(), 1);
        std::fs::write(lib.join("done.mobi"), b"x").unwrap();
        std::fs::write(lib.join("done.epub"), b"mine").unwrap();
        std::fs::write(lib.join("cover.jpg"), b"x").unwrap();
        std::fs::write(lib.join(".hidden.fb2"), &fb2).unwrap();
        let (found, cut) = collect(std::slice::from_ref(&lib));
        assert!(!cut);
        let names: Vec<_> = found
            .iter()
            .map(|(_, f)| {
                f.strip_prefix(&lib)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(
            names,
            ["broken.fb2", "done.mobi", "notes.txt", "sub/Лес.fb2"]
        );
        let out = dir.path().join("out");
        let jobs = plan(&found, Some(&out));
        let results = slots(jobs.len());
        run(&jobs, &AtomicBool::new(false), &|i, o| {
            results.lock().unwrap()[i] = Some(o)
        });
        let results = results.into_inner().unwrap();
        assert!(
            matches!(&results[0], Some(Outcome::Failed(ru, en)) if ru.contains("FB2") && en.contains("FB2"))
        );
        assert!(matches!(&results[1], Some(Outcome::Failed(..))));
        assert!(matches!(&results[2], Some(Outcome::Done("TXT", _))));
        assert!(
            matches!(&results[3], Some(Outcome::Done("FB2", issues)) if issues.iter().all(|i| i.kind == "cover"))
        );
        let made = std::fs::read(out.join("sub/Лес.epub")).unwrap();
        assert_eq!(epub::open(&made).unwrap().meta.title, "Тёмный лес");
        assert_eq!(counts(&results), (2, 0, 2));
        let report = report(&jobs, &results, true);
        assert!(report.starts_with("BookSplice: сконвертировано 2, пропущено 0, не удалось 2"));
        assert!(report.contains("broken.fb2 — Не удалось сконвертировать FB2"));
        // Nothing else was written, and the sources are untouched.
        assert_eq!(std::fs::read(lib.join("sub/Лес.fb2")).unwrap(), fb2);
        assert_eq!(std::fs::read(lib.join("done.epub")).unwrap(), b"mine");
        // Running again next to the books skips what is there.
        let jobs = plan(&found, None);
        std::fs::write(lib.join("sub/Лес.epub"), b"mine").unwrap();
        assert_eq!(convert(&jobs[3]), Outcome::Exists);
        assert_eq!(std::fs::read(lib.join("sub/Лес.epub")).unwrap(), b"mine");
        assert!(matches!(convert(&jobs[2]), Outcome::Done("TXT", _)));
        assert_eq!(convert(&jobs[2]), Outcome::Exists);
        let left: Vec<_> = std::fs::read_dir(&lib)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".part"))
            .collect();
        assert!(left.is_empty());
    }
}
