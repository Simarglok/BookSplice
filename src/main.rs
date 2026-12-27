#![recursion_limit = "256"]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#[cfg(test)]
mod a11y;
mod batch;
mod catalog;
mod check;
mod comic;
mod covers;
mod desktop;
mod dialog;
mod ebook;
mod epub;
mod exchange;
mod fb2;
mod fb3;
mod headings;
mod html;
mod inspect;
mod install;
mod jxr;
mod kfx;
mod language;
mod listen;
mod litres;
mod mcp;
mod media;
mod mobi;
mod office;
mod pack;
#[cfg(any(not(target_os = "macos"), test))]
mod picker;
#[cfg(target_os = "macos")]
mod picker_mac;
mod prompt;
mod rtf;
#[cfg(test)]
mod shot;
mod sources;
mod update;
mod webpage;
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
mod theme;
mod trash;
mod txt;
use theme::*;
enum Event {
    Progress(String, f32),
    Loaded(Vec<Track>, Vec<u8>, Vec<String>),
    Art(Vec<u8>),
    Done(PathBuf),
    Error(String),
}
/// What an open file dialog was asked for.
enum Want {
    Parts,
    Save(Box<Book>),
}
#[derive(Default)]
struct App {
    // Card contents drawn past their card, for the layout test.
    #[cfg(test)]
    spill: Vec<(&'static str, Rect, Rect)>,
    dialog: Option<dialog::Dialog<Want, Vec<PathBuf>>>,
    logo: Option<TextureHandle>,
    art: Option<TextureHandle>,
    exchange: exchange::Exchange,
    book: Book,
    cover: Option<TextureHandle>,
    covers: covers::Search,
    rx: Option<mpsc::Receiver<Event>>,
    stop: Stop,
    progress: f32,
    msg: String,
    error: bool,
    done: Option<PathBuf>,
    confirm: bool,
    // "New book" waits for confirmation when there is work to lose.
    reset_ask: bool,
    skipped: Vec<String>,
    multiple_albums: bool,
    closing: bool,
    drops: Drops,
    converting: bool,
    #[cfg(not(target_os = "macos"))]
    picker: Option<picker::Picker>,
    updater: Option<update::Updater>,
    update_open: bool,
    // The Ebooks tab is shown instead of the audiobook editor.
    ebooks: bool,
    books: ebook::Editor,
    book_covers: covers::Search,
}
impl App {
    fn has_work(&self) -> bool {
        !self.book.tracks.is_empty()
            || !self.book.cover.is_empty()
            || [&self.book.title, &self.book.author, &self.book.narrator]
                .iter()
                .any(|s| !s.trim().is_empty())
    }
    fn reset(&mut self) {
        *self = Self {
            logo: self.logo.take(),
            art: self.art.take(),
            updater: self.updater.take(),
            ebooks: self.ebooks,
            books: std::mem::take(&mut self.books),
            ..Default::default()
        }
    }
    // A newer release: what it is, and install or open its page.
    fn update_dialog(&mut self, ctx: &Context, busy: bool) {
        let Some(updater) = self.updater.clone() else {
            return;
        };
        let state = updater.state();
        if state == update::State::Restart {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if !self.update_open {
            return;
        }
        let release = match &state {
            update::State::Available(r)
            | update::State::Installing(r)
            | update::State::Failed(r, _) => r.clone(),
            _ => {
                self.update_open = false;
                return;
            }
        };
        let installing = matches!(state, update::State::Installing(_));
        let (mut install, mut page, mut later) = (false, false, false);
        let modal = Modal::new(Id::new("update"))
            .frame(Frame::NONE.fill(WHITE).corner_radius(18).inner_margin(20))
            .show(ctx, |ui| {
                ui.set_width(440.);
                ui.label(
                    RichText::new(crate::trf!(
                        "Доступна BookSplice {}",
                        "BookSplice {} is available",
                        update::label(&release.version)
                    ))
                    .font(serif(24.)),
                );
                ui.add_space(6.);
                ui.label(crate::trf!(
                    "Установлена версия {}. Обновление скачивается с GitHub, проверяется по контрольной сумме релиза, затем BookSplice перезапустится. Книги и настройки не затрагиваются.",
                    "You have {}. The update is downloaded from GitHub, checked against the release checksum, then BookSplice restarts. Books and settings are not touched.",
                    update::label(update::CURRENT)
                ));
                if let update::State::Failed(_, e) = &state {
                    ui.add_space(8.);
                    ui.colored_label(Color32::from_rgb(175, 32, 40), e);
                }
                if busy {
                    ui.add_space(8.);
                    ui.label(crate::tr!(
                        "Дождитесь окончания сборки M4B, чтобы обновиться.",
                        "Wait for the M4B build to finish before updating."
                    ));
                }
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    if installing {
                        ui.spinner();
                        ui.label(crate::tr!(
                            "Скачиваем и проверяем…",
                            "Downloading and checking…"
                        ));
                    } else if update::installable() {
                        install = ui
                            .add_enabled(
                                !busy,
                                action(crate::tr!("Обновить и перезапустить", "Update and restart"), true),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked();
                    }
                    page = btn(ui, crate::tr!("Что нового", "What's new"), false).clicked();
                    if !installing {
                        later = btn(ui, crate::tr!("Позже", "Later"), false).clicked();
                    }
                });
            });
        if install {
            updater.install(release.clone(), ctx.clone());
        }
        if page {
            update::open(&release.page);
        }
        if later || (!installing && modal.should_close()) {
            self.update_open = false
        }
    }
    // Same question as the web app before clearing a book.
    fn reset_dialog(&mut self, ctx: &Context) {
        if !self.reset_ask {
            return;
        }
        let (mut yes, mut no) = (false, false);
        let modal = Modal::new(Id::new("new-book"))
            .frame(Frame::NONE.fill(WHITE).corner_radius(18).inner_margin(20))
            .show(ctx, |ui| {
                ui.set_width(420.);
                ui.label(RichText::new(crate::tr!("Начать новую книгу?", "Start a new book?")).font(serif(24.)));
                ui.add_space(6.);
                ui.label(if self.done.is_some() {
                    crate::tr!(
                        "Части, обложка, метаданные и названия глав будут сброшены. Сохранённый M4B останется на диске.",
                        "Parts, cover, metadata and chapter titles will be cleared. The saved M4B stays on disk."
                    )
                } else {
                    crate::tr!(
                        "Части, обложка, метаданные и названия глав будут сброшены. M4B ещё не создан.",
                        "Parts, cover, metadata and chapter titles will be cleared. No M4B has been created yet."
                    )
                });
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    yes = btn(ui, crate::tr!("Сбросить", "Clear"), true).clicked();
                    no = btn(ui, crate::tr!("Отмена", "Cancel"), false).clicked();
                });
            });
        if yes {
            self.reset()
        } else if no || modal.should_close() {
            self.reset_ask = false
        }
    }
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
    /// Files chosen in the Audiobooks tab. Books alone go to the Ebooks tab;
    /// next to audio they are left out.
    fn chosen(&mut self, ctx: &Context, mut paths: Vec<PathBuf>) {
        if paths.iter().any(|p| !is_epub(p)) {
            paths.retain(|p| !is_epub(p))
        }
        self.route(ctx, paths)
    }
    /// Opens each file in the tab it belongs to.
    fn route(&mut self, ctx: &Context, mut ready: Vec<PathBuf>) {
        // Several books, or a folder dropped on the Ebooks tab, are
        // converted to EPUB together.
        let books = ready
            .iter()
            .filter(|p| crate::batch::format_of(p).is_some())
            .count();
        let shelves: Vec<PathBuf> = ready
            .iter()
            .filter(|p| {
                self.ebooks
                    && p.is_dir()
                    && !crate::batch::collect(std::slice::from_ref(*p)).0.is_empty()
            })
            .cloned()
            .collect();
        if books >= 2 || !shelves.is_empty() {
            let mut take = shelves;
            take.extend(
                ready
                    .iter()
                    .filter(|p| crate::batch::format_of(p).is_some())
                    .cloned(),
            );
            ready.retain(|p| !take.contains(p) && !is_epub(p));
            self.ebooks = true;
            self.books.request_batch(take);
        }
        // An EPUB opens in the Ebooks tab; everything else is audio.
        if let Some(i) = ready.iter().position(|p| is_epub(p)) {
            let path = ready.swap_remove(i);
            ready.retain(|p| !is_epub(p));
            self.ebooks = true;
            self.books.request_open(path);
        } else if !ready.is_empty() {
            self.ebooks = false;
        }
        self.import(ctx, ready)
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
                    self.exchange = Default::default();
                    self.book.renames.clear();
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
        self.ask(ctx, Want::Parts, picker_mac::choose);
        #[cfg(not(target_os = "macos"))]
        {
            self.picker = Some(picker::Picker::new(
                self.book.tracks.last().map(|t| t.path.as_path()),
            ));
            ctx.request_repaint()
        }
    }

    fn folder(&mut self, ctx: &Context) {
        self.ask(ctx, Want::Parts, || {
            rfd::FileDialog::new().pick_folder().into_iter().collect()
        })
    }
    fn ask(&mut self, ctx: &Context, want: Want, run: impl FnOnce() -> Vec<PathBuf> + 'static) {
        if self.dialog.is_none() {
            self.dialog = Some(dialog::open(ctx, want, run))
        }
    }
    fn answer(&mut self, ctx: &Context) {
        match dialog::take(&mut self.dialog) {
            Some((Want::Parts, paths)) => self.chosen(ctx, paths),
            Some((Want::Save(b), paths)) => {
                if let Some(p) = paths.into_iter().next() {
                    self.save_to(ctx, *b, p)
                }
            }
            None => {}
        }
    }
    fn sidebar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let h = (ui.available_height()
            - 230.
            - if self.book.tracks.is_empty() { 0. } else { 52. }
            - 62.)
            .clamp(60., 215.);
        // The box takes the cover's proportions; square until one is set.
        let ratio = self.cover.as_ref().map_or(1., |t| {
            let [w, th] = t.size();
            (w as f32 / th.max(1) as f32).clamp(0.5, 2.)
        });
        let full = ui.available_width();
        let w = (h * ratio).min(full);
        let (row, _) = ui.allocate_exact_size(vec2(full, w / ratio), Sense::hover());
        let r = Rect::from_center_size(row.center(), vec2(w, w / ratio));
        let response = ui.interact(r, ui.id().with("cover"), Sense::click());
        describe(
            ui,
            &response,
            WidgetType::Button,
            if self.cover.is_some() {
                crate::tr!("Заменить обложку", "Replace cover")
            } else {
                crate::tr!("Добавить обложку", "Add cover")
            },
        );
        let p = ui.painter();
        p.rect_filled(r, 12., if self.cover.is_some() { INK } else { PALE });
        if let Some(tex) = &self.cover {
            draw(p, tex, r)
        } else {
            picture(p, r.center() - vec2(0., 14.));
            p.text(
                r.center() + vec2(0., 19.),
                Align2::CENTER_CENTER,
                crate::tr!("Добавить обложку", "Add cover"),
                bold(14.),
                TEAL,
            );
        }
        if response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(crate::tr!("Выбрать JPEG или PNG", "Choose a JPEG or PNG"))
            .clicked()
        {
            let d = rfd::FileDialog::new()
                .add_filter(crate::tr!("Обложка", "Cover"), &["jpg", "jpeg", "png"]);
            self.ask(&ctx, Want::Parts, || d.pick_file().into_iter().collect())
        }
        chips(ui, |ui| {
            if ui
                .button(crate::tr!("Найти обложку", "Find cover"))
                .clicked()
            {
                let language = self
                    .book
                    .tracks
                    .iter()
                    .find(|t| !t.language.is_empty())
                    .map_or("", |t| t.language.as_str());
                self.covers
                    .open(&self.book.title, &self.book.author, language);
            }
            if self.cover.is_some() && ui.button(crate::tr!("Правка", "Edit")).clicked() {
                self.covers.edit(&self.book.cover);
            }
            if self.cover.is_some() && ui.button(crate::tr!("Убрать", "Remove")).clicked() {
                self.cover = None;
                self.book.cover.clear();
                self.done = None;
            }
        });
        ui.add_space(10.);
        // Scrolls when a low window or a taller font leaves too little room.
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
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

                if !self.book.tracks.is_empty()
                    && ui
                        .add_sized(
                            [ui.available_width(), 44.],
                            action(crate::tr!("Найти метаданные", "Find metadata"), false).wrap(),
                        )
                        .clicked()
                {
                    self.exchange.open(&self.book)
                }
            });
    }
    fn tracks(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let empty = self.book.tracks.is_empty();
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::tr!("Части книги", "Book parts")).font(bold(19.)));
            Frame::NONE
                .fill(PALE)
                .corner_radius(12)
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(self.book.tracks.len().to_string())
                            .color(TEAL)
                            .font(bold(13.)),
                    );
                });
            if !empty {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if btn(ui, crate::tr!("Папка", "Folder"), false).clicked() {
                        self.folder(&ctx)
                    }
                    if btn(ui, crate::tr!("+ Добавить", "+ Add"), false).clicked() {
                        self.choose(&ctx)
                    }
                });
            }
        });
        ui.add_space(8.);
        if empty {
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
            let y = c.y + 38.;
            draw(
                p,
                self.art.as_ref().unwrap(),
                Rect::from_center_size(
                    pos2(c.x, y - 83.),
                    vec2(215., (r.height() - 175.).clamp(64., 126.)),
                ),
            );
            let drop = crate::tr!("Перетащите файлы или папку", "Drop files or a folder here");
            let rect = p.text(
                pos2(c.x, y),
                Align2::CENTER_CENTER,
                drop,
                serif((r.width() / 16.).clamp(20., 28.)),
                INK,
            );
            readable(ui, rect, drop);
            let hint = crate::tr!(
                "Все части станут одной аудиокнигой в M4B.",
                "All parts will become one M4B audiobook."
            );
            let rect = p.text(
                pos2(c.x, y + 29.),
                Align2::CENTER_CENTER,
                hint,
                FontId::proportional(14.),
                MUTED,
            );
            readable(ui, rect, hint);
            p.text(
                pos2(c.x, y + 119.),
                Align2::CENTER_CENTER,
                "MP3   ·   M4A   ·   M4B   ·   FLAC   ·   WAV   ·   AAC",
                FontId::proportional(12.),
                MUTED,
            );
            let mut buttons = child(
                ui,
                Rect::from_center_size(pos2(c.x, y + 73.), vec2(258., 42.)),
                "import",
            );
            buttons.horizontal(|ui| {
                if ui
                    .add_sized(
                        [151., 42.],
                        action(crate::tr!("+ Выбрать файлы", "+ Choose files"), true),
                    )
                    .clicked()
                {
                    self.choose(&ctx)
                }
                if ui
                    .add_sized([96., 42.], action(crate::tr!("Папка", "Folder"), false))
                    .clicked()
                {
                    self.folder(&ctx)
                }
            });
            return;
        }
        let count = self.book.tracks.len();
        let mut change = None;
        // Chapter titles as they will be written, with accepted renames.
        let lens: Vec<f64> = self.book.tracks.iter().map(|t| t.seconds).collect();
        let chapters = media::chapter_list(&self.book, &lens);
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, t) in self.book.tracks.iter().enumerate() {
                    let prefix = format!("c{i}-");
                    let own: Vec<_> = chapters
                        .iter()
                        .filter(|c| c.0.starts_with(&prefix))
                        .collect();
                    let renamed = own
                        .iter()
                        .filter(|c| self.book.renames.get(&c.0).is_some_and(|n| *n != c.2))
                        .count();
                    let title = if t.title.is_empty() {
                        name(&t.path)
                    } else {
                        t.title.clone()
                    };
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
                                    Label::new(RichText::new(&title).font(bold(15.))).truncate(),
                                )
                                .on_hover_text(t.path.display().to_string());
                                let mut meta = crate::trf!(
                                    "{}  •  {}  •  глав {}",
                                    "{}  •  {}  •  Chapters {}",
                                    t.codec.to_uppercase(),
                                    clock(t.seconds),
                                    t.chapters.len().max(1)
                                );
                                if renamed > 0 {
                                    meta += &crate::trf!(
                                        "  •  переименовано {}",
                                        "  •  {} renamed",
                                        renamed
                                    );
                                }
                                label(ui, &meta);
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().button_padding = vec2(6., 4.);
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
                                theme::name(&response, &format!("{tip}: {title}"));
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
                    // Preview of the chapter titles that go into the M4B.
                    let chapters = crate::tr!("Названия глав", "Chapter titles");
                    let header = CollapsingHeader::new(RichText::new(chapters).color(MUTED))
                        .id_salt(("chapters", i, &t.path))
                        .show(ui, |ui| {
                            for (id, start, title) in &own {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(clock(*start)).monospace().color(MUTED));
                                    match self.book.renames.get(id).filter(|n| *n != title) {
                                        Some(new) => {
                                            ui.add(
                                                Label::new(RichText::new(new).color(TEAL))
                                                    .truncate(),
                                            )
                                            .on_hover_text(crate::trf!(
                                                "Было: {}",
                                                "Was: {}",
                                                title
                                            ));
                                        }
                                        None => {
                                            ui.add(Label::new(title.as_str()).truncate());
                                        }
                                    }
                                });
                            }
                        });
                    theme::name(&header.header_response, &format!("{chapters}: {title}"));
                    ui.separator();
                }
            });
        if let Some((i, d)) = change {
            self.exchange = Default::default();
            self.book.renames.clear();
            if d == 0 {
                self.book.tracks.remove(i);
            } else {
                self.book.tracks.swap(i, (i as i32 + d) as usize)
            }
            self.done = None;
            if self.book.tracks.is_empty() {
                self.reset()
            }
        }
    }
    fn save(&mut self, ctx: &Context) {
        let file = format!("{}.m4b", media::safe(&self.book.title));
        let d = rfd::FileDialog::new()
            .set_title(crate::tr!("Сохранить аудиокнигу", "Save audiobook"))
            .set_file_name(file)
            .add_filter("M4B", &["m4b"]);
        self.ask(ctx, Want::Save(Box::new(self.book.clone())), || {
            d.save_file().into_iter().collect()
        })
    }
    fn save_to(&mut self, ctx: &Context, b: Book, mut p: PathBuf) {
        p.set_extension("m4b");
        self.converting = true;
        self.task(ctx, move |s, f| {
            media::convert(&b, &p, &s, f)?;
            Ok(Event::Done(p))
        })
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
            let bar = ui.add(
                ProgressBar::new(self.progress)
                    .fill(TEAL)
                    .desired_height(6.),
            );
            theme::name(&bar, crate::tr!("Ход обработки", "Progress"));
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
                    reveal(p)
                }
            } else {
                ui.label(RichText::new(clock(self.book.seconds())).font(bold(19.)));
                let mode = if self.book.tracks.is_empty() {
                    crate::tr!(
                        "Формат определяется автоматически",
                        "Automatic format detection"
                    )
                } else if self.book.copy_audio() {
                    crate::tr!("AAC без перекодирования", "AAC without re-encoding")
                } else {
                    crate::tr!("AAC высокого качества", "High-quality AAC")
                };
                label(ui, mode);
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
/// Show a file in Finder or Explorer.
pub fn reveal(p: &std::path::Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(p)
        .spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer.exe")
        .arg(p.parent().unwrap_or(p))
        .spawn();
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = p;
}
// Books for the Ebooks tab: EPUB, and other formats to convert. DRM books
// are let in to be refused clearly.
fn is_epub(path: &std::path::Path) -> bool {
    let name = path
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().to_lowercase());
    [
        ".epub", ".kepub", ".fb2", ".fb2.zip", ".fb3", ".mobi", ".azw3", ".azw", ".prc", ".kfx",
        ".docx", ".odt", ".rtf", ".txt", ".html", ".htm", ".xhtml", ".cbz",
    ]
    .iter()
    .any(|e| name.ends_with(e))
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
        self.answer(ctx);
        self.books.answer(ctx);
        // The window keeps drawing behind an open file dialog; files dropped
        // on it and an update restart wait for the answer.
        let asking = self.dialog.is_some() || self.books.asking();
        if (self.rx.is_some() || self.books.busy()) && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.stop.store(true, Ordering::Relaxed);
            self.books.stop();
            self.closing = true
        }
        if self.closing && self.rx.is_none() && !self.books.busy() {
            ctx.send_viewport_cmd(ViewportCommand::Close)
        }
        #[cfg(not(target_os = "macos"))]
        if let Some(picker) = &mut self.picker {
            if let Some(paths) = picker.show(ctx) {
                self.picker = None;
                self.chosen(ctx, paths)
            }
        }
        if !self.closing
            && !self.converting
            && !self.exchange.visible
            && !self.covers.visible
            && !self.book_covers.visible
        {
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
            let ready = self.drops.poll(now, paths, self.rx.is_some() || asking);
            if let Some(d) = self.drops.deadline {
                if d > now {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(d - now))
                }
            }
            self.route(ctx, ready);
        }
        let busy = self.rx.is_some();
        self.reset_dialog(ctx);
        self.books.dialogs(ctx);
        if self.updater.is_none() {
            self.updater = Some(update::Updater::start(ctx.clone()));
        }
        if !asking {
            self.update_dialog(ctx, busy || self.books.busy())
        }

        CentralPanel::default()
            .frame(Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                let view = ui.max_rect();
                let compact = view.height() < 760.;
                let width = (view.width() - if compact { 36. } else { 72. }).min(1080.);
                let x = view.center().x - width / 2.;
                let header = if compact { 58. } else { 70. };
                let p = ui.painter().clone();
                p.rect_filled(
                    Rect::from_min_size(view.min, vec2(view.width(), header)),
                    0.,
                    Color32::from_rgb(255, 254, 250),
                );
                p.hline(view.x_range(), header, Stroke::new(1., LINE));
                let logo = self
                    .logo
                    .get_or_insert_with(|| texture(ctx, "logo", include_bytes!("../icon.png")));
                self.art.get_or_insert_with(|| {
                    texture(ctx, "books", include_bytes!("../ui/books.png"))
                });
                draw(
                    &p,
                    logo,
                    Rect::from_center_size(pos2(x + 18., header / 2.), vec2(36., 36.)),
                );
                let name = p.text(
                    pos2(x + 47., header / 2.),
                    Align2::LEFT_CENTER,
                    "BookSplice",
                    bold(22.),
                    INK,
                );
                let controls = child(
                    ui,
                    Rect::from_min_size(pos2(x, 0.), vec2(width, header)),
                    "header",
                )
                .with_layout(Layout::right_to_left(Align::Center), |ui| {
                    use language::Language;
                    // Show the language in use: the saved choice, otherwise
                    // the system one.
                    let before = if language::ru() {
                        Language::Russian
                    } else {
                        Language::English
                    };
                    let mut value = before;
                    // Header controls share one height.
                    ui.spacing_mut().interact_size.y = 34.;
                    ui.spacing_mut().button_padding.y = 8.;
                    ui.add_enabled_ui(!busy, |ui| {
                        let current = if before == Language::Russian {
                            "Русский"
                        } else {
                            "English"
                        };
                        let combo = ComboBox::from_id_salt("ui-language")
                            .width(110.)
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut value, Language::English, "English");
                                ui.selectable_value(&mut value, Language::Russian, "Русский");
                            });
                        name_choice(
                            &combo.response,
                            crate::tr!("Язык интерфейса", "Interface language"),
                            current,
                        );
                        let (r, _) = ui.allocate_exact_size(vec2(19., 20.), Sense::hover());
                        globe(ui.painter(), r.center());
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
                                crate::tr!("Готово • M4B проверен", "Done • M4B verified").into()
                        } else if self.confirm {
                            self.msg = self.review_message()
                        }
                        #[cfg(target_os = "macos")]
                        picker_mac::refresh_menu();
                        ctx.request_repaint();
                    }
                    if ui
                        .add_enabled(
                            !busy && !self.books.busy(),
                            action(crate::tr!("Новая книга", "New book"), false)
                                .min_size(vec2(0., 34.)),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(crate::tr!(
                            "Сбросить текущую книгу и начать заново",
                            "Clear the current book and start over"
                        ))
                        .clicked()
                    {
                        if self.ebooks {
                            self.books.request_reset()
                        } else if self.has_work() {
                            self.reset_ask = true
                        } else {
                            self.reset()
                        }
                    }
                    // A newer release, left of New book.
                    if let Some(update::State::Available(r) | update::State::Failed(r, _)) =
                        self.updater.as_ref().map(|u| u.state())
                    {
                        // A narrow window keeps room for the tabs.
                        let text = if view.width() < 900. {
                            crate::tr!("Обновить", "Update").to_string()
                        } else {
                            crate::trf!("Обновить до {}", "Update to {}", update::label(&r.version))
                        };
                        if ui
                            .add(action(&text, true).min_size(vec2(0., 34.)))
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(crate::trf!(
                                "Доступна BookSplice {}",
                                "BookSplice {} is available",
                                update::label(&r.version)
                            ))
                            .clicked()
                        {
                            self.update_open = true
                        }
                    }
                })
                .response
                .rect
                .left();
                // Audiobooks and Ebooks tabs after the name. The version
                // makes room for them in a narrow window.
                let version_text = update::label(update::CURRENT);
                let version_width = ctx.fonts(|f| {
                    f.layout_no_wrap(version_text.clone(), FontId::proportional(13.), MUTED)
                        .size()
                        .x
                });
                let short = controls - name.right() < version_width + 320.;
                let tabs_x = if short {
                    name.right() + 18.
                } else {
                    let version = p.text(
                        name.right_center() + vec2(8., 2.),
                        Align2::LEFT_CENTER,
                        version_text,
                        FontId::proportional(13.),
                        MUTED,
                    );
                    // The version links to its release notes.
                    let link = ui.interact(version.expand(4.), Id::new("version"), Sense::click());
                    describe(
                        ui,
                        &link,
                        WidgetType::Link,
                        &crate::trf!(
                            "BookSplice {}. Что нового в этой версии",
                            "BookSplice {}. What's new in this version",
                            update::label(update::CURRENT)
                        ),
                    );
                    if link
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(crate::tr!(
                            "Что нового в этой версии",
                            "What's new in this version"
                        ))
                        .clicked()
                    {
                        update::open(&format!(
                            "https://github.com/Simarglok/BookSplice/releases/tag/v{}",
                            update::CURRENT
                        ));
                    }
                    version.right() + 22.
                };
                if let Some(ebooks) = tabs(
                    ui,
                    Rect::from_min_max(pos2(tabs_x, 0.), pos2(controls - 12., header)),
                    self.ebooks,
                    controls - tabs_x < 300.,
                ) {
                    self.ebooks = ebooks
                }
                let top = header + if compact { 70. } else { 98. };
                let mid = (header + top) / 2.;
                let heading = if self.ebooks {
                    crate::tr!("Оформить электронную книгу", "Edit an ebook")
                } else {
                    crate::tr!("Создать аудиокнигу", "Create an audiobook")
                };
                let rect = p.text(
                    pos2(x, mid),
                    Align2::LEFT_CENTER,
                    heading,
                    serif(if width < 820. { 34. } else { 43. }),
                    INK,
                );
                readable(ui, rect, heading);
                let local = crate::tr!(
                    "Файлы остаются на устройстве",
                    "Your files stay on this device"
                );
                let privacy = p.text(
                    pos2(x + width, mid),
                    Align2::RIGHT_CENTER,
                    local,
                    FontId::proportional(14.),
                    MUTED,
                );
                readable(ui, privacy, local);
                lock(&p, privacy.left_center() - vec2(16., 0.));
                let gap = if compact { 12. } else { 18. };
                let foot = if self.ebooks {
                    self.books.foot()
                } else if busy {
                    84.
                } else if self.confirm {
                    114.
                } else if !self.msg.is_empty() {
                    96.
                } else {
                    72.
                };
                let bottom = view.bottom() - gap * 2. - foot;
                let side = (width * 0.29).max(249.);
                for left in [true, false] {
                    let r = Rect::from_min_max(
                        pos2(if left { x } else { x + side + gap }, top),
                        pos2(if left { x + side } else { x + width }, bottom),
                    );
                    card(ui, r);
                    let mut area = child(
                        ui,
                        r.shrink(if compact { 14. } else { 19. }),
                        if left { "sidebar" } else { "parts" },
                    );
                    #[cfg(test)]
                    let room = area.max_rect();
                    if busy && !self.ebooks {
                        area.disable()
                    }
                    match (self.ebooks, left) {
                        (true, true) => self.books.sidebar(&mut area, &mut self.book_covers),
                        (true, false) => self.books.book(&mut area, self.art.as_ref().unwrap()),
                        (false, true) => self.sidebar(&mut area),
                        (false, false) => self.tracks(&mut area),
                    }
                    #[cfg(test)]
                    self.spill
                        .push((if left { "sidebar" } else { "main" }, area.min_rect(), room));
                }
                let r = Rect::from_min_size(pos2(x, bottom + gap), vec2(width, foot));
                card(ui, r);
                let mut area = child(
                    ui,
                    r.shrink2(vec2(20., if foot > 100. { 10. } else { 15. })),
                    "bottom",
                );
                #[cfg(test)]
                let room = area.max_rect();
                if self.ebooks {
                    self.books.bottom(&mut area)
                } else {
                    self.bottom(&mut area)
                }
                #[cfg(test)]
                self.spill.push(("bottom", area.min_rect(), room));
            });
        if let Some(pic) = self.covers.show(ctx) {
            self.book.cover = pic;
            self.cover = None;
            self.done = None;
            if !self.confirm {
                self.msg.clear();
            }
            ctx.request_repaint();
        }
        if let Some(pic) = self.book_covers.show(ctx) {
            self.books.set_cover(&pic);
            ctx.request_repaint();
        }
        if self.exchange.show(ctx, &mut self.book, busy) {
            self.done = None;
            self.msg.clear();
        }
    }
}
/// The two tabs in the header. Returns the chosen tab when it changes.
fn tabs(ui: &mut Ui, area: Rect, ebooks: bool, short: bool) -> Option<bool> {
    let names = [
        crate::tr!("Аудиокниги", "Audiobooks"),
        crate::tr!("Электронные книги", "Ebooks"),
    ];
    let labels = if short {
        [crate::tr!("Аудио", "Audio"), "EPUB"]
    } else {
        names
    };
    let font = bold(14.);
    let widths =
        labels.map(|l| ui.fonts(|f| f.layout_no_wrap(l.into(), font.clone(), INK).size().x) + 26.);
    let size = vec2(widths[0] + widths[1] + 8., 38.);
    if area.width() < size.x {
        return None;
    }
    let r = Rect::from_min_size(pos2(area.left(), area.center().y - size.y / 2.), size);
    ui.painter()
        .rect_filled(r, 11., Color32::from_rgb(238, 242, 238));
    let mut x = r.left() + 3.;
    let mut out = None;
    for (i, label) in labels.into_iter().enumerate() {
        let b = Rect::from_min_size(pos2(x, r.top() + 3.), vec2(widths[i], size.y - 6.));
        x += widths[i] + 2.;
        let on = ebooks == (i == 1);
        let response = ui
            .interact(b, Id::new(("tab", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        // The full name even when a narrow window shows a short one.
        name_tab(ui, &response, names[i], on);
        let p = ui.painter();
        if on {
            p.rect_filled(b.translate(vec2(0., 1.)), 8., Color32::from_black_alpha(14));
            p.rect_filled(b, 8., WHITE);
        }
        p.text(
            b.center(),
            Align2::CENTER_CENTER,
            label,
            font.clone(),
            if on {
                INK
            } else if response.hovered() {
                TEAL
            } else {
                Color32::from_rgb(69, 101, 96)
            },
        );
        if response.clicked() && !on {
            out = Some(i == 1)
        }
    }
    out
}
/// The smallest window the layout is made for; checked in shot.rs.
const MIN_SIZE: [f32; 2] = [770., 672.];
fn main() -> eframe::Result {
    language::init();
    // `BookSplice --mcp` serves agents over stdio instead of opening a window.
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        mcp::run();
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--update") {
        std::process::exit(update::run_cli());
    }
    let mut viewport = ViewportBuilder::default()
        .with_inner_size([1060., 840.])
        .with_min_inner_size(MIN_SIZE);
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
            configure(&cc.egui_ctx);
            let mut app = App::default();
            // `BookSplice book.epub` opens the book in the Ebooks tab.
            if let Some(path) = std::env::args_os()
                .nth(1)
                .map(PathBuf::from)
                .filter(|p| is_epub(p))
            {
                app.ebooks = true;
                app.books.request_open(path);
            }
            Ok(Box::new(app))
        }),
    )
}

#[test]
fn chosen_books_open_in_the_ebooks_tab() {
    let ctx = Context::default();
    let mut app = App::default();
    app.chosen(&ctx, vec!["/none/Edgedancer.epub".into()]);
    assert!(app.ebooks && app.rx.is_none() && !app.error);
    let mut app = App::default();
    app.chosen(&ctx, vec!["/none/1.mp3".into(), "/none/notes.txt".into()]);
    assert!(!app.ebooks && app.rx.is_some());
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
