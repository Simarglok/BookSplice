// MCP server over stdio: `BookSplice --mcp`. An agent can sort out an
// audiobook library with the same code as the window: read parts, look up
// the edition in Audible and MusicBrainz, fix titles and chapters, pick a
// cover and build verified M4B files. It can also tidy ebooks: read EPUB and
// FB2 files, look them up in catalogs, fix their metadata and cover and save
// checked new EPUB files. Sources are never modified or deleted, and nothing
// overwrites an existing file.
use crate::epub;
use crate::media::{self, Book, Stop};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

const AUDIO: &[&str] = &[
    "mp3", "m4a", "m4b", "aac", "flac", "wav", "ogg", "oga", "opus", "wma", "aif", "aiff", "mka",
    "mp4", "m4p", "aax", "aaxc",
];
const BOOK_LIMIT: usize = 5000;
const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

#[derive(Default)]
struct Build {
    state: &'static str,
    message: String,
    progress: f32,
    output: PathBuf,
}
struct Entry {
    book: Book,
    skipped: Vec<String>,
    build: Arc<Mutex<Build>>,
    stop: Stop,
}
// An ebook being edited: the EPUB (converted from FB2 if need be), the
// metadata and cover to write, and the last file saved.
struct Ebook {
    path: PathBuf,
    data: Vec<u8>,
    book: epub::Book,
    from: Option<&'static str>,
    meta: epub::Meta,
    cover: Option<(Vec<u8>, String)>,
    saved: Option<PathBuf>,
    issues: Vec<crate::check::Issue>,
    // Contents titles as edited, and better ones to offer.
    toc: Vec<String>,
    headings: Vec<Option<String>>,
}
#[derive(Default)]
pub struct Server {
    books: BTreeMap<String, Entry>,
    next: usize,
    ebooks: BTreeMap<String, Ebook>,
}

pub fn run() {
    let mut server = Server::default();
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => server.message(&msg),
            Err(_) => Some(json!({"jsonrpc":"2.0","id":null,
                "error":{"code":-32700,"message":"Parse error"}})),
        };
        if let Some(r) = reply {
            if writeln!(out, "{r}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
    // Stop running builds when the client goes away.
    for e in server.books.values() {
        e.stop.store(true, Relaxed);
    }
}

fn text(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim)
}
fn fail<T>(msg: impl Into<String>) -> Result<T, String> {
    Err(msg.into())
}
const DETAILS: [&str; 9] = [
    "series",
    "series_index",
    "language",
    "publisher",
    "date",
    "isbn",
    "asin",
    "copyright",
    "description",
];
fn detail<'a>(d: &'a mut media::Details, k: &str) -> &'a mut String {
    match k {
        "series" => &mut d.series,
        "series_index" => &mut d.series_index,
        "language" => &mut d.language,
        "publisher" => &mut d.publisher,
        "date" => &mut d.date,
        "isbn" => &mut d.isbn,
        "asin" => &mut d.asin,
        "copyright" => &mut d.copyright,
        _ => &mut d.description,
    }
}
// A checked value for one detail; an empty one clears it.
fn detail_value(k: &str, v: &str) -> Result<String, String> {
    if k == "description" {
        return description(v);
    }
    let v = one_line(k, v)?;
    if v.is_empty() {
        return Ok(v);
    }
    match k {
        "series_index" if !number(&v) => fail("series_index must be a number like 3 or 2.5"),
        "language" if !language_tag(&v) => {
            fail("language must be a language code like en, ru or pt-BR")
        }
        "date" if !date(&v) => fail("date must be YYYY, YYYY-MM or YYYY-MM-DD"),
        "isbn" => epub::isbn(&v)
            .ok_or_else(|| "isbn is not a valid ISBN-10 or ISBN-13 (check digit)".into()),
        "asin" => Some(v.to_uppercase())
            .filter(|v| crate::sources::valid_asin(v))
            .ok_or_else(|| "asin must be 10 letters or digits".into()),
        _ => Ok(v),
    }
}
fn description(v: &str) -> Result<String, String> {
    if v.chars().count() > 20000 || v.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return fail("description must be plain text up to 20,000 characters");
    }
    Ok(v.trim().to_string())
}
fn details_json(d: &media::Details) -> Value {
    let mut d = d.clone();
    DETAILS
        .iter()
        .map(|k| (k.to_string(), json!(std::mem::take(detail(&mut d, k)))))
        .collect::<serde_json::Map<_, _>>()
        .into()
}
fn valid_text(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 250 && !s.chars().any(char::is_control)
}
fn audio(p: &Path) -> bool {
    p.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| AUDIO.contains(&x.to_ascii_lowercase().as_str()))
}
// Disc folders such as "CD 1" or "Disc 2" belong to the book above them.
fn disc(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    ["cd", "disc", "disk", "диск", "part", "часть"]
        .iter()
        .find_map(|w| n.strip_prefix(w))
        .is_some_and(|rest| {
            let rest = rest.trim_start_matches([' ', '_', '-', '.']);
            !rest.is_empty() && rest.chars().take_while(char::is_ascii_digit).count() > 0
        })
}

