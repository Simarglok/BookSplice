//! A whole audiobook library in one call: every book is looked up, takes the
//! suggestions that are safe and is saved to another folder with the same
//! subfolders. Books with a doubt are not saved but left open for the agent,
//! with the reasons.
use super::*;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;

const SAFE: [&str; 3] = ["fields", "cover", "duration_match"];
const BUILDERS: usize = 2;

struct Row {
    kind: &'static str,
    value: Value,
    entry: Option<Entry>,
    told: bool,
}
#[derive(Default)]
struct State {
    rows: Vec<Row>,
    now: BTreeMap<String, Option<Arc<Mutex<Build>>>>,
}
pub(super) struct Job {
    stop: Stop,
    total: usize,
    state: Arc<Mutex<State>>,
    // Threads at work.
    active: Arc<AtomicUsize>,
}
impl Job {
    pub fn stop(&self) {
        self.stop.store(true, Relaxed)
    }
    pub fn running(&self) -> bool {
        self.active.load(Relaxed) > 0
    }
}
// Counts a thread for as long as it lives, even if it panics.
struct Active(Arc<AtomicUsize>);
impl Active {
    fn new(n: &Arc<AtomicUsize>) -> Self {
        n.fetch_add(1, Relaxed);
        Self(n.clone())
    }
}
impl Drop for Active {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

#[derive(Clone)]
struct Plan {
    // The name in the answers and the subfolder of the result.
    folder: String,
    files: Vec<PathBuf>,
}
struct Rules {
    apply: Vec<String>,
    skip: Vec<String>,
    output: PathBuf,
    save: bool,
    unsure: bool,
}
fn direct_files(dir: &Path, wanted: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| !n.to_string_lossy().starts_with('.'))
                && wanted(p)
        })
        .collect();
    out.sort_by(|a, b| natord::compare(&a.to_string_lossy(), &b.to_string_lossy()));
    out
}
// The files of one book: its folder and the disc folders in it, not the other
// books below.
fn book_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = direct_files(dir, |p| {
        audio(p)
            || p.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| ["jpg", "jpeg", "png"].contains(&x.to_ascii_lowercase().as_str()))
    });
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) && disc(&e.file_name().to_string_lossy()) {
            out.extend(direct_files(&e.path(), audio))
        }
    }
    out
}
fn shares_words(a: &str, b: &str) -> bool {
    crate::litres::same_title(a, b) || crate::litres::same_title(b, a)
}
// What is wrong with a book after the suggestions were applied.
fn doubts(e: &Entry, had_edition: bool) -> Vec<String> {
    let mut why = vec![];
    if !had_edition {
        let said = e.found.as_ref().map(|f| f.1["searched"].clone());
        let said: Vec<String> = said
            .as_ref()
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(k, v)| (k, v.as_str().unwrap_or("")))
            // "Nothing" and a silent MusicBrainz are the usual answers.
            .filter(|(k, v)| !v.starts_with("no ") && *k != "MusicBrainz")
            .map(|(k, v)| format!(" ({k}: {v})"))
            .collect();
        why.push(format!("no edition found{}", said.concat()))
    }
    let list = titles(&e.book);
    let numbered = crate::inspect::numbered(&list);
    if list.len() < 2 && e.book.seconds() > 5400. {
        why.push("no chapters".into())
    } else if numbered * 2 > list.len() {
        let groups = |kind: &str| {
            let found = e.found.as_ref().map(|f| &f.1["suggestions"]);
            found
                .and_then(Value::as_array)
                .is_some_and(|l| l.iter().any(|s| s["confidence"] == kind))
        };
        why.push(match (groups("text_length"), groups("order_only")) {
            (true, _) => "chapters are only numbered; text_length titles are there to check".into(),
            (_, true) => "chapters are only numbered; order_only titles are there to check".into(),
            _ => format!("{numbered} of {} chapters are only numbered", list.len()),
        })
    }
    match crate::inspect::size(&e.book.cover) {
        None => why.push("no cover".into()),
        Some((w, h)) if w.min(h) < 600 => why.push(format!("small cover {w}×{h}")),
        _ => {}
    }
    why
}
fn edition(e: &Entry) -> Option<String> {
    let found = &e.found.as_ref()?.1;
    let link = found["suggestions"]
        .as_array()?
        .iter()
        .find(|s| s["confidence"] == "edition_fields")?;
    link["source"].as_str().map(str::to_string)
}
enum Looked {
    Ready(Box<Entry>),
    Unsure(Box<Entry>, Vec<String>),
    Row(&'static str, String),
}
fn look(p: &Plan, r: &Rules, stop: &Stop, busy: &mut usize) -> Looked {
    let sound: Vec<&PathBuf> = p.files.iter().filter(|f| audio(f)).collect();
    if sound.iter().any(|f| crate::inspect::offline(f)) {
        return Looked::Row("failed", "only in iCloud: download it first".into());
    }
    let m4b = |f: &Path| f.extension().is_some_and(|x| x.eq_ignore_ascii_case("m4b"));
    let out_dir = match p.folder.as_str() {
        "." => r.output.clone(),
        f => r.output.join(f),
    };
    if p.folder != "." && !direct_files(&out_dir, m4b).is_empty() {
        return Looked::Row("skipped", "has a result".into());
    }
    let names = |f: &&PathBuf| crate::inspect::number_only(&media::name(f));
    if sound.len() > 1 && sound.iter().all(|f| m4b(f)) && !sound.iter().all(names) {
        return Looked::Row(
            "failed",
            format!(
                "{} M4B files with names: parts of one book or separate books? Open them with open_book",
                sound.len()
            ),
        );
    }
    let mut e = match Entry::open(p.files.clone(), stop) {
        Ok(e) => e,
        Err(m) => return Looked::Row("failed", m),
    };
    let own_title = e.book.title.clone();
    let name = match &e.book.tracks[..] {
        [t] if m4b(&t.path) => media::name(&t.path),
        _ => String::new(),
    };
    // MusicBrainz has only chapter titles and can take 40 seconds to say
    // nothing. Ask it for books without titles, until it was silent twice.
    let own = titles(&e.book);
    let ask = *busy < 2 && crate::inspect::numbered(&own) * 2 > own.len();
    let found = find_metadata(&e.book, &json!({}), ask).unwrap_or_default();
    if ask && found["busy"] == json!(true) {
        *busy += 1
    }
    let list = found["suggestions"].as_array().cloned().unwrap_or_default();
    let value = |id: &str| {
        list.iter()
            .find(|s| s["id"] == id)
            .and_then(|s| s["value"].as_str())
            .unwrap_or("")
            .to_string()
    };
    let title = value("title");
    e.found = Some((json!([null, null, null]), found));
    let set_output = |e: &mut Entry| {
        let file = if name.is_empty() {
            media::safe(&e.book.title.replace(": ", " - "))
        } else {
            name.clone()
        };
        e.output = Some(out_dir.join(format!("{file}.m4b")));
    };
    // The nearest runtime by the same author can be another book.
    let folder = Path::new(&p.folder)
        .file_name()
        .map_or(String::new(), |n| media::composed(&n.to_string_lossy()));
    if !title.is_empty() && !shares_words(&own_title, &title) && !shares_words(&title, &folder) {
        set_output(&mut e);
        let why = format!("the edition found has another title, nothing applied: {title}");
        return Looked::Unsure(Box::new(e), vec![why]);
    }
    // Names that are there already are better than "Chapter 1".
    let mut kinds = r.apply.clone();
    let timed: Vec<&str> = list
        .iter()
        .filter(|s| s["confidence"] == "duration_match")
        .filter_map(|s| s["value"].as_str())
        .collect();
    let plain = |n: usize, all: usize| n * 2 > all;
    let numbers = timed
        .iter()
        .filter(|t| crate::inspect::number_only(t))
        .count();
    if plain(numbers, timed.len()) && !plain(crate::inspect::numbered(&own), own.len()) {
        kinds.retain(|k| k != "duration_match")
    }
    let old_cover = e.book.cover.clone();
    if let Err(m) = update(&mut e, &json!({"apply": kinds, "skip": r.skip}), None) {
        // Usually the cover did not download; the rest is still good.
        kinds.retain(|k| k != "cover");
        if update(&mut e, &json!({"apply": kinds, "skip": r.skip}), None).is_err() {
            set_output(&mut e);
            return Looked::Unsure(Box::new(e), vec![m]);
        }
    }
    let side = |c: &[u8]| crate::inspect::size(c).map_or(0, |(w, h)| w.min(h));
    if side(&old_cover) > side(&e.book.cover) {
        e.book.cover = old_cover
    }
    set_output(&mut e);
    if e.output.as_ref().is_some_and(|o| o.exists()) {
        return Looked::Row("skipped", "has a result".into());
    }
    let why = doubts(&e, !title.is_empty());
    if why.is_empty() || (r.unsure && r.save) {
        Looked::Ready(Box::new(e))
    } else {
        Looked::Unsure(Box::new(e), why)
    }
}
fn line(p: &Plan, e: &Entry) -> Value {
    let mut v = json!({"folder": p.folder, "title": e.book.title, "author": e.book.author,
        "chapters": titles(&e.book).len()});
    if let Some(x) = edition(e) {
        v["edition"] = json!(x)
    }
    v
}
fn save(e: &Entry, stop: &Stop, build: &Arc<Mutex<Build>>) -> Result<(), String> {
    let out = e.output.clone().ok_or("no output")?;
    let dir = out.parent().unwrap_or(&out).to_path_buf();
    let new = !dir.exists();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let progress = || {
        let report = build.clone();
        Box::new(move |m, p| {
            let mut b = report.lock().unwrap();
            b.message = m;
            b.progress = p;
        })
    };
    let mut done = Err(String::new());
    if e.finished() {
        done = media::retag(&e.book, &out, stop, progress());
    }
    // A layout that cannot be edited in place is built like any other book.
    if done.is_err() && !stop.load(Relaxed) {
        done = media::convert(&e.book, &out, stop, progress());
    }
    if done.is_err() && new {
        // Only an empty folder can be removed this way.
        let _ = std::fs::remove_dir(&dir);
    }
    done
}

fn strings(a: &Value, k: &str) -> Result<Option<Vec<String>>, String> {
    match a.get(k).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => v
            .as_array()
            .and_then(|l| l.iter().map(|x| text(x).map(str::to_string)).collect())
            .map(Some)
            .ok_or_else(|| format!("{k} must be a list of strings")),
    }
}
impl Server {
    pub(super) fn process_library(&mut self, a: &Value) -> Result<Value, String> {
        if self.job.as_ref().is_some_and(Job::running) {
            return fail("A library is being processed. Wait with library_status or cancel it.");
        }
        let root = PathBuf::from(text(&a["root"]).ok_or("root is required")?);
        let output = PathBuf::from(text(&a["output_dir"]).ok_or("output_dir is required")?);
        if !root.is_absolute() || !root.is_dir() || !output.is_absolute() || !output.is_dir() {
            return fail("root and output_dir must be absolute paths of existing folders");
        }
        let real = |p: &Path| p.canonicalize().map_err(|e| e.to_string());
        if real(&output)?.starts_with(real(&root)?) {
            return fail("output_dir must be outside root, so results are not taken for sources");
        }
        let apply = strings(a, "apply")?.unwrap_or(SAFE.map(String::from).to_vec());
        if let Some(k) = apply.iter().find(|k| !APPLY.contains(&k.as_str())) {
            return fail(format!("apply: unknown value {k}"));
        }
        let rules = Rules {
            apply,
            skip: strings(a, "skip")?.unwrap_or_default(),
            output,
            save: a["save"] != json!(false),
            unsure: a["save_unsure"] == json!(true),
        };
        let found = scan_library(a)?;
        let same = |list: &[String], x: &str| {
            let x = media::composed(x);
            list.iter().any(|y| media::composed(y) == x)
        };
        let wanted = strings(a, "folders")?;
        let all: Vec<String> = found["books"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| b["folder"].as_str().map(str::to_string))
            .collect();
        if let Some(w) = &wanted {
            if let Some(x) = w.iter().find(|x| !same(&all, x)) {
                return fail(format!(
                    "No audiobook in folder {x}. Take folders from scan_library"
                ));
            }
        }
        let plans: Vec<Plan> = all
            .into_iter()
            .filter(|f| wanted.as_ref().is_none_or(|w| same(w, f)))
            .map(|folder| Plan {
                files: book_files(&root.join(&folder)),
                folder,
            })
            .collect();
        if plans.is_empty() {
            return fail("No audiobooks found in root");
        }
        let job = Job {
            stop: Stop::default(),
            total: plans.len(),
            state: Default::default(),
            active: Default::default(),
        };
        let total = job.total;
        start(&job, plans, rules);
        self.job = Some(job);
        Ok(json!({"started": true, "books": total,
            "hint": "Call library_status with wait_seconds 50 until state is done. Each answer has only what is new."}))
    }
    pub(super) fn library_status(&mut self, a: &Value) -> Result<Value, String> {
        let job = self.job.take().ok_or("Call process_library first")?;
        if a["cancel"] == json!(true) {
            job.stop()
        }
        wait(a, || !job.running());
        let running = job.running();
        let all = a["all"] == json!(true);
        let mut fresh: Vec<(&'static str, Value)> = vec![];
        let mut count: BTreeMap<&str, usize> = BTreeMap::new();
        let mut now = vec![];
        {
            let mut s = job.state.lock().unwrap();
            for r in &mut s.rows {
                *count.entry(r.kind).or_default() += 1;
                if let Some(e) = r.entry.take() {
                    r.value["book_id"] = json!(self.keep(e));
                }
                if all || !std::mem::replace(&mut r.told, true) {
                    fresh.push((r.kind, r.value.clone()))
                }
            }
            for (folder, build) in &s.now {
                let b = build.as_ref().map(|b| b.lock().unwrap());
                now.push(json!({"folder": folder,
                    "message": b.as_ref().map_or("Looking up".to_string(), |b| b.message.clone()),
                    "progress": b.map_or(0., |b| (b.progress as f64 * 100.).round() / 100.)}))
            }
        }
        let done: usize = count.values().sum();
        let mut v = json!({
            "state": match (running, job.stop.load(Relaxed)) {
                (true, true) => "stopping",
                (true, _) => "running",
                (_, true) => "cancelled",
                _ => "done",
            },
            "books": job.total,
            "left": job.total - done,
            "counts": count,
        });
        if !now.is_empty() {
            v["now"] = json!(now)
        }
        let mut new = serde_json::Map::new();
        for (kind, value) in fresh {
            let list = new.entry(kind).or_insert_with(|| json!([]));
            list.as_array_mut().unwrap().push(value)
        }
        if new.contains_key("unsure") {
            v["hint"] = json!("Unsure books are open under book_id with the changes made so far. Settle the reasons with get_book, find_metadata, find_covers and update_book, then call build_m4b (or save_tags for one finished M4B) without output: it goes to the planned place.")
        }
        if !new.is_empty() {
            v["new"] = new.into()
        }
        self.job = Some(job);
        Ok(v)
    }
}
fn start(job: &Job, plans: Vec<Plan>, rules: Rules) {
    let (tx, rx) = mpsc::sync_channel::<(Plan, Box<Entry>)>(4);
    let rx = Arc::new(Mutex::new(rx));
    for _ in 0..if rules.save { BUILDERS } else { 0 } {
        let (rx, state, stop) = (rx.clone(), job.state.clone(), job.stop.clone());
        let active = Active::new(&job.active);
        std::thread::spawn(move || {
            let _active = active;
            loop {
                let next = rx.lock().unwrap().recv();
                let Ok((plan, e)) = next else { break };
                if stop.load(Relaxed) {
                    continue;
                }
                let build = Arc::new(Mutex::new(Build::default()));
                let mut s = state.lock().unwrap();
                s.now.insert(plan.folder.clone(), Some(build.clone()));
                drop(s);
                let done = save(&e, &stop, &build);
                let mut s = state.lock().unwrap();
                s.now.remove(&plan.folder);
                if done.is_err() && stop.load(Relaxed) {
                    continue;
                }
                let mut value = line(&plan, &e);
                s.rows.push(match done {
                    Ok(()) => Row {
                        kind: "saved",
                        value,
                        entry: None,
                        told: false,
                    },
                    Err(m) => {
                        value["error"] = json!(m);
                        Row {
                            kind: "failed",
                            value,
                            entry: Some(*e),
                            told: false,
                        }
                    }
                });
            }
        });
    }
    let (state, stop) = (job.state.clone(), job.stop.clone());
    let active = Active::new(&job.active);
    std::thread::spawn(move || {
        let _active = active;
        let mut busy = 0;
        for plan in plans {
            if stop.load(Relaxed) {
                break;
            }
            state.lock().unwrap().now.insert(plan.folder.clone(), None);
            let looked = look(&plan, &rules, &stop, &mut busy);
            state.lock().unwrap().now.remove(&plan.folder);
            if stop.load(Relaxed) {
                break;
            }
            let row = match looked {
                Looked::Ready(e) if rules.save => {
                    // Waits while the builders are behind.
                    if tx.send((plan, e)).is_err() {
                        break;
                    }
                    continue;
                }
                Looked::Ready(e) => Row {
                    kind: "ready",
                    value: line(&plan, &e),
                    entry: Some(*e),
                    told: false,
                },
                Looked::Unsure(e, why) => {
                    let mut value = line(&plan, &e);
                    value["why"] = json!(why);
                    Row {
                        kind: "unsure",
                        value,
                        entry: Some(*e),
                        told: false,
                    }
                }
                Looked::Row(kind, why) => Row {
                    kind,
                    value: json!({"folder": plan.folder, "why": why}),
                    entry: None,
                    told: false,
                },
            };
            state.lock().unwrap().rows.push(row);
        }
    });
}

#[test]
fn library_without_a_search() {
    let dir = tempfile::tempdir().unwrap();
    let (root, out) = (dir.path().join("in"), dir.path().join("out"));
    let touch = |p: PathBuf| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"x").unwrap();
    };
    touch(root.join("Done/01.mp3"));
    touch(out.join("Done/Done.m4b"));
    touch(root.join("Series/Book One.m4b"));
    touch(root.join("Series/Book Two.m4b"));
    touch(root.join("Broken/01.mp3"));
    touch(root.join("Discs/CD 1/01.mp3"));
    touch(root.join("Discs/Extra/01.mp3"));
    assert_eq!(book_files(&root.join("Discs")).len(), 1);
    let mut s = Server::default();
    let args = json!({"root": root, "output_dir": out});
    for (k, v) in [
        ("output_dir", json!(root)),
        ("folders", json!(["Nowhere"])),
        ("apply", json!(["all"])),
    ] {
        let mut bad = args.clone();
        bad[k] = v;
        assert!(tool(&mut s, "process_library", bad).1, "{k}");
    }
    let mut args = args;
    args["folders"] = json!(["Done", "Series", "Broken"]);
    let (v, err) = tool(&mut s, "process_library", args);
    assert!(!err && v["books"] == 3, "{v}");
    let (v, _) = tool(&mut s, "library_status", json!({"wait_seconds": 50}));
    assert_eq!(
        (&v["state"], &v["left"]),
        (&json!("done"), &json!(0)),
        "{v}"
    );
    assert_eq!(v["counts"], json!({"failed": 2, "skipped": 1}));
    assert!(v["new"]["failed"].to_string().contains("separate books"));
    let (v, _) = tool(&mut s, "library_status", json!({}));
    assert!(v.get("new").is_none());
    let (v, _) = tool(&mut s, "library_status", json!({"all": true}));
    assert_eq!(v["new"]["skipped"][0]["folder"], "Done");
}
#[test]
fn doubts_and_saving() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("01.mp3");
    let made = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", "sine=duration=2"])
        .arg(&src)
        .status()
        .unwrap();
    assert!(made.success());
    let mut e = Entry::open(vec![src], &Stop::default()).unwrap();
    let why = doubts(&e, false).join("|");
    for x in ["no edition", "only numbered", "no cover"] {
        assert!(why.contains(x), "{why}");
    }
    e.book.renames.insert("c0-0".into(), "Dawn".into());
    e.book.title = "Book".into();
    let mut png = vec![];
    image::RgbImage::new(700, 700)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    e.book.cover = png;
    assert!(doubts(&e, true).is_empty());
    let out = dir.path().join("new/deep/Book.m4b");
    e.output = Some(out.clone());
    save(&e, &Stop::default(), &Default::default()).unwrap();
    assert_eq!(crate::inspect::saved(&out).unwrap()["cover"], "700×700");
    // Never over an existing file; a folder made in vain is removed.
    assert!(save(&e, &Stop::default(), &Default::default()).is_err());
    e.output = Some(dir.path().join("gone/Book.m4b"));
    let stopped = Stop::new(AtomicBool::new(true));
    assert!(save(&e, &stopped, &Default::default()).is_err());
    assert!(!dir.path().join("gone").exists());
}
