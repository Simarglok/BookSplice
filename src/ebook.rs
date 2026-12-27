// The Ebooks tab: open an EPUB, edit its metadata and cover, and save a new
// EPUB, next to it or in its place; a replaced file goes to the Trash. The same core as the
// web app (src/epub.rs) does the reading and writing.
use crate::batch::{self, Outcome};
use crate::theme::*;
use crate::{catalog, dialog, epub};
use crate::{tr, trf};
use eframe::egui::*;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
        mpsc, Arc, Mutex,
    },
    thread,
};

// Form fields as text. Several authors are separated by "&", as in Calibre,
// because names may contain commas.
#[derive(Clone, Default, PartialEq)]
struct Form {
    title: String,
    authors: String,
    series: String,
    series_index: String,
    language: String,
    publisher: String,
    date: String,
    isbn: String,
    subjects: String,
    description: String,
}
fn tidy(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn list(s: &str, sep: &[char]) -> Vec<String> {
    s.split(sep).map(tidy).filter(|x| !x.is_empty()).collect()
}
impl Form {
    fn from(m: &epub::Meta) -> Self {
        Self {
            title: m.title.clone(),
            authors: m.authors.join(" & "),
            series: m.series.clone(),
            series_index: m.series_index.clone(),
            language: m.language.clone(),
            publisher: m.publisher.clone(),
            date: m.date.clone(),
            isbn: m.isbn.clone(),
            subjects: m.subjects.join(", "),
            description: m.description.clone(),
        }
    }
    fn meta(&self) -> epub::Meta {
        epub::Meta {
            title: tidy(&self.title),
            authors: list(&self.authors, &['&']),
            series: tidy(&self.series),
            series_index: tidy(&self.series_index),
            language: tidy(&self.language),
            publisher: tidy(&self.publisher),
            date: tidy(&self.date),
            isbn: tidy(&self.isbn),
            subjects: list(&self.subjects, &[',', ';']),
            // Paragraph breaks in a description are kept.
            description: self.description.trim().to_string(),
        }
    }
}
const KEYS: [&str; 10] = [
    "title",
    "authors",
    "series",
    "series_index",
    "language",
    "publisher",
    "date",
    "isbn",
    "subjects",
    "description",
];
impl Form {
    fn slot(&mut self, k: &str) -> &mut String {
        match k {
            "title" => &mut self.title,
            "authors" => &mut self.authors,
            "series" => &mut self.series,
            "series_index" => &mut self.series_index,
            "language" => &mut self.language,
            "publisher" => &mut self.publisher,
            "date" => &mut self.date,
            "isbn" => &mut self.isbn,
            "subjects" => &mut self.subjects,
            _ => &mut self.description,
        }
    }
}
// What a catalog result would change: the field, its new text, and whether it
// is ticked at first. Empty fields and a broken ISBN are filled by default;
// what the user already has is replaced only when they tick it.
fn offer(form: &Form, found: &epub::Meta) -> Vec<(&'static str, String, bool)> {
    let mut new = Form::from(found);
    let mut out = vec![];
    for k in KEYS {
        let value = new.slot(k).clone();
        if value.trim().is_empty() {
            continue;
        }
        let mut probe = form.clone();
        *probe.slot(k) = value.clone();
        if changes(&form.meta(), &probe).is_empty() {
            continue;
        }
        let mut current = form.clone();
        let current = current.slot(k).trim().to_string();
        // The same ISBN written with or without hyphens.
        if k == "isbn"
            && epub::isbn(&current).is_some()
            && epub::isbn(&current) == epub::isbn(&value)
        {
            continue;
        }
        let tick = current.is_empty() || (k == "isbn" && epub::isbn(&current).is_none());
        out.push((k, value, tick));
    }
    // What will be filled in comes first, so it is in view.
    out.sort_by_key(|t| !t.2);
    out
}
// Which fields differ, in form order. The original is compared after the
// same clean-up, so a book with odd spacing does not count as changed.
fn changes(book: &epub::Meta, form: &Form) -> Vec<&'static str> {
    let (a, b) = (Form::from(book).meta(), form.meta());
    let mut out = vec![];
    for (k, same) in [
        ("title", a.title == b.title),
        ("authors", a.authors == b.authors),
        ("series", a.series == b.series),
        ("series_index", a.series_index == b.series_index),
        ("language", a.language == b.language),
        ("publisher", a.publisher == b.publisher),
        ("date", a.date == b.date),
        ("isbn", a.isbn == b.isbn),
        ("subjects", a.subjects == b.subjects),
        ("description", a.description == b.description),
    ] {
        if !same {
            out.push(k)
        }
    }
    out
}
fn field_name(k: &str) -> &'static str {
    match k {
        "title" => tr!("название", "title"),
        "authors" => tr!("авторы", "authors"),
        "series" => tr!("серия", "series"),
        "series_index" => tr!("номер в серии", "number in series"),
        "language" => tr!("язык", "language"),
        "publisher" => tr!("издательство", "publisher"),
        "date" => tr!("дата издания", "published"),
        "isbn" => "ISBN",
        "subjects" => tr!("жанры", "genres"),
        "description" => tr!("аннотация", "description"),
        "format" => tr!("формат EPUB", "EPUB format"),
        "toc" => tr!("оглавление", "contents"),
        _ => tr!("обложка", "cover"),
    }
}
/// The suggested name of the new file: "Author - Title.epub".
pub fn file_name(meta: &epub::Meta, original: &Path) -> String {
    let pick = |s: &str| -> String {
        let s: String = s
            .chars()
            .map(|c| {
                if c.is_control() || "\\/:*?\"<>|".contains(c) {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        tidy(&s).chars().take(120).collect()
    };
    let (title, author) = (
        pick(&meta.title),
        pick(meta.authors.first().map_or("", |s| s.as_str())),
    );
    let stem = original
        .file_stem()
        .map_or(String::new(), |s| s.to_string_lossy().into_owned());
    if title.is_empty() {
        format!("{stem}.epub")
    } else if author.is_empty() {
        format!("{title}.epub")
    } else {
        format!("{author} - {title}.epub")
    }
}
fn media_of(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', ..] => Some("image/png"),
        [0xff, 0xd8, ..] => Some("image/jpeg"),
        _ => None,
    }
}
// A picture in the format of the cover it replaces, so the file keeps its name
// and media type. A book without a cover gets the picture as it is.
pub(crate) fn cover_for(bytes: &[u8], current: Option<&str>) -> Result<(Vec<u8>, String), String> {
    let Some(have) = media_of(bytes) else {
        return Err(tr!("Выберите JPEG или PNG.", "Choose a JPEG or PNG.").into());
    };
    if bytes.len() > 12 << 20 {
        return Err(tr!(
            "Выберите JPEG или PNG до 12 МБ.",
            "Choose a JPEG or PNG under 12 MB."
        )
        .into());
    }
    let want = match current {
        None => have,
        Some(m @ ("image/jpeg" | "image/png")) => m,
        Some(m) => {
            return Err(trf!(
                "Обложку в формате {} пока нельзя заменить.",
                "A {} cover cannot be replaced yet.",
                m
            ))
        }
    };
    if want == have {
        return Ok((bytes.to_vec(), want.into()));
    }
    let im = image::load_from_memory(bytes).map_err(|_| {
        tr!(
            "Не удалось прочитать изображение.",
            "Could not read this image."
        )
        .to_string()
    })?;
    let mut out = Vec::new();
    let done = if want == "image/png" {
        im.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .is_ok()
    } else {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92)
            .encode_image(&im.to_rgb8())
            .is_ok()
    };
    if done {
        Ok((out, want.into()))
    } else {
        Err(tr!(
            "Не удалось прочитать изображение.",
            "Could not read this image."
        )
        .into())
    }
}
// The new EPUB, checked by reading it back, written to `out`. A temporary
// file next to it is renamed at the end, so a failed save never leaves half a
// book under the chosen name. A file already there goes to the Trash.
pub(crate) fn write(
    data: &[u8],
    book: &epub::Book,
    meta: &epub::Meta,
    cover: Option<&(Vec<u8>, String)>,
    toc: Option<&[String]>,
    out: &Path,
    ru: bool,
) -> Result<(), String> {
    let change = epub::Change {
        meta,
        cover: cover.map(|(b, m)| (b.as_slice(), m.as_str())),
        toc,
    };
    let bytes = epub::save_checked(data, book, &change).map_err(|e| e.message(ru))?;
    let tmp = out.with_extension("epub.part");
    std::fs::write(&tmp, &bytes)
        .map_err(|e| e.to_string())
        .and_then(|_| {
            let moved = |p: &Path| {
                crate::trash::trash(p).map_err(|e| {
                    if ru {
                        format!("прежний файл не удалось переместить в Корзину, он остался на месте ({e})")
                    } else {
                        format!("the old file could not be moved to the Trash and was left in place ({e})")
                    }
                })
            };
            crate::trash::replace(&tmp, out, moved)
        })
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
}
pub(crate) type ReadBook = (Vec<u8>, epub::Book, Option<&'static str>);
/// An EPUB, or an FB2 converted to one, ready to edit: the EPUB bytes, the
/// book, and the format it was converted from. Errors come in Russian and
/// English.
pub(crate) fn read_book(data: Vec<u8>, name: &str) -> Result<ReadBook, (String, String)> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut from = None;
    let ru = crate::language::ru();
    let data = match crate::pack::to_epub(&data, name, &crate::fb2::iso_time(secs), ru) {
        Some(Ok((e, f))) => {
            from = Some(f);
            e
        }
        Some(Err(_)) => {
            // The message in both languages.
            let msg = |ru| {
                crate::pack::to_epub(&data, name, "", ru)
                    .and_then(|r| r.err())
                    .unwrap_or_default()
            };
            return Err((msg(true), msg(false)));
        }
        None => data,
    };
    match epub::open(&data) {
        Ok(book) => Ok((data, book, from)),
        Err(e) => Err((e.message(true), e.message(false))),
    }
}
/// The bytes of the book's cover picture, or nothing.
pub(crate) fn cover_of(data: &[u8], book: &epub::Book) -> Vec<u8> {
    book.cover
        .as_ref()
        .and_then(|c| book.entries.iter().find(|e| e.name == c.path))
        .and_then(|e| epub::read(data, e).ok())
        .unwrap_or_default()
}
fn megabytes(n: usize) -> String {
    if n < 1 << 20 {
        let k = (n as f64 / 1024.).round().max(1.);
        return format!("{k} {}", tr!("КБ", "KB"));
    }
    let v = format!("{:.1}", n as f64 / 1048576.);
    let v = v.trim_end_matches(".0");
    if crate::language::ru() {
        format!("{} МБ", v.replace('.', ","))
    } else {
        format!("{v} MB")
    }
}

// Two fields in one row; `share` is the first one's part of the width.
fn pair(
    ui: &mut Ui,
    a: (&str, &mut String, &str),
    b: (&str, &mut String, &str),
    share: f32,
) -> [Response; 2] {
    let gap = 10.;
    let w = ui.available_width() - gap;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        [(a, w * share), (b, w * (1. - share))].map(|((title, value, hint), width)| {
            ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                field(ui, title, value, hint)
            })
            .inner
        })
    })
    .inner
}
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Warn,
    Ok,
}
// A message in both languages, so switching the language updates it.
struct Note {
    ru: String,
    en: String,
    tone: Tone,
}
enum Ask {
    Open(PathBuf),
    Reset,
}
// A catalog search and the result being looked at.
#[derive(Default)]
struct Find {
    rx: Option<mpsc::Receiver<Option<Vec<catalog::Found>>>>,
    results: Vec<catalog::Found>,
    failed: bool,
    pick: Option<usize>,
    take: Vec<(&'static str, String, bool)>,
    // Catalog covers by result, loaded when a result is looked at.
    covers: std::collections::HashMap<usize, Offer>,
}
// A catalog cover: loading, not usable (no texture), or ready to take.
#[derive(Default)]
struct Offer {
    rx: Option<mpsc::Receiver<Option<Vec<u8>>>>,
    bytes: Vec<u8>,
    size: [usize; 2],
    texture: Option<TextureHandle>,
    tick: bool,
}
// Whether a catalog cover should replace the book's one by default: the book
// has none, or a small one and the catalog's is larger.
fn better_cover(current: Option<[usize; 2]>, has_cover: bool, new: [usize; 2]) -> bool {
    let side = |s: [usize; 2]| s[0].max(s[1]);
    match current {
        _ if !has_cover => true,
        Some(c) => side(c) < 600 && side(new) > side(c),
        None => false,
    }
}
struct Loaded {
    path: PathBuf,
    // The format the book was converted from, like "FB2".
    from: Option<&'static str>,
    data: Vec<u8>,
    book: epub::Book,
    cover: Vec<u8>,
    // What the quick check found in the book.
    issues: Vec<crate::check::Issue>,
    // The contents as BookSplice improved them; the same as the file's when
    // there is nothing to improve.
    better: Vec<String>,
    // Some titles come from Audible.
    audible: bool,
}
fn titles(book: &epub::Book) -> Vec<String> {
    book.toc.iter().map(|t| t.title.clone()).collect()
}
// Whether edited contents titles differ. An empty one keeps the old title.
fn retitled(book: &epub::Book, titles: &[String]) -> bool {
    book.toc.iter().zip(titles).any(|(t, n)| {
        let n = epub::clean_title(n);
        !n.is_empty() && n != t.title
    })
}

// Many books to EPUB: found, then running, then finished with a report.
struct Batch {
    found: Vec<(PathBuf, PathBuf)>,
    cut: bool,
    // None: next to each book.
    dest: Option<PathBuf>,
    jobs: Vec<batch::Job>,
    results: Arc<Mutex<Vec<Option<Outcome>>>>,
    stop: Arc<AtomicBool>,
    left: Arc<AtomicUsize>,
    started: bool,
    copied: bool,
}
impl Batch {
    fn running(&self) -> bool {
        self.started && self.left.load(Relaxed) > 0
    }
    fn results(&self) -> Vec<Option<Outcome>> {
        self.results.lock().unwrap().clone()
    }
}

/// What an open file dialog was asked for.
enum Want {
    Book,
    Folder,
    Dest,
    Cover,
    Save,
    Report(String),
}
/// The table of contents with editable titles.
fn contents(ui: &mut Ui, l: &Loaded, toc: &mut [String]) {
    ui.label(
        RichText::new(trf!("Оглавление · {}", "Table of contents · {}", toc.len())).font(bold(15.)),
    );
    let count = |a: &[String]| {
        a.iter()
            .zip(&l.book.toc)
            .filter(|(a, t)| **a != t.title)
            .count()
    };
    let improved = l
        .better
        .iter()
        .zip(&l.book.toc)
        .find(|(b, t)| **b != t.title);
    let auto = improved.is_some() && *toc == l.better[..];
    ui.add(
        Label::new(
            RichText::new(match improved {
                Some((b, t)) if auto => {
                    let (from, to) = (&t.title, b);
                    let n = count(toc);
                    if l.audible {
                        trf!(
                            "Исправлено автоматически, названия глав с Audible: {}. Например: {} → {}. Проверьте перед сохранением.",
                            "Improved automatically, with chapter names from Audible: {}. For example: {} → {}. Check before saving.",
                            n, from, to
                        )
                    } else {
                        trf!(
                            "Исправлено автоматически: {}. Например: {} → {}. Проверьте перед сохранением.",
                            "Improved automatically: {}. For example: {} → {}. Check before saving.",
                            n, from, to
                        )
                    }
                }
                _ if count(toc) > 0 => tr!(
                    "Названия изменены. Они попадут в новый EPUB при сохранении.",
                    "The titles are changed. They go into the new EPUB when you save."
                )
                .into(),
                _ => tr!(
                    "Названия взяты из файла книги. Их можно исправить.",
                    "The titles come from the book file. You can edit them."
                )
                .into(),
            })
            .size(13.)
            .color(MUTED),
        )
        .wrap(),
    );
    let changed = count(toc) > 0;
    if changed || (improved.is_some() && !auto) {
        ui.add_space(4.);
        chips(ui, |ui| {
            if changed
                && ui
                    .button(tr!("Вернуть как в файле", "Restore from the file"))
                    .clicked()
            {
                toc.clone_from_slice(&titles(&l.book));
            }
            if improved.is_some()
                && !auto
                && ui
                    .button(tr!("Исправить автоматически", "Improve automatically"))
                    .clicked()
            {
                toc.clone_from_slice(&l.better);
            }
        });
    }
    ui.add_space(6.);
    ui.spacing_mut().item_spacing.y = 4.;
    for (i, (t, title)) in l.book.toc.iter().zip(toc).enumerate() {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
        // A long contents draws only what is in view, and a little around it
        // so Tab reaches the next field.
        if !ui.is_rect_visible(row.expand(60.)) {
            continue;
        }
        let row = row.with_min_x(row.left() + t.depth.min(4) as f32 * 16.);
        let edit = ui.put(
            row,
            TextEdit::singleline(title)
                .id_salt(("ebook-toc", i))
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(9, 6)),
        );
        name(
            &edit,
            &trf!("Глава {}: {}", "Chapter {}: {}", i + 1, t.title),
        );
        if edit.lost_focus() && epub::clean_title(title).is_empty() {
            title.clone_from(&t.title);
        }
        if *title != t.title && !edit.has_focus() {
            edit.on_hover_text(trf!("В файле: {}", "In the file: {}", t.title));
        }
    }
}
#[derive(Default)]
pub struct Editor {
    dialog: Option<dialog::Dialog<Want, Option<PathBuf>>>,
    loaded: Option<Loaded>,
    form: Form,
    // Titles of the contents as edited, in the book's order.
    toc: Vec<String>,
    replaced: Option<(Vec<u8>, String)>,
    texture: Option<TextureHandle>,
    size: Option<[usize; 2]>,
    note: Option<Note>,
    ask: Option<Ask>,
    saving: Option<mpsc::Receiver<Result<PathBuf, String>>>,
    /// The file being written takes the place of another.
    replaces: bool,
    saved: Option<PathBuf>,
    // The details last saved; a new cover or catalog data clears `saved`.
    saved_meta: Option<epub::Meta>,
    saved_toc: Vec<String>,
    // Chapter lists of audiobook editions, for contents of numbers.
    audio: Option<mpsc::Receiver<Vec<Vec<String>>>>,
    more: bool,
    find: Option<Find>,
    batch: Option<Batch>,
}
impl Editor {
    /// Edits for the screenshot test.
    #[cfg(test)]
    pub fn demo_edit(&mut self) {
        self.form.title = "New title".into();
        self.form.series = "Saga".into();
        self.form.series_index = "3".into();
        self.form.isbn = "978-0-7653-2636-0".into();
        self.more = true;
        if let Some(h) = self.loaded.as_mut().and_then(|l| l.better.last_mut()) {
            *h = "A long heading taken from the text of the chapter".into();
        }
        if let Some(t) = self.toc.first_mut() {
            *t = "Chapter 1. A new title that is longer than the narrow card has room for".into();
        }
    }
    /// Catalog results for the screenshot test.
    #[cfg(test)]
    pub fn demo_find(&mut self) {
        let found = |source, title: &str, series: &str, isbn: &str, publisher: &str| {
            catalog::Found {
            source,
            cover: String::new(),
            link: "https://openlibrary.org/books/OL1M".into(),
            meta: epub::Meta {
                title: title.into(),
                authors: vec!["Brandon Sanderson".into()],
                series: series.into(),
                series_index: if series.is_empty() { "" } else { "2" }.into(),
                language: "en".into(),
                publisher: publisher.into(),
                date: "2014-03-04".into(),
                isbn: isbn.into(),
                subjects: vec!["Fantasy".into(), "Epic fantasy".into()],
                description: "The eagerly awaited sequel to The Way of Kings.\n\nSix years ago, the Assassin in White...".into(),
            },
        }
        };
        self.find = Some(Find {
            results: vec![
                found(
                    "Open Library",
                    "Words of Radiance",
                    "The Stormlight Archive",
                    "9780765326362",
                    "Tor Fantasy",
                ),
                found(
                    "Open Library",
                    "Words of Radiance Part One",
                    "",
                    "9781938570308",
                    "Dragonsteel Entertainment, LLC",
                ),
                found(
                    "ЛитРес",
                    "Слова сияния",
                    "Архив Буресвета",
                    "978-5-389-13562-8",
                    "",
                ),
            ],
            ..Default::default()
        });
        self.pick(0);
    }
    /// A catalog cover being offered, for the screenshot test.
    #[cfg(test)]
    pub fn demo_cover(&mut self) {
        let im = image::RgbImage::from_fn(1005, 1500, |x, y| {
            image::Rgb([20 + (x / 8) as u8, 60, 90 + (y / 12) as u8])
        });
        let mut png = vec![];
        image::DynamicImage::ImageRgb8(im)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let (tx, rx) = mpsc::channel();
        tx.send(Some(png)).unwrap();
        if let Some(f) = &mut self.find {
            f.covers.insert(
                f.pick.unwrap_or(0),
                Offer {
                    rx: Some(rx),
                    ..Default::default()
                },
            );
        }
    }
    /// A batch asking where to save, or finished, for the screenshot test.
    #[cfg(test)]
    pub fn demo_batch(&mut self, finished: bool) {
        let root = PathBuf::from("/Users/me/Books");
        let names = [
            "Анна Петрова - Тёмный лес.fb2",
            "Sanderson - Tress of the Emerald Sea.kfx",
            "Oxford Dictionary of English.azw",
            "Notes from the road.docx",
            "Night City 01.cbz",
            "Words of Radiance.azw3",
        ];
        let found: Vec<_> = names
            .iter()
            .map(|n| (root.clone(), root.join("Kindle").join(n)))
            .collect();
        self.batch = Some(Batch {
            found: found.clone(),
            cut: false,
            dest: None,
            jobs: batch::plan(&found, None),
            results: Arc::default(),
            stop: Arc::default(),
            left: Arc::default(),
            started: finished,
            copied: false,
        });
        if finished {
            let cover = crate::check::Issue {
                kind: "cover",
                ru: "Нет обложки: найдите её в «Найти данные» или кнопкой «Найти обложку».".into(),
                en: "No cover: get one from Find details or the Find cover button.".into(),
            };
            let b = self.batch.as_mut().unwrap();
            *b.results.lock().unwrap() = vec![
                Some(Outcome::Done("FB2", vec![])),
                Some(Outcome::Done("KFX", vec![])),
                Some(Outcome::Failed(
                    "Не удалось сконвертировать книгу Kindle: книга защищена DRM.".into(),
                    "Could not convert the Kindle book: the book is protected by DRM.".into(),
                )),
                Some(Outcome::Done("DOCX", vec![cover])),
                Some(Outcome::Done("CBZ", vec![])),
                Some(Outcome::Exists),
            ];
        }
    }
    #[cfg(test)]
    pub fn demo_apply(&mut self) {
        self.apply()
    }
    pub fn busy(&self) -> bool {
        self.saving.is_some() || self.batch.as_ref().is_some_and(|b| b.running())
    }
    /// Stops a running batch after the books being converted now.
    pub fn stop(&self) {
        if let Some(b) = &self.batch {
            b.stop.store(true, Relaxed)
        }
    }
    /// Converts the books in these folders and files to EPUB, after asking
    /// where to put them.
    pub fn request_batch(&mut self, paths: Vec<PathBuf>) {
        if self.busy() {
            return;
        }
        let (found, cut) = batch::collect(&paths);
        if found.is_empty() {
            return self.say(
                "Здесь нет книг для конвертации: FB2, Kindle, DOCX, RTF, TXT, HTML и других. EPUB конвертировать не нужно.",
                "There are no books to convert here: FB2, Kindle, DOCX, RTF, TXT, HTML and others. EPUB needs no converting.",
                Tone::Warn,
            );
        }
        self.find = None;
        self.batch = Some(Batch {
            found,
            cut,
            dest: None,
            jobs: vec![],
            results: Arc::default(),
            stop: Arc::default(),
            left: Arc::default(),
            started: false,
            copied: false,
        });
    }
    fn ask_file(
        &mut self,
        ctx: &Context,
        want: Want,
        run: impl FnOnce() -> Option<PathBuf> + 'static,
    ) {
        if self.dialog.is_none() {
            self.dialog = Some(dialog::open(ctx, want, run))
        }
    }
    /// A file dialog is open.
    pub fn asking(&self) -> bool {
        self.dialog.is_some()
    }
    /// Acts on the file dialog once it is closed.
    pub fn answer(&mut self, ctx: &Context) {
        let Some((want, Some(p))) = dialog::take(&mut self.dialog) else {
            return;
        };
        match want {
            Want::Book => self.request_open(p),
            Want::Folder => self.request_batch(vec![p]),
            Want::Dest => {
                if let Some(b) = &mut self.batch {
                    b.dest = Some(p)
                }
            }
            Want::Cover => match std::fs::read(&p) {
                Ok(b) => {
                    self.set_cover(&b);
                }
                Err(e) => {
                    let e = e.to_string();
                    self.say(e.clone(), e, Tone::Warn)
                }
            },
            Want::Save => self.save_to(ctx, p),
            Want::Report(text) => {
                let _ = std::fs::write(p, text);
            }
        }
    }
    pub fn choose_folder(&mut self, ctx: &Context) {
        let d = rfd::FileDialog::new().set_title(tr!("Папка с книгами", "Folder of books"));
        self.ask_file(ctx, Want::Folder, || d.pick_folder())
    }
    fn start_batch(&mut self, ctx: &Context) {
        let Some(b) = &mut self.batch else { return };
        b.jobs = batch::plan(&b.found, b.dest.as_deref());
        b.results = Arc::new(batch::slots(b.jobs.len()));
        b.left.store(b.jobs.len(), Relaxed);
        b.started = true;
        let (jobs, results, stop, left) = (
            b.jobs.clone(),
            b.results.clone(),
            b.stop.clone(),
            b.left.clone(),
        );
        let ctx = ctx.clone();
        thread::spawn(move || {
            batch::run(&jobs, &stop, &|i, o| {
                results.lock().unwrap()[i] = Some(o);
                left.fetch_sub(1, Relaxed);
                ctx.request_repaint();
            });
            // Books never started after a stop.
            left.store(0, Relaxed);
            ctx.request_repaint();
        });
    }
    /// The batch panel in the right card.
    fn batch_panel(&mut self, ui: &mut Ui) {
        let ru = crate::language::ru();
        let Some(b) = &mut self.batch else { return };
        let (mut start, mut close, mut pick) = (false, false, false);
        let mut save = None;
        ui.label(RichText::new(tr!("Книги в EPUB", "Books to EPUB")).font(bold(19.)));
        ui.add_space(10.);
        if !b.started {
            let mut kinds: Vec<(String, usize)> = vec![];
            for (_, f) in &b.found {
                let k = batch::format_of(f).unwrap_or("").to_uppercase();
                match kinds.iter_mut().find(|x| x.0 == k) {
                    Some(x) => x.1 += 1,
                    None => kinds.push((k, 1)),
                }
            }
            let list = kinds
                .iter()
                .map(|(k, n)| format!("{k} {n}"))
                .collect::<Vec<_>>()
                .join(", ");
            ui.label(trf!(
                "Найдено книг: {} ({})",
                "Books found: {} ({})",
                b.found.len(),
                list
            ));
            if b.cut {
                ui.label(
                    RichText::new(trf!(
                        "Взяты первые {} книг или 12 уровней папок.",
                        "Only the first {} books or 12 folder levels are taken.",
                        batch::MAX_BOOKS
                    ))
                    .color(MUTED),
                );
            }
            ui.add_space(12.);
            ui.label(
                RichText::new(tr!("Куда сохранить EPUB", "Where to save the EPUBs"))
                    .font(bold(15.)),
            );
            ui.add_space(4.);
            if ui
                .radio(
                    b.dest.is_none(),
                    tr!("Рядом с каждой книгой", "Next to each book"),
                )
                .clicked()
            {
                b.dest = None
            }
            ui.horizontal(|ui| {
                let label = match &b.dest {
                    Some(d) => trf!("В папку {}", "To the folder {}", d.display()),
                    None => tr!("В отдельную папку…", "To another folder…").into(),
                };
                if ui.radio(b.dest.is_some(), label).clicked() {
                    pick = true
                }
            });
            ui.add_space(8.);
            ui.label(
                RichText::new(tr!(
                    "Исходные файлы не меняются. Если EPUB с таким именем уже есть, книга пропускается. Каждая новая книга проверяется.",
                    "The source files are not changed. A book whose EPUB name is taken is skipped. Every new book is checked."
                ))
                .color(MUTED),
            );
            ui.add_space(14.);
            ui.horizontal(|ui| {
                start = btn(ui, tr!("Конвертировать", "Convert"), true).clicked();
                close = btn(ui, tr!("Отмена", "Cancel"), false).clicked();
            });
        } else {
            let results = b.results();
            let total = b.jobs.len();
            let (done, skipped, failed) = batch::counts(&results);
            let finished = done + skipped + failed;
            let running = b.running();
            if running {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(trf!(
                        "Конвертируем… {} из {}",
                        "Converting… {} of {}",
                        finished,
                        total
                    ));
                });
                let bar = ui.add(
                    ProgressBar::new(finished as f32 / total.max(1) as f32).desired_height(8.),
                );
                crate::theme::name(&bar, tr!("Ход конвертации", "Conversion progress"));
            } else {
                let stopped = finished < total;
                ui.label(
                    RichText::new(if stopped {
                        trf!(
                            "Остановлено: обработано {} из {}",
                            "Stopped: {} of {} done",
                            finished,
                            total
                        )
                    } else {
                        tr!("Готово", "Done").into()
                    })
                    .font(bold(15.)),
                );
            }
            ui.label(trf!(
                "Сконвертировано {}, пропущено {} (EPUB уже есть), не удалось {}",
                "Converted {}, skipped {} (EPUB already there), failed {}",
                done,
                skipped,
                failed
            ));
            ui.add_space(8.);
            let warn = Color32::from_rgb(163, 55, 39);
            let note = Color32::from_rgb(146, 64, 0);
            ScrollArea::vertical()
                .id_salt("ebook-batch")
                .max_height((ui.available_height() - 56.).max(60.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.;
                    let name = |p: &Path| {
                        p.file_name()
                            .map_or(String::new(), |n| n.to_string_lossy().into_owned())
                    };
                    // Failures first, then books with notes, then the rest.
                    let mut order: Vec<usize> = (0..b.jobs.len()).collect();
                    order.sort_by_key(|&i| match &results[i] {
                        Some(Outcome::Failed(..)) => 0,
                        Some(Outcome::Done(_, v)) if !v.is_empty() => 1,
                        Some(Outcome::Done(..)) => 2,
                        Some(Outcome::Exists) => 3,
                        None => 4,
                    });
                    for i in order {
                        let j = &b.jobs[i];
                        let (text, color, more) = match &results[i] {
                            Some(Outcome::Failed(r, e)) => (
                                format!("{} — {}", name(&j.source), if ru { r } else { e }),
                                warn,
                                vec![],
                            ),
                            Some(Outcome::Done(from, v)) => (
                                format!("{} → {} ({from})", name(&j.source), name(&j.out)),
                                INK,
                                v.iter().map(|x| x.text(ru).to_string()).collect(),
                            ),
                            Some(Outcome::Exists) => (
                                format!(
                                    "{} {}",
                                    name(&j.source),
                                    tr!("— EPUB уже есть", "— EPUB already there")
                                ),
                                MUTED,
                                vec![],
                            ),
                            None => continue,
                        };
                        ui.add(Label::new(RichText::new(text).color(color)).truncate())
                            .on_hover_text(j.source.display().to_string());
                        for m in more {
                            ui.horizontal(|ui| {
                                ui.add_space(18.);
                                ui.add(Label::new(RichText::new(m).color(note).size(12.5)).wrap());
                            });
                        }
                    }
                });
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                if running {
                    if btn(ui, tr!("Остановить", "Stop"), false).clicked() {
                        b.stop.store(true, Relaxed)
                    }
                    return;
                }
                close = btn(ui, tr!("Закрыть", "Close"), true).clicked();
                let report = || batch::report(&b.jobs, &results, ru);
                if btn(
                    ui,
                    if b.copied {
                        tr!("Скопировано", "Copied")
                    } else {
                        tr!("Скопировать отчёт", "Copy report")
                    },
                    false,
                )
                .clicked()
                {
                    ui.ctx().copy_text(report());
                    b.copied = true;
                }
                if btn(ui, tr!("Сохранить отчёт…", "Save report…"), false).clicked()
                {
                    let mut d = rfd::FileDialog::new()
                        .set_file_name(tr!("Отчёт BookSplice.txt", "BookSplice report.txt"))
                        .add_filter("TXT", &["txt"]);
                    if let Some(dir) = b
                        .dest
                        .clone()
                        .or_else(|| b.found.first().map(|f| f.0.clone()))
                    {
                        d = d.set_directory(dir)
                    }
                    save = Some((d, report()));
                }
                let first = b
                    .jobs
                    .iter()
                    .zip(&results)
                    .find(|(_, r)| matches!(r, Some(Outcome::Done(..))))
                    .map(|(j, _)| j.out.clone());
                if let Some(p) = first {
                    if btn(ui, tr!("Показать EPUB", "Show EPUBs"), false).clicked() {
                        crate::reveal(&p)
                    }
                }
            });
        }
        if pick {
            let d = rfd::FileDialog::new()
                .set_title(tr!("Куда сохранить EPUB", "Where to save the EPUBs"));
            self.ask_file(ui.ctx(), Want::Dest, || d.pick_folder())
        }
        if let Some((d, text)) = save {
            self.ask_file(ui.ctx(), Want::Report(text), || d.save_file())
        }
        if close {
            self.batch = None
        } else if start {
            self.start_batch(ui.ctx())
        }
    }
    fn list(&self) -> Vec<&'static str> {
        let Some(l) = &self.loaded else {
            return vec![];
        };
        let mut v = changes(&l.book.meta, &self.form);
        if l.from.is_some() {
            v.insert(0, "format")
        }
        if retitled(&l.book, &self.toc) {
            v.push("toc")
        }
        if self.replaced.is_some() {
            v.push("cover")
        }
        v
    }
    fn say(&mut self, ru: impl Into<String>, en: impl Into<String>, tone: Tone) {
        self.note = Some(Note {
            ru: ru.into(),
            en: en.into(),
            tone,
        })
    }
    /// Open a book, asking first when edits would be lost.
    // Changes that are not in a saved file yet.
    fn unsaved(&self) -> bool {
        let saved = self.saved.is_some()
            && self.saved_meta.as_ref() == Some(&self.form.meta())
            && self.saved_toc == self.toc;
        // Automatic titles alone are not the user's work.
        let auto = self.loaded.as_ref().is_some_and(|l| l.better == self.toc);
        !saved && self.list().iter().any(|k| *k != "toc" || !auto)
    }
    pub fn request_open(&mut self, path: PathBuf) {
        if self.busy() {
            return;
        }
        if !self.unsaved() {
            self.open(path)
        } else {
            self.ask = Some(Ask::Open(path))
        }
    }
    pub fn request_reset(&mut self) {
        if self.busy() {
            return;
        }
        if !self.unsaved() {
            *self = Self::default()
        } else {
            self.ask = Some(Ask::Reset)
        }
    }
    fn open(&mut self, path: PathBuf) {
        let data = match std::fs::read(&path) {
            Ok(d) => d,
            Err(e) => {
                let e = e.to_string();
                return self.say(
                    format!("Не удалось открыть файл: {e}"),
                    format!("Could not open this file: {e}"),
                    Tone::Warn,
                );
            }
        };
        let name = path
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned());
        match read_book(data, &name) {
            Ok((data, book, from)) => {
                let cover = cover_of(&data, &book);
                let issues = crate::check::check(&data, &book);
                let better: Vec<String> = crate::headings::improve(&data, &book)
                    .into_iter()
                    .zip(titles(&book))
                    .map(|(n, t)| n.unwrap_or(t))
                    .collect();
                *self = Self {
                    toc: better.clone(),
                    form: Form::from(&book.meta),
                    loaded: Some(Loaded {
                        path,
                        from,
                        data,
                        book,
                        cover,
                        issues,
                        better,
                        audible: false,
                    }),
                    ..Default::default()
                };
                let m = &self.loaded.as_ref().unwrap().book.meta;
                if let Some(f) = from {
                    self.say(
                        format!("Книга сконвертирована из {f}. Проверьте данные и сохраните EPUB."),
                        format!(
                            "The book was converted from {f}. Check the details and save the EPUB."
                        ),
                        Tone::Ok,
                    )
                } else if m.title.is_empty() && m.authors.is_empty() {
                    self.say(
                        "У книги нет названия и автора. Заполните их перед сохранением.",
                        "The book has no title or author yet. Fill them in before saving.",
                        Tone::Warn,
                    )
                }
            }
            Err((ru, en)) => self.say(ru, en, Tone::Warn),
        }
    }
    pub fn choose(&mut self, ctx: &Context) {
        let d = rfd::FileDialog::new().add_filter(
            tr!("Книги", "Books"),
            &[
                "epub", "kepub", "fb2", "fb3", "zip", "mobi", "azw3", "azw", "prc", "kfx", "docx",
                "odt", "rtf", "txt", "html", "htm", "xhtml", "cbz",
            ],
        );
        self.ask_file(ctx, Want::Book, || d.pick_file())
    }
    /// A new cover from the search window, a catalog or a file.
    pub fn set_cover(&mut self, bytes: &[u8]) -> bool {
        let Some(l) = &self.loaded else { return false };
        match cover_for(bytes, l.book.cover.as_ref().map(|c| c.media.as_str())) {
            Ok(c) => {
                self.replaced = Some(c);
                self.texture = None;
                self.note = None;
                self.saved = None;
                true
            }
            Err(e) => {
                self.say(e.clone(), e, Tone::Warn);
                false
            }
        }
    }
    fn cover_file(&mut self, ctx: &Context) {
        let d = rfd::FileDialog::new().add_filter(tr!("Обложка", "Cover"), &["jpg", "jpeg", "png"]);
        self.ask_file(ctx, Want::Cover, || d.pick_file())
    }
    fn cover_bytes(&self) -> &[u8] {
        match (&self.replaced, &self.loaded) {
            (Some((b, _)), _) => b,
            (None, Some(l)) => &l.cover,
            _ => &[],
        }
    }
    fn save(&mut self, ctx: &Context) {
        let Some(l) = &self.loaded else { return };
        let meta = self.form.meta();
        if meta.title.is_empty() {
            return self.say(
                "Введите название перед сохранением.",
                "Enter a title before saving.",
                Tone::Warn,
            );
        }
        let mut dialog = rfd::FileDialog::new()
            .set_title(tr!("Сохранить EPUB", "Save EPUB"))
            .set_file_name(file_name(&meta, &l.path))
            .add_filter("EPUB", &["epub"]);
        if let Some(dir) = l.path.parent() {
            dialog = dialog.set_directory(dir)
        }
        self.ask_file(ctx, Want::Save, || dialog.save_file())
    }
    fn is_open(&self, p: &Path) -> bool {
        self.loaded
            .as_ref()
            .is_some_and(|l| match (p.canonicalize(), l.path.canonicalize()) {
                (Ok(a), Ok(b)) => a == b,
                _ => p == l.path,
            })
    }
    fn save_to(&mut self, ctx: &Context, mut out: PathBuf) {
        let Some(l) = &self.loaded else { return };
        let meta = self.form.meta();
        if !out
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("epub"))
        {
            out.as_mut_os_string().push(".epub");
            // The dialog asked about replacing a file with another name.
            if out.exists() {
                return self.say(
                    "Файл с таким именем уже есть. Выберите другое имя.",
                    "A file with this name already exists. Choose another name.",
                    Tone::Warn,
                );
            }
        }
        self.replaces = out.exists();
        let (data, book, cover) = (l.data.clone(), l.book.clone(), self.replaced.clone());
        let toc = retitled(&l.book, &self.toc).then(|| self.toc.clone());
        let ru = crate::language::ru();
        let (tx, rx) = mpsc::channel();
        self.saving = Some(rx);
        self.note = None;
        self.saved = None;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = write(
                &data,
                &book,
                &meta,
                cover.as_ref(),
                toc.as_deref(),
                &out,
                ru,
            )
            .map(|_| out);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    /// Chapter names from an audiobook. Titles the user edited stay.
    fn take_audio(&mut self, lists: &[Vec<String>]) {
        let Some(l) = &mut self.loaded else { return };
        let Some(names) = lists
            .iter()
            .map(|a| crate::headings::from_audio(&l.book, &l.better, a))
            .find(|n| n.iter().any(|x| x.is_some()))
        else {
            return;
        };
        let mut n = 0;
        for (i, name) in names.into_iter().enumerate() {
            let Some(name) = name else { continue };
            if self.toc[i] == l.better[i] || self.toc[i] == l.book.toc[i].title {
                self.toc[i].clone_from(&name);
                n += 1;
            }
            l.better[i] = name;
        }
        l.audible = true;
        if n > 0 {
            self.saved = None;
            self.say(
                format!("В оглавление добавлены названия глав с Audible: {n}. Проверьте их."),
                format!("Chapter names from Audible added to the contents: {n}. Check them."),
                Tone::Ok,
            );
        }
    }
    fn poll(&mut self, ctx: &Context) {
        if self.saving.is_none() {
            match self.audio.as_ref().map(|rx| rx.try_recv()) {
                Some(Ok(lists)) => {
                    self.audio = None;
                    self.take_audio(&lists);
                }
                Some(Err(mpsc::TryRecvError::Disconnected)) => self.audio = None,
                _ => {}
            }
        }
        if let Some(f) = &mut self.find {
            if let Some(rx) = &f.rx {
                match rx.try_recv() {
                    Ok(r) => {
                        f.rx = None;
                        f.failed = r.is_none();
                        f.results = r.unwrap_or_default();
                        f.pick = None;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                    Err(_) => {
                        f.rx = None;
                        f.failed = true;
                    }
                }
            }
        }
        // A single result is opened right away.
        if let Some(f) = &mut self.find {
            if f.rx.is_none() && f.pick.is_none() && f.results.len() == 1 {
                f.pick = Some(0);
                f.take = offer(&self.form, &f.results[0].meta);
            }
        }
        // The cover of the result being looked at.
        let has_cover = !self.cover_bytes().is_empty();
        let current = if has_cover { self.size } else { None };
        if let Some(f) = &mut self.find {
            if let Some(i) = f.pick {
                let address = f.results[i].cover.clone();
                if !address.is_empty() && !f.covers.contains_key(&i) {
                    let (tx, rx) = mpsc::channel();
                    let ctx = ctx.clone();
                    thread::spawn(move || {
                        let _ = tx.send(catalog::cover(&address));
                        ctx.request_repaint();
                    });
                    f.covers.insert(
                        i,
                        Offer {
                            rx: Some(rx),
                            ..Default::default()
                        },
                    );
                }
            }
            for (i, o) in f.covers.iter_mut() {
                let Some(rx) = &o.rx else { continue };
                let got = match rx.try_recv() {
                    Ok(r) => r,
                    Err(mpsc::TryRecvError::Empty) => continue,
                    Err(_) => None,
                };
                o.rx = None;
                let Some(im) = got.as_deref().and_then(|b| image::load_from_memory(b).ok()) else {
                    continue;
                };
                let size = [im.width() as usize, im.height() as usize];
                // Open Library's placeholder and tiny thumbnails are no use.
                if size[0].max(size[1]) < 300 || current == Some(size) {
                    continue;
                }
                let thumb = im.thumbnail(160, 160).to_rgba8();
                o.texture = Some(ctx.load_texture(
                    format!("ebook-found-cover-{i}"),
                    ColorImage::from_rgba_unmultiplied(
                        [thumb.width() as usize, thumb.height() as usize],
                        thumb.as_raw(),
                    ),
                    TextureOptions::LINEAR,
                ));
                o.size = size;
                o.tick = better_cover(current, has_cover, size);
                o.bytes = got.unwrap_or_default();
            }
        }
        if let Some(rx) = &self.saving {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err(tr!("Сохранение прервано", "Saving was interrupted").into()),
            };
            self.saving = None;
            match result {
                Ok(p) => {
                    let name = p
                        .file_name()
                        .map_or(String::new(), |n| n.to_string_lossy().into());
                    // The open book was replaced: go on from the new file.
                    let replaced = std::mem::take(&mut self.replaces);
                    if replaced && self.is_open(&p) {
                        self.open(p.clone())
                    }
                    if replaced {
                        self.say(
                            format!("Сохранено и проверено: {name}. Прежний файл в Корзине."),
                            format!("Saved and checked: {name}. The old file is in the Trash."),
                            Tone::Ok,
                        )
                    } else {
                        self.say(
                            format!("Сохранено и проверено: {name}"),
                            format!("Saved and checked: {name}"),
                            Tone::Ok,
                        )
                    }
                    self.saved = Some(p);
                    self.saved_meta = Some(self.form.meta());
                    self.saved_toc = self.toc.clone();
                }
                Err(e) => self.say(
                    format!("Не удалось сохранить: {e}"),
                    format!("Could not save: {e}"),
                    Tone::Warn,
                ),
            }
        }
        if self.texture.is_none() && !self.cover_bytes().is_empty() {
            if let Ok(im) = image::load_from_memory(self.cover_bytes()) {
                self.size = Some([im.width() as usize, im.height() as usize]);
                let im = im.thumbnail(480, 480).to_rgba8();
                self.texture = Some(ctx.load_texture(
                    "ebook-cover",
                    ColorImage::from_rgba_unmultiplied(
                        [im.width() as usize, im.height() as usize],
                        im.as_raw(),
                    ),
                    TextureOptions::LINEAR,
                ))
            } else {
                self.size = None;
            }
        }
    }
    /// Looks the book up in catalogs by its ISBN, or title and author.
    fn search(&mut self, ctx: &Context) {
        let m = self.form.meta();
        let q = catalog::Query {
            title: m.title,
            author: m.authors.first().cloned().unwrap_or_default(),
            isbn: m.isbn,
            language: m.language,
        };
        self.audio = None;
        if self
            .loaded
            .as_ref()
            .is_some_and(|l| !l.audible && !crate::headings::unnamed(&l.book).is_empty())
        {
            let (tx, rx) = mpsc::channel();
            let (ctx, q) = (ctx.clone(), q.clone());
            thread::spawn(move || {
                let _ = tx.send(crate::sources::audio_titles(
                    &q.title,
                    &q.author,
                    &q.language,
                ));
                ctx.request_repaint();
            });
            self.audio = Some(rx);
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(catalog::search(&q));
            ctx.request_repaint();
        });
        self.find = Some(Find {
            rx: Some(rx),
            ..Default::default()
        });
    }
    fn pick(&mut self, i: usize) {
        if let Some(f) = &mut self.find {
            f.pick = Some(i);
            f.take = offer(&self.form, &f.results[i].meta);
        }
    }
    fn apply(&mut self) {
        let Some(mut f) = self.find.take() else {
            return;
        };
        let picture = f
            .pick
            .and_then(|i| f.covers.remove(&i))
            .filter(|o| o.tick && o.texture.is_some())
            .map(|o| o.bytes);
        let (Some(i), take) = (f.pick, f.take) else {
            return;
        };
        let mut names = vec![];
        let took_cover = picture.is_some();
        if let Some(b) = picture {
            if !self.set_cover(&b) {
                return;
            }
        }
        for (k, value, tick) in take {
            if tick {
                *self.form.slot(k) = value;
                names.push(field_name(k));
                if !matches!(k, "title" | "authors" | "series" | "series_index") {
                    self.more = true
                }
            }
        }
        if took_cover {
            names.push(field_name("cover"));
        }
        let source = if f.results[i].source == "ЛитРес" && !crate::language::ru() {
            "LitRes"
        } else {
            f.results[i].source
        };
        self.say(
            format!(
                "Подставлено из {source}: {}. Проверьте и сохраните новый EPUB.",
                names.join(", ")
            ),
            format!(
                "Filled in from {source}: {}. Check them and save a new EPUB.",
                names.join(", ")
            ),
            Tone::Ok,
        );
        self.saved = None;
    }
    /// The catalog panel in the right card.
    fn catalog(&mut self, ui: &mut Ui) {
        let ru = crate::language::ru();
        let mut close = false;
        let mut again = false;
        let mut chosen = None;
        let mut apply = false;
        let now = if self.cover_bytes().is_empty() {
            None
        } else {
            self.size
        };
        let Some(f) = &mut self.find else { return };
        ui.add_space(10.);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr!("Данные из каталогов", "Details from catalogs")).font(bold(16.)),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui.small_button(tr!("Закрыть", "Close")).clicked();
            });
        });
        ui.add_space(6.);
        if f.rx.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(tr!("Ищем в каталогах…", "Searching catalogs…")).color(MUTED),
                );
            });
        } else if f.failed || f.results.is_empty() {
            ui.label(RichText::new(if f.failed {
                tr!(
                    "Каталоги не ответили. Проверьте интернет и попробуйте ещё раз.",
                    "The catalogs did not answer. Check the internet connection and try again."
                )
            } else {
                tr!(
                    "Ничего не нашлось. Уточните название и автора или впишите ISBN и попробуйте снова.",
                    "Nothing found. Correct the title and author or enter the ISBN, then try again."
                )
            }).color(MUTED));
            ui.add_space(8.);
            again = btn(ui, tr!("Искать снова", "Search again"), false).clicked();
        } else {
            let w = ui.available_width();
            let list_h = if f.pick.is_some() {
                let h = ui.available_height();
                // Leaves room for the offered details and the button.
                (h * 0.38).min(h - 260.).max(70.)
            } else {
                ui.available_height()
            };
            ScrollArea::vertical()
                .id_salt("ebook-found")
                .max_height(list_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.;
                    for (i, r) in f.results.iter().enumerate() {
                        let m = &r.meta;
                        let source = if r.source == "ЛитРес" && !ru {
                            "LitRes"
                        } else {
                            r.source
                        };
                        let mut line = vec![source.to_string()];
                        let index = if m.series_index.is_empty() {
                            String::new()
                        } else {
                            format!(" #{}", m.series_index)
                        };
                        for x in [
                            m.authors.join(", "),
                            if m.series.is_empty() {
                                String::new()
                            } else {
                                format!("{}{index}", m.series)
                            },
                            m.date.chars().take(4).collect(),
                            m.publisher.clone(),
                            m.isbn.clone(),
                        ] {
                            if !x.is_empty() {
                                line.push(x)
                            }
                        }
                        let mut job = text::LayoutJob::default();
                        job.append(&m.title, 0., TextFormat::simple(bold(14.), INK));
                        job.append(
                            &format!("\n{}", line.join(" · ")),
                            0.,
                            TextFormat::simple(FontId::proportional(12.5), MUTED),
                        );
                        job.wrap.max_width = w - 24.;
                        job.wrap.max_rows = 2;
                        job.wrap.break_anywhere = true;
                        let sel = f.pick == Some(i);
                        let text = format!("{}. {}", m.title, line.join(", "));
                        let row = ui.add(
                            Button::new(job)
                                .min_size(vec2(w - 4., 0.))
                                .fill(if sel { PALE } else { WHITE })
                                .stroke(Stroke::new(1., if sel { TEAL } else { LINE }))
                                .corner_radius(10),
                        );
                        name_option(ui, &row, &text, sel);
                        if row.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            chosen = Some(i)
                        }
                    }
                });
            if let Some(i) = f.pick {
                ui.add_space(10.);
                let offer = f.covers.get_mut(&i);
                let loading = offer.as_ref().is_some_and(|o| o.rx.is_some());
                let ready = offer.as_ref().is_some_and(|o| o.texture.is_some());
                if f.take.is_empty() && !loading && !ready {
                    ui.label(
                        RichText::new(tr!(
                            "Здесь всё уже совпадает с книгой.",
                            "Everything here already matches the book."
                        ))
                        .color(MUTED),
                    );
                } else {
                    ui.label(
                        RichText::new(tr!("Что подставить", "What to fill in")).font(bold(14.)),
                    );
                    ui.add_space(2.);
                    if let Some(o) = offer {
                        ui.horizontal(|ui| {
                            if let Some(t) = &o.texture {
                                ui.checkbox(&mut o.tick, field_name("cover"));
                                let [w, h] = t.size();
                                let high = 56.;
                                ui.add(
                                    Image::new((t.id(), vec2(w as f32 * high / h as f32, high)))
                                        .corner_radius(4),
                                );
                                let [nw, nh] = o.size;
                                let was = match now {
                                    Some([cw, ch]) => trf!("сейчас {} × {}", "now {} × {}", cw, ch),
                                    None => tr!("в книге нет обложки", "the book has none").into(),
                                };
                                ui.label(
                                    RichText::new(format!("{nw} × {nh} · {was}")).color(MUTED),
                                );
                            } else {
                                ui.spinner();
                                ui.label(
                                    RichText::new(tr!("Загружаем обложку…", "Loading the cover…"))
                                        .color(MUTED),
                                );
                            }
                        });
                        ui.add_space(4.);
                    }
                    let mut form = self.form.clone();
                    ScrollArea::vertical()
                        .id_salt("ebook-take")
                        .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysVisible)
                        .min_scrolled_height(34.)
                        .max_height((ui.available_height() - 70.).max(34.))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            Grid::new("ebook-take-grid")
                                .num_columns(2)
                                .spacing([10., 6.])
                                .show(ui, |ui| {
                                    for (k, value, tick) in f.take.iter_mut() {
                                        let tick = ui.checkbox(tick, field_name(k));
                                        let current = form.slot(k).trim().to_string();
                                        let short: String = value.replace('\n', " ");
                                        name(&tick, &format!("{}: {short}", field_name(k)));
                                        let r = ui.add(Label::new(short).truncate());
                                        if current.is_empty() {
                                            r.on_hover_text(value.as_str());
                                        } else {
                                            r.on_hover_text(format!(
                                                "{}\n\n{}: {current}",
                                                value,
                                                tr!("Сейчас", "Now")
                                            ));
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                }
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    apply = ui
                        .add_enabled(
                            f.take.iter().any(|t| t.2)
                                || f.covers
                                    .get(&i)
                                    .is_some_and(|o| o.tick && o.texture.is_some()),
                            action(tr!("Подставить выбранное", "Fill in selected"), true),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked();
                    ui.hyperlink_to(tr!("Страница книги", "Book page"), &f.results[i].link);
                });
            }
        }
        if close {
            self.find = None
        } else if again {
            self.search(ui.ctx())
        } else if let Some(i) = chosen {
            self.pick(i)
        } else if apply {
            self.apply()
        }
    }
    /// Asks before discarding edits.
    pub fn dialogs(&mut self, ctx: &Context) {
        self.poll(ctx);
        let Some(ask) = &self.ask else { return };
        let (mut yes, mut no) = (false, false);
        let modal = Modal::new(Id::new("ebook-discard"))
            .frame(Frame::NONE.fill(WHITE).corner_radius(18).inner_margin(20))
            .show(ctx, |ui| {
                ui.set_width(420.);
                ui.label(
                    RichText::new(tr!(
                        "Отменить правки этой книги?",
                        "Discard the changes to this book?"
                    ))
                    .font(serif(24.)),
                );
                ui.add_space(6.);
                ui.label(tr!(
                    "Изменения ещё не сохранены в новый EPUB. Исходный файл не менялся.",
                    "The changes are not saved to a new EPUB yet. The original file is unchanged."
                ));
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    yes = btn(ui, tr!("Отменить правки", "Discard"), true).clicked();
                    no = btn(ui, tr!("Вернуться", "Keep editing"), false).clicked();
                });
            });
        if yes {
            match ask {
                Ask::Open(p) => {
                    let p = p.clone();
                    self.open(p)
                }
                Ask::Reset => *self = Self::default(),
            }
        } else if no || modal.should_close() {
            self.ask = None
        }
    }
    /// Left card: cover and fields.
    pub fn sidebar(&mut self, ui: &mut Ui, covers: &mut crate::covers::Search) {
        let has = self.loaded.is_some() && !self.busy();
        let h = (ui.available_height() * 0.32).clamp(90., 215.);
        let ratio = self.texture.as_ref().map_or(0.7, |t| {
            let [w, th] = t.size();
            (w as f32 / th.max(1) as f32).clamp(0.5, 2.)
        });
        let full = ui.available_width();
        let w = (h * ratio).min(full);
        let (row, _) = ui.allocate_exact_size(vec2(full, w / ratio), Sense::hover());
        let r = Rect::from_center_size(row.center(), vec2(w, w / ratio));
        let response = ui.interact(r, ui.id().with("ebook-cover"), Sense::click());
        ui.add_enabled_ui(has, |ui| {
            describe(
                ui,
                &response,
                WidgetType::Button,
                if self.cover_bytes().is_empty() {
                    tr!("Добавить обложку", "Add cover")
                } else {
                    tr!("Заменить обложку", "Replace cover")
                },
            )
        });
        let p = ui.painter();
        p.rect_filled(r, 12., if self.texture.is_some() { INK } else { PALE });
        if let Some(tex) = &self.texture {
            draw(p, tex, r)
        } else {
            picture(p, r.center() - vec2(0., 14.));
            p.text(
                r.center() + vec2(0., 19.),
                Align2::CENTER_CENTER,
                if self.cover_bytes().is_empty() {
                    tr!("Нет обложки", "No cover")
                } else {
                    tr!("Обложка не показана", "Cover not shown")
                },
                bold(13.),
                TEAL,
            );
        }
        if has
            && response
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tr!("Выбрать JPEG или PNG", "Choose a JPEG or PNG"))
                .clicked()
        {
            self.cover_file(ui.ctx())
        }
        ui.add_enabled_ui(has, |ui| {
            chips(ui, |ui| {
                if ui.button(tr!("Найти обложку", "Find cover")).clicked() {
                    let m = self.form.meta();
                    covers.open_book(
                        &m.title,
                        m.authors.first().map_or("", |s| s.as_str()),
                        &m.language,
                    );
                }
                if ui.button(tr!("Из файла", "From file")).clicked() {
                    self.cover_file(ui.ctx())
                }
                if self.replaced.is_some() && ui.button(tr!("Вернуть", "Restore")).clicked()
                {
                    self.replaced = None;
                    self.texture = None;
                }
            });
        });
        ui.add_space(8.);
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_enabled_ui(has, |ui| self.fields(ui));
            });
    }
    fn fields(&mut self, ui: &mut Ui) {
        let f = &mut self.form;
        field(
            ui,
            tr!("Название", "Title"),
            &mut f.title,
            tr!("Название книги", "Book title"),
        );
        field(
            ui,
            tr!("Авторы", "Authors"),
            &mut f.authors,
            tr!("Нескольких разделяйте знаком &", "Separate several with &"),
        );
        let [_, number] = pair(
            ui,
            (tr!("Серия", "Series"), &mut f.series, ""),
            ("№", &mut f.series_index, ""),
            0.74,
        );
        name(&number, tr!("Номер в серии", "Number in the series"));
        ui.add_space(4.);
        CollapsingHeader::new(
            RichText::new(tr!("Язык, ISBN и другое…", "Language, ISBN, more…")).color(MUTED),
        )
        .id_salt("ebook-more")
        .open(if self.more { Some(true) } else { None })
        .show(ui, |ui| {
            field(ui, tr!("Язык", "Language"), &mut f.language, "en, ru, de…");
            field(ui, tr!("Издательство", "Publisher"), &mut f.publisher, "");
            pair(
                ui,
                (tr!("Дата издания", "Published"), &mut f.date, "2014-03-04"),
                ("ISBN", &mut f.isbn, ""),
                0.5,
            );
            field(
                ui,
                tr!("Жанры", "Genres"),
                &mut f.subjects,
                tr!("Через запятую", "Separated by commas"),
            );
            let label = ui.label(RichText::new(tr!("Аннотация", "Description")).size(14.));
            ui.add(
                TextEdit::multiline(&mut f.description)
                    .desired_width(f32::INFINITY)
                    .desired_rows(5)
                    .margin(Margin::symmetric(11, 9))
                    .font(FontId::proportional(14.)),
            )
            .labelled_by(label.id);
        });
        self.more = false;
    }
    /// Right card: the file, facts, warnings and contents, or a place to drop one.
    pub fn book(&mut self, ui: &mut Ui, art: &TextureHandle) {
        if self.batch.is_some() {
            return self.batch_panel(ui);
        }
        let Some(l) = &self.loaded else {
            return self.empty(ui, art);
        };
        let (name, path) = (
            l.path
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into()),
            l.path.display().to_string(),
        );
        let mut other = false;
        let mut find = false;
        let mut folder = false;
        let narrow = ui.available_width() < 470.;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("Книга", "Book")).font(bold(19.)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                other = ui
                    .add_enabled(
                        !self.busy(),
                        action(
                            if narrow {
                                tr!("+ Другая", "+ Another")
                            } else {
                                tr!("+ Другая книга", "+ Another book")
                            },
                            false,
                        ),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked();
                folder = ui
                    .add_enabled(
                        !self.busy(),
                        action(tr!("Папку в EPUB…", "Folder to EPUB…"), false),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(tr!(
                        "Сконвертировать все книги из папки",
                        "Convert every book in a folder"
                    ))
                    .clicked();
                if self.find.is_none() {
                    find = ui
                        .add_enabled(
                            !self.busy(),
                            action(tr!("Найти данные", "Find details"), false),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(tr!(
                            "Поиск по ISBN или названию и автору в Open Library, ЛитРес и FantLab; серия и названия глав ищутся на Audible",
                            "Search Open Library, LitRes and FantLab by ISBN or title and author; the series and chapter names come from Audible"
                        ))
                        .clicked();
                }
                // The file name only where it fits next to the title.
                if ui.available_width() > 150. {
                    ui.add(Label::new(RichText::new(&name).color(MUTED)).truncate())
                        .on_hover_text(path);
                }
            });
        });
        if other {
            return self.choose(ui.ctx());
        }
        if folder {
            return self.choose_folder(ui.ctx());
        }
        if find {
            self.search(ui.ctx());
        }
        if self.find.is_some() {
            return self.catalog(ui);
        }
        let l = self.loaded.as_ref().unwrap();
        ui.add_space(10.);
        let cover = if self.replaced.is_some() {
            tr!("новая, ещё не сохранена", "new, not saved yet")
        } else if l.cover.is_empty() {
            tr!("нет", "none")
        } else {
            tr!("есть", "yes")
        };
        let cover = match self.size {
            Some([w, h]) if !self.cover_bytes().is_empty() => format!("{cover} · {w} × {h}"),
            _ => cover.to_string(),
        };
        let busy = self.busy();
        let mut toc = std::mem::take(&mut self.toc);
        // Everything below the heading scrolls together, so facts and
        // warnings never push the contents out of a low card.
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Grid::new("ebook-facts")
                    .num_columns(2)
                    .spacing([16., 7.])
                    .show(ui, |ui| {
                        let mut facts = vec![
                            (tr!("Размер", "Size"), megabytes(l.data.len())),
                            ("EPUB", l.book.version.clone()),
                            (
                                tr!("Файлов в порядке чтения", "Files in reading order"),
                                l.book.chapters.to_string(),
                            ),
                            (tr!("Обложка", "Cover"), cover),
                        ];
                        if let Some(f) = l.from {
                            facts.insert(
                                0,
                                (
                                    tr!("Исходный файл", "Source file"),
                                    trf!(
                                        "{}, сконвертирован в EPUB, ещё не сохранён",
                                        "{}, converted to EPUB, not saved yet",
                                        f
                                    ),
                                ),
                            );
                        }
                        for (k, v) in facts {
                            ui.label(RichText::new(k).color(MUTED));
                            // A long value wraps instead of leaving the card.
                            ui.add(Label::new(v).wrap());
                            ui.end_row();
                        }
                    });
                let mut warnings = vec![];
                if !l.book.damaged.is_empty() {
                    warnings.push(trf!(
                        "Уже повреждено в этом файле и будет скопировано как есть: {}",
                        "Already damaged in this file and copied as is: {}",
                        l.book.damaged.join(", ")
                    ));
                }
                let isbn = self.form.isbn.trim();
                if !isbn.is_empty() && epub::isbn(isbn).is_none() {
                    warnings.push(
                        tr!(
                            "Контрольная цифра ISBN не сходится. Проверьте номер.",
                            "The ISBN checksum does not match. Check the number."
                        )
                        .into(),
                    );
                }
                if self.size.is_some_and(|[w, h]| w.max(h) < 600) {
                    warnings.push(
                        tr!(
                            "Обложка маленькая, в читалках она может выглядеть размытой.",
                            "The cover is small; readers may show it blurred."
                        )
                        .into(),
                    );
                }
                let ru = crate::language::ru();
                for i in &l.issues {
                    if i.kind == "cover" && self.replaced.is_some() {
                        continue;
                    }
                    warnings.push(i.text(ru).to_string());
                }
                if !warnings.is_empty() {
                    ui.add_space(10.);
                }
                for w in warnings {
                    ui.add(
                        Label::new(RichText::new(w).color(Color32::from_rgb(146, 64, 0))).wrap(),
                    );
                }
                ui.add_space(10.);
                if !toc.is_empty() {
                    ui.add_enabled_ui(!busy, |ui| contents(ui, l, &mut toc));
                }
            });
        self.toc = toc;
    }
    fn empty(&mut self, ui: &mut Ui, art: &TextureHandle) {
        let r = ui.available_rect_before_wrap();
        let p = ui.painter();
        let c = r.center();
        p.rect_filled(r, 13., Color32::from_rgb(249, 251, 248));
        p.extend(Shape::dashed_line(
            &[
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
                r.left_top(),
            ],
            Stroke::new(1.2, Color32::from_rgb(169, 197, 187)),
            6.,
            5.,
        ));
        let y = c.y + 30.;
        draw(
            p,
            art,
            Rect::from_center_size(
                pos2(c.x, y - 83.),
                vec2(215., (r.height() - 175.).clamp(64., 126.)),
            ),
        );
        // The line shrinks until it fits the card.
        let fit = |text: &str, font: &dyn Fn(f32) -> FontId, mut size: f32| {
            while size > 12.
                && p.layout_no_wrap(text.into(), font(size), INK).size().x > r.width() - 48.
            {
                size -= 1.
            }
            font(size)
        };
        let title = tr!(
            "Перетащите книгу сюда: EPUB, FB2, Kindle, DOCX, RTF, TXT, HTML и другие",
            "Drop a book here: EPUB, FB2, Kindle, DOCX, RTF, TXT, HTML and more"
        );
        let rect = p.text(
            pos2(c.x, y),
            Align2::CENTER_CENTER,
            title,
            fit(title, &serif, (r.width() / 16.).clamp(20., 28.)),
            INK,
        );
        readable(ui, rect, title);
        // The hint wraps to a second line in a narrow window.
        let hint = tr!(
            "Правьте данные и обложку; другие форматы превращаются в EPUB. Исходный файл не меняется, пока вы сами его не замените.",
            "Edit details and cover; other formats become EPUB. The original file stays unchanged unless you replace it."
        );
        let mut job = text::LayoutJob::simple(
            hint.into(),
            FontId::proportional(14.),
            MUTED,
            r.width() - 48.,
        );
        job.halign = Align::Center;
        let galley = p.layout_job(job);
        let at = pos2(c.x, y + 20.);
        readable(ui, galley.rect.translate(at.to_vec2()), hint);
        p.galley(at, galley, MUTED);
        let mut b = child(
            ui,
            Rect::from_center_size(pos2(c.x - 105., y + 86.), vec2(160., 42.)),
            "ebook-choose",
        );
        if b.add_sized(
            [160., 42.],
            action(tr!("Выбрать книгу", "Choose book"), true),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
        {
            self.choose(ui.ctx())
        }
        let mut f = child(
            ui,
            Rect::from_center_size(pos2(c.x + 95., y + 86.), vec2(200., 42.)),
            "ebook-folder",
        );
        if f.add_sized(
            [200., 42.],
            action(tr!("Папку в EPUB…", "Folder to EPUB…"), false),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tr!(
            "Сконвертировать все книги из папки: FB2, Kindle, DOCX, RTF, TXT, HTML и другие",
            "Convert every book in a folder: FB2, Kindle, DOCX, RTF, TXT, HTML and more"
        ))
        .clicked()
        {
            self.choose_folder(ui.ctx())
        }
    }
    /// Height the bottom card needs.
    pub fn foot(&self) -> f32 {
        if self.note.is_some() {
            96.
        } else {
            72.
        }
    }
    /// Bottom card: what changed, undo and save.
    pub fn bottom(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if let Some(n) = &self.note {
            let text = if crate::language::ru() { &n.ru } else { &n.en };
            ui.add(
                Label::new(RichText::new(text).color(match n.tone {
                    Tone::Warn => Color32::from_rgb(163, 55, 39),
                    Tone::Ok => TEAL,
                }))
                .truncate(),
            )
            .on_hover_text(text);
        }
        let list = self.list();
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let state = if self.loaded.is_none() {
                tr!("Книга не выбрана", "No book")
            } else if self.busy() {
                tr!("Сохраняем и проверяем…", "Saving and checking…")
            } else if list.is_empty() {
                tr!("Изменений нет", "No changes")
            } else {
                tr!("Изменено:", "Changed:")
            };
            if self.busy() {
                ui.spinner();
            }
            ui.label(RichText::new(state).font(bold(17.)));
            let right = 300.;
            ui.allocate_ui_with_layout(
                vec2((ui.available_width() - right).max(60.), 40.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    label(
                        ui,
                        &list
                            .iter()
                            .map(|k| field_name(k))
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !self.busy() && !list.is_empty(),
                        action(tr!("Сохранить EPUB…", "Save EPUB…"), true),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(tr!(
                        "Новый файл или замена исходного. Заменённый файл попадёт в Корзину.",
                        "A new file, or a replacement of the original. A replaced file goes to the Trash."
                    ))
                    .clicked()
                {
                    self.save(&ctx)
                }
                if list.iter().any(|k| *k != "format")
                    && !self.busy()
                    && btn(ui, tr!("Отменить правки", "Undo changes"), false).clicked()
                {
                    let l = self.loaded.as_ref().unwrap();
                    self.form = Form::from(&l.book.meta);
                    self.toc = titles(&l.book);
                    self.replaced = None;
                    self.texture = None;
                    self.note = None;
                }
                if let Some(p) = self.saved.clone() {
                    if btn(ui, tr!("Показать файл", "Show file"), false)
                        .on_hover_text(p.display().to_string())
                        .clicked()
                    {
                        crate::reveal(&p)
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn form_changes_and_names() {
        let meta = epub::Meta {
            title: "Old  title".into(),
            authors: vec!["A, B".into(), "C".into()],
            subjects: vec!["x".into(), "y".into()],
            ..Default::default()
        };
        let mut f = Form::from(&meta);
        assert!(changes(&meta, &f).is_empty());
        f.title = " Old title ".into();
        f.subjects = "x;  y".into();
        assert!(changes(&meta, &f).is_empty());
        f.authors = "A, B & D".into();
        f.isbn = "978-0-7653-2636-2".into();
        assert_eq!(changes(&meta, &f), ["authors", "isbn"]);
        assert_eq!(f.meta().authors, ["A, B", "D"]);
        let m = f.meta();
        assert_eq!(
            file_name(&m, Path::new("/x/old.epub")),
            "A, B - Old title.epub"
        );
        assert_eq!(
            file_name(&m, Path::new("/x/A, B - Old title.epub")),
            "A, B - Old title.epub"
        );
        let empty = epub::Meta::default();
        assert_eq!(file_name(&empty, Path::new("/x/old.epub")), "old.epub");
        let bad = epub::Meta {
            title: "a/b: c?".into(),
            ..Default::default()
        };
        assert_eq!(file_name(&bad, Path::new("old.epub")), "a b c.epub");
    }
    #[test]
    fn catalog_offer() {
        let form = Form {
            title: "Words of radiance".into(),
            authors: "Brandon Sanderson".into(),
            isbn: "978-0-7653-2636-0".into(),
            publisher: "Tor".into(),
            ..Default::default()
        };
        let found = epub::Meta {
            title: "Words of Radiance".into(),
            authors: vec!["Brandon  Sanderson".into()],
            series: "The Stormlight Archive".into(),
            publisher: "Tor Fantasy".into(),
            isbn: "9780765326362".into(),
            subjects: vec!["Fantasy".into(), "Magic".into()],
            ..Default::default()
        };
        let o: Vec<_> = offer(&form, &found).into_iter().collect();
        assert_eq!(
            o,
            [
                ("series", "The Stormlight Archive".to_string(), true),
                ("isbn", "9780765326362".into(), true),
                ("subjects", "Fantasy, Magic".into(), true),
                ("title", "Words of Radiance".into(), false),
                ("publisher", "Tor Fantasy".into(), false),
            ]
        );
    }
    #[test]
    fn opens_fb2_as_a_new_epub() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("book.fb2");
        let bytes = crate::fb2::tests::cp1251_encode(crate::fb2::tests::SAMPLE);
        std::fs::write(&src, &bytes).unwrap();
        let mut e = Editor::default();
        e.request_open(src.clone());
        assert_eq!(e.form.title, "Тёмный лес");
        assert_eq!(e.list(), ["format"]);
        let l = e.loaded.as_ref().unwrap();
        assert_eq!(
            file_name(&e.form.meta(), &l.path),
            "Анна Петрова - Тёмный лес.epub"
        );
        let out = dir.path().join("new.epub");
        write(&l.data, &l.book, &e.form.meta(), None, None, &out, true).unwrap();
        assert_eq!(
            epub::open(&std::fs::read(&out).unwrap())
                .unwrap()
                .meta
                .series,
            "Лесные хроники"
        );
        assert_eq!(std::fs::read(&src).unwrap(), bytes);
        // A broken FB2 is reported, not opened.
        // An unsaved conversion asks before another book replaces it; once
        // saved, it asks again only after a new edit.
        std::fs::write(&src, b"<FictionBook><description/></FictionBook>").unwrap();
        e.request_open(src.clone());
        assert!(matches!(e.ask, Some(Ask::Open(_))));
        e.ask = None;
        e.saved = Some(dir.path().join("saved.epub"));
        e.saved_meta = Some(e.form.meta());
        e.saved_toc = e.toc.clone();
        assert!(!e.unsaved());
        e.form.title.push_str(" 2");
        assert!(e.unsaved());
        e.open(src);
        assert!(e
            .note
            .as_ref()
            .unwrap()
            .en
            .starts_with("Could not convert the FB2"));
    }
    #[test]
    fn edits_the_contents() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("book.epub");
        let bytes = crate::headings::tests::numbered(
            &["1", "2"],
            &["<p>1</p>", "<p>2</p><p>Snow fell.</p>"],
        );
        std::fs::write(&src, &bytes).unwrap();
        let mut e = Editor::default();
        e.open(src);
        assert_eq!(e.toc, ["1", "2"]);
        let l = e.loaded.as_ref().unwrap();
        assert_eq!(l.better, ["1", "2"]);
        assert!(e.list().is_empty());
        // Emptied or respaced titles are no change.
        e.toc = vec!["".into(), " 2 ".into()];
        assert!(e.list().is_empty());
        e.toc = vec!["1. Rain".into(), "Chapter 2".into()];
        assert_eq!(e.list(), ["toc"]);
        assert!(e.unsaved());
        let l = e.loaded.as_ref().unwrap();
        let out = dir.path().join("new.epub");
        write(
            &l.data,
            &l.book,
            &e.form.meta(),
            None,
            Some(&e.toc),
            &out,
            true,
        )
        .unwrap();
        let back = epub::open(&std::fs::read(&out).unwrap()).unwrap();
        assert_eq!(titles(&back), e.toc);
        e.saved = Some(out);
        e.saved_meta = Some(e.form.meta());
        e.saved_toc = e.toc.clone();
        assert!(!e.unsaved());
        e.toc[0].push('!');
        assert!(e.unsaved());
    }
    #[test]
    fn improves_the_contents() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("book.epub");
        let bytes = crate::headings::tests::numbered(&["1", "2", "3"], &["<p>x</p>"; 3]);
        std::fs::write(&src, &bytes).unwrap();
        let mut e = Editor::default();
        e.open(src);
        // Done at once, listed as a change, and not the user's work to lose.
        assert_eq!(e.toc, ["Chapter 1", "Chapter 2", "Chapter 3"]);
        assert_eq!(e.list(), ["toc"]);
        assert!(!e.unsaved());
        e.toc[1] = "Mine".into();
        assert!(e.unsaved());
        // Names from Audible leave the user's title alone.
        let audio = ["Credits", "1. Rain", "2. Snow", "3. Wind"].map(String::from);
        e.take_audio(&[vec!["Chapter 1".into()], audio.into()]);
        assert_eq!(e.toc, ["Chapter 1. Rain", "Mine", "Chapter 3. Wind"]);
        assert!(e.note.as_ref().unwrap().en.contains(": 2."));
    }
    #[test]
    fn writes_a_checked_copy() {
        let data = epub::tests::book3();
        let book = epub::open(&data).unwrap();
        let mut form = Form::from(&book.meta);
        form.title = "New title".into();
        form.authors = "Anna Smith & Bob Jones".into();
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("new.epub");
        let jpeg = (b"\xff\xd8\xff new".to_vec(), "image/jpeg".to_string());
        write(&data, &book, &form.meta(), Some(&jpeg), None, &out, false).unwrap();
        let saved = std::fs::read(&out).unwrap();
        let back = epub::open(&saved).unwrap();
        assert!(changes(&back.meta, &form).is_empty());
        let c = back.cover.as_ref().unwrap();
        let e = back.entries.iter().find(|e| e.name == c.path).unwrap();
        assert_eq!(epub::read(&saved, e).unwrap(), jpeg.0);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        // A target that cannot be written leaves nothing behind.
        let bad = dir.path().join("missing/new.epub");
        assert!(write(&data, &book, &form.meta(), None, None, &bad, false).is_err());
    }
    #[test]
    #[cfg_attr(not(windows), ignore = "puts a file in the real Trash")]
    fn replaces_the_open_book() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("book.epub");
        std::fs::write(&src, epub::tests::book3()).unwrap();
        let ctx = Context::default();
        let mut e = Editor::default();
        e.open(src.clone());
        e.form.series = "Saga".into();
        assert_eq!(e.list(), ["series"]);
        e.save_to(&ctx, src.clone());
        for _ in 0..200 {
            e.poll(&ctx);
            if !e.busy() {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(50));
        }
        let note = &e.note.as_ref().unwrap().en;
        assert!(note.contains("in the Trash"), "{note}");
        // Editing goes on from the new file.
        assert!(e.list().is_empty() && !e.unsaved());
        assert_eq!(e.saved.as_ref(), Some(&src));
        let back = epub::open(&std::fs::read(&src).unwrap()).unwrap();
        assert_eq!(back.meta.series, "Saga");
    }
    #[test]
    fn asks_for_another_name() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("Vol. 1.epub");
        std::fs::write(&src, epub::tests::book3()).unwrap();
        let mut e = Editor::default();
        e.open(src);
        // The dialog did not ask about "Vol. 1.epub".
        e.save_to(&Context::default(), dir.path().join("Vol. 1"));
        assert!(!e.busy());
        assert!(e.note.as_ref().unwrap().en.contains("already exists"));
    }
    #[test]
    fn catalog_cover() {
        assert!(better_cover(None, false, [300, 450]));
        assert!(better_cover(Some([200, 300]), true, [1000, 1500]));
        assert!(!better_cover(Some([800, 1200]), true, [1000, 1500]));
        assert!(!better_cover(Some([200, 300]), true, [100, 150]));
        // A ticked catalog cover is taken with the fields.
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("book.epub");
        std::fs::write(&src, epub::tests::book3()).unwrap();
        let mut e = Editor::default();
        e.request_open(src);
        let mut png = vec![];
        image::DynamicImage::ImageRgb8(image::RgbImage::new(400, 600))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        e.demo_find();
        let ctx = Context::default();
        let f = e.find.as_mut().unwrap();
        f.covers.insert(
            0,
            Offer {
                texture: Some(ctx.load_texture("t", ColorImage::example(), TextureOptions::LINEAR)),
                bytes: png,
                size: [400, 600],
                tick: true,
                ..Default::default()
            },
        );
        e.apply();
        assert!(e.replaced.is_some());
        assert!(e.list().contains(&"cover"));
        assert!(
            e.note.as_ref().unwrap().en.contains("cover"),
            "{}",
            e.note.as_ref().unwrap().en
        );
    }
    #[test]
    fn cover_keeps_the_book_format() {
        let im = image::RgbImage::new(40, 60);
        let mut png = vec![];
        image::DynamicImage::ImageRgb8(im)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let (jpeg, media) = cover_for(&png, Some("image/jpeg")).unwrap();
        assert_eq!(
            (media.as_str(), media_of(&jpeg)),
            ("image/jpeg", Some("image/jpeg"))
        );
        assert_eq!(image::load_from_memory(&jpeg).unwrap().height(), 60);
        assert_eq!(cover_for(&png, None).unwrap().1, "image/png");
        assert!(cover_for(&png, Some("image/gif")).is_err());
        assert!(cover_for(b"GIF89a", None).is_err());
    }
}