impl Server {
    pub fn message(&mut self, msg: &Value) -> Option<Value> {
        let id = msg.get("id").cloned();
        let method = msg["method"].as_str().unwrap_or("");
        // Notifications get no reply.
        let id = id?;
        let result = match method {
            "initialize" => {
                let asked = msg["params"]["protocolVersion"].as_str().unwrap_or("");
                let version = if VERSIONS.contains(&asked) {
                    asked
                } else {
                    VERSIONS[0]
                };
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "booksplice", "title": "BookSplice", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS,
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools() })),
            "tools/call" => {
                let name = msg["params"]["name"].as_str().unwrap_or("");
                let args = msg["params"]
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let known = tools()
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["name"] == name);
                if !known {
                    return Some(json!({"jsonrpc":"2.0","id":id,
                        "error":{"code":-32602,"message":format!("Unknown tool: {name}")}}));
                }
                let (value, error) = match self.call(name, &args) {
                    Ok(v) => (v, false),
                    Err(e) => (json!({ "error": e }), true),
                };
                Ok(json!({
                    "content": [{"type": "text", "text": serde_json::to_string_pretty(&value).unwrap()}],
                    "structuredContent": value,
                    "isError": error,
                }))
            }
            _ => Err((-32601, format!("Method not found: {method}"))),
        };
        Some(match result {
            Ok(r) => json!({"jsonrpc":"2.0","id":id,"result":r}),
            Err((code, message)) => {
                json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
            }
        })
    }

    fn call(&mut self, name: &str, a: &Value) -> Result<Value, String> {
        match name {
            "scan_library" => scan_library(a),
            "open_book" => self.open_book(a),
            "get_book" => Ok(summary(self.entry(a)?)),
            "find_metadata" => find_metadata(&self.entry(a)?.book, a),
            "update_book" => self.update_book(a),
            "find_covers" => find_covers(a),
            "build_m4b" => self.write(a, media::convert),
            "save_tags" => self.save_tags(a),
            "build_status" => Ok(status(self.entry(a)?)),
            "cancel_build" => {
                let e = self.entry(a)?;
                e.stop.store(true, Relaxed);
                Ok(status(e))
            }
            "scan_ebooks" => scan_ebooks(a),
            "convert_ebooks" => convert_ebooks(a),
            "open_ebook" => self.open_ebook(a),
            "get_ebook" => Ok(ebook_summary(self.ebook(a)?)),
            "find_ebook_details" => find_ebook_details(self.ebook(a)?, a),
            "update_ebook" => self.update_ebook(a),
            "save_ebook" => self.save_ebook(a),
            "close_ebook" => {
                let id = text(&a["ebook_id"]).unwrap_or("").to_string();
                self.ebooks.remove(&id).ok_or("Unknown ebook_id")?;
                Ok(json!({"closed": id}))
            }
            "close_book" => {
                let id = text(&a["book_id"]).unwrap_or("").to_string();
                let e = self.books.remove(&id).ok_or("Unknown book_id")?;
                e.stop.store(true, Relaxed);
                Ok(json!({"closed": id}))
            }
            _ => fail("Unknown tool"),
        }
    }
    fn entry(&self, a: &Value) -> Result<&Entry, String> {
        let id = text(&a["book_id"]).ok_or("book_id is required")?;
        self.books
            .get(id)
            .ok_or_else(|| format!("Unknown book_id {id}. Call open_book first."))
    }
    fn entry_mut(&mut self, a: &Value) -> Result<&mut Entry, String> {
        let id = text(&a["book_id"]).ok_or("book_id is required")?;
        self.books
            .get_mut(id)
            .ok_or_else(|| format!("Unknown book_id {id}. Call open_book first."))
    }

    fn ebook(&self, a: &Value) -> Result<&Ebook, String> {
        let id = text(&a["ebook_id"]).ok_or("ebook_id is required")?;
        self.ebooks
            .get(id)
            .ok_or_else(|| format!("Unknown ebook_id {id}. Call open_ebook first."))
    }
    fn open_ebook(&mut self, a: &Value) -> Result<Value, String> {
        let path = PathBuf::from(text(&a["path"]).ok_or("path is required")?);
        if !path.is_absolute() || !path.is_file() {
            return fail("path must be an absolute path to a book file");
        }
        if path.metadata().map_or(0, |m| m.len()) > EBOOK_LIMIT {
            return fail("The file is larger than 300 MB");
        }
        let data = std::fs::read(&path).map_err(|e| format!("Could not read the file: {e}"))?;
        let name = path
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned());
        let (data, book, from) = crate::ebook::read_book(data, &name).map_err(|(_, en)| en)?;
        self.next += 1;
        let id = format!("e{}", self.next);
        let meta = book.meta.clone();
        let issues = crate::check::check(&data, &book);
        let toc = book.toc.iter().map(|t| t.title.clone()).collect();
        let headings = crate::headings::improve(&data, &book);
        self.ebooks.insert(
            id.clone(),
            Ebook {
                path,
                data,
                book,
                from,
                meta,
                cover: None,
                saved: None,
                issues,
                toc,
                headings,
            },
        );
        let mut v = ebook_summary(&self.ebooks[&id]);
        v["ebook_id"] = json!(id);
        Ok(v)
    }
    fn update_ebook(&mut self, a: &Value) -> Result<Value, String> {
        let id = text(&a["ebook_id"])
            .ok_or("ebook_id is required")?
            .to_string();
        let e = self
            .ebooks
            .get(&id)
            .ok_or_else(|| format!("Unknown ebook_id {id}. Call open_ebook first."))?;
        // Validate everything first, then apply, so a bad value changes nothing.
        let mut m = e.meta.clone();
        for k in [
            "title",
            "series",
            "series_index",
            "language",
            "publisher",
            "date",
            "isbn",
        ] {
            let Some(v) = a.get(k).filter(|v| !v.is_null()) else {
                continue;
            };
            let v = v.as_str().ok_or(format!("{k} must be a string"))?;
            let v = one_line(k, v)?;
            let ok = match k {
                "title" => !v.is_empty(),
                "series_index" => v.is_empty() || number(&v),
                "language" => v.is_empty() || language_tag(&v),
                "date" => v.is_empty() || date(&v),
                "isbn" => v.is_empty() || epub::isbn(&v).is_some(),
                _ => true,
            };
            if !ok {
                return fail(match k {
                    "title" => "title cannot be empty",
                    "series_index" => "series_index must be a number like 3 or 2.5",
                    "language" => "language must be a language code like en, ru or pt-BR",
                    "date" => "date must be YYYY, YYYY-MM or YYYY-MM-DD",
                    _ => "isbn is not a valid ISBN-10 or ISBN-13 (check digit)",
                });
            }
            *match k {
                "title" => &mut m.title,
                "series" => &mut m.series,
                "series_index" => &mut m.series_index,
                "language" => &mut m.language,
                "publisher" => &mut m.publisher,
                "date" => &mut m.date,
                _ => &mut m.isbn,
            } = v;
        }
        for k in ["authors", "subjects"] {
            let Some(v) = a.get(k).filter(|v| !v.is_null()) else {
                continue;
            };
            let list = v
                .as_array()
                .ok_or(format!("{k} must be a list of strings"))?;
            if list.len() > 50 {
                return fail(format!("{k}: at most 50 entries"));
            }
            let mut out = vec![];
            for x in list {
                let x = one_line(
                    k,
                    x.as_str().ok_or(format!("{k} must be a list of strings"))?,
                )?;
                if !x.is_empty() && !out.contains(&x) {
                    out.push(x)
                }
            }
            if k == "authors" {
                m.authors = out
            } else {
                m.subjects = out
            }
        }
        if let Some(v) = a.get("description").filter(|v| !v.is_null()) {
            m.description = description(v.as_str().ok_or("description must be a string")?)?;
        }
        if m.series.is_empty() {
            m.series_index.clear();
        }
        let mut toc = e.toc.clone();
        if let Some(v) = a.get("toc").filter(|v| !v.is_null()) {
            let list = v.as_array().ok_or("toc must be a list")?;
            for x in list {
                let i = x["index"]
                    .as_u64()
                    .ok_or("each toc entry needs an index from open_ebook")?
                    as usize;
                let title = x["title"].as_str().ok_or("each toc entry needs a title")?;
                let title = one_line("toc title", title)?;
                if title.is_empty() {
                    return fail("a toc title cannot be empty");
                }
                *toc.get_mut(i)
                    .ok_or(format!("toc has no entry with index {i}"))? = title;
            }
        }
        let media = e.book.cover.as_ref().map(|c| c.media.clone());
        let cover = if let Some(p) = text(&a["cover_path"]).filter(|s| !s.is_empty()) {
            let bytes = std::fs::read(p).map_err(|e| format!("cover_path: {e}"))?;
            Some(crate::ebook::cover_for(&bytes, media.as_deref())?)
        } else if let Some(id) = a["cover_openlibrary_id"].as_u64() {
            let bytes = crate::covers::image_bytes(id)
                .ok_or("Could not download that Open Library cover")?;
            Some(crate::ebook::cover_for(&bytes, media.as_deref())?)
        } else if let Some(u) = text(&a["cover_url"]).filter(|s| !s.is_empty()) {
            let bytes = crate::catalog::cover(u)
                .ok_or("Could not download that cover; use a cover_url from find_ebook_details")?;
            Some(crate::ebook::cover_for(
                &checked_cover(bytes)?,
                media.as_deref(),
            )?)
        } else {
            None
        };
        let e = self.ebooks.get_mut(&id).unwrap();
        e.meta = m;
        e.toc = toc;
        if cover.is_some() {
            e.cover = cover;
        }
        if a["restore_cover"].as_bool() == Some(true) {
            e.cover = None;
        }
        // Later changes are not in the saved copy.
        e.saved = None;
        Ok(ebook_summary(e))
    }
    fn save_ebook(&mut self, a: &Value) -> Result<Value, String> {
        let out = PathBuf::from(text(&a["output"]).ok_or("output is required")?);
        if !out.is_absolute()
            || !out
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("epub"))
        {
            return fail("output must be an absolute path ending in .epub");
        }
        if out.exists() {
            return fail("output already exists. BookSplice never overwrites files.");
        }
        if !out.parent().is_some_and(Path::is_dir) {
            return fail("The output folder does not exist");
        }
        let id = text(&a["ebook_id"])
            .ok_or("ebook_id is required")?
            .to_string();
        let e = self
            .ebooks
            .get_mut(&id)
            .ok_or_else(|| format!("Unknown ebook_id {id}. Call open_ebook first."))?;
        if e.meta.title.trim().is_empty() {
            return fail("Set a title first");
        }
        crate::ebook::write(
            &e.data,
            &e.book,
            &e.meta,
            e.cover.as_ref(),
            Some(&e.toc),
            &out,
            false,
        )?;
        e.saved = Some(out.clone());
        let mut v = ebook_summary(e);
        v["saved"] = json!(out);
        v["verified"] = json!(true);
        Ok(v)
    }

    fn open_book(&mut self, a: &Value) -> Result<Value, String> {
        let paths: Vec<PathBuf> = a["paths"]
            .as_array()
            .ok_or("paths must be a list of files or folders")?
            .iter()
            .filter_map(|p| text(p).map(PathBuf::from))
            .collect();
        if paths.is_empty() || paths.iter().any(|p| !p.is_absolute()) {
            return fail("paths must be absolute file or folder paths");
        }
        let stop: Stop = Arc::new(AtomicBool::new(false));
        let (tracks, cover, skipped) = media::scan(paths, &stop, |_, _| {})?;
        let mut book = Book::default();
        book.add(tracks, cover);
        self.next += 1;
        let id = format!("b{}", self.next);
        self.books.insert(
            id.clone(),
            Entry {
                book,
                skipped,
                build: Arc::new(Mutex::new(Build {
                    state: "idle",
                    ..Default::default()
                })),
                stop: Arc::new(AtomicBool::new(false)),
            },
        );
        let mut v = summary(&self.books[&id]);
        v["book_id"] = json!(id);
        Ok(v)
    }

    fn update_book(&mut self, a: &Value) -> Result<Value, String> {
        let e = self.entry_mut(a)?;
        if e.build.lock().unwrap().state == "running" {
            return fail("A build is running for this book. Wait or cancel it first.");
        }
        let layout = layout(&e.book);
        // Validate everything first, then apply, so a bad value changes nothing.
        let mut fields = vec![];
        for k in ["title", "author", "narrator"] {
            if let Some(v) = a.get(k).filter(|v| !v.is_null()) {
                let v = v.as_str().ok_or(format!("{k} must be a string"))?;
                if !valid_text(v) {
                    return fail(format!("{k} must be 1–250 characters without line breaks"));
                }
                fields.push((k, v.trim().to_string()));
            }
        }
        let mut details = e.book.details.clone();
        for k in DETAILS {
            let Some(v) = a.get(k).filter(|v| !v.is_null()) else {
                continue;
            };
            let v = v.as_str().ok_or(format!("{k} must be a string"))?;
            *detail(&mut details, k) = detail_value(k, v)?;
        }
        if details.series.is_empty() {
            details.series_index.clear();
        }
        let mut chapters = vec![];
        for c in a["chapters"].as_array().into_iter().flatten() {
            let id = text(&c["id"]).ok_or("each chapter needs an id from get_book")?;
            let title = text(&c["title"]).ok_or("each chapter needs a title")?;
            if !layout.iter().any(|x| x.0 == id) {
                return fail(format!("Unknown chapter id {id}"));
            }
            if !valid_text(title) {
                return fail(format!(
                    "Chapter {id}: title must be 1–250 characters without line breaks"
                ));
            }
            chapters.push((id.to_string(), title.to_string()));
        }
        let cover = if let Some(p) = text(&a["cover_path"]).filter(|s| !s.is_empty()) {
            let bytes = std::fs::read(p).map_err(|e| format!("cover_path: {e}"))?;
            Some(checked_cover(bytes)?)
        } else if let Some(id) = a["cover_openlibrary_id"].as_u64() {
            let bytes = crate::covers::image_bytes(id)
                .ok_or("Could not download that Open Library cover")?;
            Some(checked_cover(bytes)?)
        } else if let Some(u) = text(&a["cover_url"]).filter(|s| !s.is_empty()) {
            let bytes = crate::catalog::cover(u)
                .ok_or("Could not download that cover; use a cover_url from find_metadata")?;
            Some(checked_cover(bytes)?)
        } else {
            None
        };
        let b = &mut e.book;
        b.details = details;
        for (k, v) in fields {
            match k {
                "title" => b.title = v,
                "author" => b.author = v,
                _ => b.narrator = v,
            }
        }
        for (id, title) in chapters {
            let original = layout.iter().find(|x| x.0 == id).map(|x| x.2.as_str());
            if original == Some(title.as_str()) {
                b.renames.remove(&id);
            } else {
                b.renames.insert(id, title);
            }
        }
        if let Some(c) = cover {
            b.cover = c;
        }
        if a["remove_cover"].as_bool() == Some(true) {
            b.cover.clear();
        }
        Ok(summary(e))
    }

    fn save_tags(&mut self, a: &Value) -> Result<Value, String> {
        let b = &self.entry(a)?.book;
        let one = matches!(&b.tracks[..], [t] if t.path.extension().and_then(|x| x.to_str())
            .is_some_and(|x| ["m4b", "m4a", "mp4"].contains(&x.to_ascii_lowercase().as_str())));
        if !one {
            return fail("save_tags needs a book made of one M4B, M4A or MP4 file. Use build_m4b.");
        }
        if !b.renames.is_empty() {
            return fail("Chapter titles were changed, and save_tags copies chapters as they are. Use build_m4b.");
        }
        self.write(a, media::retag)
    }
    fn write(&mut self, a: &Value, how: Writer) -> Result<Value, String> {
        let out = PathBuf::from(text(&a["output"]).ok_or("output is required")?);
        if !out.is_absolute() || out.extension().and_then(|x| x.to_str()) != Some("m4b") {
            return fail("output must be an absolute path ending in .m4b");
        }
        if out.exists() {
            return fail("output already exists. BookSplice never overwrites files.");
        }
        if !out.parent().is_some_and(Path::is_dir) {
            return fail("The output folder does not exist");
        }
        let e = self.entry_mut(a)?;
        if !valid_text(&e.book.title) {
            return fail("Set a book title first");
        }
        {
            let mut b = e.build.lock().unwrap();
            if b.state == "running" {
                return fail("A build is already running for this book");
            }
            *b = Build {
                state: "running",
                message: "Starting".into(),
                progress: 0.,
                output: out.clone(),
            };
        }
        e.stop = Arc::new(AtomicBool::new(false));
        let (book, stop, build) = (e.book.clone(), e.stop.clone(), e.build.clone());
        std::thread::spawn(move || {
            let report = build.clone();
            let progress = Box::new(move |m, p| {
                let mut b = report.lock().unwrap();
                b.message = m;
                b.progress = p;
            });
            let result = how(&book, &out, &stop, progress);
            let mut b = build.lock().unwrap();
            match result {
                Ok(()) => {
                    b.state = "done";
                    b.progress = 1.;
                    b.message = "M4B saved and verified".into();
                }
                Err(m) => {
                    b.state = if stop.load(Relaxed) {
                        "cancelled"
                    } else {
                        "failed"
                    };
                    b.message = m;
                }
            }
        });
        Ok(status(e))
    }
}

