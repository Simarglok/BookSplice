// Local Desktop metadata exchange. All identifiers are scoped to a local request.
use crate::{
    media::{self, Book},
    tr,
};
use eframe::egui::*;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
const FIELDS: [&str; 3] = ["title", "author", "narrator"];
fn valid(s: &str) -> bool {
    !s.trim().is_empty()
        && s.encode_utf16().count() <= 250
        && !s.chars().any(|c| {
            c.is_control() || matches!(c,'<'|'>'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
}
fn safe(s: &str) -> bool {
    valid(s)
        && !s.contains(['/', '\\', '@'])
        && ![
            "sk-", "password", "secret", "token", "api_key", "bearer ", "www.",
        ]
        .iter()
        .any(|x| s.to_lowercase().contains(x))
}
fn source(s: &str) -> bool {
    let Ok(u) = url::Url::parse(s) else {
        return false;
    };
    let Some(url::Host::Domain(host)) = u.host() else {
        return false;
    };
    valid(s)
        && s.starts_with("https://")
        && s[8..].split_once('/').is_some_and(|(a, _)| {
            a.chars()
                .all(|x| x.is_ascii_alphanumeric() || ".-".contains(x))
        })
        && host.contains('.')
        && ![".local", ".localhost", ".internal"]
            .iter()
            .any(|x| host.trim_end_matches('.').ends_with(x))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    v: u8,
    request: String,
    revision: String,
    batch: usize,
    count: usize,
    note: Option<String>,
    changes: Vec<Change>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    id: String,
    value: String,
    reason: String,
    source: String,
    position: Option<usize>,
    duration: Option<usize>,
    basis: Option<String>,
    #[serde(skip)]
    matched: bool,
    #[serde(skip)]
    selected: bool,
    #[serde(skip)]
    blocked: bool,
    #[serde(skip)]
    delta: usize,
}
fn service_track(name: &str) -> bool {
    let name = name.to_lowercase();
    name.split(|c: char| !c.is_alphabetic()).any(|word| {
        matches!(
            word,
            "credit" | "credits" | "copyright" | "титры" | "копирайт"
        )
    }) || [
        "opening title",
        "closing title",
        "end title",
        "publisher’s note",
        "publisher's note",
        "выходные данные",
        "конец книги",
        "книгу читал",
    ]
    .iter()
    .any(|term| name.contains(term))
}
const BATCH_SIZE: usize = 256;
fn parse(raw: &str, q: &Value) -> Option<Reply> {
    if raw.len() > 1_048_576 {
        return None;
    }
    let s = raw.trim();
    let s = if let Some(s) = s.strip_prefix("```") {
        s.strip_prefix("json")
            .unwrap_or(s)
            .trim()
            .strip_suffix("```")?
    } else {
        s
    };
    // An explicit null is not an omitted field.
    let shape: Value = serde_json::from_str(s).ok()?;
    if shape.get("note").is_some_and(Value::is_null)
        || shape["changes"].as_array()?.iter().any(|c| {
            ["position", "duration", "basis"]
                .iter()
                .any(|k| c.get(k).is_some_and(Value::is_null))
        })
    {
        return None;
    }
    let mut r: Reply = serde_json::from_str(s).ok()?;
    if r.v != 1
        || q["request"] != r.request
        || q["revision"] != r.revision
        || q["batch"] != r.batch
        || r.count > 10000
        || r.changes.len() > BATCH_SIZE + 3
        || r.note.as_deref().is_some_and(|s| !valid(s))
    {
        return None;
    }
    let mut seen = HashSet::new();
    for c in &mut r.changes {
        if !seen.insert(&c.id) || !valid(&c.value) || !valid(&c.reason) || !source(&c.source) {
            return None;
        }
        if FIELDS.contains(&c.id.as_str()) {
            if c.position.is_some() || c.duration.is_some() || c.basis.is_some() {
                return None;
            }
        } else {
            let ch = q["chapters"].as_array()?.iter().find(|x| x["id"] == c.id)?;
            let p = c.position?;
            if let Some(basis) = &c.basis {
                if basis != "order" || c.duration.is_some() || p == 0 || ch["position"] != p {
                    return None;
                }
                c.blocked = ch["name"].as_str().is_some_and(service_track);
                continue;
            }
            let d = c.duration?;
            if p == 0 || p > r.count || d == 0 {
                return None;
            }
            let secs = ch["seconds"].as_u64().unwrap_or(0) as usize;
            c.delta = secs.abs_diff(d);
            c.blocked = secs == 0 || ch["position"] != p || secs.abs_diff(d) > 1.max(secs / 100);
        }
    }
    Some(r)
}
type Values = BTreeMap<String, String>;
// Compact list such as "3, 7–9, 50". Long lists end with an ellipsis.
fn ranges(list: &[usize], limit: usize) -> String {
    let mut spans = vec![];
    let mut i = 0;
    while i < list.len() && spans.len() < limit {
        let start = list[i];
        while i + 1 < list.len() && list[i + 1] == list[i] + 1 {
            i += 1
        }
        spans.push(if start == list[i] {
            start.to_string()
        } else {
            format!("{start}–{}", list[i])
        });
        i += 1
    }
    if i < list.len() {
        spans.push("…".into())
    }
    spans.join(", ")
}
// Positions per part. Groups come from follow-up or split requests.
fn pages(len: usize, groups: Option<&Vec<Vec<usize>>>) -> Vec<Vec<usize>> {
    let all = [(1..=len).collect::<Vec<_>>()];
    groups
        .map_or(&all[..], Vec::as_slice)
        .iter()
        .flat_map(|g| g.chunks(BATCH_SIZE).map(<[usize]>::to_vec))
        .filter(|g| !g.is_empty())
        .collect()
}
fn halve(pages: &[Vec<usize>], index: usize) -> Option<Vec<Vec<usize>>> {
    let page = pages.get(index).filter(|p| p.len() > 1)?;
    let (a, b) = page.split_at(page.len().div_ceil(2));
    let mut groups = pages.to_vec();
    groups.splice(index..=index, [a.to_vec(), b.to_vec()]);
    Some(groups)
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Matched,
    Renamed,
    Review,
    Missing,
}
fn done(s: Option<&State>) -> bool {
    matches!(s, Some(State::Matched | State::Renamed))
}
#[derive(Default)]
pub struct Exchange {
    pub(crate) visible: bool,
    installer: crate::install::Installer,
    pending: Option<crate::desktop::Pending>,
    problem: Option<&'static str>,
    layout: Vec<(String, f64, String)>,
    base: Values,
    flags: [bool; 7],
    batch: usize,
    request: Value,
    prompt: String,
    result: Option<Reply>,
    notice: Option<String>,
    coverage: Option<String>,
    error: bool,
    undo: Vec<Vec<(String, String, String)>>,
    groups: Option<Vec<Vec<usize>>>,
    states: BTreeMap<String, State>,
}
fn get<'a>(b: &'a Book, k: &str, layout: &'a [(String, f64, String)]) -> &'a str {
    match k {
        "title" => &b.title,
        "author" => &b.author,
        "narrator" => &b.narrator,
        _ => b
            .renames
            .get(k)
            .or_else(|| layout.iter().find(|x| x.0 == k).map(|x| &x.2))
            .map_or("", String::as_str),
    }
}
fn set(b: &mut Book, k: &str, v: String) {
    match k {
        "title" => b.title = v,
        "author" => b.author = v,
        "narrator" => b.narrator = v,
        _ => {
            b.renames.insert(k.into(), v);
        }
    }
}
fn filename(b: &Book, s: &str) -> bool {
    b.tracks.iter().any(|t| {
        media::name(&t.path) == s
            || t.path
                .parent()
                .and_then(|p| p.file_name())
                .is_some_and(|x| x == s)
    })
}
impl Exchange {
    pub fn open(&mut self, b: &Book) {
        self.visible = true;
        self.installer.invalidate();
        if self.layout.is_empty() {
            self.start(b)
        }
    }
    fn start(&mut self, b: &Book) {
        self.layout =
            media::chapter_list(b, &b.tracks.iter().map(|t| t.seconds).collect::<Vec<_>>());
        self.base = FIELDS
            .into_iter()
            .chain(self.layout.iter().map(|x| x.0.as_str()))
            .map(|k| (k.to_owned(), get(b, k, &self.layout).to_owned()))
            .collect();
        self.flags = [
            !filename(b, &b.title),
            !filename(b, &b.author),
            !filename(b, &b.narrator),
            true,
            true,
            true,
            false,
        ];
        self.batch = 0;
        self.groups = None;
        self.states.clear();
        self.build(b, true)
    }
    fn pages(&self) -> Vec<Vec<usize>> {
        pages(self.layout.len(), self.groups.as_ref())
    }
    // Replies to the previous layout fail closed under a new request id.
    fn regroup(&mut self, b: &Book, groups: Vec<Vec<usize>>, batch: usize) {
        self.groups = Some(groups);
        self.batch = batch;
        self.build(b, false);
        self.request["request"] = json!(crate::desktop::id());
        self.prompt = serde_json::to_string_pretty(&self.request).unwrap();
    }
    fn record(&mut self) {
        let Some(r) = &self.result else { return };
        for ch in self.request["chapters"].as_array().into_iter().flatten() {
            let id = ch["id"].as_str().unwrap_or_default().to_owned();
            let state = self.states.get(&id).copied();
            let next = match r.changes.iter().find(|c| c.id == id) {
                None if done(state.as_ref()) => continue,
                None => State::Missing,
                Some(_) if state == Some(State::Renamed) => continue,
                Some(c) if c.matched => State::Matched,
                Some(_) => State::Review,
            };
            self.states.insert(id, next);
        }
    }
    fn unfinished(&self) -> Vec<usize> {
        (1..=self.layout.len())
            .filter(|&p| !done(self.states.get(&self.layout[p - 1].0)))
            .collect()
    }
    fn summary(&self) -> String {
        let count = |s| self.states.values().filter(|x| **x == s).count();
        let pending = self.layout.len() - self.states.len();
        let mut parts = vec![format!(
            "{} {} / {}",
            tr!("Готово", "Done"),
            count(State::Matched) + count(State::Renamed),
            self.layout.len()
        )];
        for (n, label) in [
            (count(State::Renamed), tr!("переименовано", "renamed")),
            (count(State::Matched), tr!("совпало", "already match")),
            (count(State::Review), tr!("проверить", "to review")),
            (count(State::Missing), tr!("без ответа", "no reply")),
            (pending, tr!("не запрошено", "not requested")),
        ] {
            if n > 0 {
                parts.push(format!("{label} {n}"))
            }
        }
        let gaps: Vec<_> = self
            .unfinished()
            .into_iter()
            .filter(|&p| self.states.contains_key(&self.layout[p - 1].0))
            .collect();
        let mut text = parts.join(" · ");
        if !gaps.is_empty() {
            text += &format!(
                ". {} — {}",
                tr!("Нужно внимание", "Needs attention"),
                ranges(&gaps, 12)
            );
        }
        text
    }
    fn build(&mut self, b: &Book, new: bool) {
        self.pending = None;
        self.problem = None;
        self.result = None;
        self.error = false;
        let mut tags = json!({});
        for (i, k) in FIELDS.iter().enumerate() {
            let s = &self.base[*k];
            if self.flags[i] && safe(s) {
                tags[k] = json!(s)
            }
        }
        if self.flags[3] {
            tags["seconds"] = json!(b.seconds().round() as usize)
        }
        if self.flags[4] {
            let t = &b.tracks[0];
            if safe(&t.language) {
                tags["language"] = json!(t.language)
            }
            if let Some((_, year)) = t.extra.iter().find(|(k, s)| k == "date" && safe(s)) {
                tags["year"] = json!(year)
            }
        }
        let pages = self.pages();
        self.batch = self.batch.min(pages.len().saturating_sub(1));
        let chapters: Vec<_> = pages
            .get(self.batch)
            .into_iter()
            .flatten()
            .map(|&p| (p - 1, &self.layout[p - 1]))
            .map(|(i, (id, start, _))| {
                let mut ch = json!({"id":id,"position":i+1});
                if self.flags[3] {
                    ch["seconds"] =
                        json!(
                            (self.layout.get(i + 1).map_or_else(|| b.seconds(), |x| x.1) - start)
                                .round() as usize
                        )
                }
                let name = &self.base[id];
                if self.flags[5] && safe(name) && (self.flags[6] || !filename(b, name)) {
                    ch["name"] = json!(name)
                }
                ch
            })
            .collect();
        let nonce = crate::desktop::id;
        let (request, revision) = if new {
            (json!(nonce()), json!(nonce()))
        } else {
            (
                self.request["request"].clone(),
                self.request["revision"].clone(),
            )
        };
        self.request = json!({"v":1,"request":request,"revision":revision,"batch":self.batch+1,"count":self.layout.len(),"book":tags,"chapters":chapters});
        self.prompt = serde_json::to_string_pretty(&self.request).unwrap();
    }
    pub fn show(&mut self, ctx: &Context, b: &mut Book, busy: bool) -> bool {
        if !self.visible || busy {
            return false;
        }
        let mut open = true;
        let mut changed = false;
        let mut continuing = false;
        use crate::theme::*;
        let mut edits = vec![];
        let mut invalid = false;
        let dialog = Modal::new(Id::new("metadata"))
            .frame(Frame::NONE.fill(WHITE).corner_radius(18).inner_margin(20));
        let modal = dialog.show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() * 0.92).min(880.) - 40.);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Метаданные через ChatGPT", "Metadata with ChatGPT")).font(serif(26.)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("×").clicked() {
                        open = false
                    }
                });
            });
            ui.separator();
            if let Some(result) = self.pending.as_ref().and_then(|p| p.poll()) {
                self.pending = None;
                match result {
                    Ok(returned) => {
                        self.notice=returned.notice;self.coverage=returned.coverage;
                        self.result = parse(&returned.raw, &self.request);
                        self.error = self.result.is_none();
                        if let Some(r)=&mut self.result {
                            for c in &mut r.changes {
                                let old=get(b,&c.id,&self.layout);
                                c.blocked |= c.basis.is_some() && service_track(old);
                                c.matched = !c.blocked && c.basis.is_none() && old==c.value;
                            }
                        }
                        self.record();
                    }
                    Err(e) => self.problem = Some(e),
                }
            }
            let page_count=self.pages().len();
            let more=self.batch+1<page_count;
            let part:Vec<usize>=self.request["chapters"].as_array().into_iter().flatten().filter_map(|c|c["position"].as_u64()).map(|p|p as usize).collect();
            ui.label(self.summary());
            ui.horizontal_wrapped(|ui|{
             ui.label(format!("{} {} / {}",tr!("Дорожки","Tracks"),ranges(&part,8),self.layout.len()));
             if let Some(r)=&mut self.result {
              let select=if ui.button(tr!("Совпавшие","Select matches")).clicked(){Some(1)}
              else if ui.button(tr!("Выбрать все","Select all")).clicked(){Some(2)}
              else if ui.button(tr!("Снять все","Clear")).clicked(){Some(0)}else{None};
              if let Some(mode)=select{
               for c in &mut r.changes{
                let old=get(b,&c.id,&self.layout);
                c.selected=!c.matched && !c.blocked && self.base[&c.id]==old && old!=c.value.trim() &&
                (mode==2 || mode==1 && c.duration.is_some() && c.delta<=1 && r.count==self.layout.len());
               }
              }
             }
            });
            let scroll = ScrollArea::vertical().id_salt((self.batch,self.result.is_some())).max_height(ctx.screen_rect().height() * 0.86 - 205.).auto_shrink([false, true]);
            scroll.show(ui, |ui| {
                if self.result.is_none() {
                    let ready = ui.add_enabled_ui(self.pending.is_none(), |ui| self.installer.show(ui)).inner;
                    ui.separator();
                    ui.label(tr!("Выберите данные для поиска. В новом чате проверьте черновик и нажмите «Отправить». Аудиофайлы остаются на устройстве.", "Choose what to share. Review the draft in the new chat and press Send. Audio stays on this device."));
                    ui.add_enabled_ui(self.pending.is_none(), |ui| {
                        let mut rebuild = false;
                        ui.horizontal_wrapped(|ui| {
                            for (flag, label) in self.flags.iter_mut().zip([tr!("Название", "Title"), tr!("Автор", "Author"), tr!("Чтец", "Narrator"), tr!("Длительность", "Duration"), tr!("Издание", "Edition"), tr!("Главы", "Chapters"), tr!("Имена файлов", "File names")]) {
                                rebuild |= ui.checkbox(flag, label).changed()
                            }
                        });
                        if rebuild {
                            self.build(b, true)
                        }

                        let preview = self.request["book"].as_object().unwrap().values().filter_map(Value::as_str).collect::<Vec<_>>().join(" · ");
                        if !preview.is_empty() {
                            ui.label(RichText::new(preview).font(bold(15.)));
                        }
                        ui.collapsing(tr!("Данные запроса", "Request details"), |ui| {
                            ui.add(TextEdit::multiline(&mut self.prompt.as_str()).desired_width(f32::INFINITY));
                        });
                    });
                    if let Some(pending)=&mut self.pending {
                        pending.retry_ui(ui);
                        ui.horizontal_wrapped(|ui| {
                            ui.spinner();
                            ui.label(tr!("Ответ ещё не получен. Отправьте черновик в ChatGPT.", "No reply yet. Make sure you sent the draft in ChatGPT."));
                            if ui.button(tr!("Отменить поиск", "Cancel search")).clicked() {
                                self.pending = None;
                            }
                        });
                    } else if ui.add_enabled(ready, action(tr!("Открыть в ChatGPT ↗", "Open in ChatGPT ↗"), true)).clicked() {
                        self.error = false;
                        self.problem = None;
                        self.result = None;
                        self.pending = Some(crate::desktop::Pending::start(self.request.clone(), ctx.clone()));
                    }
                    if let Some(problem) = self.problem {
                        ui.colored_label(Color32::DARK_RED,problem);
                    }
                    if self.error {
                        ui.colored_label(Color32::DARK_RED,tr!("Неверный или неполный ответ. Повторите поиск.", "Invalid or incomplete reply. Try again."));
                        if part.len()>1 {
                            ui.label(tr!("Если ответ оборвался, нажмите «Разделить часть» и отправьте запрос меньшего размера.","If the reply was cut off, use Split part and send the smaller request."));
                        }
                    }
                } else if let Some(r) = &mut self.result {
                    let amber=Color32::from_rgb(146,64,0);
                    let green=Color32::from_rgb(0,100,71);
                    let has_candidates=r.changes.iter().any(|c|!c.matched);
                    if !has_candidates {
                        if r.changes.is_empty(){ui.label(tr!("Нет предложений для применения","No suggestions to apply"));}
                        else{ui.colored_label(green,tr!("Данные совпадают. Применять нечего.","Match. Nothing to apply."));}
                    }
                    for c in r.changes.iter().filter(|c|c.matched){
                        let label=match c.id.as_str(){
                          "title"=>tr!("Название","Title").to_owned(),
                          "author"=>tr!("Автор","Author").to_owned(),
                          "narrator"=>tr!("Чтец","Narrator").to_owned(),
                          _=>format!("#{}",c.position.unwrap_or_default())
                        };
                        ui.horizontal_wrapped(|ui|{
                            ui.colored_label(green,format!("{label} · {}",c.value));
                            if let Ok(url)=url::Url::parse(&c.source){ui.hyperlink_to(url.host_str().unwrap_or("Source"),&c.source);}
                        });
                    }
                    if r.count==0{ui.colored_label(amber,tr!("Число дорожек в источнике неизвестно","Source track count unknown"));}
                    else if r.count!=self.layout.len(){ui.colored_label(amber,tr!("Число дорожек в источнике отличается","Source track count differs"));}
                    if let Some(summary)=&self.coverage{ui.label(summary);}
                    if let Some(note)=&r.note{ui.label(format!("ChatGPT · {note}"));}
                    if let Some(notice)=&self.notice{ui.label(notice);}
                    if has_candidates {
                      ui.add_space(8.);
                      ui.columns(3, |cols| {
                        for (col, text) in cols.iter_mut().zip([tr!("Сейчас", "Current"), tr!("Предложение", "Suggested"), tr!("Источник и обоснование", "Source and reason")]) {
                            col.label(RichText::new(text).font(bold(14.)).color(MUTED));
                        }
                      });
                    }
                    for c in r.changes.iter_mut().filter(|c|!c.matched) {
                        let old = get(b, &c.id, &self.layout);
                        let label = match c.id.as_str() {
                            "title" => tr!("Название", "Title").into(),
                            "author" => tr!("Автор", "Author").into(),
                            "narrator" => tr!("Чтец", "Narrator").into(),
                            _ => {
                                let i = self.layout.iter().position(|x| x.0 == c.id).unwrap();
                                format!("#{} · {}", i + 1, media::clock(self.layout[i].1))
                            }
                        };
                        let allowed = !c.blocked && self.base[&c.id] == old;
                        ui.separator();

                        ui.push_id(&c.id, |ui| {
                            ui.columns(3, |cols| {
                                cols[0].add_enabled_ui(allowed, |ui| {
                                    ui.checkbox(&mut c.selected, RichText::new(label).font(bold(14.)));
                                    ui.label(if old.is_empty() { "—" } else { old });
                                });
                                cols[1].add_enabled_ui(allowed, |ui| {
                                    ui.add(TextEdit::multiline(&mut c.value).desired_rows(1).desired_width(f32::INFINITY).margin(Margin::same(8)).char_limit(250));
                                    if c.selected && !valid(&c.value) {
                                        invalid = true;
                                        ui.colored_label(Color32::DARK_RED, tr!("Проверьте значение", "Check this value"));
                                    }
                                });
                                if c.basis.is_some() {
                                    cols[2].colored_label(amber,tr!("По порядку · время не подтверждено. Сверьте с аудио.","By order only · timing unknown. Check the audio."));
                                }else if allowed && c.delta>1{
                                    cols[2].colored_label(amber,format!("{} {} {}",tr!("Разница","Difference"),c.delta,tr!("с · проверьте","s · review")));
                                }else if allowed && c.position.is_some(){
                                    cols[2].colored_label(green,tr!("Порядок и длительность совпадают","Position and duration match"));
                                }
                                if let Ok(url) = url::Url::parse(&c.source) {
                                    cols[2].hyperlink_to(url.host_str().unwrap_or("Source"), &c.source);
                                }
                                cols[2].label(RichText::new(&c.reason).size(14.).color(MUTED));
                            })
                        });
                        if !allowed {
                            ui.colored_label(amber,if c.blocked && c.basis.is_some(){tr!("Служебная дорожка защищена","Credits protected")}else{tr!("Конфликт или несовпадение главы", "Local conflict or chapter mismatch")});
                        }
                        if allowed && c.selected && old != c.value.trim() && valid(&c.value) {
                            edits.push((c.id.clone(), old.to_string(), c.value.trim().to_string()))
                        }
                    }
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if self.result.is_some() && ui.add_enabled(!invalid && !edits.is_empty(), action(&format!("{} ({})",tr!("Применить выбранное","Apply selected"),edits.len()), true)).clicked() {
                    for (k, _, v) in &edits {
                        set(b, k, v.clone());
                        if !FIELDS.contains(&k.as_str()) {
                            self.states.insert(k.clone(), State::Renamed);
                        }
                    }
                    self.undo.push(edits);
                    if more{
                     self.batch+=1;self.build(b,false);continuing=true;
                    }
                    changed = true
                }
                if ui.add_enabled(!self.undo.is_empty(), action(tr!("Отменить правки", "Undo changes"), false)).clicked() {
                    for (k, old, v) in self.undo.pop().unwrap() {
                        if get(b, &k, &self.layout) == v {
                            if self.states.get(&k) == Some(&State::Renamed) {
                                self.states.insert(k.clone(), State::Review);
                            }
                            if self.layout.iter().any(|x| x.0 == k && x.2 == old) {
                                b.renames.remove(&k);
                            } else {
                                set(b, &k, old)
                            }
                        }
                    }
                    changed = true
                }

                if ui.add_enabled(self.pending.is_none(), action(tr!("Новый запрос", "New request"), false)).clicked() {
                    self.start(b)
                }
                if !changed && self.pending.is_none() {
                    let open = self.unfinished();
                    if !self.states.is_empty() && !open.is_empty()
                        && ui.button(format!("{} ({})", tr!("Дозапросить оставшиеся", "Request remaining"), open.len())).clicked()
                    {
                        self.regroup(b, vec![open], 0);
                    } else if part.len() > 1 && ui.button(tr!("Разделить часть", "Split part")).clicked() {
                        if let Some(groups) = halve(&self.pages(), self.batch) {
                            let batch = self.batch;
                            self.regroup(b, groups, batch);
                        }
                    }
                }
                if !changed && self.pending.is_none() && page_count > 1 {
                    if ui.add_enabled(self.batch > 0, Button::new("‹")).clicked() {
                        self.batch -= 1;
                        self.build(b, false)
                    }
                    ui.label(format!("{}/{}", self.batch + 1, page_count));
                    if ui.add_enabled(more, Button::new(tr!("Продолжить ›","Continue ›"))).clicked() {
                        self.batch += 1;
                        self.build(b, false)
                    }
                }
            });
        });
        self.visible = open && (!changed || continuing) && !modal.should_close();
        if !self.visible {
            self.pending = None;
        }
        if changed {
            self.result = None
        }
        changed
    }
}
#[test]
fn shared_examples() {
    let q: Value = serde_json::from_str(include_str!("../web/example.json")).unwrap();
    let raw = include_str!("../web/reply.json");
    assert_eq!(parse(raw, &q).unwrap().changes.len(), 2);
    for bad in [
        raw.replace("demo-42", "old"),
        raw.replace("https:", "javascript:"),
        raw.replace("c1-0", "narrator"),
        raw.replace("The Bell", "<html>"),
        raw.replace("\"position\"", "\"start\""),
    ] {
        assert!(parse(&bad, &q).is_none())
    }
    assert!(
        parse(&raw.replace("\"duration\":60", "\"duration\":98"), &q)
            .unwrap()
            .changes[0]
            .blocked
    )
}

