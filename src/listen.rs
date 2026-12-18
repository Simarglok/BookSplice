//! Experiment: on-device speech recognition of chapter openings on macOS 26+.
//! BookSpliceListen (scripts/listen.swift) sits next to the app binary; the
//! audio never leaves the Mac. Apple may download the language model once.
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

use crate::media::Book;

/// Seconds heard at the start of each chapter.
const CLIP: f64 = 12.;
/// Upper bound so a long book cannot keep the helper busy for minutes.
const LIMIT: usize = 400;

pub fn helper() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    if let Some(p) = std::env::var_os("BOOKSPLICE_LISTEN") {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    let p = std::env::current_exe()
        .ok()?
        .parent()?
        .join("BookSpliceListen");
    p.is_file().then_some(p)
}

/// Where each chapter starts: the file and the offset inside it.
pub fn starts(b: &Book, layout: &[(String, f64, String)]) -> Vec<(String, PathBuf, f64, f64)> {
    let mut offsets = vec![0.];
    for t in &b.tracks {
        offsets.push(offsets.last().unwrap() + t.seconds);
    }
    let total = *offsets.last().unwrap();
    layout
        .iter()
        .enumerate()
        .filter_map(|(k, (id, start, _))| {
            let i: usize = id.strip_prefix('c')?.split('-').next()?.parse().ok()?;
            let track = b.tracks.get(i)?;
            let end = layout.get(k + 1).map_or(total, |x| x.1);
            let len = (end - start).clamp(0., CLIP);
            (len >= 1.).then(|| (id.clone(), track.path.clone(), start - offsets[i], len))
        })
        .take(LIMIT)
        .collect()
}

/// Text heard at the start of each chapter, by chapter id.
// Shown as a progress bar: first the openings are cut, then recognised.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    pub recognising: AtomicBool,
}

pub fn listen(
    language: &str,
    starts: Vec<(String, PathBuf, f64, f64)>,
    progress: &Progress,
) -> Result<BTreeMap<String, String>, String> {
    let helper = helper().ok_or("BookSpliceListen")?;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut ids = vec![];
    let mut files = vec![];
    progress.total.store(starts.len(), Relaxed);
    for (id, path, at, len) in starts {
        progress.done.fetch_add(1, Relaxed);
        let out = dir.path().join(format!("{}.wav", files.len()));
        if crate::media::excerpt(&path, at, len, &out).is_ok() {
            ids.push(id);
            files.push(out);
        }
    }
    if files.is_empty() {
        return Err(crate::tr!(
            "Не удалось вырезать начало глав.",
            "Could not cut the chapter openings."
        )
        .into());
    }
    progress.total.store(files.len(), Relaxed);
    progress.done.store(0, Relaxed);
    progress.recognising.store(true, Relaxed);
    let language = if language.is_empty() { "en" } else { language };
    let mut child = Command::new(helper)
        .arg(language)
        .args(&files)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut heard = BTreeMap::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let Ok(line) = line else { break };
        let Some((i, text)) = line.split_once('\t') else {
            continue;
        };
        if let Ok(i) = i.parse::<usize>() {
            progress.done.fetch_max(i + 1, Relaxed);
        }
        if let (Ok(i), false) = (i.parse::<usize>(), text.trim().is_empty()) {
            if let Some(id) = ids.get(i) {
                heard.insert(id.clone(), text.trim().to_string());
            }
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    match status.code() {
        Some(0) => Ok(heard),
        Some(2) => Err(crate::trf!(
            "Распознавание языка «{}» недоступно на этом Mac.",
            "Speech recognition for “{}” is not available on this Mac.",
            language
        )),
        Some(3) => Err(crate::tr!(
            "Распознавание речи требует macOS 26 или новее.",
            "Speech recognition needs macOS 26 or later."
        )
        .into()),
        _ if !heard.is_empty() => Ok(heard),
        _ => Err(crate::tr!(
            "Распознавание речи не удалось.",
            "Speech recognition failed."
        )
        .into()),
    }
}

// Real run: BOOKSPLICE_LISTEN=target/BookSpliceListen BOOKSPLICE_CLIPS=a.mp3:b.mp3
// cargo test listen -- --ignored --nocapture
#[test]
#[ignore]
fn live_listen() {
    let mut b = Book::default();
    for p in std::env::var("BOOKSPLICE_CLIPS").unwrap().split(':') {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        b.tracks
            .push(crate::media::probe(std::path::Path::new(p), &stop).unwrap());
    }
    let lens: Vec<f64> = b.tracks.iter().map(|t| t.seconds).collect();
    let layout = crate::media::chapter_list(&b, &lens);
    let heard = listen("ru", starts(&b, &layout), &Progress::default()).unwrap();
    println!("{heard:#?}");
    assert_eq!(heard.len(), layout.len());
}