// media::convert or media::retag.
type Writer = fn(&Book, &Path, &Stop, Box<dyn Fn(String, f32)>) -> media::Result<()>;
const EBOOK_LIMIT: u64 = 300 << 20;
fn one_line(k: &str, v: &str) -> Result<String, String> {
    if v.chars().count() > 500 || v.chars().any(char::is_control) {
        return fail(format!("{k}: up to 500 characters on one line"));
    }
    Ok(v.split_whitespace().collect::<Vec<_>>().join(" "))
}
fn number(s: &str) -> bool {
    let (a, b) = s.split_once('.').unwrap_or((s, "0"));
    !a.is_empty()
        && a.len() <= 6
        && a.bytes().all(|c| c.is_ascii_digit())
        && !b.is_empty()
        && b.len() <= 3
        && b.bytes().all(|c| c.is_ascii_digit())
}
fn language_tag(s: &str) -> bool {
    let mut parts = s.split('-');
    parts
        .next()
        .is_some_and(|p| (2..=3).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_alphabetic()))
        && parts.all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_alphanumeric()))
}
fn date(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    match b.len() {
        4 => digits(0..4),
        7 => digits(0..4) && b[4] == b'-' && digits(5..7),
        10 => digits(0..4) && b[4] == b'-' && digits(5..7) && b[7] == b'-' && digits(8..10),
        _ => false,
    }
}
fn meta_json(m: &epub::Meta) -> Value {
    json!({"title": m.title, "authors": m.authors, "series": m.series, "series_index": m.series_index,
        "language": m.language, "publisher": m.publisher, "date": m.date, "isbn": m.isbn,
        "subjects": m.subjects, "description": m.description})
}
fn ebook_summary(e: &Ebook) -> Value {
    let a = &e.book.meta;
    let m = &e.meta;
    let mut changed: Vec<&str> = [
        ("title", a.title != m.title),
        ("authors", a.authors != m.authors),
        ("series", a.series != m.series),
        ("series_index", a.series_index != m.series_index),
        ("language", a.language != m.language),
        ("publisher", a.publisher != m.publisher),
        ("date", a.date != m.date),
        (
            "isbn",
            epub::isbn(&a.isbn).unwrap_or(a.isbn.clone())
                != epub::isbn(&m.isbn).unwrap_or(m.isbn.clone()),
        ),
        ("subjects", a.subjects != m.subjects),
        (
            "description",
            a.description
                .split_whitespace()
                .ne(m.description.split_whitespace()),
        ),
    ]
    .into_iter()
    .filter(|x| x.1)
    .map(|x| x.0)
    .collect();
    if e.book.toc.iter().zip(&e.toc).any(|(a, b)| a.title != *b) {
        changed.push("toc")
    }
    if e.cover.is_some() {
        changed.push("cover")
    }
    let cover = crate::ebook::cover_of(&e.data, &e.book);
    let size = image::ImageReader::new(std::io::Cursor::new(
        e.cover.as_ref().map_or(&cover[..], |c| &c.0[..]),
    ))
    .with_guessed_format()
    .ok()
    .and_then(|r| r.into_dimensions().ok());
    let mut warnings = vec![];
    if m.authors.is_empty() {
        warnings.push("No author".to_string())
    }
    if !m.isbn.is_empty() && epub::isbn(&m.isbn).is_none() {
        warnings.push("The ISBN check digit does not match".into())
    }
    if size.is_some_and(|(w, h)| w.max(h) < 600) {
        warnings.push("The cover is smaller than 600 pixels".into())
    }
    // The quick check: XML, missing files, broken links, contents, cover.
    for i in &e.issues {
        if i.kind != "cover" || e.cover.is_none() {
            warnings.push(i.en.clone())
        }
    }
    if !e.book.damaged.is_empty() {
        warnings.push(format!(
            "Already damaged in the source and copied as is: {}",
            e.book.damaged.join(", ")
        ))
    }
    json!({
        "path": e.path,
        "converted_from": e.from,
        "epub_version": e.book.version,
        "size_mb": (e.data.len() as f64 / 104857.6).round() / 10.,
        "metadata": meta_json(m),
        "changed": changed,
        "cover": size.map(|(w, h)| json!({"width": w, "height": h, "new": e.cover.is_some()})),
        "toc": e.book.toc.iter().enumerate().take(300).map(|(i, t)| {
            let mut v = json!({"index": i, "title": e.toc[i], "depth": t.depth});
            if let Some(h) = e.headings[i].as_ref().filter(|h| **h != e.toc[i]) {
                v["heading"] = json!(h);
            }
            v
        }).collect::<Vec<_>>(),
        "toc_entries": e.book.toc.len(),
        "warnings": warnings,
        "saved": e.saved,
        "hint": if e.saved.is_some() {
            "Saved and verified. The source file is unchanged; close_ebook when done."
        } else if changed.is_empty() && e.from.is_none() {
            "Nothing to save yet."
        } else {
            "Call save_ebook with a new .epub path to write the changes."
        },
    })
}
fn ebook_format(p: &Path) -> Option<&'static str> {
    let n = p.file_name()?.to_string_lossy().to_lowercase();
    if n.ends_with(".epub") {
        Some("epub")
    } else if n.ends_with(".fb2") || n.ends_with(".fb2.zip") {
        Some("fb2")
    } else {
        // Text documents (TXT, RTF, HTML, DOCX, ODT) open one by one but are not
        // scanned: most of them in a folder tree are not books.
        ["kepub", "fb3", "cbz", "mobi", "azw3", "azw", "prc", "kfx"]
            .into_iter()
            .find(|e| n.ends_with(&format!(".{e}")))
    }
}
fn scan_ebooks(a: &Value) -> Result<Value, String> {
    let root = PathBuf::from(text(&a["root"]).ok_or("root is required")?);
    if !root.is_absolute() || !root.is_dir() {
        return fail("root must be an absolute path to a folder");
    }
    let depth = a["max_depth"].as_u64().unwrap_or(6).min(12) as usize;
    let mut files = vec![];
    let mut truncated = false;
    fn walk(dir: &Path, depth: usize, files: &mut Vec<PathBuf>, truncated: &mut bool) {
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
            if files.len() >= BOOK_LIMIT {
                *truncated = true;
                return;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(kind) = e.file_type() else { continue };
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            if kind.is_file() && ebook_format(&e.path()).is_some() {
                files.push(e.path())
            } else if kind.is_dir() {
                if depth == 0 {
                    *truncated = true
                } else {
                    walk(&e.path(), depth - 1, files, truncated)
                }
            }
        }
    }
    walk(&root, depth, &mut files, &mut truncated);
    // Several files at a time: most of the time goes to reading them.
    let workers = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(8);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<Mutex<Value>> = files.iter().map(|_| Mutex::new(Value::Null)).collect();
    std::thread::scope(|sc| {
        for _ in 0..workers {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Relaxed);
                let Some(p) = files.get(i) else { break };
                *slots[i].lock().unwrap() = describe_ebook(p);
            });
        }
    });
    let books: Vec<Value> = slots.into_iter().map(|m| m.into_inner().unwrap()).collect();
    Ok(json!({"root": root, "ebooks": books, "count": books.len(), "truncated": truncated}))
}
// Books in other formats to EPUB files, a slice of them per call.
fn convert_ebooks(a: &Value) -> Result<Value, String> {
    let paths: Vec<PathBuf> = a["paths"]
        .as_array()
        .ok_or("paths is required")?
        .iter()
        .map(|p| p.as_str().map(PathBuf::from).ok_or("paths must be strings"))
        .collect::<Result<_, _>>()?;
    if paths.is_empty() || paths.iter().any(|p| !p.is_absolute() || !p.exists()) {
        return fail("paths must be absolute paths of existing folders or book files");
    }
    let dest = match text(&a["output_dir"]).filter(|s| !s.is_empty()) {
        Some(d) => {
            let d = PathBuf::from(d);
            if !d.is_absolute() || d.parent().is_none_or(|p| !p.is_dir()) {
                return fail("output_dir must be an absolute path whose parent folder exists");
            }
            Some(d)
        }
        None => None,
    };
    let start = a["start"].as_u64().unwrap_or(0) as usize;
    let limit = a["limit"].as_u64().unwrap_or(100).clamp(1, 1000) as usize;
    let (found, cut) = crate::batch::collect(&paths);
    let jobs = crate::batch::plan(&found, dest.as_deref());
    let slice = jobs
        .get(start.min(jobs.len())..(start + limit).min(jobs.len()))
        .unwrap_or(&[]);
    let results = crate::batch::slots(slice.len());
    crate::batch::run(slice, &AtomicBool::new(false), &|i, o| {
        results.lock().unwrap()[i] = Some(o)
    });
    let results = results.into_inner().unwrap();
    let (converted, skipped, failed) = crate::batch::counts(&results);
    let list: Vec<Value> = slice
        .iter()
        .zip(&results)
        .map(|(j, r)| {
            let mut v = json!({"source": j.source, "output": j.out});
            match r {
                Some(crate::batch::Outcome::Done(from, issues)) => {
                    v["status"] = json!("converted");
                    v["from"] = json!(from);
                    v["warnings"] = json!(issues.iter().map(|i| &i.en).collect::<Vec<_>>());
                }
                Some(crate::batch::Outcome::Exists) => {
                    v["status"] = json!("skipped");
                    v["reason"] = json!("A file with the output name already exists");
                }
                Some(crate::batch::Outcome::Failed(_, en)) => {
                    v["status"] = json!("failed");
                    v["error"] = json!(en);
                }
                None => v["status"] = json!("not started"),
            }
            v
        })
        .collect();
    let next = start + slice.len();
    let mut out = json!({
        "books_found": jobs.len(),
        "start": start,
        "converted": converted,
        "skipped": skipped,
        "failed": failed,
        "results": list,
        "truncated": cut,
    });
    if next < jobs.len() {
        out["next_start"] = json!(next);
        out["hint"] = json!("Call convert_ebooks again with the same paths and output_dir and start = next_start for the rest.");
    }
    Ok(out)
}
fn describe_ebook(p: &Path) -> Value {
    let format = ebook_format(p).unwrap_or("");
    let len = p.metadata().map_or(0, |m| m.len());
    let mut v =
        json!({"path": p, "format": format, "size_mb": (len as f64 / 104857.6).round() / 10.});
    if len > EBOOK_LIMIT {
        v["error"] = json!("larger than 300 MB");
        return v;
    }
    let read = std::fs::read(p).map_err(|e| e.to_string()).and_then(|d| {
        let name = p
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned());
        if let Some(r) = crate::pack::describe(&d, &name, false) {
            r.map(|m| (m, None, None)).map_err(|e| match e {
                epub::Error::Broken(s) => s,
                e => e.message(false),
            })
        } else {
            epub::open(&d)
                .map(|b| (b.meta, Some(b.version), Some(b.cover.is_some())))
                .map_err(|e| e.message(false))
        }
    });
    match read {
        Ok((m, version, cover)) => {
            let mut problems = vec![];
            if m.title.trim().is_empty() {
                problems.push("no title")
            }
            if m.authors.is_empty() {
                problems.push("no author")
            }
            if !m.isbn.is_empty() && epub::isbn(&m.isbn).is_none() {
                problems.push("invalid ISBN")
            }
            if cover == Some(false) {
                problems.push("no cover")
            }
            if version.is_none() {
                problems.push("not EPUB")
            }
            v["title"] = json!(m.title);
            v["authors"] = json!(m.authors);
            v["series"] = json!(m.series);
            v["series_index"] = json!(m.series_index);
            v["language"] = json!(m.language);
            v["isbn"] = json!(m.isbn);
            v["epub_version"] = json!(version);
            v["problems"] = json!(problems);
        }
        Err(e) => v["error"] = json!(e),
    }
    v
}
fn find_ebook_details(e: &Ebook, a: &Value) -> Result<Value, String> {
    let pick = |k: &str, have: &str| {
        text(&a[k])
            .map(str::to_string)
            .unwrap_or_else(|| have.to_string())
    };
    let q = crate::catalog::Query {
        title: pick("title", &e.meta.title),
        author: pick("author", e.meta.authors.first().map_or("", |s| s.as_str())),
        isbn: pick("isbn", &e.meta.isbn),
        language: e.meta.language.clone(),
    };
    // Names for chapters that the contents only number.
    let now: Vec<String> = e
        .toc
        .iter()
        .zip(&e.headings)
        .map(|(t, h)| h.as_ref().unwrap_or(t).clone())
        .collect();
    let names = if crate::headings::unnamed(&e.book).is_empty() {
        vec![]
    } else {
        crate::sources::audio_titles(&q.title, &q.author, &q.language)
            .iter()
            .map(|a| crate::headings::from_audio(&e.book, &now, a))
            .find(|n| n.iter().any(|x| x.is_some()))
            .unwrap_or_default()
    };
    let toc: Vec<Value> = names
        .into_iter()
        .enumerate()
        .filter_map(|(i, n)| Some(json!({"index": i, "title": n?})))
        .collect();
    let found =
        crate::catalog::search(&q).ok_or("The catalogs did not answer. Try again later.")?;
    Ok(json!({
        "results": found.iter().map(|f| {
            let mut r = json!({"source": f.source, "link": f.link, "metadata": meta_json(&f.meta)});
            if !f.cover.is_empty() {
                r["cover_url"] = json!(f.cover);
            }
            r
        }).collect::<Vec<_>>(),
        "toc": toc,
        "hint": "toc has chapter names from the Audible edition for update_ebook, when the contents only number them. Results are suggestions for this edition or a similar one. Copy only the fields you trust into update_ebook; check ISBN and series against the book itself. A cover_url can go to update_ebook when the book has no cover or a small one."
    }))
}

