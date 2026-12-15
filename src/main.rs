#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod language;
mod media;
#[cfg(any(not(target_os = "macos"), test))]
mod picker;
#[cfg(target_os = "macos")]
mod picker_mac;
#[derive(Default)]
struct Drops {
    paths: Vec<PathBuf>,
    deadline: Option<f64>,
}
impl Drops {
    fn poll(&mut self, now: f64, new: Vec<PathBuf>, busy: bool) -> Vec<PathBuf> {
        if !new.is_empty() {
            self.paths.extend(new);
            self.deadline = Some(now + 0.12);
        }
        if !busy && self.deadline.is_some_and(|d| now >= d) {
            self.deadline = None;
            return std::mem::take(&mut self.paths);
        }
        vec![]
    }
}
use eframe::egui::*;
use media::{clock, name, Book, Stop, Track};
use std::{
    path::PathBuf,
    sync::{atomic::Ordering, mpsc},
    thread,
};
const INK: Color32 = Color32::from_rgb(29, 41, 59);
const MUTED: Color32 = Color32::from_rgb(90, 106, 124);
const BG: Color32 = Color32::from_rgb(244, 246, 249);
const LINE: Color32 = Color32::from_rgb(219, 225, 232);
const TEAL: Color32 = Color32::from_rgb(0, 110, 99);
const GOLD: Color32 = Color32::from_rgb(255, 190, 109);
const WHITE: Color32 = Color32::WHITE;
enum Event {
    Progress(String, f32),
    Loaded(Vec<Track>, Vec<u8>, Vec<String>),
    Art(Vec<u8>),
    Done(PathBuf),
    Error(String),
}
#[derive(Default)]
struct App {
    book: Book,
    cover: Option<TextureHandle>,
    rx: Option<mpsc::Receiver<Event>>,
    stop: Stop,
    progress: f32,
    msg: String,
    error: bool,
    done: Option<PathBuf>,
    confirm: bool,
    skipped: Vec<String>,
    multiple_albums: bool,
    closing: bool,
    drops: Drops,
    converting: bool,
    #[cfg(not(target_os = "macos"))]
    picker: Option<picker::Picker>,
}
fn btn(ui: &mut Ui, s: &str, primary: bool) -> Response {
    ui.add(
        Button::new(
            RichText::new(s)
                .size(14.)
                .color(if primary { WHITE } else { INK }),
        )
        .min_size(vec2(if primary { 154. } else { 88. }, 34.))
        .corner_radius(8)
        .fill(if primary { TEAL } else { WHITE })
        .stroke(Stroke::new(1., if primary { TEAL } else { LINE })),
    )
}
fn label(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(13.).color(MUTED));
}
fn bars(p: &Painter, center: Pos2, scale: f32, color: Color32) {
    for (i, h) in [8., 17., 29., 14., 22., 39., 24., 11., 20., 12., 6.]
        .iter()
        .enumerate()
    {
        let x = center.x + (i as f32 - 5.) * 9. * scale;
        p.rect_filled(
            Rect::from_center_size(pos2(x, center.y), vec2(5., h * 2.) * scale),
            3.,
            color,
        );
    }
}
fn field(ui: &mut Ui, title: &str, value: &mut String, hint: &str) {
    label(ui, title);
    Frame::NONE
        .fill(BG)
        .stroke(Stroke::new(1., LINE))
        .corner_radius(7)
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(value)
                    .frame(false)
                    .desired_width(f32::INFINITY)
                    .hint_text(hint)
                    .margin(Margin::symmetric(9, 7))
                    .font(FontId::proportional(15.)),
            );
        });
    ui.add_space(6.);
}
impl App {
    fn review_message(&self) -> String {
        crate::trf!(
            "{}Проверьте состав книги. {}",
            "{}Review the book contents. {}",
            if self.multiple_albums {
                crate::tr!("Разные альбомы. ", "Multiple albums. ")
            } else {
                ""
            },
            if self.skipped.is_empty() {
                String::new()
            } else {
                crate::trf!(
                    "Пропущено файлов: {} ({})",
                    "Skipped {} file(s) ({})",
                    self.skipped.len(),
                    self.skipped
                        .iter()
                        .take(2)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        )
    }
    fn task(
        &mut self,
        ctx: &Context,
        f: impl FnOnce(Stop, &dyn Fn(String, f32)) -> media::Result<Event> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.stop = Stop::default();
        let stop = self.stop.clone();
        self.progress = 0.;
        self.error = false;
        self.msg = crate::tr!("Подготовка…", "Preparing…").into();
        self.done = None;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let report = |s, p| {
                let _ = tx.send(Event::Progress(s, p));
                ctx.request_repaint();
            };
            let e = f(stop, &report).unwrap_or_else(Event::Error);
            let _ = tx.send(e);
            ctx.request_repaint();
        });
    }
    fn import(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.task(ctx, move |stop, report| {
            if paths.len() == 1 && is_picture(&paths[0]) {
                return media::art(&paths[0], 0, &stop).map(Event::Art);
            }
            let (t, a, s) = media::scan(paths, &stop, report)?;
            Ok(Event::Loaded(t, a, s))
        });
    }
    fn poll(&mut self, ctx: &Context) {
        while let Some(rx) = &self.rx {
            let e = match rx.try_recv() {
                Ok(e) => e,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    Event::Error(crate::tr!("Обработка прервана", "Processing interrupted").into())
                }
            };
            match e {
                Event::Progress(s, p) => {
                    self.msg = s;
                    self.progress = p;
                    continue;
                }
                Event::Error(s) => {
                    self.error = true;
                    self.msg = s
                }
                Event::Done(p) => {
                    self.msg = crate::tr!("Готово • M4B проверен", "Done • M4B verified").into();
                    self.done = Some(p)
                }
                Event::Art(pic) => {
                    self.book.cover = pic;
                    self.cover = None;
                    self.msg.clear()
                }
                Event::Loaded(t, pic, skip) => {
                    self.cover = None;
                    self.book.add(t, pic);
                    self.msg.clear();
                    let albums = self
                        .book
                        .tracks
                        .iter()
                        .map(|t| &t.album)
                        .filter(|s| !s.is_empty())
                        .collect::<std::collections::HashSet<_>>();
                    self.confirm = albums.len() > 1 || !skip.is_empty();
                    if self.confirm {
                        self.skipped = skip;
                        self.multiple_albums = albums.len() > 1;
                        self.msg = self.review_message();
                    }
                }
            }
            self.converting = false;
            self.rx = None;
        }
        if self.cover.is_none() && !self.book.cover.is_empty() {
            if let Ok(im) = image::load_from_memory(&self.book.cover) {
                let im = im.thumbnail(480, 480).to_rgba8();
                self.cover = Some(ctx.load_texture(
                    "cover",
                    ColorImage::from_rgba_unmultiplied(
                        [im.width() as usize, im.height() as usize],
                        im.as_raw(),
                    ),
                    TextureOptions::LINEAR,
                ))
            }
        }
    }
    fn choose(&mut self, ctx: &Context) {
        #[cfg(target_os = "macos")]
        self.import(ctx, picker_mac::choose());
        #[cfg(not(target_os = "macos"))]
        {
            self.picker = Some(picker::Picker::new(
                self.book.tracks.last().map(|t| t.path.as_path()),
            ));
            ctx.request_repaint()
        }
    }
    fn sidebar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let (r, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 159.), Sense::click());
        let p = ui.painter();
        p.rect_filled(r, 12., INK);
        if let Some(tex) = &self.cover {
            let size = tex.size_vec2();
            let ratio = (r.width() / size.x).min(r.height() / size.y);
            p.image(
                tex.id(),
                Rect::from_center_size(r.center(), size * ratio),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                WHITE,
            );
        } else {
            bars(p, r.center() - vec2(0., 12.), 0.85, GOLD);
            p.text(
                r.center() + vec2(0., 44.),
                Align2::CENTER_CENTER,
                crate::tr!("Добавить обложку", "Add cover"),
                FontId::proportional(14.),
                WHITE,
            );
        }
        if response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(crate::tr!("Выбрать JPEG или PNG", "Choose a JPEG or PNG"))
            .clicked()
        {
            if let Some(p) = rfd::FileDialog::new()
                .add_filter(crate::tr!("Обложка", "Cover"), &["jpg", "jpeg", "png"])
                .pick_file()
            {
                self.import(&ctx, vec![p])
            }
        }
        if self.cover.is_some()
            && ui
                .small_button(crate::tr!("Убрать обложку", "Remove cover"))
                .clicked()
        {
            self.cover = None;
            self.book.cover.clear()
        }
        ui.add_space(10.);
        field(
            ui,
            crate::tr!("Название", "Title"),
            &mut self.book.title,
            crate::tr!("Название книги", "Book title"),
        );
        field(
            ui,
            crate::tr!("Автор", "Author"),
            &mut self.book.author,
            crate::tr!("Имя автора", "Author name"),
        );
        field(
            ui,
            crate::tr!("Чтец", "Narrator"),
            &mut self.book.narrator,
            crate::tr!("Имя чтеца", "Narrator name"),
        );
    }
    fn tracks(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let empty = self.book.tracks.is_empty();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if empty {
                    crate::tr!("Части книги", "Book parts").into()
                } else {
                    crate::trf!("Части • {}", "Parts • {}", self.book.tracks.len())
                })
                .size(18.)
                .strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if btn(ui, crate::tr!("Добавить…", "Add…"), false)
                    .on_hover_text(crate::tr!(
                        "Выбрать папку или несколько файлов",
                        "Choose a folder or multiple files"
                    ))
                    .clicked()
                {
                    self.choose(&ctx)
                }
            });
        });
        ui.add_space(10.);
        if empty {
            let (r, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click());
            let p = ui.painter();
            let c = r.center();
            p.rect_filled(
                r,
                14.,
                if resp.hovered() {
                    Color32::from_rgb(229, 244, 241)
                } else {
                    BG
                },
            );
            p.rect_stroke(r, 14., Stroke::new(1., LINE), StrokeKind::Inside);
            p.circle_filled(c - vec2(0., 47.), 26., TEAL);
            p.line_segment(
                [c - vec2(11., 47.), c - vec2(-11., 47.)],
                Stroke::new(2.5, WHITE),
            );
            p.line_segment(
                [c - vec2(0., 58.), c - vec2(0., 36.)],
                Stroke::new(2.5, WHITE),
            );
            p.text(
                c + vec2(0., 10.),
                Align2::CENTER_CENTER,
                crate::tr!("Перетащите файлы или папку", "Drop files or a folder here"),
                FontId::proportional(18.),
                INK,
            );
            p.text(
                c + vec2(0., 39.),
                Align2::CENTER_CENTER,
                crate::tr!(
                    "Все части станут одной аудиокнигой",
                    "All parts will become one audiobook"
                ),
                FontId::proportional(14.),
                MUTED,
            );
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.choose(&ctx)
            }
            return;
        }
        let count = self.book.tracks.len();
        let mut change = None;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, t) in self.book.tracks.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{:02}", i + 1))
                                .monospace()
                                .color(TEAL),
                        );
                        let w = ui.available_width() - 159.;
                        ui.allocate_ui_with_layout(
                            vec2(w, 46.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.add(
                                    Label::new(RichText::new(name(&t.path)).size(15.)).truncate(),
                                )
                                .on_hover_text(t.path.display().to_string());
                                label(
                                    ui,
                                    &crate::trf!(
                                        "{}  •  {}  •  глав {}",
                                        "{}  •  {}  •  Chapters {}",
                                        t.codec.to_uppercase(),
                                        clock(t.seconds),
                                        t.chapters.len().max(1)
                                    ),
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            for (symbol, act, enabled, tip) in [
                                (
                                    "×",
                                    0,
                                    true,
                                    crate::tr!("Убрать из списка", "Remove from list"),
                                ),
                                ("↓", 1, i + 1 < count, crate::tr!("Ниже", "Move down")),
                                ("↑", -1, i > 0, crate::tr!("Выше", "Move up")),
                            ] {
                                let response = ui
                                    .add_enabled(
                                        enabled,
                                        Button::new(if act == 0 { symbol } else { "" })
                                            .fill(BG)
                                            .min_size(vec2(28., 28.)),
                                    )
                                    .on_hover_text(tip);
                                if act != 0 {
                                    let c = response.rect.center();
                                    let dy = act as f32;
                                    let stroke = Stroke::new(1.7, if enabled { INK } else { LINE });
                                    ui.painter().line_segment(
                                        [c - vec2(4., 2. * dy), c + vec2(0., 2. * dy)],
                                        stroke,
                                    );
                                    ui.painter().line_segment(
                                        [c + vec2(4., -2. * dy), c + vec2(0., 2. * dy)],
                                        stroke,
                                    );
                                }
                                if response.clicked() {
                                    change = Some((i, act))
                                }
                            }
                        });
                    });
                    ui.separator();
                }
            });
        if let Some((i, d)) = change {
            if d == 0 {
                self.book.tracks.remove(i);
            } else {
                self.book.tracks.swap(i, (i as i32 + d) as usize)
            }
            self.done = None;
            if self.book.tracks.is_empty() {
                *self = Self::default()
            }
        }
    }
    fn save(&mut self, ctx: &Context) {
        let file = format!("{}.m4b", media::safe(&self.book.title));
        if let Some(mut p) = rfd::FileDialog::new()
            .set_title(crate::tr!("Сохранить аудиокнигу", "Save audiobook"))
            .set_file_name(file)
            .add_filter("M4B", &["m4b"])
            .save_file()
        {
            p.set_extension("m4b");
            self.converting = true;
            let b = self.book.clone();
            self.task(ctx, move |s, f| {
                media::convert(&b, &p, &s, f)?;
                Ok(Event::Done(p))
            })
        }
    }
    fn bottom(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.rx.is_some() {
            ui.horizontal(|ui| {
                if btn(ui, crate::tr!("Отменить", "Cancel"), false).clicked() {
                    self.drops = Drops::default();
                    self.stop.store(true, Ordering::Relaxed)
                }
                ui.add(Label::new(&self.msg).truncate());
            });
            ui.add(
                ProgressBar::new(self.progress)
                    .fill(TEAL)
                    .desired_height(6.),
            );
            return;
        }
        if !self.msg.is_empty() {
            ui.horizontal(|ui| {
                if self.confirm
                    && btn(ui, crate::tr!("Состав верный", "Confirm list"), false).clicked()
                {
                    self.confirm = false;
                    self.msg.clear()
                }
                ui.add(
                    Label::new(RichText::new(&self.msg).color(if self.error {
                        Color32::from_rgb(163, 55, 39)
                    } else {
                        TEAL
                    }))
                    .truncate(),
                )
                .on_hover_text(&self.msg);
            });
        }
        ui.horizontal(|ui| {
            if let Some(p) = &self.done {
                if btn(ui, crate::tr!("Показать файл", "Show file"), false)
                    .on_hover_text(p.display().to_string())
                    .clicked()
                {
                    #[cfg(target_os = "macos")]
                    let _ = std::process::Command::new("/usr/bin/open")
                        .arg("-R")
                        .arg(p)
                        .spawn();
                    #[cfg(windows)]
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(p.parent().unwrap())
                        .spawn();
                }
            } else {
                let mode = if self.book.tracks.is_empty() {
                    crate::tr!(
                        "Определение формата автоматически",
                        "Automatic format detection"
                    )
                    .into()
                } else {
                    format!(
                        "{}  •  {}",
                        clock(self.book.seconds()),
                        if self.book.copy_audio() {
                            crate::tr!("AAC без перекодирования", "AAC without re-encoding")
                        } else {
                            crate::tr!("AAC высокого качества", "High-quality AAC")
                        }
                    )
                };
                label(ui, &mode);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(
                    !self.book.tracks.is_empty()
                        && !self.book.title.trim().is_empty()
                        && !self.confirm,
                    |ui| {
                        if btn(ui, crate::tr!("Создать M4B…", "Create M4B…"), true).clicked()
                        {
                            self.save(&ctx)
                        }
                    },
                );
            });
        });
    }
}
fn is_picture(path: &std::path::Path) -> bool {
    matches!(
        path.extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "jpg" | "jpeg" | "png"
    )
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.poll(ctx);
        if self.rx.is_some() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.stop.store(true, Ordering::Relaxed);
            self.closing = true
        }
        if self.closing && self.rx.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::Close)
        }
        #[cfg(not(target_os = "macos"))]
        if let Some(picker) = &mut self.picker {
            if let Some(paths) = picker.show(ctx) {
                self.picker = None;
                self.import(ctx, paths)
            }
        }
        if !self.closing && !self.converting {
            let (now, paths) = ctx.input(|i| {
                (
                    i.time,
                    i.raw
                        .dropped_files
                        .iter()
                        .filter_map(|f| f.path.clone())
                        .collect(),
                )
            });
            let ready = self.drops.poll(now, paths, self.rx.is_some());
            if let Some(d) = self.drops.deadline {
                if d > now {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(d - now))
                }
            }
            self.import(ctx, ready);
        }
        let busy = self.rx.is_some();
        TopBottomPanel::top("head")
            .exact_height(60.)
            .frame(
                Frame::NONE
                    .fill(WHITE)
                    .inner_margin(Margin::symmetric(22, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(36., 36.), Sense::hover());
                    ui.painter().rect_filled(r, 9., TEAL);
                    bars(ui.painter(), r.center(), 0.28, WHITE);
                    ui.label(RichText::new("BookSplice").size(22.).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                !busy,
                                Button::new(crate::tr!("Новая книга", "New book")).frame(false),
                            )
                            .clicked()
                        {
                            *self = Self::default()
                        }
                        use language::Language;
                        let before = language::current();
                        let mut value = before;
                        let system = crate::tr!("Системный", "System");
                        let choice = match before {
                            Language::System => system,
                            Language::English => "English",
                            Language::Russian => "Русский",
                        };
                        ui.add_enabled_ui(!busy, |ui| {
                            ComboBox::from_id_salt("ui-language")
                                .width(125.)
                                .selected_text(choice)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut value, Language::System, system);
                                    ui.selectable_value(&mut value, Language::English, "English");
                                    ui.selectable_value(&mut value, Language::Russian, "Русский");
                                });
                            ui.label(crate::tr!("Язык", "Language"));
                        });
                        if value != before {
                            if language::select(value).is_err() {
                                self.error = true;
                                self.msg = crate::tr!(
                                    "Не удалось сохранить язык",
                                    "Could not save language preference"
                                )
                                .into()
                            } else if self.done.is_some() {
                                self.msg =
                                    crate::tr!("Готово • M4B проверен", "Done • M4B verified")
                                        .into()
                            } else if self.confirm {
                                self.msg = self.review_message()
                            }
                            #[cfg(target_os = "macos")]
                            picker_mac::refresh_menu();
                            ctx.request_repaint();
                        }
                    });
                });
            });
        TopBottomPanel::bottom("bottom")
            .exact_height(if busy {
                82.
            } else if self.confirm {
                104.
            } else if self.msg.is_empty() {
                60.
            } else {
                86.
            })
            .frame(
                Frame::NONE
                    .fill(WHITE)
                    .inner_margin(Margin::symmetric(22, 13)),
            )
            .show(ctx, |ui| self.bottom(ui));
        CentralPanel::default()
            .frame(Frame::NONE.fill(BG).inner_margin(16))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.x = 14.;
                ui.horizontal_top(|ui| {
                    for left in [true, false] {
                        let w = if left { 238. } else { ui.available_width() };
                        let h = ui.available_height();
                        ui.allocate_ui_with_layout(
                            vec2(w, h),
                            Layout::top_down(Align::Min),
                            |ui| {
                                Frame::NONE
                                    .fill(WHITE)
                                    .corner_radius(14)
                                    .inner_margin(16)
                                    .show(ui, |ui| {
                                        ui.set_min_size(vec2(w - 32., h - 32.));
                                        ui.spacing_mut().item_spacing = vec2(7., 5.);
                                        if busy {
                                            ui.disable()
                                        }
                                        if left {
                                            self.sidebar(ui)
                                        } else {
                                            self.tracks(ui)
                                        }
                                    });
                            },
                        );
                    }
                });
            });
    }
}
fn main() -> eframe::Result {
    language::init();
    let mut viewport = ViewportBuilder::default()
        .with_inner_size([850., 686.])
        .with_min_inner_size([770., 672.]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../icon.png")) {
        viewport = viewport.with_icon(icon)
    }
    eframe::run_native(
        "BookSplice",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(|cc| {
            let mut v = Visuals::light();
            v.override_text_color = Some(INK);
            v.extreme_bg_color = BG;
            v.selection.bg_fill = TEAL;
            v.selection.stroke.color = WHITE;
            v.widgets.inactive.bg_fill = BG;
            v.widgets.inactive.bg_stroke = Stroke::new(1., LINE);
            v.widgets.hovered.bg_stroke = Stroke::new(1., TEAL);
            cc.egui_ctx.set_visuals(v);
            cc.egui_ctx.style_mut(|s| {
                s.spacing.button_padding = vec2(12., 6.);
                s.spacing.item_spacing = vec2(9., 6.);
            });
            Ok(Box::new(App::default()))
        }),
    )
}

#[test]
fn keeps_drop_events_across_frames() {
    let mut d = Drops::default();
    assert!(d.poll(1., vec!["01".into()], false).is_empty());
    assert!(d.poll(1.08, vec!["02".into()], false).is_empty());
    assert!(d.poll(1.4, vec![], true).is_empty());
    assert_eq!(
        d.poll(1.5, vec![], false),
        vec![PathBuf::from("01"), PathBuf::from("02")]
    );
    assert!(d.poll(1.6, vec![], false).is_empty());
}