#[test]
fn order_review() {
    let mut q: Value = serde_json::from_str(include_str!("../web/example.json")).unwrap();
    let mut r: Value = serde_json::from_str(include_str!("../web/reply.json")).unwrap();
    r["count"] = json!(0);
    r["changes"][0].as_object_mut().unwrap().remove("duration");
    r["changes"][0]["basis"] = json!("order");
    let parsed = parse(&r.to_string(), &q).unwrap();
    assert!(!parsed.changes[0].selected && !parsed.changes[0].blocked);
    for (key, value) in [
        ("position", json!(1)),
        ("basis", json!("unknown")),
        ("basis", Value::Null),
        ("duration", json!(60)),
        ("id", json!("author")),
    ] {
        let mut bad = r.clone();
        bad["changes"][0][key] = value;
        assert!(parse(&bad.to_string(), &q).is_none());
    }
    q["chapters"][1]["name"] = json!("Opening Credits");
    assert!(parse(&r.to_string(), &q).unwrap().changes[0].blocked);
}

#[test]
fn long_book_reply() {
    let mut q: Value = serde_json::from_str(include_str!("../web/example.json")).unwrap();
    let mut r: Value = serde_json::from_str(include_str!("../web/reply.json")).unwrap();
    q["count"] = json!(600);
    r["count"] = json!(600);
    for (batch, n) in [(1, 256), (2, 256), (3, 88)] {
        let positions = ((batch - 1) * 256 + 1)..=((batch - 1) * 256 + n);
        q["batch"] = json!(batch);
        r["batch"] = json!(batch);
        q["chapters"] = json!(positions
            .clone()
            .map(|i| json!({"position":i,"id":format!("c0-{}",i-1),"seconds":120}))
            .collect::<Vec<_>>());
        r["changes"]=json!(positions.map(|i|json!({"position":i,"id":format!("c0-{}",i-1),"duration":120,"value":format!("Title {i}"),"reason":"a".repeat(180),"source":"https://example.org/audio"})).collect::<Vec<_>>());
        let parsed = parse(&r.to_string(), &q).unwrap();
        assert_eq!(parsed.changes.len(), n);
        assert!(parsed.changes.iter().all(|c| !c.blocked));
        r["batch"] = json!(batch + 1);
        assert!(parse(&r.to_string(), &q).is_none());
    }
}