fn checked_cover(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    let jpeg = bytes.starts_with(&[255, 216, 255]);
    let png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
    if !(jpeg || png) || bytes.len() > 10 << 20 {
        return fail("The cover must be a JPEG or PNG up to 10 MB");
    }
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_dimensions()
        .map_err(|_| "The cover image cannot be read")?;
    if w < 300 || h < 300 {
        return fail(format!("The cover is {w}×{h}; use at least 300×300"));
    }
    Ok(bytes)
}

fn layout(b: &Book) -> Vec<(String, f64, String)> {
    media::chapter_list(b, &b.tracks.iter().map(|t| t.seconds).collect::<Vec<_>>())
}
fn durations(b: &Book, layout: &[(String, f64, String)]) -> Vec<f64> {
    (0..layout.len())
        .map(|i| layout.get(i + 1).map_or_else(|| b.seconds(), |x| x.1) - layout[i].1)
        .collect()
}
fn tag_asin(b: &Book) -> Option<String> {
    if crate::sources::valid_asin(&b.details.asin) {
        return Some(b.details.asin.clone());
    }
    b.tracks.iter().find_map(|t| {
        t.extra
            .iter()
            .find(|(k, v)| k == "asin" && crate::sources::valid_asin(v))
            .map(|(_, v)| v.clone())
    })
}

fn summary(e: &Entry) -> Value {
    let b = &e.book;
    let layout = layout(b);
    let lens = durations(b, &layout);
    let chapters: Vec<Value> = layout
        .iter()
        .zip(&lens)
        .enumerate()
        .map(|(i, ((id, start, original), len))| {
            let title = b.renames.get(id).unwrap_or(original);
            json!({"id": id, "position": i + 1, "start": media::clock(*start),
                "seconds": len.round() as u64, "title": title, "renamed": title != original})
        })
        .collect();
    let tracks: Vec<Value> = b
        .tracks
        .iter()
        .map(|t| {
            json!({"file": t.path, "seconds": t.seconds.round() as u64, "codec": t.codec,
                "title": t.title, "chapters": t.chapters.len()})
        })
        .collect();
    let language = b.tracks.first().map_or("", |t| t.language.as_str());
    json!({
        "title": b.title,
        "author": b.author,
        "narrator": b.narrator,
        "language": crate::sources::detect(language, &b.title, &b.author),
        "asin": tag_asin(b),
        "details": details_json(&b.details),
        "duration": media::clock(b.seconds()),
        "seconds": b.seconds().round() as u64,
        "cover": !b.cover.is_empty(),
        "lossless_copy": b.copy_audio(),
        "tracks": tracks,
        "skipped_files": e.skipped,
        "chapters": chapters,
        "build": status(e)["build"],
    })
}

fn status(e: &Entry) -> Value {
    let b = e.build.lock().unwrap();
    json!({"build": {"state": b.state, "progress": (b.progress * 100.).round() / 100.,
        "message": b.message, "output": b.output}})
}

