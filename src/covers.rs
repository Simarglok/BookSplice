use crate::{theme::*, tr};
use eframe::egui::*;
use std::{
    io::{Cursor, Read},
    process::Stdio,
    sync::mpsc,
};

fn download(url: &str, limit: usize) -> Option<Vec<u8>> {
    #[cfg(windows)]
    let curl = std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/curl.exe");
    #[cfg(not(windows))]
    let curl = "/usr/bin/curl";
    let mut proc = crate::install::command(curl)
        .args([
            "-q",
            "--silent",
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
        .take(limit as u64 + 1)
        .read_to_end(&mut data);
    if !proc.wait().ok()?.success() || read.is_err() || data.len() > limit {
        return None;
    }
    Some(data)
}
fn candidates(data: &[u8]) -> Option<Vec<(u64, String)>> {
    let v: serde_json::Value = serde_json::from_slice(data).ok()?;
    let mut rows = vec![];
    for item in v["docs"].as_array()? {
        let Some(id) = item["cover_i"].as_u64() else {
            continue;
        };
        if id == 0 || rows.iter().any(|(n, _)| *n == id) {
            continue;
        }
        let title = item["title"].as_str().unwrap_or_default();
        let author = item["author_name"][0].as_str().unwrap_or_default();
        rows.push((
            id,
            format!("{title} · {author}").chars().take(220).collect(),
        ));
        if rows.len() == 6 {
            break;
        }
    }
    Some(rows)
}
struct Cover {
    title: String,
    bytes: Vec<u8>,
    preview: TextureHandle,
}
fn picture_data(bytes: Vec<u8>, title: String, ctx: &Context) -> Option<Cover> {
    let (w, h) = image::ImageReader::with_format(Cursor::new(&bytes), image::ImageFormat::Jpeg)
        .into_dimensions()
        .ok()?;
    if !(32..=4096).contains(&w) || !(32..=4096).contains(&h) || w * h > 10_000_000 {
        return None;
    }
    let im = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .ok()?
        .thumbnail(300, 380)
        .to_rgba8();
    let preview = ctx.load_texture(
        "candidate",
        ColorImage::from_rgba_unmultiplied(
            [im.width() as usize, im.height() as usize],
            im.as_raw(),
        ),
        TextureOptions::LINEAR,
    );
    Some(Cover {
        title,
        bytes,
        preview,
    })
}
enum Event {
    Found(Cover),
    End(bool),
}
fn search(query: &str, ctx: &Context, tx: &mpsc::Sender<Event>) -> Option<()> {
    let mut url = url::Url::parse("https://openlibrary.org/search.json").ok()?;
    url.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("fields", "title,author_name,cover_i")
        .append_pair("limit", "12");
    let rows = candidates(&download(url.as_str(), 524288)?)?;
    let mut ok = rows.is_empty();
    for (id, title) in rows {
        if let Some(cover) = download(
            &format!("https://covers.openlibrary.org/b/id/{id}-L.jpg?default=false"),
            5 * 1024 * 1024,
        )
        .and_then(|d| picture_data(d, title, ctx))
        {
            tx.send(Event::Found(cover)).ok()?;
            ok = true;
            ctx.request_repaint();
        }
    }
    ok.then_some(())
}
#[derive(Default)]
pub struct Search {
    pub visible: bool,
    query: String,
    rows: Vec<Cover>,
    rx: Option<mpsc::Receiver<Event>>,
    finished: Option<bool>,
}
impl Search {
    pub fn open(&mut self, title: &str, author: &str) {
        *self = Self {
            visible: true,
            query: format!("{title} {author}")
                .trim()
                .chars()
                .take(250)
                .collect(),
            ..Default::default()
        };
    }
    fn start(&mut self, ctx: Context) {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.finished = None;
        self.rows.clear();
        let query = self.query.trim().to_string();
        std::thread::spawn(move || {
            let ok = search(&query, &ctx, &tx).is_some();
            let _ = tx.send(Event::End(ok));
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ctx: &Context) -> Option<Vec<u8>> {
        if !self.visible {
            return None;
        }
        if let Some(rx) = &self.rx {
            for event in rx.try_iter() {
                match event {
                    Event::Found(c) => self.rows.push(c),
                    Event::End(ok) => self.finished = Some(ok),
                }
            }
            if self.finished.is_some() {
                self.rx = None;
            }
        }
        let mut choice = None;
        let mut close = false;
        let modal=Modal::new(Id::new("cover-search")).frame(Frame::NONE.fill(WHITE).corner_radius(18).inner_margin(20)).show(ctx,|ui|{
            ui.set_width((ctx.screen_rect().width()-100.).min(760.));
            ui.horizontal(|ui|{
                ui.label(RichText::new(tr!("Поиск обложки","Find a cover")).font(serif(26.)));
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if ui.button("×").clicked(){close=true}});
            });
            ui.label(tr!("В Open Library отправится только текст поиска. Проверьте издание перед выбором.","Only the search text goes to Open Library. Check the edition before choosing."));
            ui.horizontal(|ui|{
                let field=ui.add(TextEdit::singleline(&mut self.query).char_limit(250).desired_width(ui.available_width()-135.).margin(Margin::same(9)).hint_text(tr!("Название и автор","Title and author")));
                if field.changed(){self.rows.clear();self.finished=None;self.rx=None;}
                let ready=!self.query.trim().is_empty()&&self.rx.is_none();
                if ui.add_enabled(ready,action(tr!("Найти","Search"),true)).clicked()||ready&&field.lost_focus()&&ui.input(|i|i.key_pressed(Key::Enter)){self.start(ctx.clone())}
            });
            if self.rx.is_some(){ui.spinner();}
            if self.finished==Some(false){ui.label(tr!("Не удалось загрузить обложки. Повторите поиск.","Could not load covers. Try again."));}
            else if self.finished==Some(true)&&self.rows.is_empty(){ui.label(tr!("Обложек нет. Попробуйте сократить запрос.","No covers found. Try a shorter query."));}
            ScrollArea::vertical().max_height(ctx.screen_rect().height()*0.57).show(ui,|ui|{
                for (n,group) in self.rows.chunks(3).enumerate(){
                    ui.push_id(n,|ui|ui.columns(3,|cols|{
                        for (i,c) in group.iter().enumerate(){
                            let col=&mut cols[i];
                            let (r,_)=col.allocate_exact_size(vec2(col.available_width(),194.),Sense::hover());
                            col.painter().rect_filled(r,10.,PALE);
                            draw(col.painter(),&c.preview,r.shrink(6.));
                            col.add(Label::new(&c.title).truncate()).on_hover_text(&c.title);
                            if btn(col,tr!("Выбрать","Use cover"),false).clicked(){choice=Some(n*3+i)}
                        }
                    }));
                    ui.add_space(8.);
                }
            });
        });
        let selected = choice.map(|i| self.rows.swap_remove(i).bytes);
        if close || selected.is_some() || modal.should_close() {
            *self = Self::default();
        }
        selected
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids_only() {
        let rows=candidates(br#"{"docs":[{"cover_i":"https://invalid"},{"cover_i":0},{"cover_i":2},{"cover_i":2}]}"#).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, 2);
        assert!(picture_data(vec![1, 2, 3], String::new(), &Context::default()).is_none());
    }
    #[test]
    #[ignore = "live Open Library public example"]
    fn live() {
        let (tx, rx) = mpsc::channel();
        search("The Hobbit Tolkien", &Context::default(), &tx).unwrap();
        assert!(rx.try_iter().any(|e| matches!(e, Event::Found(_))));
    }
}
