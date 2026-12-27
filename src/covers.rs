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
            || host.ends_with(".archive.org")
            || host.ends_with(".mzstatic.com")
            || host == "cdn.litres.ru")
}
/// An Open Library cover as it was uploaded; "-L" copies end at 500 pixels.
pub(crate) fn image_bytes(id: u64) -> Option<Vec<u8>> {
    picture(&open_library(id, ""))
        .filter(|d| decode(d).is_some())
        .or_else(|| picture(&open_library(id, "-L")))
}
fn open_library(id: u64, size: &str) -> String {
    format!("https://covers.openlibrary.org/b/id/{id}{size}.jpg?default=false")
}
fn picture(address: &str) -> Option<Vec<u8>> {
    let mut url = url::Url::parse(address).ok()?;
    for _ in 0..4 {
        if !image_host(&url) {
            return None;
        }
        let (data, next) = request(url.as_str(), 8 * 1024 * 1024)?;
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
#[derive(Clone, Default)]
struct Edition {
    id: u64,
    // The picture's address outside Open Library.
    url: String,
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
                ..Default::default()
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
fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}
/// Whether a store's result is the book asked for: stores fill the list up
/// with other books of the author.
fn about(query: &str, title: &str, author: &str) -> bool {
    let q = words(query);
    let by = words(author);
    let main = words(title.split(['(', '[', ':']).next().unwrap_or(""));
    let all = words(title);
    !q.is_empty()
        && (q.iter().all(|w| all.contains(w) || by.contains(w))
            || !main.is_empty()
                && main.iter().all(|w| q.contains(w))
                && by.iter().any(|w| q.contains(w)))
}
/// Books of an Apple search answer. The address in it is a thumbnail; the
/// same picture is served at any size up to the original.
fn apple_rows(v: &Value, query: &str, kind: Kind) -> Vec<Edition> {
    let mut rows = vec![];
    for r in v["results"].as_array().into_iter().flatten() {
        let title = [&r["trackName"], &r["collectionName"]]
            .into_iter()
            .map(text)
            .find(|s| !s.is_empty())
            .unwrap_or_default();
        let id = r["trackId"].as_u64().or(r["collectionId"].as_u64());
        let art = r["artworkUrl100"].as_str().and_then(|a| a.rsplit_once('/'));
        let (Some(id), Some((art, _))) = (id, art) else {
            continue;
        };
        if !about(query, &title, &text(&r["artistName"])) {
            continue;
        }
        let year: String = text(&r["releaseDate"]).chars().take(4).collect();
        let what = match kind {
            Kind::Audio => tr!("Аудиокнига", "Audiobook"),
            _ => tr!("Электронная книга", "Ebook"),
        };
        rows.push(Edition {
            id: id | 1 << 63,
            url: format!("{art}/2000x2000bb.jpg"),
            title,
            info: ["Apple Books", &year, what]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
            kind,
            ..Default::default()
        });
    }
    rows.truncate(6);
    rows
}
/// Covers from Apple Books and, for Russian books, LitRes.
fn stores(query: &str, prefer: &str) -> Vec<Edition> {
    let country = match prefer {
        "ger" => "de",
        "fre" => "fr",
        "spa" => "es",
        "ita" => "it",
        "por" => "br",
        "pol" => "pl",
        "jpn" => "jp",
        "dut" => "nl",
        _ => "us",
    };
    let apple = |media: &str, kind: Kind| {
        for c in [country, "us"] {
            let mut url = url::Url::parse("https://itunes.apple.com/search").unwrap();
            url.query_pairs_mut()
                .append_pair("term", query)
                .append_pair("media", media)
                .append_pair("country", c)
                .append_pair("limit", "15");
            let rows = json(url.as_str()).map_or(vec![], |v| apple_rows(&v, query, kind));
            if !rows.is_empty() || country == "us" {
                return rows;
            }
        }
        vec![]
    };
    std::thread::scope(|s| {
        let litres = s.spawn(|| {
            crate::catalog::litres_covers(query, prefer == "rus")
                .into_iter()
                .filter(|f| about(query, &f.meta.title, &f.meta.authors.join(" ")))
                .enumerate()
                .map(|(i, f)| Edition {
                    id: i as u64 | 1 << 62,
                    url: f.cover,
                    title: f.meta.title,
                    info: [
                        tr!("ЛитРес", "LitRes"),
                        f.meta.date.get(..4).unwrap_or(""),
                        tr!("Электронная книга", "Ebook"),
                    ]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · "),
                    kind: Kind::Other,
                    ..Default::default()
                })
                .collect::<Vec<_>>()
        });
        let audio = s.spawn(|| apple("audiobook", Kind::Audio));
        let mut rows = apple("ebook", Kind::Other);
        rows.splice(0..0, litres.join().unwrap_or_default());
        rows.extend(audio.join().unwrap_or_default());
        rows
    })
}
/// Store covers go first, then the wanted language; audiobook covers lead for
/// an audiobook and close the list for an ebook.
fn arrange(rows: &mut [Edition], prefer: &str, ebook: bool) {
    rows.sort_by_key(|r| {
        (
            ebook == (r.kind == Kind::Audio),
            r.url.is_empty(),
            !prefer.is_empty() && r.lang != prefer,
        )
    });
}
use image::{imageops::FilterType, DynamicImage};
/// A cover found for the MCP server, already downloaded.
pub(crate) struct Offer {
    pub title: String,
    pub info: String,
    pub link: String,
    pub size: (u32, u32),
    pub bytes: Vec<u8>,
}
/// Covers from Apple Books, LitRes and Open Library with their real sizes.
///
/// `known` is an address find_metadata gave.
pub(crate) fn offers(query: &str, language: &str, ebook: bool, known: &str) -> Vec<Offer> {
    let prefer = code(language);
    let (mut rows, open) = std::thread::scope(|s| {
        let open = s.spawn(|| works(query).unwrap_or_default());
        (stores(query, &prefer), open.join().unwrap_or_default())
    });
    arrange(&mut rows, &prefer, ebook);
    if !known.is_empty() {
        rows.insert(
            0,
            Edition {
                url: known.into(),
                title: query.into(),
                info: if known.contains("litres") {
                    "LitRes"
                } else {
                    "Audible"
                }
                .into(),
                ..Default::default()
            },
        )
    }
    rows.truncate(9);
    rows.extend(
        open.into_iter()
            .filter(|w| w.cover > 0 && about(query, w.name.split(" · ").next().unwrap_or(""), ""))
            .take(4)
            .map(|w| Edition {
                id: w.cover,
                title: w.name,
                info: "Open Library".into(),
                ..Default::default()
            }),
    );
    let mut out: Vec<Offer> = vec![];
    for batch in rows.chunks(5) {
        let got: Vec<_> = std::thread::scope(|s| {
            let jobs: Vec<_> = batch
                .iter()
                .map(|r| {
                    s.spawn(move || {
                        let bytes = if r.url.is_empty() {
                            image_bytes(r.id)
                        } else {
                            crate::catalog::cover(&r.url)
                        }?;
                        let size = crate::inspect::size(&bytes)?;
                        Some(Offer {
                            title: r.title.clone(),
                            info: r.info.clone(),
                            link: if r.url.is_empty() {
                                open_library(r.id, "")
                            } else {
                                r.url.clone()
                            },
                            size,
                            bytes,
                        })
                    })
                })
                .collect();
            jobs.into_iter()
                .filter_map(|j| j.join().ok().flatten())
                .collect()
        });
        for o in got {
            if o.size.0.min(o.size.1) >= 300 && !out.iter().any(|x| x.bytes == o.bytes) {
                out.push(o)
            }
        }
    }
    out
}
// Digits 0–9, five rows of three pixels each.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];
/// One picture with numbered covers side by side, as a JPEG.
pub(crate) fn sheet(covers: &[(usize, &[u8])]) -> Option<Vec<u8>> {
    const CELL: u32 = 200;
    const DOT: u32 = 5;
    let columns = covers.len().clamp(1, 5) as u32;
    let rows = (covers.len() as u32).div_ceil(columns);
    let mut out =
        image::RgbImage::from_pixel(columns * CELL, rows * CELL, image::Rgb([232, 232, 232]));
    for (i, (number, bytes)) in covers.iter().enumerate() {
        let (left, top) = (i as u32 % columns * CELL, i as u32 / columns * CELL);
        let Ok(im) = image::load_from_memory(bytes) else {
            continue;
        };
        let im = im
            .resize(CELL - 8, CELL - 8, FilterType::Triangle)
            .to_rgb8();
        let at = |a: u32, b: u32| (a + (CELL - b) / 2) as i64;
        image::imageops::overlay(&mut out, &im, at(left, im.width()), at(top, im.height()));
        let digits: Vec<usize> = number
            .to_string()
            .bytes()
            .map(|b| (b - b'0') as usize)
            .collect();
        let wide = digits.len() as u32 * 4 + 1;
        for y in 0..7 * DOT {
            for x in 0..wide * DOT {
                let (cx, cy) = (x / DOT, y / DOT);
                let on = cx > 0 && cy > 0 && cy < 6 && (cx - 1) % 4 < 3 && {
                    let d = digits[((cx - 1) / 4) as usize];
                    DIGITS[d][cy as usize - 1] >> (2 - (cx - 1) % 4) & 1 == 1
                };
                let c = if on { [255; 3] } else { [0; 3] };
                out.put_pixel(left + x, top + y, image::Rgb(c));
            }
        }
    }
    let mut jpeg = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80)
        .encode_image(&out)
        .ok()?;
    Some(jpeg)
}
#[test]
fn numbered_sheet() {
    let png = include_bytes!("../web/icon-192.png");
    let covers: Vec<(usize, &[u8])> = (0..7).map(|i| (i + 5, &png[..])).collect();
    let im = image::load_from_memory(&sheet(&covers).unwrap()).unwrap();
    assert_eq!((im.width(), im.height()), (1000, 400));
    // The label's corner is black.
    assert!(im.to_rgb8().get_pixel(1, 1).0.iter().all(|c| *c < 40));
}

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
        let (r, image) = ui.allocate_exact_size(
            vec2(
                ui.available_width(),
                (ui.ctx().screen_rect().height() - 355.).clamp(120., 480.),
            ),
            Sense::hover(),
        );
        ui.painter().rect_filled(r, 10., PALE);
        draw(ui.painter(), self.preview.as_ref().unwrap(), r.shrink(6.));
        describe(
            ui,
            &image,
            WidgetType::Image,
            tr!("Предпросмотр обложки", "Cover preview"),
        );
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
    Books(Option<Vec<Work>>, Vec<Edition>),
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
    // Covers from the stores; they answer the query, not one work.
    extra: Vec<Edition>,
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
    /// Search results without the network.
    #[cfg(test)]
    pub fn sample(ctx: &Context) -> Self {
        let book = |name: &str| Work {
            name: name.into(),
            ..Default::default()
        };
        Self {
            visible: true,
            books: vec![book("Sample"), book("Other")],
            rows: vec![Edition {
                id: 1,
                title: "Sample".into(),
                info: "2020".into(),
                lang: String::new(),
                kind: Kind::Audio,
                url: Default::default(),
            }],
            images: vec![Cover::new(include_bytes!("../web/icon-192.png").to_vec(), ctx).unwrap()],
            loaded: [(1, Some(0))].into(),
            ..Default::default()
        }
    }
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
        self.extra.clear();
        let query = self.query.trim().to_owned();
        let prefer = self.prefer.clone();
        self.task(ctx, move |_, tx| {
            let (books, extra) = std::thread::scope(|s| {
                let extra = s.spawn(|| stores(&query, &prefer));
                (works(&query), extra.join().unwrap_or_default())
            });
            tx.send(Event::Books(books, extra)).ok()
        });
    }
    fn load_work(&mut self, ctx: &Context) {
        self.reset();
        let work = self.books[self.work].clone();
        let prefer = self.prefer.clone();
        let first = self.work == 0;
        let mut all = self.extra.clone();
        // Another work picked by hand shows only the store covers of its book.
        all.retain(|e| first || about(&work.name, &e.title, &work.name));
        let ebook = self.free;
        self.task(ctx, move |_, tx| {
            let data = json(&format!(
                "https://openlibrary.org{}/editions.json?limit=50",
                work.key
            ));
            let entries = data.as_ref().and_then(|v| v["entries"].as_array());
            let rows = editions(&work, entries.map_or(&[], Vec::as_slice), &prefer);
            all.extend(rows);
            arrange(&mut all, &prefer, ebook);
            tx.send(Event::Rows(all, entries.is_none())).ok()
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
        let mut jobs = Vec::new();
        for e in self.filtered() {
            if !self.loaded.contains_key(&e.id) && !ids.contains(&e.id) {
                ids.push(e.id);
                jobs.push((e.id, e.url.clone()))
            }
            if ids.len() == 8 {
                break;
            }
        }
        if ids.is_empty() {
            return;
        }
        self.task(ctx, move |ctx, tx| {
            let jobs = std::sync::Mutex::new(jobs.into_iter());
            let load = |address: &str| picture(address).and_then(|b| Cover::new(b, ctx));
            std::thread::scope(|s| {
                for _ in 0..4 {
                    let tx = tx.clone();
                    let jobs = &jobs;
                    s.spawn(move || loop {
                        let Some((id, url)) = jobs.lock().unwrap().next() else {
                            return;
                        };
                        let send = |c| {
                            let ok = tx.send(Event::Image(id, c)).is_ok();
                            ctx.request_repaint();
                            ok
                        };
                        if !url.is_empty() {
                            if !send(load(&url)) {
                                return;
                            }
                            continue;
                        }
                        // The small copy comes quickly; the original, often
                        // much larger, takes its place.
                        let small = load(&open_library(id, "-L"));
                        let shown = small.is_some();
                        if shown && !send(small) {
                            return;
                        }
                        let full = load(&open_library(id, ""));
                        if (full.is_some() || !shown) && !send(full) {
                            return;
                        }
                    });
                }
            });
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
                Event::Books(books, extra) => {
                    self.failed = books.is_none();
                    self.books = books.unwrap_or_default();
                    self.extra = extra;
                    work = !self.books.is_empty();
                    if !work && !self.extra.is_empty() {
                        self.rows = self.extra.clone();
                        arrange(&mut self.rows, &self.prefer, self.free);
                        images = true
                    }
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
            "Текст поиска получат Open Library и Apple Books, для русских книг ещё ЛитРес. Обложки могут загружаться из Internet Archive.",
            "Open Library and Apple Books receive your search text, for Russian books also LitRes. Images may load from Internet Archive."
        ));
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut self.query)
                    .char_limit(250)
                    .desired_width(ui.available_width() - 135.)
                    .margin(Margin::same(9))
                    .hint_text(tr!("Название и автор", "Title and author")),
            );
            name(&field, tr!("Название и автор", "Title and author"));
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
            let combo = ComboBox::from_id_salt("work")
                .width(ui.available_width())
                .truncate()
                .show_index(ui, &mut self.work, self.books.len(), |i| {
                    &self.books[i].name
                });
            name_choice(&combo, tr!("Книга", "Book"), &self.books[self.work].name);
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
                let combo = ComboBox::from_id_salt("book-lang")
                    .selected_text(language_name(&self.lang))
                    .show_ui(ui, |ui| {
                        let mut langs = std::collections::BTreeSet::from([String::new()]);
                        langs.extend(self.rows.iter().map(|e| e.lang.clone()));
                        for c in langs {
                            ui.selectable_value(&mut self.lang, c.clone(), language_name(&c));
                        }
                    });
                name_choice(
                    &combo.response,
                    tr!("Язык издания", "Edition language"),
                    language_name(&self.lang),
                );
            });
            if old != (self.kind, self.lang.clone()) {
                self.rx = None;
                self.more(&ctx)
            }
        }
        if self.rx.is_some() {
            name(&ui.spinner(), tr!("Загрузка обложек", "Loading covers"));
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
                                let label = format!(
                                    "{}: {}, {}, {} × {}",
                                    tr!("Просмотр обложки", "Preview cover"),
                                    list[0].title,
                                    list[0].info,
                                    c.w,
                                    c.h
                                );
                                describe(col, &response, WidgetType::Button, &label);
                                col.add(
                                    Label::new(RichText::new(&list[0].title).strong()).truncate(),
                                )
                                .on_hover_text(&list[0].title);
                                col.label(&list[0].info);
                                col.small(format!("{} × {}", c.w, c.h));
                                let button = btn(col, tr!("Просмотр", "Preview"), false);
                                name(&button, &label);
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
                        let button = ui.button("×");
                        name(&button, tr!("Закрыть", "Close"));
                        close = button.clicked();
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
    fn store_covers() {
        let q = "Edgedancer Brandon Sanderson";
        assert!(about(
            q,
            "Edgedancer (Stormlight Archive)",
            "Brandon Sanderson"
        ));
        assert!(about(
            "Tress",
            "Tress of the Emerald Sea",
            "Brandon Sanderson"
        ));
        assert!(!about(q, "The Way of Kings", "Brandon Sanderson"));
        assert!(!about(q, "Edgedancer", "Somebody Else"));
        assert!(about(
            "Чёрный лес Анна Петрова",
            "Черный лес",
            "Анна Петрова"
        ));
        let art = "https://is1-ssl.mzstatic.com/image/thumb/P/v4/a/c.jpg/100x100bb.jpg";
        let v = serde_json::json!({"results": [
            {"trackId": 7, "trackName": "Edgedancer", "artistName": "Brandon Sanderson",
             "artworkUrl100": art, "releaseDate": "2017-10-17T07:00:00Z"},
            {"trackId": 8, "trackName": "Elantris", "artistName": "Brandon Sanderson",
             "artworkUrl100": art},
            {"trackId": 9, "trackName": "Edgedancer", "artistName": "Brandon Sanderson"},
        ]});
        let mut rows = apple_rows(&v, q, Kind::Audio);
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].url,
            "https://is1-ssl.mzstatic.com/image/thumb/P/v4/a/c.jpg/2000x2000bb.jpg"
        );
        assert!(image_host(&url::Url::parse(&rows[0].url).unwrap()));
        assert!(!image_host(
            &url::Url::parse("https://mzstatic.com.evil.com/a").unwrap()
        ));
        // Audiobook covers close the list for an ebook and lead otherwise.
        rows.push(Edition {
            id: 1,
            ..Default::default()
        });
        arrange(&mut rows, "", true);
        assert_eq!(rows[0].id, 1);
        arrange(&mut rows, "", false);
        assert_eq!(rows[1].id, 1);
    }
    #[test]
    #[ignore = "live public catalogs"]
    fn live_sizes() {
        for (q, lang) in [
            ("Edgedancer Brandon Sanderson", "eng"),
            ("Слова сияния Брендон Сандерсон", "rus"),
        ] {
            let rows = stores(q, lang);
            assert!(!rows.is_empty());
            for r in rows {
                let im = picture(&r.url).and_then(|b| decode(&b));
                println!(
                    "{} | {} | {:?}",
                    r.title,
                    r.info,
                    im.map(|i| (i.width(), i.height()))
                );
            }
        }
        let im = decode(&image_bytes(14658530).unwrap()).unwrap();
        println!("Open Library {} x {}", im.width(), im.height());
        assert!(im.height() > 1000);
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