fn scan_library(a: &Value) -> Result<Value, String> {
    let root = PathBuf::from(text(&a["root"]).ok_or("root is required")?);
    if !root.is_absolute() || !root.is_dir() {
        return fail("root must be an absolute path to a folder");
    }
    let depth = a["max_depth"].as_u64().unwrap_or(6).min(12) as usize;
    let mut books = vec![];
    let mut truncated = false;
    fn walk(dir: &Path, depth: usize, books: &mut Vec<Value>, truncated: &mut bool) {
        if books.len() >= BOOK_LIMIT {
            *truncated = true;
            return;
        }
        let Ok(items) = std::fs::read_dir(dir) else {
            return;
        };
        let mut files = vec![];
        let mut dirs = vec![];
        for e in items.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(kind) = e.file_type() else { continue };
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                dirs.push(e.path())
            } else if kind.is_file() {
                files.push(e.path())
            }
        }
        dirs.sort_by(|a, b| natord::compare(&a.to_string_lossy(), &b.to_string_lossy()));
        let audio_files: Vec<&PathBuf> = files.iter().filter(|p| audio(p)).collect();
        let discs: Vec<&PathBuf> = dirs
            .iter()
            .filter(|d| disc(&d.file_name().unwrap_or_default().to_string_lossy()))
            .filter(|d| std::fs::read_dir(d).is_ok_and(|r| r.flatten().any(|e| audio(&e.path()))))
            .collect();
        let mut parts: Vec<PathBuf> = vec![];
        let mut count = audio_files.len();
        let mut size: u64 = audio_files
            .iter()
            .filter_map(|p| p.metadata().ok())
            .map(|m| m.len())
            .sum();
        if !discs.is_empty() {
            for d in &discs {
                for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                    if audio(&e.path()) {
                        count += 1;
                        size += e.metadata().map_or(0, |m| m.len());
                    }
                }
            }
            parts.extend(discs.iter().map(|d| (*d).clone()));
        }
        if count > 0 {
            if !audio_files.is_empty() {
                parts.insert(0, dir.to_path_buf());
            }
            let m4b: Vec<&PathBuf> = files
                .iter()
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("m4b")))
                .collect();
            let images = files.iter().any(|p| {
                p.extension().and_then(|x| x.to_str()).is_some_and(|x| {
                    matches!(x.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png")
                })
            });
            books.push(json!({
                "folder": dir,
                "paths": if discs.is_empty() { vec![dir.to_path_buf()] } else { parts },
                "audio_files": count,
                "size_mb": (size as f64 / 1048576.).round(),
                "m4b_files": m4b,
                // Only finished books here: nothing to build.
                "already_m4b": !m4b.is_empty() && m4b.len() == count,
                "cover_image": images,
            }));
        }
        if depth == 0 {
            if !dirs.is_empty() {
                *truncated = true;
            }
            return;
        }
        for d in &dirs {
            if !discs.contains(&d) {
                walk(d, depth - 1, books, truncated);
            }
        }
    }
    walk(&root, depth, &mut books, &mut truncated);
    Ok(json!({"root": root, "books": books, "count": books.len(), "truncated": truncated}))
}

fn find_metadata(b: &Book, a: &Value) -> Result<Value, String> {
    let layout = layout(b);
    let lens = durations(b, &layout);
    let title = text(&a["title"])
        .filter(|s| !s.is_empty())
        .unwrap_or(&b.title);
    let author = text(&a["author"])
        .filter(|s| !s.is_empty())
        .unwrap_or(&b.author);
    let asin = text(&a["asin"])
        .filter(|s| !s.is_empty())
        .map(str::to_uppercase)
        .or_else(|| tag_asin(b));
    if asin
        .as_deref()
        .is_some_and(|s| !crate::sources::valid_asin(s))
    {
        return fail("asin must be 10 letters or digits");
    }
    let language = crate::sources::detect(
        b.tracks.first().map_or("", |t| t.language.as_str()),
        title,
        author,
    );
    let request = json!({"chapters": layout.iter().zip(&lens).enumerate().map(|(i, ((id, _, _), len))|
        json!({"id": id, "position": i + 1, "seconds": len.round() as u64})).collect::<Vec<_>>()});
    let d = crate::sources::direct(asin.as_deref(), &language, title, author, &lens);
    let mut suggestions: Vec<Value> = vec![];
    let mut source = Value::Null;
    if let Some(au) = &d.audible {
        suggestions.extend(crate::sources::fields(au, b.seconds()));
        if let Some(f) = &au.book {
            let link = crate::sources::product_url(&au.asin, au.region);
            let reason = format!("Audible edition {}.", au.asin);
            suggestions.extend(detail_suggestions(&f.details, &f.cover, &reason, &link));
        }
        if let Some(al) = &au.aligned {
            suggestions.extend(crate::sources::changes(&request, al, &au.asin, au.region));
            source = json!({"catalog": "Audible", "asin": au.asin, "region": au.region});
        }
    }
    if source.is_null() {
        if let Some(r) = &d.release {
            let name = format!("MusicBrainz release {}", r.title);
            suggestions.extend(crate::sources::aligned_changes(
                &request,
                &r.aligned,
                &crate::sources::release_url(&r.id),
                |x| {
                    if x.first == x.last {
                        format!("{name}, track {}", x.first)
                    } else {
                        format!("{name}, tracks {}–{} merged by duration", x.first, x.last)
                    }
                },
            ));
            source = json!({"catalog": "MusicBrainz", "release": r.id, "title": r.title, "date": r.date});
        }
    }
    let mut messages = d.messages;
    let mut litres = Value::Null;
    let cyrillic = |s: &str| s.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
    if language == "ru" || cyrillic(title) {
        let r = crate::litres::find(title, author, &lens);
        let timed = suggestions.iter().any(|s| s["position"].is_u64());
        if !r.answered {
            messages.push("LitRes did not answer. Try again later.".into());
        }
        if let Some(e) = &r.edition {
            let known: Vec<Value> = suggestions.iter().map(|s| s["id"].clone()).collect();
            let m = &e.found.meta;
            let reason = if e.exact {
                format!(
                    "LitRes edition; all {} files have the lengths of this book's chapters.",
                    e.files
                )
            } else {
                format!(
                    "LitRes edition with the same runtime, {}.",
                    media::clock(e.seconds)
                )
            };
            let mut list: Vec<Value> = [
                ("title", m.title.clone()),
                ("author", m.authors.join(", ")),
                ("narrator", e.narrator.clone()),
            ]
            .into_iter()
            .filter(|x| !x.1.is_empty())
            .map(|(id, v)| json!({"id": id, "value": v, "reason": reason, "source": e.found.link}))
            .collect();
            let details = media::Details {
                series: m.series.clone(),
                series_index: m.series_index.clone(),
                language: m.language.clone(),
                publisher: m.publisher.clone(),
                date: m.date.clone(),
                isbn: epub::isbn(&m.isbn).unwrap_or_default(),
                description: m.description.clone(),
                ..Default::default()
            };
            list.extend(detail_suggestions(
                &details,
                &e.found.cover,
                &reason,
                &e.found.link,
            ));
            // An Audible edition found above goes first.
            suggestions.extend(list.into_iter().filter(|s| !known.contains(&s["id"])));
        } else if let Some(e) = &r.other {
            messages.push(format!(
                "LitRes has another edition: “{}”, {}, {} files, {}. This book lasts {}, so its fields were not used.",
                e.found.meta.title, e.found.link, e.files, media::clock(e.seconds), media::clock(b.seconds())
            ));
        }
        if let Some(c) = &r.contents {
            litres = json!({"source": c.link, "entries": c.entries.iter().take(500)
                .map(|x| json!({"title": x.title, "depth": x.depth})).collect::<Vec<_>>()});
            match &c.titles {
                Some((titles, score)) if !timed => {
                    let sure = *score >= 0.7;
                    for (i, (t, (id, ..))) in titles.iter().zip(&layout).enumerate() {
                        suggestions.push(json!({"id": id, "position": i + 1, "value": t,
                            "source": c.link, "basis": if sure { "text_length" } else { "order" },
                            "reason": format!("Contents of the LitRes ebook, entry by entry. Text and audio lengths agree at {score:.2} (1 is exact).")}));
                    }
                }
                None if !timed => messages.push(
                    "The contents of the LitRes ebook do not line up with the lengths of these chapters, so no titles are suggested. See litres_contents.".into(),
                ),
                _ => {}
            }
        }
    }
    // Chapter ids map to update_book. Order-only matches need a human check.
    for s in &mut suggestions {
        s["confidence"] = json!(if s["basis"] == "text_length" {
            "text_length"
        } else if s.get("basis").is_some() {
            "order_only"
        } else if s.get("duration").is_some() {
            "duration_match"
        } else {
            "edition_fields"
        });
    }
    Ok(json!({
        "found": !suggestions.is_empty(),
        "source": source,
        "suggestions": suggestions,
        "messages": messages,
        "litres_contents": litres,
        "musicbrainz_busy": d.busy,
        "hint": if suggestions.is_empty() && d.busy {
            "MusicBrainz did not answer (it is often busy). Wait a minute and call find_metadata again, or pass the Audible asin of the exact edition."
        } else if suggestions.is_empty() {
            "Nothing matched by duration. Search the web for the exact edition (publisher, narrator, runtime), then call find_metadata again with its Audible asin, or set titles with update_book."
        } else {
            "Review the suggestions, then pass the ones you accept to update_book: fields under their id, and chapters as {id, title}. A LitRes series can be the publisher's own line of books, and its date is the year of the text. Listen to a few chapters before you trust text_length or order_only titles."
        },
    }))
}

fn detail_suggestions(d: &media::Details, cover: &str, reason: &str, source: &str) -> Vec<Value> {
    let mut d = d.clone();
    DETAILS
        .iter()
        .map(|k| (*k, std::mem::take(detail(&mut d, k))))
        .chain([("cover_url", cover.to_string())])
        .filter(|(k, v)| {
            !v.is_empty() && (*k == "cover_url" || detail_value(k, v).is_ok_and(|x| !x.is_empty()))
        })
        .map(|(k, v)| json!({"id": k, "value": v, "reason": reason, "source": source}))
        .collect()
}