#[test]
fn follow_up_and_split_parts() {
    assert_eq!(ranges(&[3, 7, 8, 9, 50], 8), "3, 7–9, 50");
    assert_eq!(ranges(&[1, 3, 5], 2), "1, 3, …");
    let all = pages(600, None);
    assert_eq!(all.iter().map(Vec::len).collect::<Vec<_>>(), [256, 256, 88]);
    let split = halve(&all, 2).unwrap();
    assert_eq!(
        split.iter().map(Vec::len).collect::<Vec<_>>(),
        [256, 256, 44, 44]
    );
    assert_eq!(split.concat(), (1..=600).collect::<Vec<_>>());
    assert!(halve(&[vec![5]], 0).is_none());
    let gaps = pages(106, Some(&vec![vec![31, 47, 106]]));
    assert_eq!(gaps, [vec![31, 47, 106]]);
    // A follow-up reply maps by local id and rejects tracks outside the part.
    let mut q: Value = serde_json::from_str(include_str!("../web/example.json")).unwrap();
    let mut r: Value = serde_json::from_str(include_str!("../web/reply.json")).unwrap();
    q["count"] = json!(106);
    r["count"] = json!(106);
    q["chapters"] =
        json!([31, 47].map(|p| json!({"position":p,"id":format!("c0-{}",p-1),"seconds":120})));
    r["changes"] = json!([
        json!({"position":47,"id":"c0-46","duration":120,"value":"Interlude","reason":"Index","source":"https://example.org/audio"})
    ]);
    assert!(!parse(&r.to_string(), &q).unwrap().changes[0].blocked);
    r["changes"][0]["id"] = json!("c0-47");
    assert!(parse(&r.to_string(), &q).is_none());
}
