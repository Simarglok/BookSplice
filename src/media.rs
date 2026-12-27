#[path = "credits.rs"]
mod credits;
#[path = "tags.rs"]
pub mod tags;
#[path = "timeline.rs"]
mod timeline;
use serde_json::Value;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};
pub use tags::Details;
use tags::{Edit, Key};
pub type Result<T> = std::result::Result<T, String>;
pub type Stop = Arc<AtomicBool>;
#[derive(Clone, Default, Debug)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub album: String,
    pub author: String,
    stored_roles: (String, String),
    pub narrator: String,
    pub codec: String,
    pub config: String,
    pub part: Option<timeline::Part>,
    pub rate: u32,
    pub channels: u32,
    pub seconds: f64,
    pub number: (u32, u32),
    pub chapters: Vec<(f64, String)>,
    pub cover: Option<u64>,
    pub language: String,
    pub bitrate: u64,
    pub extra: Vec<(String, String)>,
    pub details: Details,
}
#[derive(Clone, Default)]
pub struct Book {
    pub tracks: Vec<Track>,
    pub renames: std::collections::BTreeMap<String, String>,
    pub title: String,
    pub author: String,
    pub narrator: String,
    pub cover: Vec<u8>,
    pub details: Details,
}
/// macOS can give "ё" in a file name as two characters. Titles need one:
/// catalogs and comparisons do not find the other.
pub fn composed(s: &str) -> String {
    icu_normalizer::ComposingNormalizerBorrowed::new_nfc()
        .normalize(s)
        .into_owned()
}
pub fn name(p: &Path) -> String {
    composed(&p.file_stem().unwrap_or_default().to_string_lossy())
}
pub fn clock(t: f64) -> String {
    let n = t.round() as u64;
    format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
}
pub fn safe(s: &str) -> String {
    let a = s
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(100)
        .collect::<String>();
    let a = a.trim_matches([' ', '.']);
    if a.is_empty() {
        "Audiobook".into()
    } else {
        a.into()
    }
}
// Windows canonicalize gives \\?\C:\..., which users and ffmpeg see; keep the plain
// form for ordinary drive paths that fit the classic limit.
fn plain(p: PathBuf) -> PathBuf {
    #[cfg(windows)]
    if let Some(s) = p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        if s.as_bytes().get(1) == Some(&b':') && s.len() < 260 {
            return PathBuf::from(s);
        }
    }
    p
}