fn find_covers(a: &Value) -> Result<Value, String> {
    let query = text(&a["query"]).ok_or("query is required")?;
    if !valid_text(query) {
        return fail("query must be 1–250 characters");
    }
    let works = crate::covers::works(query).ok_or("Open Library is unavailable")?;
    let found: Vec<Value> = works
        .iter()
        .filter(|w| w.cover > 0)
        .map(|w| {
            json!({"openlibrary_cover_id": w.cover, "work": w.name,
            "preview": format!("https://covers.openlibrary.org/b/id/{}-M.jpg", w.cover)})
        })
        .collect();
    Ok(json!({"covers": found,
        "hint": "Pass openlibrary_cover_id to update_book as cover_openlibrary_id, or a local image as cover_path."}))
}

const INSTRUCTIONS: &str = "BookSplice turns folders of audiobook parts into one M4B per book with chapters, \
metadata and a cover. Typical flow: scan_library on the library folder; for each book open_book with its paths; \
find_metadata (Audible, MusicBrainz and, for Russian books, LitRes, matched by durations); review suggestions and apply the ones you \
trust with update_book (order_only and text_length chapter suggestions need care); optionally find_covers and set one; \
build_m4b to a new .m4b path, then poll build_status until done. To change only the tags or the cover of a finished M4B, use save_tags instead: \
it writes a checked copy without building again. Source files are never changed or deleted and \
existing files are never overwritten. Ask the user before deleting or moving anything yourself.

Ebooks (EPUB, and FB2, FB3, MOBI, AZW3, KFX, DOCX, ODT, RTF, TXT, HTML and CBZ converted to EPUB): scan_ebooks lists books with their metadata and problems; open_ebook reads one; find_ebook_details searches Open Library (with the series from Audible) and, for Russian books, LitRes and FantLab by ISBN or title and author; update_ebook sets title, authors, series, number, language, publisher, date, ISBN, genres, description and cover; save_ebook writes a new, verified .epub (never over the source or another file).";

fn tools() -> Value {
    let id = json!({"type": "string", "description": "Book id returned by open_book"});
    let only_id = json!({"type": "object", "properties": {"book_id": id}, "required": ["book_id"]});
    let ebook_id = json!({"type": "string", "description": "Ebook id returned by open_ebook"});
    let ebook_only =
        json!({"type": "object", "properties": {"ebook_id": ebook_id}, "required": ["ebook_id"]});
    json!([
        {"name": "scan_library", "title": "Scan audiobook library",
         "description": "Find audiobooks in a folder tree: every folder with audio files (disc folders like CD 1, CD 2 are merged into their book). Reads no audio, only file names and sizes. Reports existing .m4b files.",
         "annotations": {"readOnlyHint": true},
         "inputSchema": {"type": "object", "properties": {
            "root": {"type": "string", "description": "Absolute path of the library folder"},
            "max_depth": {"type": "integer", "minimum": 0, "maximum": 12, "description": "Folder levels to descend, default 6"}},
          "required": ["root"]}},
        {"name": "open_book", "title": "Open a book",
         "description": "Read audio files or folders as one book: tags, durations, embedded chapters and cover. Returns book_id, metadata and the chapter list with ids.",
         "annotations": {"readOnlyHint": true},
         "inputSchema": {"type": "object", "properties": {
            "paths": {"type": "array", "items": {"type": "string"}, "minItems": 1,
                      "description": "Absolute file or folder paths, usually the paths from scan_library"}},
          "required": ["paths"]}},
        {"name": "get_book", "title": "Show a book", "description": "Current metadata, chapters, cover and build state of an open book.",
         "annotations": {"readOnlyHint": true}, "inputSchema": only_id},
        {"name": "find_metadata", "title": "Find edition metadata",
         "description": "Look up the edition in Audible (by ASIN from the tags or argument, otherwise by title, author and runtime) and MusicBrainz, and match chapter titles to the book's chapters by duration. For Russian books also LitRes: the audiobook with the same runtime (fields, series, ISBN, description, cover) and chapter titles from the contents of its ebook, checked against chapter lengths. Returns suggestions only; nothing is changed.",
         "annotations": {"readOnlyHint": true, "openWorldHint": true},
         "inputSchema": {"type": "object", "properties": {
            "book_id": id,
            "asin": {"type": "string", "description": "Audible ASIN of the exact edition, if known"},
            "title": {"type": "string", "description": "Title to search instead of the current one"},
            "author": {"type": "string", "description": "Author to search instead of the current one"}},
          "required": ["book_id"]}},
        {"name": "update_book", "title": "Change book metadata",
         "description": "Set title, author, narrator, series, description, date, ISBN and other details, chapter titles (by chapter id) and the cover of an open book. Only the fields given change; an empty string clears a detail. Changes apply to the M4B saved next by build_m4b or save_tags; source files are untouched. All values are validated before anything changes.",
         "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true},
         "inputSchema": {"type": "object", "properties": {
            "book_id": id,
            "title": {"type": "string"}, "author": {"type": "string"}, "narrator": {"type": "string"},
            "series": {"type": "string"},
            "series_index": {"type": "string", "description": "Number in the series, like 3 or 2.5"},
            "language": {"type": "string", "description": "Language code like en, ru or pt-BR"},
            "publisher": {"type": "string"},
            "date": {"type": "string", "description": "YYYY, YYYY-MM or YYYY-MM-DD"},
            "isbn": {"type": "string", "description": "ISBN-10 or ISBN-13 with a valid check digit"},
            "asin": {"type": "string", "description": "Audible ASIN"},
            "copyright": {"type": "string"},
            "description": {"type": "string", "description": "Plain text; paragraphs separated by blank lines"},
            "chapters": {"type": "array", "items": {"type": "object", "properties": {
                "id": {"type": "string"}, "title": {"type": "string"}}, "required": ["id", "title"]}},
            "cover_path": {"type": "string", "description": "Absolute path of a JPEG or PNG, at least 300×300"},
            "cover_openlibrary_id": {"type": "integer", "description": "Cover id from find_covers"},
            "cover_url": {"type": "string", "description": "cover_url suggested by find_metadata (Audible or LitRes)"},
            "remove_cover": {"type": "boolean"}},
          "required": ["book_id"]}},
        {"name": "find_covers", "title": "Find covers",
         "description": "Search Open Library for book covers. Returns cover ids with preview URLs.",
         "annotations": {"readOnlyHint": true, "openWorldHint": true},
         "inputSchema": {"type": "object", "properties": {
            "query": {"type": "string", "description": "Title and author"}}, "required": ["query"]}},
        {"name": "build_m4b", "title": "Build M4B",
         "description": "Start building one M4B with chapters, metadata and cover, then verify it. Runs in the background; poll build_status. Never overwrites an existing file.",
         "annotations": {"readOnlyHint": false, "destructiveHint": false},
         "inputSchema": {"type": "object", "properties": {
            "book_id": id,
            "output": {"type": "string", "description": "Absolute path of the new .m4b file in an existing folder"}},
          "required": ["book_id", "output"]}},
        {"name": "save_tags", "title": "Save new tags",
         "description": "Save a copy of a finished M4B (a book of one M4B, M4A or MP4 file) with its new title, credits, details and cover. Audio and chapters are copied as they are, so it takes little longer than copying the file; the copy is then checked. Chapter titles cannot change here: use build_m4b for them. Runs in the background; poll build_status. Never overwrites a file, including the source.",
         "annotations": {"readOnlyHint": false, "destructiveHint": false},
         "inputSchema": {"type": "object", "properties": {
            "book_id": id,
            "output": {"type": "string", "description": "Absolute path of the new .m4b file in an existing folder"}},
          "required": ["book_id", "output"]}},
        {"name": "build_status", "title": "Build status", "description": "State (idle, running, done, failed, cancelled), progress 0–1 and message of the book's build or save.",
         "annotations": {"readOnlyHint": true}, "inputSchema": only_id},
        {"name": "cancel_build", "title": "Cancel build", "description": "Stop a running build. The partial file is removed.",
         "annotations": {"readOnlyHint": false, "destructiveHint": false}, "inputSchema": only_id},
        {"name": "close_book", "title": "Close book", "description": "Forget an open book and stop its build.",
         "annotations": {"readOnlyHint": false, "destructiveHint": false}, "inputSchema": only_id},
        {"name": "scan_ebooks", "title": "Scan ebook library",
         "description": "Find EPUB, KEPUB, FB2, zipped FB2, FB3, CBZ and Kindle (MOBI, AZW3, AZW, KFX) files in a folder tree (TXT, RTF, HTML, DOCX and ODT are not scanned: open them one by one) and read their metadata: title, authors, series, language, ISBN, EPUB version, and problems such as no author, invalid ISBN, no cover or not EPUB. Books with DRM are reported as errors. Read only.",
         "annotations": {"readOnlyHint": true},
         "inputSchema": {"type": "object", "properties": {
            "root": {"type": "string", "description": "Absolute path of the library folder"},
            "max_depth": {"type": "integer", "minimum": 0, "maximum": 12, "description": "Folder levels to descend, default 6"}},
          "required": ["root"]}},
        {"name": "convert_ebooks", "title": "Convert ebooks to EPUB",
         "description": "Convert every FB2, zipped FB2, FB3, MOBI, AZW3, AZW or KFX without DRM, DOCX, ODT, RTF, TXT and CBZ file in the given folders (with subfolders) and files to EPUB 3. HTML files are converted when they are given by path, not when they are found in a folder. Each EPUB is written next to its book as name.epub, or under output_dir with the same subfolders. Source files are never changed and existing files are never overwritten: a book whose EPUB name is taken is skipped, so calling again continues where it stopped. Every new EPUB is read back and checked (XML, missing files, broken links, contents, cover). Books are converted up to `limit` per call; use next_start for the rest. Returns each book's status, output path, warnings or error (DRM, damaged file).",
         "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true},
         "inputSchema": {"type": "object", "properties": {
            "paths": {"type": "array", "items": {"type": "string"}, "description": "Absolute paths of folders or book files"},
            "output_dir": {"type": "string", "description": "Absolute path of a folder for the EPUB files; created if missing. Omit to write next to each book"},
            "start": {"type": "integer", "minimum": 0, "description": "Index of the first book to convert, from next_start"},
            "limit": {"type": "integer", "minimum": 1, "maximum": 1000, "description": "Books to convert in this call, default 100"}},
          "required": ["paths"]}},
        {"name": "open_ebook", "title": "Open an ebook",
         "description": "Read an EPUB, or convert another format to EPUB 3 in memory: FB2, zipped FB2, FB3, MOBI, AZW3 or KFX without DRM, DOCX, ODT, RTF, TXT, HTML (one file; pictures only when embedded; Archive of Our Own downloads keep author, series, tags and summary) or CBZ. Returns ebook_id, metadata, cover size, table of contents and warnings. The file is not changed.",
         "annotations": {"readOnlyHint": true},
         "inputSchema": {"type": "object", "properties": {
            "path": {"type": "string", "description": "Absolute path of the book file"}},
          "required": ["path"]}},
        {"name": "get_ebook", "title": "Show an ebook", "description": "Current metadata to be saved, what changed, cover, contents and warnings of an open ebook.",
         "annotations": {"readOnlyHint": true}, "inputSchema": ebook_only},
        {"name": "find_ebook_details", "title": "Find ebook details",
         "description": "Search Open Library (with the series from Audible) and, for Russian books, LitRes and FantLab by ISBN or by title and author. Returns editions with title, authors, series and number, language, publisher, date, ISBN, genres, description and a cover_url when the catalog has a cover. Suggestions only; nothing is changed.",
         "annotations": {"readOnlyHint": true, "openWorldHint": true},
         "inputSchema": {"type": "object", "properties": {
            "ebook_id": ebook_id,
            "title": {"type": "string", "description": "Title to search instead of the current one"},
            "author": {"type": "string", "description": "Author to search instead of the current one"},
            "isbn": {"type": "string", "description": "ISBN to search instead of the current one"}},
          "required": ["ebook_id"]}},
        {"name": "update_ebook", "title": "Change ebook metadata",
         "description": "Set metadata, cover and contents titles of an open ebook for the next save_ebook. Only the fields given change; an empty string clears a field. All values are checked before anything changes. The source file is untouched.",
         "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true},
         "inputSchema": {"type": "object", "properties": {
            "ebook_id": ebook_id,
            "title": {"type": "string"},
            "authors": {"type": "array", "items": {"type": "string"}, "description": "Each author as one name"},
            "series": {"type": "string"},
            "series_index": {"type": "string", "description": "Number in the series, like 3 or 2.5"},
            "language": {"type": "string", "description": "Language code like en, ru or pt-BR"},
            "publisher": {"type": "string"},
            "date": {"type": "string", "description": "YYYY, YYYY-MM or YYYY-MM-DD"},
            "isbn": {"type": "string", "description": "ISBN-10 or ISBN-13 with a valid check digit"},
            "subjects": {"type": "array", "items": {"type": "string"}, "description": "Genres"},
            "description": {"type": "string", "description": "Plain text; paragraphs separated by blank lines"},
            "toc": {"type": "array", "description": "New titles for entries of the table of contents. Take the index from toc of open_ebook or get_ebook. An entry that is only a number may have a heading there: a better title, from the text of its chapter or like Chapter 1.",
              "items": {"type": "object", "properties": {"index": {"type": "integer", "minimum": 0}, "title": {"type": "string"}}, "required": ["index", "title"]}},
            "cover_path": {"type": "string", "description": "Absolute path of a JPEG or PNG; converted to the format of the book's cover"},
            "cover_openlibrary_id": {"type": "integer", "description": "Cover id from find_covers"},
            "cover_url": {"type": "string", "description": "cover_url of a find_ebook_details result (Open Library or LitRes)"},
            "restore_cover": {"type": "boolean", "description": "Drop a new cover and keep the book's own"}},
          "required": ["ebook_id"]}},
        {"name": "save_ebook", "title": "Save ebook",
         "description": "Write the ebook with its changes to a new .epub, read it back and check it. Unchanged parts are copied byte for byte. Never overwrites a file, including the source.",
         "annotations": {"readOnlyHint": false, "destructiveHint": false},
         "inputSchema": {"type": "object", "properties": {
            "ebook_id": ebook_id,
            "output": {"type": "string", "description": "Absolute path of the new .epub file in an existing folder"}},
          "required": ["ebook_id", "output"]}},
        {"name": "close_ebook", "title": "Close ebook", "description": "Forget an open ebook.",
         "annotations": {"readOnlyHint": false, "destructiveHint": false}, "inputSchema": ebook_only}
    ])
}

