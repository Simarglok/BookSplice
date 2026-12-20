// MCP server over stdio: `BookSplice --mcp`. An agent can sort out an
// audiobook library with the same code as the window: read parts, look up
// the edition in Audible and MusicBrainz, fix titles and chapters, pick a
// cover and build verified M4B files. Sources are never modified or deleted,
// and a build never overwrites an existing file.
use crate::media::{self, Book, Stop};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

const AUDIO: &[&str] = &[
    "mp3", "m4a", "m4b", "aac", "flac", "wav", "ogg", "oga", "opus", "wma", "aif", "aiff", "mka",
    "mp4",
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
#[derive(Default)]
pub struct Server {
    books: BTreeMap<String, Entry>,
    next: usize,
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
            "build_m4b" => self.build_m4b(a),
            "build_status" => Ok(status(self.entry(a)?)),
            "cancel_build" => {
                let e = self.entry(a)?;
                e.stop.store(true, Relaxed);
                Ok(status(e))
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
        } else {
            None
        };
        let b = &mut e.book;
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

    fn build_m4b(&mut self, a: &Value) -> Result<Value, String> {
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
            let result = media::convert(&book, &out, &stop, move |m, p| {
                let mut b = report.lock().unwrap();
                b.message = m;
                b.progress = p;
            });
            let mut b = build.lock().unwrap();
            match result {
                Ok(()) => {
                    b.state = "done";
                    b.progress = 1.;
                    b.message = "M4B built and verified".into();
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
    // Chapter ids map to update_book. Order-only matches need a human check.
    for s in &mut suggestions {
        s["confidence"] = json!(if s.get("basis").is_some() {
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
        "messages": d.messages,
        "musicbrainz_busy": d.busy,
        "hint": if suggestions.is_empty() && d.busy {
            "MusicBrainz did not answer (it is often busy). Wait a minute and call find_metadata again, or pass the Audible asin of the exact edition."
        } else if suggestions.is_empty() {
            "Nothing matched by duration. Search the web for the exact edition (publisher, narrator, runtime), then call find_metadata again with its Audible asin, or set titles with update_book."
        } else {
            "Review the suggestions, then pass the ones you accept to update_book: title/author/narrator fields and chapters as {id, title}."
        },
    }))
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
find_metadata (Audible and MusicBrainz, matched by track durations); review suggestions and apply the ones you \
trust with update_book (order_only chapter suggestions need care); optionally find_covers and set one; \
build_m4b to a new .m4b path, then poll build_status until done. Source files are never changed or deleted and \
existing files are never overwritten. Ask the user before deleting or moving anything yourself.";

fn tools() -> Value {
    let id = json!({"type": "string", "description": "Book id returned by open_book"});
    let only_id = json!({"type": "object", "properties": {"book_id": id}, "required": ["book_id"]});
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
         "description": "Look up the edition in Audible (by ASIN from the tags or argument, otherwise by title, author and runtime) and MusicBrainz, and match chapter titles to the book's chapters by duration. Returns suggestions only; nothing is changed.",
         "annotations": {"readOnlyHint": true, "openWorldHint": true},
         "inputSchema": {"type": "object", "properties": {
            "book_id": id,
            "asin": {"type": "string", "description": "Audible ASIN of the exact edition, if known"},
            "title": {"type": "string", "description": "Title to search instead of the current one"},
            "author": {"type": "string", "description": "Author to search instead of the current one"}},
          "required": ["book_id"]}},
        {"name": "update_book", "title": "Change book metadata",
         "description": "Set title, author, narrator, chapter titles (by chapter id) and the cover of an open book. Changes apply to the M4B built next; source files are untouched. All values are validated before anything changes.",
         "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true},
         "inputSchema": {"type": "object", "properties": {
            "book_id": id,
            "title": {"type": "string"}, "author": {"type": "string"}, "narrator": {"type": "string"},
            "chapters": {"type": "array", "items": {"type": "object", "properties": {
                "id": {"type": "string"}, "title": {"type": "string"}}, "required": ["id", "title"]}},
            "cover_path": {"type": "string", "description": "Absolute path of a JPEG or PNG, at least 300×300"},
            "cover_openlibrary_id": {"type": "integer", "description": "Cover id from find_covers"},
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
        {"name": "build_status", "title": "Build status", "description": "State (idle, running, done, failed, cancelled), progress 0–1 and message of the book's build.",
         "annotations": {"readOnlyHint": true}, "inputSchema": only_id},
        {"name": "cancel_build", "title": "Cancel build", "description": "Stop a running build. The partial file is removed.",
         "annotations": {"readOnlyHint": false, "destructiveHint": false}, "inputSchema": only_id},
        {"name": "close_book", "title": "Close book", "description": "Forget an open book and stop its build.",
         "annotations": {"readOnlyHint": false, "destructiveHint": false}, "inputSchema": only_id}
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
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 10);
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
                .into_owned()
        })
        .collect();
    assert_eq!(folders, ["A", "B", "D/E"]);
    assert_eq!(v["books"][1]["paths"].as_array().unwrap().len(), 2);
    assert_eq!(v["books"][1]["audio_files"], 2);
    assert_eq!(v["books"][0]["cover_image"], true);
    assert_eq!(v["books"][0]["already_m4b"], false);
    assert!(disc("CD 1") && disc("Disc_02") && disc("Диск 3") && !disc("Cdrom") && !disc("Part"));
}