fn cmd(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c.stdin(Stdio::null());
    c
}
fn tool(s: &str) -> Result<Command> {
    let bin = format!("{s}{}", std::env::consts::EXE_SUFFIX);
    let here = std::env::current_exe().map_err(err)?;
    let mut dirs = vec![here.parent().unwrap().to_owned()];
    #[cfg(target_os = "macos")]
    dirs.extend([
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ]);
    dirs.extend(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute()),
    );
    let exe = dirs
        .iter()
        .map(|p| p.join(&bin))
        .find(|p| p.is_file())
        .ok_or_else(|| {
            crate::trf!(
                "Нужен {bin}. Установите FFmpeg или положите ffmpeg и ffprobe рядом с BookSplice.",
                "Missing {bin}. Install FFmpeg or place ffmpeg and ffprobe next to BookSplice."
            )
        })?;
    let mut c = cmd(&exe);
    c.args(["-v", "error", "-protocol_whitelist", "file,pipe"]);
    if s == "ffmpeg" {
        c.args(["-nostdin", "-xerror"]);
    }
    Ok(c)
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn check(stop: &Stop) -> Result<()> {
    if stop.load(Ordering::Relaxed) {
        Err(crate::tr!("Отменено", "Cancelled").into())
    } else {
        Ok(())
    }
}
fn read(mut r: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut data = vec![];
        let _ = r.read_to_end(&mut data);
        data
    })
}
fn finish(mut child: std::process::Child, stop: &Stop) -> Result<Vec<u8>> {
    let out = child.stdout.take().map(read);
    let log = child.stderr.take().map(read);
    let started = std::time::Instant::now();
    let status = loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(crate::tr!("Отменено", "Cancelled").into());
        }
        if let Some(status) = child.try_wait().map_err(err)? {
            break status;
        }
        thread::sleep(Duration::from_millis(
            if started.elapsed().as_millis() < 200 {
                5
            } else {
                25
            },
        ))
    };
    let bytes = out
        .map(|x| x.join().unwrap_or_default())
        .unwrap_or_default();
    if !status.success() {
        let msg = log
            .map(|x| x.join().unwrap_or_default())
            .unwrap_or_default();
        let msg = String::from_utf8_lossy(&msg);
        return Err(if msg.trim().is_empty() {
            crate::trf!(
                "Ошибка обработки ({status})",
                "Processing failed ({status})"
            )
        } else {
            msg.trim().chars().take(500).collect()
        });
    }
    Ok(bytes)
}
fn run(c: &mut Command, stop: &Stop) -> Result<Vec<u8>> {
    check(stop)?;
    finish(
        c.stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(err)?,
        stop,
    )
}
fn num(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .unwrap_or_default()
}
fn string(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_owned()
}
/// Sample entry types of encrypted audio: Apple FairPlay, Audible AAX and
/// Common Encryption. ffprobe reads them as plain AAC, so they are checked here.
const PROTECTED: &[&str] = &["drms", "aavd", "enca"];
pub fn drm_message() -> &'static str {
    crate::tr!(
        "Файл защищён DRM (Audible или Apple). BookSplice не снимает защиту.",
        "The file is protected by DRM (Audible or Apple). BookSplice does not remove protection."
    )
}
fn is_drm(e: &str) -> bool {
    e == drm_message()
}
pub fn probe(path: &Path, stop: &Stop) -> Result<Track> {
    let ext = path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(ext.as_str(), "aax" | "aaxc") {
        return Err(drm_message().into());
    }
    let bytes = run(
        tool("ffprobe")?
            .args([
                "-show_streams",
                "-show_data_hash",
                "sha256",
                "-show_format",
                "-show_chapters",
                "-of",
                "json",
                "-i",
            ])
            .arg(path),
        stop,
    )?;
    let d: Value = serde_json::from_slice(&bytes).map_err(err)?;
    let streams = d["streams"]
        .as_array()
        .ok_or(crate::tr!("Нет дорожек", "No tracks"))?;
    let a = streams
        .iter()
        .find(|s| s["codec_type"] == "audio")
        .ok_or(crate::tr!("Нет звука", "No audio"))?;
    if PROTECTED.contains(&string(&a["codec_tag_string"]).as_str()) {
        return Err(drm_message().into());
    }
    let f = &d["format"];
    let tag = |keys: &[&str]| -> String {
        for k in keys {
            for t in [&f["tags"], &a["tags"]] {
                if let Some(m) = t.as_object() {
                    for (key, v) in m {
                        if (key.eq_ignore_ascii_case(k)
                            || (!k.is_ascii() && key.to_lowercase() == *k))
                            && !string(v).is_empty()
                        {
                            return string(v);
                        }
                    }
                }
            }
        }
        String::new()
    };
    let index = |key: &str| {
        tag(&[key])
            .split('/')
            .next()
            .unwrap_or("")
            .parse()
            .unwrap_or(0)
    };
    let seconds = if num(&a["duration"]) > 0. {
        num(&a["duration"])
    } else {
        num(&f["duration"])
    };
    if !(seconds > 0. && seconds.is_finite()) {
        return Err(crate::tr!("Не определена длительность", "Unknown duration").into());
    }
    let chapters = d["chapters"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, c)| {
            let t = num(&c["start_time"]);
            let mut n = string(&c["tags"]["title"]);
            if n.is_empty() {
                n = crate::trf!("Глава {}", "Chapter {}", i + 1)
            }
            (t >= 0. && t < seconds).then_some((t, n))
        })
        .collect();
    let (author, narrator) = credits::resolve(
        tag,
        string(&f["format_name"]).split(',').any(|x| x == "mp4"),
    );
    let asin = Some(tag(&["asin", "audible_asin", "cdek"]).trim().to_uppercase())
        .filter(|v| crate::sources::valid_asin(v));
    let details = Details {
        series: tag(SERIES),
        series_index: tag(SERIES_INDEX),
        language: Some(tag(&["language"]))
            .filter(|l| l != "und")
            .unwrap_or_default(),
        publisher: tag(&["publisher"]),
        date: tag(&["date"]),
        isbn: tag(&["isbn"]),
        asin: asin.clone().unwrap_or_default(),
        copyright: tag(&["copyright"]),
        description: tag(&["synopsis", "description"]),
    };
    Ok(Track {
        details,
        path: path.to_owned(),
        title: tag(&["title"]),
        album: tag(&["album"]),
        author,
        stored_roles: (tag(&["artist"]), tag(&["composer"])),
        narrator,
        number: (index("disc"), index("track")),
        seconds,
        codec: string(&a["codec_name"]),
        config: string(&a["extradata_hash"]),
        part: if a["codec_name"] == "aac"
            && a["profile"] == "LC"
            && a["index"] == 0
            && !string(&a["extradata_hash"]).is_empty()
        {
            timeline::inspect(path, num(&a["sample_rate"]) as u32)
        } else {
            None
        },
        rate: num(&a["sample_rate"]) as u32,
        channels: num(&a["channels"]) as u32,
        chapters,
        language: tag(&["language"]),
        bitrate: num(&a["bit_rate"]) as u64,
        extra: [
            "date",
            "copyright",
            "description",
            "comment",
            "grouping",
            "synopsis",
        ]
        .iter()
        .filter_map(|k| {
            let value = tag(&[k]);
            (!value.is_empty()).then(|| (k.to_string(), value))
        })
        // Audible ASIN written by download tools; used only for Audible lookups.
        .chain(asin.map(|v| ("asin".to_string(), v)))
        .collect(),
        cover: streams
            .iter()
            .find(|s| s["disposition"]["attached_pic"] == 1)
            .and_then(|s| s["index"].as_u64()),
    })
}
pub fn art(p: &Path, index: u64, stop: &Stop) -> Result<Vec<u8>> {
    let raw = run(
        tool("ffmpeg")?.arg("-i").arg(p).args([
            "-map",
            &format!("0:{index}"),
            "-frames:v",
            "1",
            "-c:v",
            "copy",
            "-f",
            "image2pipe",
            "pipe:1",
        ]),
        stop,
    )?;
    if raw.starts_with(&[255, 216, 255]) || raw.starts_with(b"\x89PNG") {
        return Ok(raw);
    }
    run(
        tool("ffmpeg")?.arg("-i").arg(p).args([
            "-map",
            &format!("0:{index}"),
            "-frames:v",
            "1",
            "-vf",
            "scale=1600:1600:force_original_aspect_ratio=decrease",
            "-c:v",
            "mjpeg",
            "-q:v",
            "2",
            "-f",
            "image2pipe",
            "pipe:1",
        ]),
        stop,
    )
}
pub fn scan(
    paths: Vec<PathBuf>,
    stop: &Stop,
    progress: impl Fn(String, f32),
) -> Result<(Vec<Track>, Vec<u8>, Vec<String>)> {
    let mut files = vec![];
    fn visit(p: PathBuf, v: &mut Vec<PathBuf>) -> Result<()> {
        if p.is_dir() {
            for item in fs::read_dir(p).map_err(err)? {
                let e = item.map_err(err)?;
                if !e.file_type().map_err(err)?.is_symlink()
                    && !e.file_name().to_string_lossy().starts_with('.')
                {
                    visit(e.path(), v)?
                }
            }
        } else if p.is_file() {
            v.push(plain(p.canonicalize().map_err(err)?))
        }
        Ok(())
    }
    for p in paths {
        visit(p, &mut files)?
    }
    files.sort_by(|a, b| natord::compare(&a.to_string_lossy(), &b.to_string_lossy()));
    files.dedup();
    let mut tracks = Vec::new();
    let mut skipped = vec![];
    let mut drm = false;
    let mut cover = vec![];
    // Bounded parallel reads, with a deterministic merge in input order.
    let mut audio = vec![];
    for p in &files {
        check(stop)?;
        if matches!(
            p.extension()
                .and_then(|x| x.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "jpg" | "jpeg" | "png"
        ) {
            if cover.is_empty() {
                cover = art(p, 0, stop).unwrap_or_default()
            }
        } else {
            audio.push(p)
        }
    }
    let workers = thread::available_parallelism()
        .map_or(2, usize::from)
        .min(6);
    for (i, batch) in audio.chunks(workers).enumerate() {
        check(stop)?;
        progress(
            crate::trf!(
                "Чтение • {} из {}",
                "Reading • {} of {}",
                i * workers + 1,
                audio.len()
            ),
            (i * workers) as f32 / audio.len() as f32,
        );
        let results = thread::scope(|scope| {
            let handles = batch
                .iter()
                .map(|p| scope.spawn(move || probe(p, stop)))
                .collect::<Vec<_>>();
            handles
                .into_iter()
                .map(|job| {
                    job.join()
                        .unwrap_or_else(|_| Err(crate::tr!("Ошибка чтения", "Read error").into()))
                })
                .collect::<Vec<_>>()
        });
        for (p, result) in batch.iter().zip(results) {
            match result {
                Ok(t) => tracks.push(t),
                Err(e) => {
                    check(stop)?;
                    if audio.len() == 1 || e.starts_with(crate::tr!("Нужен", "Missing")) {
                        return Err(e);
                    }
                    if is_drm(&e) {
                        drm = true;
                        skipped.push(format!("{} (DRM)", name(p)))
                    } else {
                        skipped.push(name(p))
                    }
                }
            }
        }
    }
    if tracks.is_empty() && drm {
        return Err(drm_message().into());
    }
    if tracks.is_empty() {
        return Err(crate::tr!(
            "В выбранных файлах нет доступных аудиодорожек",
            "No usable audio tracks found"
        )
        .into());
    }
    if tracks.iter().all(|t| t.number.1 != 0) {
        tracks.sort_by_key(|t| t.number)
    }
    if let Some(t) = tracks.iter().find(|t| t.cover.is_some()) {
        if let Ok(pic) = art(&t.path, t.cover.unwrap(), stop) {
            cover = pic
        }
    }
    check(stop)?;
    Ok((tracks, cover, skipped))
}
impl Book {
    pub fn add(&mut self, tracks: Vec<Track>, cover: Vec<u8>) {
        if self.cover.is_empty() {
            self.cover = cover
        }
        if self.tracks.is_empty() {
            let t = &tracks[0];
            self.details = t.details.clone();
            self.author = tracks
                .iter()
                .find(|t| !t.author.is_empty())
                .map(|t| t.author.clone())
                .unwrap_or_default();
            self.narrator = tracks
                .iter()
                .find(|t| !t.narrator.is_empty())
                .map(|t| t.narrator.clone())
                .unwrap_or_default();
            self.title = if tracks.len() == 1 && !t.title.is_empty() {
                t.title.clone()
            } else if !t.album.is_empty() {
                t.album.clone()
            } else if tracks.len() > 1 {
                composed(
                    &t.path
                        .parent()
                        .and_then(Path::file_name)
                        .unwrap_or_default()
                        .to_string_lossy(),
                )
            } else {
                name(&t.path)
            };
        }
        for t in tracks {
            if !self.tracks.iter().any(|x| x.path == t.path) {
                self.tracks.push(t)
            }
        }
    }
    pub fn copy_audio(&self) -> bool {
        let Some(t) = self.tracks.first() else {
            return false;
        };
        t.codec == "aac"
            && matches!(t.channels, 1 | 2)
            && (self.tracks.len() == 1
                || self.tracks.iter().all(|x| {
                    x.part.is_some()
                        && x.config == t.config
                        && x.rate == t.rate
                        && x.channels == t.channels
                        && x.path.to_str().is_some_and(|s| !s.contains(['\n', '\r']))
                }))
    }
    pub fn seconds(&self) -> f64 {
        self.tracks.iter().map(|t| t.seconds).sum()
    }
}

// A short mono 16 kHz excerpt from `at` seconds into a file, for on-device
// speech recognition of chapter openings.
pub fn excerpt(path: &Path, at: f64, secs: f64, out: &Path) -> Result<()> {
    let status = tool("ffmpeg")?
        .arg("-ss")
        .arg(format!("{:.3}", at.max(0.)))
        .arg("-t")
        .arg(format!("{secs:.3}"))
        .arg("-i")
        .arg(path)
        .args(["-vn", "-sn", "-dn", "-ac", "1", "-ar", "16000", "-y"])
        .arg(out)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(err)?;
    if status.success() {
        Ok(())
    } else {
        Err("ffmpeg".into())
    }
}
pub fn chapter_list(book: &Book, lens: &[f64]) -> Vec<(String, f64, String)> {
    let mut result = vec![];
    let mut offset = 0.;
    for (i, (t, &len)) in book.tracks.iter().zip(lens).enumerate() {
        if t.chapters.is_empty() {
            let title = if !t.title.is_empty() {
                t.title.clone()
            } else {
                name(&t.path)
            };
            result.push((format!("c{i}-0"), offset, title));
        } else {
            for (j, (s, title)) in t.chapters.iter().enumerate() {
                // A trailing marker duplicated at the next join is not another chapter.
                if j > 0
                    && j + 1 == t.chapters.len()
                    && len - *s < 0.025
                    && book
                        .tracks
                        .get(i + 1)
                        .and_then(|p| p.chapters.first())
                        .is_some_and(|(start, n)| *start < 0.025 && n == title)
                {
                    continue;
                }
                if *s < len {
                    result.push((format!("c{i}-{j}"), offset + s, title.clone()))
                }
            }
        }
        offset += len;
    }
    result
}
const SERIES: &[&str] = &["series", "series_name"];
const SERIES_INDEX: &[&str] = &["series-part", "series_part", "series part", "series_index"];
/// ISO 639-2 for an M4B: "ru" and "ru-RU" are "rus" there.
fn language3(code: &str) -> String {
    let c = code.split('-').next().unwrap_or("").to_lowercase();
    match c.as_str() {
        "en" => "eng",
        "ru" => "rus",
        "de" => "deu",
        "fr" => "fra",
        "es" => "spa",
        "it" => "ita",
        "pt" => "por",
        "uk" => "ukr",
        "be" => "bel",
        "pl" => "pol",
        "cs" => "ces",
        "nl" => "nld",
        "sv" => "swe",
        "ja" => "jpn",
        "zh" => "zho",
        "ko" => "kor",
        "tr" => "tur",
        _ => &c,
    }
    .into()
}
// The short description field holds 255 characters at most.
fn short(s: &str) -> String {
    if s.chars().count() <= 255 {
        return s.into();
    }
    let cut: String = s.chars().take(254).collect();
    let cut = cut.rsplit_once(char::is_whitespace).map_or(&*cut, |x| x.0);
    format!("{}…", cut.trim_end())
}
/// Tag changes for a book made from `from`. `all` also repeats the unchanged
/// fields that FFmpeg drops when it writes a new M4B.
fn edits(book: &Book, from: &Track, all: bool) -> Vec<Edit> {
    let (new, old) = (&book.details, &from.details);
    let mut out = vec![];
    let mut free = |main: &'static str, others: &[&'static str], a: &str, b: &str| {
        if all || a.trim() != b {
            out.push(Edit::text(Key::Free(main), a));
            out.extend(others.iter().map(|k| Edit::text(Key::Free(k), "")));
        }
    };
    free("SERIES", &SERIES[1..], &new.series, &old.series);
    free(
        "SERIES-PART",
        &SERIES_INDEX[1..],
        &new.series_index,
        &old.series_index,
    );
    free(
        "LANGUAGE",
        &[],
        &language3(&new.language),
        &language3(&old.language),
    );
    free("PUBLISHER", &[], &new.publisher, &old.publisher);
    free("ISBN", &[], &new.isbn, &old.isbn);
    free("ASIN", &["audible_asin", "cdek"], &new.asin, &old.asin);
    free(
        "NARRATOR",
        &[
            "narrators",
            "narrated by",
            "read by",
            "reader",
            "чтец",
            "исполнитель",
        ],
        &book.narrator,
        &from.narrator,
    );
    for (key, a, b) in [
        (b"\xa9day", &new.date, &old.date),
        (b"cprt", &new.copyright, &old.copyright),
    ] {
        if a.trim() != b {
            out.push(Edit::text(Key::Plain(key), a))
        }
    }
    if new.description.trim() != old.description {
        out.push(Edit::text(Key::Plain(b"ldes"), &new.description));
        out.push(Edit::text(
            Key::Plain(b"desc"),
            &short(new.description.trim()),
        ));
        // Many players show the comment; replace it only if it held the same text.
        let comment = from.extra.iter().find(|x| x.0 == "comment");
        if comment.is_none_or(|(_, c)| *c == old.description || *c == short(&old.description)) {
            out.push(Edit::text(Key::Plain(b"\xa9cmt"), &new.description));
        }
    }
    out
}
fn same_details(book: &Book, t: &Track) -> bool {
    let (a, b) = (&book.details, &t.details);
    [
        (&a.series, &b.series),
        (&a.series_index, &b.series_index),
        (&a.publisher, &b.publisher),
        (&a.date, &b.date),
        (&a.isbn, &b.isbn),
        (&a.asin, &b.asin),
        (&a.copyright, &b.copyright),
        (&a.description, &b.description),
    ]
    .iter()
    .all(|(a, b)| a.trim() == b.trim())
        && (a.language.is_empty() || language3(&a.language) == language3(&b.language))
}
/// Saves a copy of a finished M4B with the book's new tags, cover and chapter
/// titles. Audio is copied as it is, so nothing is built again.
pub fn retag(book: &Book, out: &Path, stop: &Stop, progress: impl Fn(String, f32)) -> Result<()> {
    if out.try_exists().map_err(err)? {
        return Err(crate::tr!(
            "Этот файл уже существует. Выберите новое имя.",
            "This file already exists. Choose a different name."
        )
        .into());
    }
    let [t] = &book.tracks[..] else {
        return Err(crate::tr!(
            "Так можно сохранить только книгу из одного файла M4B",
            "Only a book in one M4B file can be saved this way"
        )
        .into());
    };
    let mut marks = t.chapters.clone();
    for (id, title) in &book.renames {
        let mark = id
            .strip_prefix("c0-")
            .and_then(|i| marks.get_mut(i.parse::<usize>().ok()?))
            .ok_or(crate::tr!(
                "В файле нет списка глав: для названий нужна сборка M4B",
                "The file has no chapter list: new titles need a new M4B build"
            ))?;
        mark.1 = title.replace(['\r', '\n'], " ");
    }
    let titles: Vec<String> = marks.iter().map(|m| m.1.clone()).collect();
    let titles = (!book.renames.is_empty()).then_some(&titles[..]);
    let mut list = edits(book, t, false);
    if book.title.trim() != t.title {
        for k in [b"\xa9nam", b"\xa9alb"] {
            list.push(Edit::text(Key::Plain(k), &book.title));
        }
    }
    if book.author.trim() != t.author {
        for k in [b"\xa9ART", b"aART"] {
            list.push(Edit::text(Key::Plain(k), &book.author));
        }
        for k in ["author", "book_author", "bookauthor", "автор"] {
            list.push(Edit::text(Key::Free(k), ""));
        }
    }
    if book.narrator.trim() != t.narrator {
        list.push(Edit::text(Key::Plain(b"\xa9wrt"), &book.narrator));
    }
    let picture = |p: &Path, i: Option<u64>| i.map_or(Ok(vec![]), |i| art(p, i, stop));
    if book.cover != picture(&t.path, t.cover)? {
        list.push(Edit {
            key: Key::Plain(b"covr"),
            value: (!book.cover.is_empty()).then(|| book.cover.clone()),
        });
    }
    let parent = out.parent().ok_or(crate::tr!(
        "Нужна папка назначения",
        "Choose a destination folder"
    ))?;
    let stage = tempfile::Builder::new()
        .prefix("BookSplice-")
        .suffix(".partial.m4b")
        .tempfile_in(parent)
        .map_err(err)?
        .into_temp_path();
    let label = crate::tr!("Копирование", "Copying");
    tags::copy(&t.path, &stage, &list, titles, stop, |p| {
        progress(label.into(), p * 0.8)
    })?;
    progress(
        crate::tr!("Проверка глав и звука", "Checking chapters and audio").into(),
        0.82,
    );
    let packets = |p: &Path| {
        run(
            tool("ffmpeg")?
                .arg("-i")
                .arg(p)
                .args(["-map", "0:a:0", "-c", "copy"])
                // Where M4B parts were joined, times step back a little; the
                // hash is of the audio alone, so the packets are just counted.
                .args(["-bsf:a", "setts=ts=N", "-f", "hash", "-"]),
            stop,
        )
    };
    let a = probe(&stage, stop)?;
    let (before, after) = thread::scope(|s| {
        let before = s.spawn(|| packets(&t.path));
        let after = packets(&stage);
        (
            before.join().unwrap_or_else(|_| Err("ffmpeg".into())),
            after,
        )
    });
    if before? != after?
        || a.chapters != marks
        || a.seconds != t.seconds
        || a.config != t.config
        || a.title != book.title.trim()
        || a.author != book.author.trim()
        || a.narrator != book.narrator.trim()
        || !same_details(book, &a)
        || picture(&stage, a.cover)? != book.cover
    {
        return Err(crate::tr!(
            "Копия не прошла проверку. Соберите книгу заново.",
            "The copy did not pass the check. Build the book again instead."
        )
        .into());
    }
    check(stop)?;
    publish(stage, out).map_err(err)
}
fn metadata(marks: &[(f64, String)], total: f64, rate: u32) -> Result<String> {
    let mut data = String::from(";FFMETADATA1\n");
    for (i, (t, n)) in marks.iter().enumerate() {
        let start = (t * rate as f64).round() as u64;
        let end = (marks.get(i + 1).map_or(total, |c| c.0) * rate as f64).round() as u64;
        if end <= start {
            return Err(crate::trf!(
                "Некорректная граница главы «{n}»",
                "Invalid chapter boundary for “{n}”"
            ));
        }
        let title = n
            .replace('\\', "\\\\")
            .replace(';', "\\;")
            .replace('=', "\\=")
            .replace('#', "\\#")
            .replace(['\r', '\n'], " ");
        data.push_str(&format!(
            "[CHAPTER]\nTIMEBASE=1/{rate}\nSTART={start}\nEND={end}\ntitle={title}\n"
        ));
    }
    Ok(data)
}
fn encode(
    apple: bool,
    book: &Book,
    target: &Path,
    rate: u32,
    ch: u32,
    stop: &Stop,
    progress: &impl Fn(String, f32),
) -> Result<Vec<f64>> {
    let kbps = if ch == 1 {
        "128k"
    } else if book.tracks.iter().any(|t| t.bitrate >= 190000) {
        "256k"
    } else {
        "192k"
    };
    let rate_s = rate.to_string();
    let ch_s = ch.to_string();
    let mut encoder = tool("ffmpeg")?
        .args([
            "-f",
            "f32le",
            "-ar",
            &rate_s,
            "-ac",
            &ch_s,
            "-i",
            "pipe:0",
            "-c:a",
            if apple { "aac_at" } else { "aac" },
            "-b:a",
            kbps,
            "-movie_timescale",
            &rate_s,
            "-f",
            "ipod",
        ])
        .arg(target)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let log = read(encoder.stderr.take().unwrap());
    let mut lens = vec![];
    let mut buf = vec![0; 256 * 1024];
    let mut elapsed = 0.;
    let total = book.seconds();
    let mut last = std::time::Instant::now();
    let result = (|| -> Result<()> {
        let mut sink = encoder.stdin.take().unwrap();
        for (i, t) in book.tracks.iter().enumerate() {
            check(stop)?;
            let mut dec = tool("ffmpeg")?
                .arg("-i")
                .arg(&t.path)
                .args([
                    "-map", "0:a:0", "-ar", &rate_s, "-ac", &ch_s, "-f", "f32le", "pipe:1",
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(err)?;
            let errors = read(dec.stderr.take().unwrap());
            let mut source = dec.stdout.take().unwrap();
            let mut size = 0u64;
            let stride = 4. * ch as f64 * rate as f64;
            let transfer = (|| -> Result<()> {
                loop {
                    check(stop)?;
                    let n = source.read(&mut buf).map_err(err)?;
                    if n == 0 {
                        break;
                    }
                    sink.write_all(&buf[..n]).map_err(err)?;
                    size += n as u64;
                    if last.elapsed().as_millis() > 200 {
                        progress(
                            crate::trf!(
                                "Кодирование • {} из {}",
                                "Encoding • {} of {}",
                                i + 1,
                                book.tracks.len()
                            ),
                            (((elapsed + size as f64 / stride) / total) as f32).min(1.) * 0.8,
                        );
                        last = std::time::Instant::now();
                    }
                }
                Ok(())
            })();
            if transfer.is_err() {
                let _ = dec.kill();
            }
            let status = dec.wait().map_err(err)?;
            transfer?;
            if !status.success() || size == 0 {
                return Err(crate::trf!(
                    "Не удалось прочитать {}. {}",
                    "Could not read {}. {}",
                    name(&t.path),
                    String::from_utf8_lossy(&errors.join().unwrap_or_default())
                ));
            }
            let seconds = size as f64 / stride;
            if seconds + 1.0 < t.seconds * 0.98 {
                return Err(crate::trf!(
                    "Неожиданно короткая запись • {}",
                    "Unexpectedly short recording • {}",
                    name(&t.path)
                ));
            }
            elapsed += seconds;
            lens.push(seconds);
        }
        // Keep the last partial AAC packet. The output edit will hide padding.
        if apple {
            sink.write_all(&[0; 32768]).map_err(err)?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = encoder.kill();
    }
    let status = encoder.wait().map_err(err)?;
    let message = log.join().unwrap_or_default();
    check(stop)?;
    if !status.success() && !message.is_empty() {
        return Err(String::from_utf8_lossy(&message).into_owned());
    }
    result?;
    if !status.success() {
        return Err(crate::tr!("Ошибка кодирования AAC", "AAC encoding failed").into());
    }
    Ok(lens)
}
// Gives the finished file its name without replacing another one.
fn publish(stage: tempfile::TempPath, out: &Path) -> std::io::Result<()> {
    match stage.persist_noclobber(out) {
        Ok(()) => Ok(()),
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => Err(e.error),
        // exFAT and some network disks have neither exclusive rename nor hard links.
        Err(e) => reserve(e.path, out),
    }
}
// Takes the name with an empty file first, so only our own file is replaced.
fn reserve(stage: tempfile::TempPath, out: &Path) -> std::io::Result<()> {
    drop(fs::File::options().write(true).create_new(true).open(out)?);
    stage.persist(out).map_err(|e| {
        let _ = fs::remove_file(out);
        e.error
    })
}
pub fn convert(book: &Book, out: &Path, stop: &Stop, progress: impl Fn(String, f32)) -> Result<()> {
    if out.try_exists().map_err(err)? {
        return Err(crate::tr!(
            "Этот файл уже существует. Выберите новое имя.",
            "This file already exists. Choose a different name."
        )
        .into());
    }
    let first = book
        .tracks
        .first()
        .ok_or(crate::tr!("Добавьте аудио", "Add audio first"))?;
    let copy = book.copy_audio();
    let rate = if copy
        || (matches!(first.rate, 44100 | 48000) && book.tracks.iter().all(|t| t.rate == first.rate))
    {
        first.rate
    } else {
        44100
    };
    let ch = if book.tracks.iter().all(|t| t.channels == 1) {
        1
    } else {
        2
    };
    let scratch = tempfile::Builder::new()
        .prefix("BookSplice-")
        .tempdir()
        .map_err(err)?;
    let encoded = scratch.path().join("stream.m4a");
    let concat = scratch.path().join("parts.ffconcat");
    let mut parts = vec![];
    let join =
        copy && (book.tracks.len() > 1 || first.part.as_ref().is_some_and(|x| x.spans.len() > 1));
    let mut apple =
        cfg!(target_os = "macos") && !copy && book.tracks.iter().all(|t| t.codec == "mp3");
    let (input, lens) = if join {
        let mut list = String::from("ffconcat version 1.0\n");
        let mut lens = vec![];
        for t in &book.tracks {
            let part = t
                .part
                .clone()
                .ok_or(crate::tr!("Нет данных AAC", "Missing AAC data"))?;
            let raw = t
                .path
                .to_str()
                .ok_or(crate::tr!("Некорректный путь", "Invalid path"))?;
            #[cfg(windows)]
            let absolute = raw.strip_prefix(r"\\?\").unwrap_or(raw).replace('\\', "/");
            #[cfg(windows)]
            let raw = absolute.as_str();
            if raw.contains(['\n', '\r']) {
                return Err(crate::tr!(
                    "Недопустимый перенос строки в имени файла",
                    "Line breaks in file names are unsupported"
                )
                .into());
            }
            let path = raw.replace('\'', "'\\''");
            list.push_str(&format!(
                "file 'file:{path}'\noption ignore_editlist 1\nduration {:.9}\n",
                part.packets as f64 * 1024. / rate as f64
            ));
            lens.push(part.frames as f64 / rate as f64);
            parts.push(part);
        }
        fs::write(&concat, list).map_err(err)?;
        (&concat, lens)
    } else if copy {
        (&first.path, vec![first.seconds])
    } else {
        let lengths = match encode(apple, book, &encoded, rate, ch, stop, &progress) {
            Err(_) if apple => {
                check(stop)?;
                apple = false;
                if encoded.exists() {
                    fs::remove_file(&encoded).map_err(err)?;
                }
                encode(false, book, &encoded, rate, ch, stop, &progress)?
            }
            result => result?,
        };
        (&encoded, lengths)
    };
    check(stop)?;
    let total = lens.iter().sum::<f64>();
    let resolved = chapter_list(book, &lens);
    if !book.renames.is_empty() {
        let expected = chapter_list(
            book,
            &book.tracks.iter().map(|t| t.seconds).collect::<Vec<_>>(),
        );
        if !expected
            .iter()
            .map(|c| &c.0)
            .eq(resolved.iter().map(|c| &c.0))
            || book
                .renames
                .keys()
                .any(|id| !resolved.iter().any(|c| &c.0 == id))
        {
            return Err(crate::tr!(
                "Изменилась структура глав. Отмените правки глав.",
                "Chapter structure changed. Undo chapter edits."
            )
            .into());
        }
    }
    let marks: Vec<_> = resolved
        .into_iter()
        .map(|(id, start, name)| (start, book.renames.get(&id).cloned().unwrap_or(name)))
        .collect();
    let meta = scratch.path().join("chapters.ffmeta");
    fs::write(&meta, metadata(&marks, total, rate)?).map_err(err)?;
    let parent = out.parent().ok_or(crate::tr!(
        "Нужна папка назначения",
        "Choose a destination folder"
    ))?;
    let stage = tempfile::Builder::new()
        .prefix("BookSplice-")
        .suffix(".partial.m4b")
        .tempfile_in(parent)
        .map_err(err)?
        .into_temp_path();
    progress(crate::tr!("Сборка M4B", "Assembling M4B").into(), 0.82);
    let mut c = tool("ffmpeg")?;
    if join {
        c.args(["-f", "concat", "-safe", "0"]);
    }
    c.arg("-i")
        .arg(input)
        .args(["-f", "ffmetadata", "-i"])
        .arg(&meta);
    let cover = scratch.path().join(if book.cover.starts_with(b"\x89PNG") {
        "cover.png"
    } else {
        "cover.jpg"
    });
    if !book.cover.is_empty() {
        fs::write(&cover, &book.cover).map_err(err)?;
        c.arg("-i").arg(&cover);
    }
    c.args([
        "-map",
        "0:a:0",
        "-map_metadata",
        "0",
        "-map_chapters",
        "1",
        "-c:a",
        "copy",
    ]);
    if !book.cover.is_empty() {
        c.args([
            "-map",
            "2:v:0",
            "-c:v",
            "copy",
            "-disposition:v:0",
            "attached_pic",
        ]);
    }
    for (k, v) in [
        ("title", &book.title),
        ("album", &book.title),
        ("artist", &book.author),
        ("album_artist", &book.author),
        ("composer", &book.narrator),
    ] {
        c.arg("-metadata").arg(format!("{k}={}", v.trim()));
    }
    for (key, value) in &first.extra {
        c.arg("-metadata").arg(format!("{key}={value}"));
    }
    let language = language3(&book.details.language);
    if language.len() == 3 {
        c.arg("-metadata:s:a:0").arg(format!("language={language}"));
    }
    // Pipe to a seekable file via stdout is not portable. Reserve the output exclusively.
    c.args([
        "-metadata",
        "track=",
        "-metadata",
        "disc=",
        "-metadata",
        "media_type=2",
        "-metadata",
        "genre=Audiobook",
        "-movie_timescale",
        &rate.to_string(),
        "-use_editlist",
        "1",
        "-brand",
        "M4B ",
        "-movflags",
        "disable_chpl",
        "-f",
        "ipod",
    ]);
    run(c.arg("-y").arg(&stage), stop)?;
    if apple {
        let mut encoded_part = timeline::inspect(&stage, rate).ok_or(crate::tr!(
            "Не удалось проверить задержку AudioToolbox",
            "Could not verify AudioToolbox delay"
        ))?;
        let expected = (total * rate as f64).round() as u64;
        if encoded_part.frames < expected || encoded_part.frames - expected > 10000 {
            return Err(crate::tr!(
                "Неверная длительность AudioToolbox",
                "Invalid AudioToolbox duration"
            )
            .into());
        }
        if encoded_part.spans.len() != 1 {
            return Err(crate::tr!(
                "Ошибка временной шкалы AudioToolbox",
                "Invalid AudioToolbox timeline"
            )
            .into());
        }
        encoded_part.spans[0].1 = expected;
        encoded_part.frames = expected;
        parts.push(encoded_part);
    }
    if !parts.is_empty() {
        timeline::apply(&stage, rate, &parts)?;
    }
    tags::apply(&stage, &edits(book, first, true))?;
    progress(
        crate::tr!("Проверка глав и звука", "Checking chapters and audio").into(),
        0.91,
    );
    let a = probe(&stage, stop)?;
    if a.codec != "aac"
        || a.rate != rate
        || a.stored_roles.0 != book.author.trim()
        || a.stored_roles.1 != book.narrator.trim()
        || a.channels != ch
        || (a.seconds - total).abs()
            > if parts.is_empty() {
                0.075
            } else {
                1. / rate as f64
            }
        || a.title != book.title.trim()
        || (!book.cover.is_empty() && a.cover.is_none())
        || !same_details(book, &a)
    {
        return Err(crate::trf!(
            "Не прошла проверка M4B. Ожидалось {total:.3} с, получено {:.3} с.",
            "M4B validation failed. Expected {total:.3} s, got {:.3} s.",
            a.seconds
        ));
    }
    if a.chapters.len() != marks.len()
        || a.chapters
            .iter()
            .zip(&marks)
            .any(|((s, n), (t, m))| (s - t).abs() > 0.01 || n != &m.replace(['\r', '\n'], " "))
    {
        return Err(crate::trf!(
            "Ошибка проверки глав ({} из {})",
            "Chapter validation failed ({} of {})",
            a.chapters.len(),
            marks.len()
        ));
    }
    thread::scope(|scope| -> Result<()> {
        let decode = scope.spawn(|| {
            run(
                tool("ffmpeg")?
                    .arg("-i")
                    .arg(&stage)
                    .args(["-map", "0:a:0", "-f", "null", "-"]),
                stop,
            )
        });
        check(stop)?;
        #[cfg(target_os = "macos")]
        {
            use std::os::macos::fs::MetadataExt;
            let helper = std::env::current_exe()
                .map_err(err)?
                .with_file_name("BookSpliceVerify");
            if helper.is_file() {
                progress(
                    crate::tr!(
                        "Проверка FFmpeg и AVFoundation",
                        "Checking with FFmpeg and AVFoundation"
                    )
                    .into(),
                    0.94,
                );
                let frames = (a.seconds * rate as f64).round() as i64;
                let raw = run(
                    cmd(&helper)
                        .arg(&stage)
                        .arg(rate.to_string())
                        .arg(frames.to_string())
                        .arg(ch.to_string()),
                    stop,
                )
                .map_err(|e| format!("AVFoundation • {e}"))?;
                let av: Value = serde_json::from_slice(&raw).map_err(err)?;
                let chapters = av["chapters"].as_array().ok_or(crate::tr!(
                    "AVFoundation не видит главы",
                    "AVFoundation could not read chapters"
                ))?;
                if av["gaps"] != 0
                    || av["decoded_frames"] != frames
                    || chapters.len() != marks.len()
                    || chapters
                        .iter()
                        .zip(&marks)
                        .any(|(x, (t, _))| (num(&x["start"]) - t).abs() > 0.01)
                {
                    return Err(crate::tr!(
                        "AVFoundation обнаружил разрыв звука или несовпадение глав",
                        "AVFoundation detected an audio gap or mismatched chapters"
                    )
                    .into());
                }
            }
            if fs::metadata(&stage).map_err(err)?.st_flags() & 0x8000 != 0 {
                return Err(crate::tr!(
                    "iCloud скрыл временный файл. Выберите локальную папку.",
                    "iCloud hid the temporary file. Choose a local folder."
                )
                .into());
            }
        }
        decode.join().map_err(|_| {
            crate::tr!("Прервана проверка FFmpeg", "FFmpeg validation interrupted")
        })??;
        Ok(())
    })?;
    check(stop)?;
    publish(stage, out).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn staged(dir: &Path) -> tempfile::TempPath {
        let mut f = tempfile::NamedTempFile::new_in(dir).unwrap();
        f.write_all(b"new").unwrap();
        f.into_temp_path()
    }
    fn never_replaces(dir: &Path, save: fn(tempfile::TempPath, &Path) -> std::io::Result<()>) {
        let out = dir.join("Книга.m4b");
        save(staged(dir), &out).unwrap();
        assert_eq!(fs::read(&out).unwrap(), b"new");
        fs::write(&out, b"old").unwrap();
        let e = save(staged(dir), &out).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&out).unwrap(), b"old");
        // No temporary files stay behind; macOS adds "._" files on exFAT.
        let left = fs::read_dir(dir).unwrap().flatten();
        let left = left.filter(|e| !e.file_name().to_string_lossy().starts_with("._"));
        assert_eq!(left.count(), 1);
    }
    #[test]
    fn names_are_composed() {
        let p = Path::new("/x/\u{417}\u{432}\u{435}\u{308}зды.mp3");
        assert_eq!(name(p), "Звёзды");
    }
    #[test]
    fn publishes_without_replacing() {
        never_replaces(tempfile::tempdir().unwrap().path(), publish);
        never_replaces(tempfile::tempdir().unwrap().path(), reserve);
    }
    // Mounts a small exFAT image: cargo test exfat -- --ignored
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn publishes_on_exfat() {
        let tmp = tempfile::tempdir().unwrap();
        let (img, disk) = (tmp.path().join("x.dmg"), tmp.path().join("disk"));
        let hdiutil = |args: &[&std::ffi::OsStr]| {
            let s = Command::new("hdiutil").args(args).status().unwrap();
            assert!(s.success());
        };
        let o = std::ffi::OsStr::new;
        hdiutil(&[
            o("create"),
            o("-size"),
            o("40m"),
            o("-fs"),
            o("ExFAT"),
            o("-volname"),
            o("X"),
            img.as_os_str(),
        ]);
        hdiutil(&[
            o("attach"),
            o("-nobrowse"),
            o("-mountpoint"),
            disk.as_os_str(),
            img.as_os_str(),
        ]);
        let books = disk.join("books");
        fs::create_dir(&books).unwrap();
        let native = staged(&books).persist_noclobber(books.join("a")).is_err();
        let result = std::panic::catch_unwind(|| never_replaces(&books, publish));
        hdiutil(&[o("detach"), o("-force"), disk.as_os_str()]);
        assert!(native, "exFAT now supports exclusive rename");
        result.unwrap();
    }
    #[test]
    fn conversion() {
        let stop = Stop::default();
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        let file = base.join("10 странное имя.bin");
        let other = base.join("2.mp3");
        for (p, fmt, rate) in [(&file, "flac", "48000"), (&other, "mp3", "44100")] {
            run(
                tool("ffmpeg")
                    .unwrap()
                    .args([
                        "-f",
                        "lavfi",
                        "-i",
                        "sine=frequency=551:duration=1.37",
                        "-ar",
                        rate,
                        "-metadata",
                        "artist=Автор",
                        "-metadata",
                        "album_artist=Чтец",
                        "-metadata",
                        "composer=Переводчик: Другой",
                        "-metadata",
                        "NARRATOR=Чтец",
                        "-metadata",
                        "album=Книга",
                        "-metadata",
                        "title=Глава #1; тест=да",
                        "-f",
                        fmt,
                    ])
                    .arg(p),
                &stop,
            )
            .unwrap();
        }
        let jpg = base.join("cover.jpg");
        image::RgbImage::new(80, 80).save(&jpg).unwrap();
        let (tracks, pic, skipped) = scan(vec![base.into()], &stop, |_, _| {}).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(tracks[0].codec, "mp3");
        assert_eq!(tracks[1].codec, "flac");
        assert!(!pic.is_empty());
        let mut b = Book::default();
        b.add(tracks, pic);
        let out = base.join("Книга.m4b");
        convert(&b, &out, &stop, |_, _| {}).unwrap();
        let result = probe(&out, &stop).unwrap();
        assert_eq!(result.author, "Автор");
        assert_eq!(result.narrator, "Чтец");
        assert_eq!(result.chapters.len(), 2);
        assert!((result.seconds - 2.74).abs() < 0.002);
        assert!(result.cover.is_some());
        assert!(convert(&b, &out, &stop, |_, _| {}).is_err());
        let mut single = Book::default();
        single.add(vec![result], b.cover);
        assert!(single.copy_audio());
        let copy = base.join("copy.m4b");
        convert(&single, &copy, &stop, |_, _| {}).unwrap();
        let digest = |path: &Path| {
            run(
                tool("ffmpeg")
                    .unwrap()
                    .arg("-i")
                    .arg(path)
                    .args(["-map", "0:a", "-c", "copy", "-f", "hash", "-"]),
                &stop,
            )
            .unwrap()
        };
        assert_eq!(digest(&out), digest(&copy));
        stop.store(true, Ordering::Relaxed);
        let no = base.join("cancel.m4b");
        assert!(convert(&single, &no, &stop, |_, _| {}).is_err());
        assert!(!no.exists());
    }
    fn sample(p: &Path, extra: &[&str]) {
        run(
            tool("ffmpeg")
                .unwrap()
                .args([
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:duration=3",
                    "-c:a",
                    "aac",
                ])
                .args(extra)
                .arg(p),
            &Stop::default(),
        )
        .unwrap();
    }
    fn details() -> Details {
        Details {
            series: "Архив Буресвета".into(),
            series_index: "3.5".into(),
            language: "ru".into(),
            publisher: "Азбука".into(),
            date: "2021-05".into(),
            isbn: "9785389324961".into(),
            asin: "B0D9JRXHPT".into(),
            copyright: "© Автор".into(),
            description: format!("Первый абзац.\n\n{}", "слово ".repeat(80).trim()),
        }
    }
    #[test]
    fn details_survive_a_build() {
        let stop = Stop::default();
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.m4a");
        sample(&src, &["-metadata", "comment=Свой текст"]);
        let mut b = Book::default();
        b.add(vec![probe(&src, &stop).unwrap()], vec![]);
        b.title = "Книга".into();
        b.author = "Автор".into();
        b.narrator = "Чтец".into();
        b.details = details();
        let one = dir.path().join("1.m4b");
        convert(&b, &one, &stop, |_, _| {}).unwrap();
        let t = probe(&one, &stop).unwrap();
        let mut want = details();
        want.language = "rus".into();
        assert_eq!(t.details, want);
        let get = |k: &str| t.extra.iter().find(|x| x.0 == k).unwrap().1.clone();
        assert_eq!(get("comment"), "Свой текст");
        assert!(get("description").ends_with('…') && get("description").chars().count() <= 255);
        // Building from that M4B keeps every detail.
        let mut again = Book::default();
        again.add(vec![t], vec![]);
        let two = dir.path().join("2.m4b");
        convert(&again, &two, &stop, |_, _| {}).unwrap();
        assert_eq!(probe(&two, &stop).unwrap().details, want);
    }
    #[test]
    fn retags_without_a_build() {
        let stop = Stop::default();
        let dir = tempfile::tempdir().unwrap();
        let raw = dir.path().join("raw.m4a");
        sample(&raw, &[]);
        let mut b = Book::default();
        b.add(vec![probe(&raw, &stop).unwrap()], vec![]);
        (b.title, b.author) = ("Книга".into(), "Автор".into());
        b.tracks[0].chapters = vec![(0., "Пролог".into()), (1.5, "Глава 1".into())];
        let built = dir.path().join("built.m4b");
        convert(&b, &built, &stop, |_, _| {}).unwrap();
        // moov before the audio, so every offset has to move; and no tags at all.
        let fast = dir.path().join("fast.m4b");
        run(
            tool("ffmpeg")
                .unwrap()
                .arg("-i")
                .arg(&built)
                .args([
                    "-map",
                    "0:a",
                    "-c",
                    "copy",
                    "-movflags",
                    "+faststart",
                    "-f",
                    "ipod",
                ])
                .arg(&fast),
            &stop,
        )
        .unwrap();
        let bare = dir.path().join("bare.m4b");
        run(
            tool("ffmpeg")
                .unwrap()
                .arg("-i")
                .arg(&built)
                .args(["-map", "0:a", "-c", "copy", "-map_metadata", "-1"])
                .args(["-fflags", "+bitexact", "-empty_hdlr_name", "1", "-f", "mp4"])
                .arg(&bare),
            &stop,
        )
        .unwrap();
        let picture = |n: u32| {
            let p = dir.path().join("p.png");
            image::RgbImage::new(n, n).save(&p).unwrap();
            fs::read(p).unwrap()
        };
        for (i, src) in [&built, &fast, &bare].into_iter().enumerate() {
            let before = fs::read(src).unwrap();
            let mut b = Book::default();
            b.add(vec![probe(src, &stop).unwrap()], vec![]);
            b.title = "Новое имя".into();
            b.author = "Другой".into();
            b.narrator = "Чтец".into();
            b.details = details();
            b.cover = picture(400);
            let out = dir.path().join(format!("out{i}.m4b"));
            retag(&b, &out, &stop, |_, _| {}).unwrap_or_else(|e| panic!("{i} {e}"));
            assert_eq!(fs::read(src).unwrap(), before);
            assert!(retag(&b, &out, &stop, |_, _| {}).is_err());
            // Everything decodes, and the tags can be cleared again.
            run(
                tool("ffmpeg")
                    .unwrap()
                    .arg("-i")
                    .arg(&out)
                    .args(["-f", "null", "-"]),
                &stop,
            )
            .unwrap();
            let t = probe(&out, &stop).unwrap();
            assert_eq!(t.details.series, "Архив Буресвета");
            assert_eq!(t.album, "Новое имя");
            let cover = art(&out, t.cover.unwrap(), &stop).unwrap();
            assert_eq!(cover, b.cover);
            let mut c = Book::default();
            c.add(vec![t], cover);
            c.details = Details {
                language: "ru".into(),
                ..Default::default()
            };
            c.cover.clear();
            let clean = dir.path().join(format!("clean{i}.m4b"));
            retag(&c, &clean, &stop, |_, _| {}).unwrap();
            let t = probe(&clean, &stop).unwrap();
            assert_eq!((t.cover, t.details.isbn.as_str()), (None, ""));
            assert_eq!(t.details.description, "");
            // New chapter titles, longer and shorter, and once more over them.
            let mut from = clean;
            for (n, name) in ["Очень длинное название • Вторая", "I"].iter().enumerate()
            {
                let mut c = Book::default();
                c.add(vec![probe(&from, &stop).unwrap()], vec![]);
                c.renames.insert("c0-1".into(), name.to_string());
                let next = dir.path().join(format!("named{i}{n}.m4b"));
                retag(&c, &next, &stop, |_, _| {}).unwrap_or_else(|e| panic!("{i} {e}"));
                let t = probe(&next, &stop).unwrap();
                assert_eq!(t.chapters[0], c.tracks[0].chapters[0]);
                assert_eq!(t.chapters[1], (1.5, name.to_string()));
                let bytes = fs::read(&next).unwrap();
                let old = "Глава 1".as_bytes();
                let listed = bytes.windows(4).any(|w| w == b"chpl");
                assert_eq!(listed, i > 0, "{i}");
                // Nero's list, when there is one, gets the new title too.
                let kept = bytes.windows(old.len()).filter(|w| *w == old).count();
                assert!(kept <= 1, "{i} {kept}");
                from = next;
            }
            c.renames.insert("c0-9".into(), "Другая".into());
            assert!(retag(&c, &dir.path().join("no.m4b"), &stop, |_, _| {}).is_err());
        }
        // Only the results are left, no partial files.
        let left = fs::read_dir(dir.path()).unwrap().flatten();
        assert!(!left
            .into_iter()
            .any(|e| e.file_name().to_string_lossy().contains("partial")));
        let stopped = Stop::new(AtomicBool::new(true));
        let mut b = Book::default();
        b.add(vec![probe(&built, &stop).unwrap()], vec![]);
        assert!(retag(&b, &dir.path().join("x.m4b"), &stopped, |_, _| {}).is_err());
        assert!(!dir.path().join("x.m4b").exists());
    }
    #[test]
    fn formats_and_missing_cover() {
        let dir = tempfile::tempdir().unwrap();
        let stop = Stop::default();
        for (ext, codec) in [
            ("wav", "pcm_s16le"),
            ("m4a", "alac"),
            ("opus", "libopus"),
            ("mp4", "aac"),
        ] {
            let p = dir.path().join(format!("01.{ext}"));
            run(
                tool("ffmpeg")
                    .unwrap()
                    .args([
                        "-f",
                        "lavfi",
                        "-i",
                        "sine=frequency=330:duration=2.423",
                        "-ac",
                        "2",
                        "-c:a",
                        codec,
                    ])
                    .arg(&p),
                &stop,
            )
            .unwrap();
            let mut b = Book::default();
            b.add(vec![probe(&p, &stop).unwrap()], vec![]);
            b.title = "Лето & осень".into();
            b.author = "Автор".into();
            b.narrator = "Чтец".into();
            let out = dir.path().join(format!("{ext}.m4b"));
            convert(&b, &out, &stop, |_, _| {}).unwrap_or_else(|e| panic!("{ext} {e}"));
            let t = probe(&out, &stop).unwrap();
            assert_eq!(t.chapters.len(), 1);
            assert_eq!(t.cover, None);
            assert_eq!(t.channels, 2);
        }
    }
    #[test]
    fn lossless_join_and_reimport() {
        let stop = Stop::default();
        let dir = tempfile::tempdir().unwrap();
        let raw = |p: &Path| {
            run(
                tool("ffmpeg")
                    .unwrap()
                    .args(["-ignore_editlist", "1", "-i"])
                    .arg(p)
                    .args(["-map", "0:a:0", "-c:a", "copy", "-f", "data", "-"]),
                &stop,
            )
            .unwrap()
        };
        let mut expected = vec![];
        for (i, hz) in [330, 600, 900].into_iter().enumerate() {
            let p = dir.path().join(format!("книга '{i}.m4a"));
            run(
                tool("ffmpeg")
                    .unwrap()
                    .args([
                        "-f",
                        "lavfi",
                        "-i",
                        &format!("sine=frequency={hz}:duration=1.37"),
                        "-movie_timescale",
                        "44100",
                        "-c:a",
                        "aac",
                    ])
                    .arg(&p),
                &stop,
            )
            .unwrap();
            expected.extend(raw(&p));
        }
        let (tracks, _, skipped) = scan(vec![dir.path().into()], &stop, |_, _| {}).unwrap();
        assert!(skipped.is_empty());
        let mut book = Book::default();
        book.add(tracks, vec![]);
        assert!(book.copy_audio());
        book.tracks[0].rate = 48000;
        assert!(!book.copy_audio());
        book.tracks[0].rate = 44100;
        for pass in 0..2 {
            book.renames.clear();
            book.renames.insert(
                if pass == 0 { "c1-0" } else { "c0-1" }.into(),
                format!("Selected {pass}"),
            );
            book.narrator = "Test Reader".into();
            let out = dir.path().join(format!("out{pass}.m4b"));
            convert(&book, &out, &stop, |_, _| {}).unwrap();
            assert_eq!(raw(&out), expected, "AAC packets changed");
            let t = probe(&out, &stop).unwrap();
            assert!((t.seconds - 4.11).abs() < 0.00002);
            assert_eq!(t.chapters.len(), 3);
            assert_eq!(t.part.as_ref().unwrap().spans.len(), 3);
            assert_eq!(t.chapters[1].1, format!("Selected {pass}"));
            assert_eq!(t.narrator, "Test Reader");
            book.tracks = vec![t];
        }
    }
    #[test]
    fn all_mp3_exact() {
        let stop = Stop::default();
        let dir = tempfile::tempdir().unwrap();
        let mut b = Book::default();
        for i in 0..3 {
            let p = dir.path().join(format!("{i}.mp3"));
            run(
                tool("ffmpeg")
                    .unwrap()
                    .args([
                        "-f",
                        "lavfi",
                        "-i",
                        "sine=duration=2.13:sample_rate=48000",
                        "-ac",
                        "2",
                        "-c:a",
                        "libmp3lame",
                    ])
                    .arg(&p),
                &stop,
            )
            .unwrap();
            b.add(vec![probe(&p, &stop).unwrap()], vec![]);
        }
        let out = dir.path().join("mp3.m4b");
        convert(&b, &out, &stop, |_, _| {}).unwrap();
        let t = probe(&out, &stop).unwrap();
        assert_eq!((t.seconds * 48000.).round() as u64, 306720);
        assert_eq!(t.chapters.len(), 3);
        b.renames.insert("c1-0".into(), "Selected".into());
        let changed = dir.path().join("selected.m4b");
        convert(&b, &changed, &stop, |_, _| {}).unwrap();
        let after = probe(&changed, &stop).unwrap();
        assert_eq!(after.seconds, t.seconds);
        assert_eq!(after.chapters[1].1, "Selected");
        assert!(t
            .chapters
            .iter()
            .zip(&after.chapters)
            .all(|(a, b)| a.0 == b.0));
    }
    #[test]
    fn refuses_protected_audio() {
        let stop = Stop::default();
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("01.m4a");
        run(
            tool("ffmpeg")
                .unwrap()
                .args(["-f", "lavfi", "-i", "sine=duration=1", "-c:a", "aac"])
                .arg(&plain),
            &stop,
        )
        .unwrap();
        let d = fs::read(&plain).unwrap();
        let at = d.windows(4).position(|w| w == b"mp4a").unwrap();
        for (tag, file) in [(b"drms", "02.m4p"), (b"aavd", "03.m4b")] {
            let mut x = d.clone();
            x[at..at + 4].copy_from_slice(tag);
            fs::write(dir.path().join(file), x).unwrap();
            assert_eq!(
                probe(&dir.path().join(file), &stop).unwrap_err(),
                drm_message()
            );
        }
        fs::write(dir.path().join("04.aax"), b"x").unwrap();
        assert_eq!(
            probe(&dir.path().join("04.aax"), &stop).unwrap_err(),
            drm_message()
        );
        let (tracks, _, skipped) = scan(vec![dir.path().into()], &stop, |_, _| {}).unwrap();
        assert_eq!(tracks.len(), 1);
        assert_eq!(skipped, ["02 (DRM)", "03 (DRM)", "04 (DRM)"]);
        fs::remove_file(&plain).unwrap();
        assert_eq!(
            scan(vec![dir.path().into()], &stop, |_, _| {}).unwrap_err(),
            drm_message()
        );
    }

    #[test]
    fn boundary() {
        let mut b = Book::default();
        for _ in 0..2 {
            b.tracks.push(Track {
                chapters: vec![(0., "А".into()), (9.99, "А".into())],
                ..Default::default()
            })
        }
        assert_eq!(chapter_list(&b, &[10., 10.]).len(), 3);
    }
}