#[cfg(test)]
fn call(s: &mut Server, id: u64, method: &str, params: Value) -> Value {
    s.message(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
        .unwrap()
}
#[test]
fn protocol_and_errors() {
    let mut s = Server::default();
    let init = call(
        &mut s,
        1,
        "initialize",
        json!({"protocolVersion":"2025-06-18"}),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert!(s
        .message(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .is_none());
    let list = call(&mut s, 2, "tools/list", json!({}));
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 19);
    let bad = call(
        &mut s,
        3,
        "tools/call",
        json!({"name":"get_book","arguments":{"book_id":"b9"}}),
    );
    assert_eq!(bad["result"]["isError"], true);
    assert_eq!(call(&mut s, 4, "nope", json!({}))["error"]["code"], -32601);
    let rel = call(
        &mut s,
        5,
        "tools/call",
        json!({"name":"scan_library","arguments":{"root":"music"}}),
    );
    assert_eq!(rel["result"]["isError"], true);
}
#[test]
fn scans_books_and_disc_folders() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for p in [
        "A/01.mp3",
        "A/02.mp3",
        "A/cover.jpg",
        "B/CD 1/1.mp3",
        "B/CD 2/1.mp3",
        "C/notes.txt",
        "D/E/x.flac",
    ] {
        let f = root.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, b"x").unwrap();
    }
    let v = scan_library(&json!({"root": root})).unwrap();
    let folders: Vec<String> = v["books"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            Path::new(b["folder"].as_str().unwrap())
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    assert_eq!(folders, ["A", "B", "D/E"]);
    assert_eq!(v["books"][1]["paths"].as_array().unwrap().len(), 2);
    assert_eq!(v["books"][1]["audio_files"], 2);
    assert_eq!(v["books"][0]["cover_image"], true);
    assert_eq!(v["books"][0]["already_m4b"], false);
    assert!(disc("CD 1") && disc("Disc_02") && disc("Диск 3") && !disc("Cdrom") && !disc("Part"));
}
#[cfg(test)]
fn tool(s: &mut Server, name: &str, args: Value) -> (Value, bool) {
    let r = call(s, 9, "tools/call", json!({"name": name, "arguments": args}));
    (
        r["result"]["structuredContent"].clone(),
        r["result"]["isError"] == true,
    )
}
#[test]
fn ebooks_scan_edit_and_save() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("a/b")).unwrap();
    let epub_path = root.join("a/one.epub");
    std::fs::write(&epub_path, epub::tests::book3()).unwrap();
    let fb2 = crate::fb2::tests::cp1251_encode(crate::fb2::tests::SAMPLE);
    std::fs::write(root.join("a/b/two.fb2"), &fb2).unwrap();
    std::fs::write(root.join("a/broken.epub"), b"nope").unwrap();
    std::fs::write(root.join("a/notes.txt"), b"x").unwrap();
    std::fs::write(
        root.join("a/b/three.mobi"),
        crate::mobi::tests::kf6_sample(0),
    )
    .unwrap();
    std::fs::write(
        root.join("a/b/locked.azw"),
        crate::mobi::tests::kf6_sample(2),
    )
    .unwrap();
    let mut s = Server::default();

    let (v, err) = tool(&mut s, "scan_ebooks", json!({"root": root}));
    assert!(!err);
    assert_eq!(v["count"], 5);
    let names: Vec<_> = v["ebooks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            Path::new(b["path"].as_str().unwrap())
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        names,
        [
            "locked.azw",
            "three.mobi",
            "two.fb2",
            "broken.epub",
            "one.epub"
        ]
    );
    assert!(v["ebooks"][0]["error"].as_str().unwrap().contains("DRM"));
    assert_eq!(v["ebooks"][1]["format"], "mobi");
    assert_eq!(v["ebooks"][1]["authors"], json!(["Анна Петрова"]));
    assert_eq!(v["ebooks"][2]["title"], "Тёмный лес");
    assert_eq!(v["ebooks"][2]["problems"], json!(["not EPUB"]));
    assert!(v["ebooks"][3]["error"].as_str().unwrap().contains("ZIP"));

    // MOBI: converted in memory; DRM refused.
    let (v, err) = tool(
        &mut s,
        "open_ebook",
        json!({"path": root.join("a/b/three.mobi")}),
    );
    assert!(!err, "{v}");
    assert_eq!(v["converted_from"], "MOBI");
    assert_eq!(v["toc_entries"], 2);
    let (v, err) = tool(
        &mut s,
        "open_ebook",
        json!({"path": root.join("a/b/locked.azw")}),
    );
    assert!(err && v["error"].as_str().unwrap().contains("DRM"), "{v}");

    // FB2: converted, then saved as a new EPUB.
    let (v, err) = tool(
        &mut s,
        "open_ebook",
        json!({"path": root.join("a/b/two.fb2")}),
    );
    assert!(!err, "{v}");
    assert_eq!(v["converted_from"], "FB2");
    assert_eq!(v["metadata"]["series"], "Лесные хроники");
    let fid = v["ebook_id"].as_str().unwrap().to_string();
    let out = root.join("two.epub");
    let (v, err) = tool(
        &mut s,
        "save_ebook",
        json!({"ebook_id": fid, "output": out}),
    );
    assert!(!err, "{v}");
    assert_eq!(v["verified"], true);
    assert_eq!(
        epub::open(&std::fs::read(&out).unwrap())
            .unwrap()
            .meta
            .title,
        "Тёмный лес"
    );
    // Never over an existing file.
    let (v, err) = tool(
        &mut s,
        "save_ebook",
        json!({"ebook_id": fid, "output": out}),
    );
    assert!(err && v["error"].as_str().unwrap().contains("never overwrites"));

    // EPUB: a bad value changes nothing; good values are saved and read back.
    let (v, _) = tool(&mut s, "open_ebook", json!({"path": epub_path}));
    let id = v["ebook_id"].as_str().unwrap().to_string();
    let before = v["metadata"].clone();
    let (v, err) = tool(
        &mut s,
        "update_ebook",
        json!({"ebook_id": id, "title": "New", "isbn": "978-0-7653-2636-0"}),
    );
    assert!(err && v["error"].as_str().unwrap().contains("isbn"));
    let (v, _) = tool(&mut s, "get_ebook", json!({"ebook_id": id}));
    assert_eq!(v["metadata"], before);
    assert_eq!(v["changed"], json!([]));
    for bad in [
        json!({"date": "March 2014"}),
        json!({"series_index": "two"}),
        json!({"language": "english!"}),
        json!({"title": "a\nb"}),
        json!({"title": ""}),
    ] {
        let mut args = bad.clone();
        args["ebook_id"] = json!(id);
        assert!(tool(&mut s, "update_ebook", args).1, "{bad}");
    }
    let (v, err) = tool(
        &mut s,
        "update_ebook",
        json!({"ebook_id": id, "title": "  New   title ", "authors": ["Anna Smith", "Bob Jones", "Anna Smith"],
               "series": "Saga", "series_index": "2.5", "isbn": "978-0-7653-2636-2", "date": "2014-03",
               "subjects": ["Fantasy"], "description": "One.\n\nTwo."}),
    );
    assert!(!err, "{v}");
    assert_eq!(
        v["changed"],
        json!([
            "title",
            "authors",
            "series",
            "series_index",
            "date",
            "isbn",
            "subjects",
            "description"
        ])
    );
    assert_eq!(v["metadata"]["authors"], json!(["Anna Smith", "Bob Jones"]));
    // Contents titles: checked, listed as changed, and put back.
    for bad in [
        json!([{"index": 99, "title": "x"}]),
        json!([{"index": 0, "title": " "}]),
        json!([{"title": "x"}]),
    ] {
        assert!(tool(&mut s, "update_ebook", json!({"ebook_id": id, "toc": bad})).1);
    }
    let old = v["toc"][0]["title"].clone();
    let (v, err) = tool(
        &mut s,
        "update_ebook",
        json!({"ebook_id": id, "toc": [{"index": 0, "title": "Chapter  1"}]}),
    );
    assert!(!err, "{v}");
    assert_eq!(v["toc"][0]["title"], "Chapter 1");
    assert!(v["changed"].as_array().unwrap().contains(&json!("toc")));
    let toc_out = root.join("toc.epub");
    let (v, err) = tool(
        &mut s,
        "save_ebook",
        json!({"ebook_id": id, "output": toc_out}),
    );
    assert!(!err, "{v}");
    assert_eq!(
        epub::open(&std::fs::read(&toc_out).unwrap()).unwrap().toc[0].title,
        "Chapter 1"
    );
    std::fs::remove_file(&toc_out).unwrap();
    let (v, _) = tool(
        &mut s,
        "update_ebook",
        json!({"ebook_id": id, "toc": [{"index": 0, "title": old}]}),
    );
    assert!(!v["changed"].as_array().unwrap().contains(&json!("toc")));
    // The source path itself is refused: it exists.
    assert!(
        tool(
            &mut s,
            "save_ebook",
            json!({"ebook_id": id, "output": epub_path})
        )
        .1
    );
    let out = root.join("one-new.epub");
    let (_, err) = tool(&mut s, "save_ebook", json!({"ebook_id": id, "output": out}));
    assert!(!err);
    let back = epub::open(&std::fs::read(&out).unwrap()).unwrap().meta;
    assert_eq!(
        (
            back.title.as_str(),
            back.series_index.as_str(),
            back.date.as_str()
        ),
        ("New title", "2.5", "2014-03")
    );
    assert_eq!(std::fs::read(&epub_path).unwrap(), epub::tests::book3());
    assert_eq!(
        tool(&mut s, "close_ebook", json!({"ebook_id": id})).0["closed"],
        json!(id)
    );
    assert!(tool(&mut s, "get_ebook", json!({"ebook_id": id})).1);
}
#[test]
fn converts_ebooks_in_bulk() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    std::fs::create_dir_all(lib.join("b")).unwrap();
    let fb2 = crate::fb2::tests::cp1251_encode(crate::fb2::tests::SAMPLE);
    std::fs::write(lib.join("b/two.fb2"), &fb2).unwrap();
    std::fs::write(lib.join("b/three.mobi"), crate::mobi::tests::kf6_sample(0)).unwrap();
    std::fs::write(lib.join("b/locked.azw"), crate::mobi::tests::kf6_sample(2)).unwrap();
    std::fs::write(lib.join("one.epub"), epub::tests::book3()).unwrap();
    let out = dir.path().join("out");
    let mut s = Server::default();
    let args = json!({"paths": [lib], "output_dir": out, "limit": 2});
    let (v, err) = tool(&mut s, "convert_ebooks", args.clone());
    assert!(!err, "{v}");
    assert_eq!(v["books_found"], 3);
    assert_eq!(v["next_start"], 2);
    let status: Vec<_> = v["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["status"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(status, ["failed", "converted"]);
    assert!(v["results"][0]["error"].as_str().unwrap().contains("DRM"));
    let mut rest = args.clone();
    rest["start"] = json!(2);
    let (v, _) = tool(&mut s, "convert_ebooks", rest);
    assert_eq!(v["results"][0]["status"], "converted");
    assert!(v.get("next_start").is_none());
    assert!(out.join("b/two.epub").is_file() && out.join("b/three.epub").is_file());
    // Again: nothing is overwritten.
    let (v, _) = tool(
        &mut s,
        "convert_ebooks",
        json!({"paths": [lib], "output_dir": out}),
    );
    assert_eq!(
        (v["converted"].clone(), v["skipped"].clone()),
        (json!(0), json!(2))
    );
    let (_, err) = tool(&mut s, "convert_ebooks", json!({"paths": ["relative"]}));
    assert!(err);
}

