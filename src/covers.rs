use crate::{theme::*, tr};
use eframe::egui::*;
use std::{
    io::{Cursor, Read},
    process::Stdio,
    sync::mpsc,
};

pub(crate) fn request(url: &str, limit: usize) -> Option<(Vec<u8>, String)> {
    #[cfg(windows)]
    let curl = std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/curl.exe");
    #[cfg(not(windows))]
    let curl = "/usr/bin/curl";
    let mut proc = crate::install::command(curl)
        .args([
            "-q",
            "--silent",
            "--globoff",
            "--write-out",
            "\n%{redirect_url}",
            "--fail",
            "--max-time",
            "12",
            "--proto",
            "=https",
            "--user-agent",
            "BookSplice/0.4 (https://github.com/Simarglok/BookSplice)",
            "--max-filesize",
            &limit.to_string(),
            "--",
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut data = vec![];
    let read = proc
        .stdout
        .take()?
        .take(limit as u64 + 8192)
        .read_to_end(&mut data);
    if !proc.wait().ok()?.success() || read.is_err() || data.len() >= limit + 8192 {
        return None;
    }
    let at = data.iter().rposition(|&b| b == b'\n')?;
    if at > limit {
        return None;
    }
    let redirect = String::from_utf8(data.split_off(at + 1)).ok()?;
    data.pop();
    Some((data, redirect))
}
fn image_host(u: &url::Url) -> bool {
    let host = u.host_str().unwrap_or("");
    u.scheme() == "https"
        && u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none()
        && (host == "covers.openlibrary.org"
            || host == "archive.org"
            || host.ends_with(".archive.org"))
}
pub(crate) fn image_bytes(id: u64) -> Option<Vec<u8>> {
    let mut url = url::Url::parse(&format!(
        "https://covers.openlibrary.org/b/id/{id}-L.jpg?default=false"
    ))
    .ok()?;
    for _ in 0..4 {
        if !image_host(&url) {
            return None;
        }
        let (data, next) = request(url.as_str(), 5 * 1024 * 1024)?;
        if next.is_empty() {
            return data.starts_with(&[255, 216, 255]).then_some(data);
        }
        url = url::Url::parse(&next).ok()?;
    }
    None
}
use serde_json::Value;
fn json(url: &str) -> Option<Value> {
    let (data, next) = request(url, 4 * 1024 * 1024)?;
    if !next.is_empty() {
        return None;
    }
    serde_json::from_slice(&data).ok()
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").chars().take(140).collect()
}
pub(crate) fn code(s: &str) -> String {
    let s = s
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match s.as_str() {
        "en" => "eng",
        "ru" => "rus",
        "de" | "deu" => "ger",
        "fr" | "fra" => "fre",
        "es" => "spa",
        "it" => "ita",
        "pt" => "por",
        "uk" => "ukr",
        "pl" => "pol",
        "zh" | "zho" => "chi",
        "ja" => "jpn",
        "nl" | "nld" => "dut",
        "ko" => "kor",
        "und" => "",
        v if v.len() == 3 && v.bytes().all(|b| b.is_ascii_lowercase()) => v,
        _ => "",
    }
    .into()
}
fn language_name(c: &str) -> &str {
    match c {
        "eng" => tr!("Английский", "English"),
        "rus" => tr!("Русский", "Russian"),
        "ger" => tr!("Немецкий", "German"),
        "spa" => tr!("Испанский", "Spanish"),
        "fre" => tr!("Французский", "French"),
        "ita" => tr!("Итальянский", "Italian"),
        "por" => tr!("Португальский", "Portuguese"),
        "ukr" => tr!("Украинский", "Ukrainian"),
        "pol" => tr!("Польский", "Polish"),
        "" => tr!("Все языки", "All languages"),
        _ => c,
    }
}
#[derive(Clone, Default)]
pub(crate) struct Work {
    key: String,
    pub(crate) name: String,
    pub(crate) cover: u64,
}
pub(crate) fn works(query: &str) -> Option<Vec<Work>> {
    let mut url = url::Url::parse("https://openlibrary.org/search.json").ok()?;
    url.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("fields", "key,title,author_name,cover_i")
        .append_pair("limit", "12");
    Some(
        json(url.as_str())?["docs"]
            .as_array()?
            .iter()
            .filter_map(|v| {
                let key = text(&v["key"]);
                let n = key.strip_prefix("/works/OL")?.strip_suffix('W')?;
                if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                Some(Work {
                    key,
                    name: format!("{} · {}", text(&v["title"]), text(&v["author_name"][0])),
                    cover: v["cover_i"].as_u64().unwrap_or(0),
                })
            })
            .collect(),
    )
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Kind {
    #[default]
    All,
    Audio,
    Print,
    Other,
}
impl Kind {
    fn parse(f: &str) -> Self {
        let f = f.to_lowercase();
        if ["audio", "cassette", "mp3", "аудио"]
            .iter()
            .any(|s| f.contains(s))
            || f.split_whitespace().any(|s| s == "cd")
        {
            Self::Audio
        } else if [
            "paperback",
            "hardcover",
            "hardback",
            "softcover",
            "binding",
            "print",
            "brochura",
            "taschenbuch",
            "mass market",
            "poche",
            "переплёт",
            "переплет",
            "обложк",
        ]
        .iter()
        .any(|s| f.contains(s))
        {
            Self::Print
        } else {
            Self::Other
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Audio => tr!("Аудиокниги", "Audiobooks"),
            Self::Print => tr!("Печатные", "Print"),
            Self::All => tr!("Все издания", "All editions"),
            Self::Other => tr!("Формат не указан", "Format unknown"),
        }
    }
}
#[derive(Default)]
struct Edition {
    id: u64,
    title: String,
    info: String,
    lang: String,
    kind: Kind,
}
fn editions(work: &Work, entries: &[Value], prefer: &str) -> Vec<Edition> {
    let mut rows = Vec::new();
    for e in entries {
        let lang = code(
            text(&e["languages"][0]["key"])
                .rsplit('/')
                .next()
                .unwrap_or(""),
        );
        let f = text(&e["physical_format"]);
        let kind = Kind::parse(&f);
        let date = text(&e["publish_date"]);
        let year = date
            .split(|c: char| !c.is_ascii_digit())
            .find(|n| n.len() == 4)
            .unwrap_or_default();
        let info = [
            text(&e["publishers"][0]),
            year.into(),
            if f.is_empty() {
                Kind::Other.label().into()
            } else {
                f
            },
            if lang.is_empty() {
                String::new()
            } else {
                language_name(&lang).into()
            },
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        for id in e["covers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .filter(|id| *id > 0)
            .take(4)
        {
            rows.push(Edition {
                id,
                title: text(&e["title"]),
                info: info.clone(),
                lang: lang.clone(),
                kind,
            })
        }
    }
    if work.cover > 0 && !rows.iter().any(|r| r.id == work.cover) {
        rows.push(Edition {
            id: work.cover,
            title: work.name.clone(),
            kind: Kind::Other,
            info: Kind::Other.label().into(),
            ..Default::default()
        })
    }
    rows.sort_by_key(|r| {
        (
            r.kind != Kind::Audio,
            !prefer.is_empty() && r.lang != prefer,
        )
    });
    rows.truncate(100);
    rows
}
use image::{imageops::FilterType, DynamicImage};
fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let format = image::guess_format(bytes).ok()?;
    let (w, h) = image::ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .ok()?;
    if !(32..=8192).contains(&w) || !(32..=8192).contains(&h) || w * h > 10_000_000 {
        return None;
    }
    image::load_from_memory_with_format(bytes, format).ok()
}
fn texture(img: &DynamicImage, ctx: &Context) -> TextureHandle {
    let im = img.thumbnail(520, 520).to_rgba8();
    ctx.load_texture(
        "cover",
        ColorImage::from_rgba_unmultiplied(
            [im.width() as usize, im.height() as usize],
            im.as_raw(),
        ),
        TextureOptions::LINEAR,
    )
}
struct Cover {
    bytes: Vec<u8>,
    preview: TextureHandle,
    w: u32,
    h: u32,
    hash: Vec<u8>,
}
impl Cover {
    fn new(bytes: Vec<u8>, ctx: &Context) -> Option<Self> {
        let im = decode(&bytes)?;
        Some(Self {
            bytes,
            preview: texture(&im, ctx),
            w: im.width(),
            h: im.height(),
            hash: im
                .resize_exact(16, 16, FilterType::Triangle)
                .to_rgb8()
                .into_raw(),
        })
    }
    fn same(&self, b: &Self) -> bool {
        (self.w as f64 * b.h as f64 / (self.h as f64 * b.w as f64) - 1.).abs() <= 0.015
            && self
                .hash
                .iter()
                .zip(&b.hash)
                .map(|(a, b)| a.abs_diff(*b) as u32)
                .sum::<u32>()
                <= 16 * 16 * 3 * 3
    }
}
#[derive(PartialEq, Eq, Clone, Copy)]
enum Mode {
    Original,
    Blur,
    Crop,
}
fn compose(im: &DynamicImage, mode: Mode, pos: f32, max: u32) -> DynamicImage {
    let (w, h) = (im.width(), im.height());
    if mode == Mode::Original {
        return im.clone();
    }
    let side = w.min(h);
    if mode == Mode::Crop {
        let crop = im.crop_imm(
            ((w - side) as f32 * pos).round() as u32,
            ((h - side) as f32 * pos).round() as u32,
            side,
            side,
        );
        return if side > max {
            crop.resize_exact(max, max, FilterType::Triangle)
        } else {
            crop
        };
    }
    let size = max.min(w.max(h));
    let mut bg = im
        .crop_imm((w - side) / 2, (h - side) / 2, side, side)
        .resize_exact(20, 20, FilterType::Triangle)
        .brighten(-30)
        .resize_exact(size, size, FilterType::Triangle);
    let fg = im.resize(size, size, FilterType::Triangle);
    image::imageops::overlay(
        &mut bg,
        &fg,
        ((size - fg.width()) / 2).into(),
        ((size - fg.height()) / 2).into(),
    );
    bg
}
struct Editor {
    bytes: Vec<u8>,
    info: String,
    im: DynamicImage,
    mode: Mode,
    position: f32,
    preview: Option<TextureHandle>,
    // Ebook covers keep their own proportions; audiobook covers are square.
    free: bool,
}
impl Editor {
    fn new(bytes: Vec<u8>, info: String, free: bool) -> Option<Self> {
        let im = decode(&bytes)?;
        let mode = if free || im.width() == im.height() {
            Mode::Original
        } else {
            Mode::Blur
        };
        Some(Self {
            bytes,
            info,
            im,
            mode,
            position: 0.5,
            preview: None,
            free,
        })
    }
    fn output(&self) -> Option<Vec<u8>> {
        if self.mode == Mode::Original {
            return Some(self.bytes.clone());
        }
        let im = compose(&self.im, self.mode, self.position, 2000).to_rgb8();
        let mut buf = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 90)
            .encode_image(&im)
            .ok()?;
        Some(buf)
    }
    fn show(&mut self, ui: &mut Ui) -> bool {
        let before = (self.mode, self.position);
        if !self.free {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(
                    &mut self.mode,
                    Mode::Blur,
                    tr!("Размытый фон", "Soft background"),
                );
                ui.selectable_value(&mut self.mode, Mode::Crop, tr!("Обрезка", "Square crop"));
                ui.selectable_value(&mut self.mode, Mode::Original, tr!("Оригинал", "Original"));
            });
        }
        if self.mode == Mode::Crop && self.im.width() != self.im.height() {
            ui.add(
                Slider::new(&mut self.position, 0.0..=1.0)
                    .show_value(false)
                    .text(tr!("Положение кадра", "Crop position")),
            );
        }
        if self.preview.is_none() || before != (self.mode, self.position) {
            self.preview = Some(texture(
                &compose(&self.im, self.mode, self.position, 520),
                ui.ctx(),
            ));
        }
        let (r, _) = ui.allocate_exact_size(
            vec2(
                ui.available_width(),
                (ui.ctx().screen_rect().height() - 355.).clamp(120., 480.),
            ),
            Sense::hover(),
        );
        ui.painter().rect_filled(r, 10., PALE);
        draw(ui.painter(), self.preview.as_ref().unwrap(), r.shrink(6.));
        let (w, h) = (self.im.width(), self.im.height());
        let s = if self.mode == Mode::Crop {
            w.min(h)
        } else {
            w.max(h)
        }
        .min(2000);
        ui.label(if self.mode == Mode::Original {
            format!("{w} × {h}")
        } else {
            format!("{s} × {s}")
        });
        ScrollArea::vertical().max_height(65.).show(ui, |ui| {
            ui.label(&self.info);
        });
        btn(ui, tr!("Применить", "Apply"), true).clicked()
    }
}
enum Event {
    Books(Vec<Work>),
    Rows(Vec<Edition>, bool),
    Image(u64, Option<Cover>),
    End(bool),
}
#[derive(Default)]
pub struct Search {
    pub visible: bool,
    query: String,
    prefer: String,
    books: Vec<Work>,
    work: usize,
    rows: Vec<Edition>,
    kind: Kind,
    lang: String,
    images: Vec<Cover>,
    loaded: std::collections::HashMap<u64, Option<usize>>,
    rx: Option<mpsc::Receiver<Event>>,
    searched: bool,
    failed: bool,
    editor: Option<Editor>,
    local: bool,
    free: bool,
}
impl Search {
    pub fn open(&mut self, title: &str, author: &str, language: &str) {
        *self = Self {
            visible: true,
            query: format!("{title} {author}")
                .trim()
                .chars()
                .take(250)
                .collect(),
            prefer: code(language),
            ..Default::default()
        };
    }
    pub fn edit(&mut self, bytes: &[u8]) {
        *self = Self {
            visible: true,
            local: true,
            editor: Editor::new(bytes.to_vec(), String::new(), false),
            ..Default::default()
        }
    }
    /// Cover search for an ebook: the picture keeps its proportions.
    pub fn open_book(&mut self, title: &str, author: &str, language: &str) {
        self.open(title, author, language);
        self.free = true;
    }
    fn task(
        &mut self,
        ctx: &Context,
        run: impl FnOnce(&Context, &mpsc::Sender<Event>) -> Option<()> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let ok = run(&ctx, &tx).is_some();
            let _ = tx.send(Event::End(ok));
            ctx.request_repaint();
        });
    }
    fn reset(&mut self) {
        self.rx = None;
        self.rows.clear();
        self.images.clear();
        self.loaded.clear();
        self.kind = Kind::All;
        self.lang.clear();
        self.failed = false;
        self.searched = false;
    }
    fn start(&mut self, ctx: &Context) {
        self.reset();
        self.books.clear();
        self.work = 0;
        let query = self.query.trim().to_owned();
        self.task(ctx, move |_, tx| tx.send(Event::Books(works(&query)?)).ok());
    }
    fn load_work(&mut self, ctx: &Context) {
        self.reset();
        let work = self.books[self.work].clone();
        let prefer = self.prefer.clone();
        self.task(ctx, move |_, tx| {
            let data = json(&format!(
                "https://openlibrary.org{}/editions.json?limit=50",
                work.key
            ));
            let entries = data.as_ref().and_then(|v| v["entries"].as_array());
            let rows = editions(&work, entries.map_or(&[], Vec::as_slice), &prefer);
            tx.send(Event::Rows(rows, entries.is_none())).ok()
        })
    }
    fn filtered(&self) -> impl Iterator<Item = &Edition> {
        self.rows.iter().filter(|r| {
            (self.kind == Kind::All || self.kind == r.kind)
                && (self.lang.is_empty() || self.lang == r.lang)
        })
    }
    fn more(&mut self, ctx: &Context) {
        let mut ids = Vec::new();
        for e in self.filtered() {
            if !self.loaded.contains_key(&e.id) && !ids.contains(&e.id) {
                ids.push(e.id)
            }
            if ids.len() == 8 {
                break;
            }
        }
        if ids.is_empty() {
            return;
        }
        self.task(ctx, move |ctx, tx| {
            for id in ids {
                let c = image_bytes(id).and_then(|bytes| Cover::new(bytes, ctx));
                tx.send(Event::Image(id, c)).ok()?;
                ctx.request_repaint()
            }
            Some(())
        })
    }
    fn poll(&mut self, ctx: &Context) {
        let Some(rx) = &self.rx else { return };
        let mut work = false;
        let mut images = false;
        let mut end = false;
        for event in rx.try_iter() {
            match event {
                Event::Books(books) => {
                    self.books = books;
                    work = !self.books.is_empty()
                }
                Event::Rows(rows, failed) => {
                    self.rows = rows;
                    self.failed = failed;
                    images = true
                }
                Event::Image(id, Some(pic)) => {
                    let index = if let Some(i) = self.images.iter().position(|p| p.same(&pic)) {
                        if self.images[i].w * self.images[i].h < pic.w * pic.h {
                            if let Some(editor) = &mut self.editor {
                                if editor.bytes == self.images[i].bytes {
                                    if let Some(im) = decode(&pic.bytes) {
                                        editor.bytes.clone_from(&pic.bytes);
                                        editor.im = im;
                                        editor.preview = None;
                                    }
                                }
                            }
                            self.images[i] = pic
                        }
                        i
                    } else {
                        self.images.push(pic);
                        self.images.len() - 1
                    };
                    self.loaded.insert(id, Some(index));
                }
                Event::Image(id, None) => {
                    self.failed = true;
                    self.loaded.insert(id, None);
                }
                Event::End(ok) => {
                    self.failed |= !ok;
                    self.searched = true;
                    end = true
                }
            }
        }
        if end || work || images {
            self.rx = None
        }
        if work {
            self.load_work(ctx)
        } else if images {
            self.more(ctx)
        }
    }
    fn gallery(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.label(tr!(
            "Open Library получит текст поиска. Обложки могут загружаться из Internet Archive.",
            "Open Library receives your search text. Images may load from Internet Archive."
        ));
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut self.query)
                    .char_limit(250)
                    .desired_width(ui.available_width() - 135.)
                    .margin(Margin::same(9))
                    .hint_text(tr!("Название и автор", "Title and author")),
            );
            if field.changed() {
                self.reset();
                self.books.clear()
            }
            let ready = !self.query.trim().is_empty();
            if ui
                .add_enabled(ready, action(tr!("Найти", "Search"), true))
                .clicked()
                || ready && field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
            {
                self.start(&ctx)
            }
        });
        if self.books.len() > 1 {
            let old = self.work;
            ComboBox::from_id_salt("work")
                .width(ui.available_width())
                .truncate()
                .show_index(ui, &mut self.work, self.books.len(), |i| {
                    &self.books[i].name
                });
            if old != self.work {
                self.load_work(&ctx)
            }
        }
        if !self.rows.is_empty() {
            let old = (self.kind, self.lang.clone());
            ui.horizontal_wrapped(|ui| {
                for k in [Kind::All, Kind::Audio, Kind::Print] {
                    ui.selectable_value(&mut self.kind, k, k.label());
                }
                ComboBox::from_id_salt("book-lang")
                    .selected_text(language_name(&self.lang))
                    .show_ui(ui, |ui| {
                        let mut langs = std::collections::BTreeSet::from([String::new()]);
                        langs.extend(self.rows.iter().map(|e| e.lang.clone()));
                        for c in langs {
                            ui.selectable_value(&mut self.lang, c.clone(), language_name(&c));
                        }
                    });
            });
            if old != (self.kind, self.lang.clone()) {
                self.rx = None;
                self.more(&ctx)
            }
        }
        if self.rx.is_some() {
            ui.spinner();
        }
        if self.failed {
            ui.label(tr!(
                "Не все обложки загрузились. Повторите поиск.",
                "Some covers could not load. Try again."
            ));
        }
        let mut groups: Vec<(usize, Vec<&Edition>)> = Vec::new();
        let mut pending = false;
        for r in self.filtered() {
            match self.loaded.get(&r.id) {
                Some(Some(i)) => {
                    if let Some((_, list)) = groups.iter_mut().find(|(j, _)| i == j) {
                        list.push(r)
                    } else {
                        groups.push((*i, vec![r]))
                    }
                }
                None => pending = true,
                _ => {}
            }
        }
        if self.searched && self.rx.is_none() && !self.failed && groups.is_empty() {
            ui.label(tr!(
                "Нет обложек. Измените фильтры или запрос.",
                "No covers. Change filters or search terms."
            ));
        }
        let mut choice = None;
        let mut more = false;
        // The modal sizes itself from the previous frame: while results load it
        // is short, and a plain ScrollArea would keep only the space left below
        // it. Reserve room for the covers so the dialog grows to show them.
        let height = (ctx.screen_rect().height() - 330.).max(150.);
        let rows = groups.len().div_ceil(4) as f32;
        ScrollArea::vertical()
            .max_height(height)
            .min_scrolled_height(height.min(rows * 290. + 50.))
            .show(ui, |ui| {
                for (n, group) in groups.chunks(4).enumerate() {
                    ui.push_id(n, |ui| {
                        crate::theme::columns(ui, 4, |cols| {
                            for (i, (index, list)) in group.iter().enumerate() {
                                let c = &self.images[*index];
                                let col = &mut cols[i];
                                let (r, response) = col.allocate_exact_size(
                                    vec2(col.available_width(), 166.),
                                    Sense::click(),
                                );
                                col.painter().rect_filled(r, 10., PALE);
                                draw(col.painter(), &c.preview, r.shrink(6.));
                                col.add(
                                    Label::new(RichText::new(&list[0].title).strong()).truncate(),
                                )
                                .on_hover_text(&list[0].title);
                                col.label(&list[0].info);
                                col.small(format!("{} × {}", c.w, c.h));
                                let button = btn(col, tr!("Просмотр", "Preview"), false);
                                if response.on_hover_cursor(CursorIcon::PointingHand).clicked()
                                    || button.clicked()
                                {
                                    choice = Editor::new(
                                        c.bytes.clone(),
                                        list.iter()
                                            .map(|r| format!("{} · {}", r.title, r.info))
                                            .collect::<Vec<_>>()
                                            .join("\n"),
                                        self.free,
                                    )
                                }
                            }
                        })
                    });
                    ui.add_space(10.);
                }
                if pending && self.rx.is_none() {
                    more = btn(ui, tr!("Показать ещё", "Show more"), false).clicked()
                }
            });
        if more {
            self.more(&ctx)
        }
        self.editor = choice;
    }
    pub fn show(&mut self, ctx: &Context) -> Option<Vec<u8>> {
        if !self.visible {
            return None;
        }
        self.poll(ctx);
        let mut selected = None;
        let mut close = false;
        let mut back = false;
        let modal = Modal::new(Id::new("cover-search"))
            .frame(Frame::NONE.fill(WHITE).corner_radius(18).inner_margin(20))
            .show(ctx, |ui| {
                ui.set_width(
                    (ctx.screen_rect().width() - 100.).min(if self.editor.is_some() {
                        575.
                    } else {
                        840.
                    }),
                );
                ui.horizontal(|ui| {
                    let title = if self.editor.is_some() || self.local {
                        tr!("Обложка", "Cover preview")
                    } else {
                        tr!("Поиск обложки", "Find a cover")
                    };
                    ui.label(RichText::new(title).font(serif(26.)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui.button("×").clicked();
                        if self.editor.is_some() && !self.local {
                            back = ui.button(tr!("Назад", "Back")).clicked();
                        }
                    });
                });
                if let Some(editor) = &mut self.editor {
                    if editor.show(ui) {
                        selected = editor.output()
                    }
                } else if self.local {
                    ui.label(tr!(
                        "Не удалось открыть изображение. Максимум 10 Мп.",
                        "Could not open image. Limit 10 MP."
                    ));
                } else {
                    self.gallery(ui)
                }
            });
        if close || selected.is_some() || modal.should_close() {
            *self = Self::default()
        } else if back {
            self.editor = None
        }
        selected
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sorting_and_domains() {
        let records = serde_json::json!([{"covers":[1],"physical_format":"hardcover"},{"covers":[2],"physical_format":"Audio CD"},{"covers":[3],"physical_format":"eAudiobook","languages":[{"key":"/languages/eng"}]},{"covers":[0,"bad"]}]);
        let rows = editions(
            &Work::default(),
            records.as_array().unwrap(),
            &code("en-US"),
        );
        assert_eq!(rows.iter().map(|e| e.id).collect::<Vec<_>>(), [3, 2, 1]);
        assert_eq!(rows[2].kind, Kind::Print);
        for (url, ok) in [
            ("https://ia12.us.archive.org/a", true),
            ("https://notarchive.org/", false),
            ("http://archive.org/", false),
            ("https://archive.org.invalid/", false),
            ("https://archive.org:4433/", false),
        ] {
            assert_eq!(image_host(&url::Url::parse(url).unwrap()), ok)
        }
    }
    #[test]
    fn output_modes() {
        let mut im = image::RgbImage::new(64, 128);
        for (_, y, p) in im.enumerate_pixels_mut() {
            *p = image::Rgb([y as u8, 0, 0]);
        }
        let im = DynamicImage::ImageRgb8(im);
        for (pos, expected) in [(0., 0), (1., 64)] {
            let crop = compose(&im, Mode::Crop, pos, 2000).to_rgb8();
            assert_eq!(crop.dimensions(), (64, 64));
            assert_eq!(crop.get_pixel(0, 0)[0], expected);
        }
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode_image(&im)
            .unwrap();
        let mut ed = Editor::new(jpeg.clone(), String::new(), false).unwrap();
        assert_eq!(decode(&ed.output().unwrap()).unwrap().width(), 128);
        ed.mode = Mode::Original;
        assert_eq!(ed.output().unwrap(), jpeg);
    }
    #[test]
    fn upgrade_open_preview() {
        let ctx = Context::default();
        let make = |w| {
            let mut jpeg = Vec::new();
            image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
                .encode_image(&image::RgbImage::new(w, w * 2))
                .unwrap();
            Cover::new(jpeg, &ctx).unwrap()
        };
        let small = make(64);
        let mut editor = Editor::new(small.bytes.clone(), String::new(), false).unwrap();
        editor.mode = Mode::Crop;
        editor.position = 0.25;
        let (tx, rx) = mpsc::channel();
        let mut search = Search {
            images: vec![small],
            editor: Some(editor),
            rx: Some(rx),
            ..Default::default()
        };
        tx.send(Event::Image(2, Some(make(128)))).unwrap();
        search.poll(&ctx);
        assert_eq!(search.images.len(), 1);
        let editor = search.editor.unwrap();
        assert_eq!(editor.position, 0.25);
        assert_eq!(decode(&editor.output().unwrap()).unwrap().width(), 128);
    }
    #[test]
    #[ignore = "live public catalog"]
    fn live() {
        let w = works("Words of Radiance Brandon Sanderson")
            .unwrap()
            .remove(0);
        let data = json(&format!(
            "https://openlibrary.org{}/editions.json?limit=50",
            w.key
        ))
        .unwrap();
        let rows = editions(&w, data["entries"].as_array().unwrap(), "eng");
        assert_eq!(rows[0].kind, Kind::Audio);
        assert!(rows[0].info.contains("Macmillan Audio"));
        let bytes = image_bytes(rows[0].id).unwrap();
        assert!(Cover::new(bytes, &Context::default()).is_some());
    }
}