#[test]
fn audiobook_details_and_save_tags() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("a.m4b");
    let made = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=2",
            "-c:a",
            "aac",
        ])
        .args(["-metadata", "title=Old", "-f", "ipod"])
        .arg(&src)
        .status()
        .unwrap();
    assert!(made.success());
    let mut s = Server::default();
    let (v, err) = tool(&mut s, "open_book", json!({"paths": [src]}));
    assert!(!err, "{v}");
    let id = v["book_id"].clone();
    let chapter = v["chapters"][0]["id"].clone();
    // One bad value and nothing changes.
    for bad in [
        json!({"isbn": "978-0-7653-2636-0"}),
        json!({"date": "May"}),
        json!({"series_index": "two"}),
        json!({"asin": "123"}),
        json!({"series": 5}),
    ] {
        let mut args = bad.clone();
        args["book_id"] = id.clone();
        args["publisher"] = json!("X");
        assert!(tool(&mut s, "update_book", args).1, "{bad}");
    }
    let (v, _) = tool(&mut s, "get_book", json!({"book_id": id}));
    assert_eq!(v["details"]["publisher"], "");
    let (v, err) = tool(
        &mut s,
        "update_book",
        json!({"book_id": id, "title": "New", "author": "A", "narrator": "N", "series": "Saga",
               "series_index": "2", "isbn": "978-0-7653-2636-2", "date": "2014-03", "description": "One.\n\nTwo."}),
    );
    assert!(!err, "{v}");
    assert_eq!(v["details"]["series"], "Saga");
    let save = |s: &mut Server, name: &str, out: &Path| {
        let (v, err) = tool(s, name, json!({"book_id": id, "output": out}));
        assert!(!err, "{v}");
        loop {
            let (v, _) = tool(s, "build_status", json!({"book_id": id}));
            if v["build"]["state"] != "running" {
                assert_eq!(v["build"]["state"], "done", "{v}");
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    for name in ["save_tags", "build_m4b"] {
        let out = dir.path().join(format!("{name}.m4b"));
        save(&mut s, name, &out);
        let (v, _) = tool(&mut s, "open_book", json!({"paths": [out]}));
        assert_eq!(v["title"], "New");
        assert_eq!(v["narrator"], "N");
        assert_eq!(v["details"]["series_index"], "2");
        assert_eq!(v["details"]["description"], "One.\n\nTwo.");
        assert!(epub::isbn(v["details"]["isbn"].as_str().unwrap()).is_some());
    }
    // Never over the source, and not with new chapter titles.
    assert!(tool(&mut s, "save_tags", json!({"book_id": id, "output": src})).1);
    let args = json!({"book_id": id, "series": "", "chapters": [{"id": chapter, "title": "One"}]});
    let (v, _) = tool(&mut s, "update_book", args);
    assert_eq!(v["details"]["series_index"], "");
    let args = json!({"book_id": id, "output": dir.path().join("c.m4b")});
    let (v, err) = tool(&mut s, "save_tags", args);
    assert!(err && v["error"].as_str().unwrap().contains("build_m4b"));
}
