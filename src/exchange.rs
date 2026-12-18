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
    limited(s, 250)
}
// Matches NOTE in web/metadata.js: the note is display-only and may be longer.
const NOTE: usize = 1000;
fn limited(s: &str, max: usize) -> bool {
    !s.trim().is_empty()
        && s.encode_utf16().count() <= max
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
    asin: Option<String>,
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
        || r.note.as_deref().is_some_and(|s| !limited(s, NOTE))
        || r.asin
            .as_deref()
            .is_some_and(|s| !crate::sources::valid_asin(s))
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
    // Parts returned by one ChatGPT chat, reviewed in order.
    queue: std::collections::VecDeque<crate::desktop::Returned>,
    chained: bool,
    manual: String,
    // Background lookups in Audible and LitRes, and their last message.
    lookup: Option<std::sync::mpsc::Receiver<Found>>,
    found: Option<String>,
}
enum Found {
    Audible(Result<crate::sources::Audible, String>),
    Litres(String),
}
// Accept the web reply format in the manual exchange: shared trackSource and
// compact rows [position, "title", seconds|null, "reason"?]. Unknown positions
// are dropped and counted, as in the web app.
fn clip(s: &str) -> String {
    let mut out = String::new();
    let mut units = 0;
    for c in s.chars() {
        units += c.len_utf16();
        if units > NOTE - 1 {
            break;
        }
        out.push(c);
    }
    if let Some(space) = out.rfind(' ') {
        if out[..space].encode_utf16().count() > NOTE - 200 {
            out.truncate(space);
        }
    }
    out.trim_end().to_string() + "…"
}
fn expand(raw: &str, q: &Value) -> Option<(String, usize)> {
    let s = raw.trim();
    let s = match s.strip_prefix("```") {
        Some(s) => {
            let s = if s.get(..4).is_some_and(|x| x.eq_ignore_ascii_case("json")) {
                &s[4..]
            } else {
                s
            };
            s.trim().strip_suffix("```")?
        }
        None => s,
    };
    let mut v: Value = serde_json::from_str(s).ok()?;
    let top = v.as_object_mut()?;
    if top.get("changes").is_some_and(Value::is_object) {
        let one = top.remove("changes")?;
        top.insert("changes".into(), json!([one]));
    }
    // Same repair as the web parser: join a list of sentences, shorten long notes.
    if let Some(parts) = top.get("note").and_then(Value::as_array) {
        let parts: Option<Vec<&str>> = parts.iter().map(|x| x.as_str().map(str::trim)).collect();
        if let Some(parts) = parts.filter(|p| !p.is_empty()) {
            let joined = parts.join(" ");
            top.insert("note".into(), json!(joined));
        }
    }
    if let Some(note) = top.get("note").and_then(Value::as_str) {
        if note.encode_utf16().count() > NOTE {
            let clipped = clip(note);
            top.insert("note".into(), json!(clipped));
        }
    }
    let source = top.remove("trackSource");
    let reason = top.remove("trackReason");
    let chapters = q["chapters"].as_array()?;
    // orderTitles: one title per input position from a table of contents.
    // A wrong length would shift titles, so the reply is rejected.
    if let Some(titles) = top.remove("orderTitles") {
        let titles = titles.as_array()?;
        if titles.len() != chapters.len()
            || titles.iter().any(|t| !t.is_null() && !t.is_string())
            || source.is_none()
            || reason.is_none()
        {
            return None;
        }
        let rows = top.get_mut("changes")?.as_array_mut()?;
        for (ch, t) in chapters.iter().zip(titles) {
            if !t.is_null() {
                rows.push(json!([ch["position"], t, null, reason.clone()?]));
            }
        }
    }
    // contents: the edition's table of contents, aligned only when it has
    // exactly one entry per book track. Same rule as web/metadata.js.
    let toc = top.remove("contents");
    let toc_source = top.remove("contentsSource");
    if let Some(toc) = toc {
        let toc = toc.as_array()?;
        let toc_source = toc_source?;
        if toc.is_empty() || toc.iter().any(|t| !t.as_str().is_some_and(valid)) {
            return None;
        }
        let total = q["count"].as_u64()?;
        if toc.len() as u64 == total {
            let rows = top.get_mut("changes")?.as_array_mut()?;
            let taken: HashSet<u64> = rows
                .iter()
                .filter_map(|r| match r.as_array() {
                    Some(cells) => cells.first()?.as_u64(),
                    None => r.get("position")?.as_u64(),
                })
                .collect();
            for ch in chapters {
                let p = ch["position"].as_u64()?;
                if !taken.contains(&p) {
                    rows.push(json!({
                        "id": ch["id"],
                        "position": p,
                        "value": toc[p as usize - 1],
                        "source": toc_source,
                        "reason": format!("Table of contents entry {p} of {total}, one entry per track."),
                        "basis": "order",
                    }));
                }
            }
        }
    }
    let mut skipped = 0;
    let mut out = vec![];
    for row in top.get("changes")?.as_array()? {
        let Some(cells) = row.as_array() else {
            out.push(row.clone());
            continue;
        };
        let position = cells.first().and_then(Value::as_u64);
        let Some(ch) = chapters.iter().find(|c| c["position"].as_u64() == position) else {
            skipped += 1;
            continue;
        };
        if !(3..=4).contains(&cells.len()) || (cells[2].is_null() && cells.len() != 4) {
            return None;
        }
        let mut c = json!({
            "id": ch["id"],
            "position": cells[0],
            "value": cells[1],
            "source": source.clone()?,
            "reason": if cells.len() == 4 { cells[3].clone() } else { reason.clone()? },
        });
        if cells[2].is_null() {
            c["basis"] = json!("order");
        } else {
            c["duration"] = cells[2].clone();
        }
        out.push(c);
    }
    // Like the web parser: a reply whose rows all miss this part is an error.
    if out.is_empty() && skipped > 0 {
        return None;
    }
    top.insert("changes".into(), json!(out));
    Some((v.to_string(), skipped))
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
        self.queue.clear();
        self.chained = false;
        self.build(b, true)
    }
    fn pages(&self) -> Vec<Vec<usize>> {
        pages(self.layout.len(), self.groups.as_ref())
    }
    // Replies to the previous layout fail closed under a new request id.
    fn regroup(&mut self, b: &Book, groups: Vec<Vec<usize>>, batch: usize) {
        self.groups = Some(groups);
        self.queue.clear();
        self.chained = false;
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
    // A returned part must be a subset of this book with unchanged ids.
    fn accept(&self, q: &Value) -> bool {
        q["request"] == self.request["request"]
            && q["revision"] == self.request["revision"]
            && q["chapters"].as_array().is_some_and(|list| {
                !list.is_empty()
                    && list.iter().all(|c| {
                        c["position"].as_u64().is_some_and(|p| {
                            p > 0
                                && self
                                    .layout
                                    .get(p as usize - 1)
                                    .is_some_and(|x| c["id"] == x.0)
                        })
                    })
            })
    }
    fn review(&mut self, b: &Book, raw: &str, notice: Option<String>, coverage: Option<String>) {
        self.notice = notice;
        self.coverage = coverage;
        self.result = parse(raw, &self.request);
        self.error = self.result.is_none();
        if let Some(r) = &mut self.result {
            for c in &mut r.changes {
                let old = get(b, &c.id, &self.layout);
                c.blocked |= c.basis.is_some() && service_track(old);
                c.matched = !c.blocked && c.basis.is_none() && old == c.value;
            }
        }
        self.record();
    }
    fn load(&mut self, b: &Book, part: crate::desktop::Returned) {
        if !self.accept(&part.request) {
            self.error = true;
            return;
        }
        self.request = part.request;
        self.prompt = serde_json::to_string_pretty(&self.request).unwrap();
        self.review(b, &part.raw, part.notice, part.coverage);
    }
    fn paste(&mut self, b: &Book) {
        let Some((raw, skipped)) = expand(&self.manual, &self.request) else {
            self.result = None;
            self.error = true;
            return;
        };
        let total = self.request["chapters"].as_array().map_or(0, Vec::len);
        let got = parse(&raw, &self.request).map_or(0, |r| {
            r.changes
                .iter()
                .filter(|c| !FIELDS.contains(&c.id.as_str()))
                .count()
        });
        let coverage = format!(
            "{} {got} / {total}",
            tr!(
                "Названия получены для дорожек:",
                "Titles received for tracks:"
            )
        );
        let notice = (skipped > 0).then(|| {
            format!(
                "{} {skipped}",
                tr!(
                    "Пропущено строк вне этой части:",
                    "Rows outside this part skipped:"
                )
            )
        });
        self.review(b, &raw, notice, Some(coverage));
        if self.result.is_some() {
            self.manual.clear();
        }
    }
    // Every part of the current layout, for one chat that continues part by part.
    fn all_requests(&mut self, b: &Book) -> Vec<Value> {
        let keep = self.batch;
        let mut list = vec![];
        for i in 0..self.pages().len() {
            self.batch = i;
            self.build(b, false);
            list.push(self.request.clone());
        }
        self.batch = keep;
        self.build(b, false);
        list
    }
    fn unfinished(&self) -> Vec<usize> {
        (1..=self.layout.len())
            .filter(|&p| !done(self.states.get(&self.layout[p - 1].0)))
            .collect()
    }
    // A follow-up skips tracks whose suggestion still waits for review.
    fn to_ask(&self) -> Vec<usize> {
        self.unfinished()
            .into_iter()
            .filter(|&p| self.states.get(&self.layout[p - 1].0) != Some(&State::Review))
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
    fn durations(&self, b: &Book) -> Vec<f64> {
        (0..self.layout.len())
            .map(|i| self.layout.get(i + 1).map_or_else(|| b.seconds(), |x| x.1) - self.layout[i].1)
            .collect()
    }
    fn look(&mut self, b: &Book, litres: bool) {
        let (tx, rx) = std::sync::mpsc::channel();
        let asin = self.result.as_ref().and_then(|r| r.asin.clone());
        let language = self.request["book"]["language"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let (title, author) = (self.base["title"].clone(), self.base["author"].clone());
        let tracks = self.durations(b);
        std::thread::spawn(move || {
            let found = if litres {
                Found::Litres(crate::sources::litres(&title, &author, &tracks))
            } else {
                Found::Audible(crate::sources::audible(
                    asin.as_deref(),
                    &language,
                    &title,
                    &author,
                    &tracks,
                ))
            };
            let _ = tx.send(found);
        });
        self.lookup = Some(rx);
        self.found = None;
    }
    // Audible chapters replace ChatGPT's chapter suggestions in the current
    // reply; book fields stay.
    fn use_audible(&mut self, b: &Book, a: crate::sources::Audible) {
        let Some(r) = &self.result else { return };
        let mut changes: Vec<Value> = r
            .changes
            .iter()
            .filter(|c| FIELDS.contains(&c.id.as_str()))
            .map(|c| json!({"id":c.id,"value":c.value,"reason":c.reason,"source":c.source}))
            .collect();
        changes.extend(crate::sources::changes(
            &self.request,
            &a.aligned,
            &a.asin,
            a.region,
        ));
        let mut raw = json!({"v":1,"request":self.request["request"],"revision":self.request["revision"],
            "batch":self.request["batch"],"count":self.request["count"],"asin":a.asin,"changes":changes});
        if let Some(note) = &r.note {
            raw["note"] = json!(note);
        }
        let order = a.aligned.iter().filter(|x| !x.timed).count();
        let text = crate::trf!(
            "Главы Audible ({} шт.) сопоставлены со всеми {} дорожками по длительности, только по порядку — {}.",
            "Audible chapters ({}) matched to all {} tracks by duration, {} by order only.",
            a.chapters,
            self.layout.len(),
            order
        );
        self.review(b, &raw.to_string(), Some(text), None);
    }
    fn build(&mut self, b: &Book, new: bool) {
        self.found = None;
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
        // A language code steers ChatGPT to sources in that language.
        let language = crate::sources::detect(
            &b.tracks[0].language,
            &self.base["title"],
            &self.base["author"],
        );
        if language.is_empty() {
            tags.as_object_mut().unwrap().remove("language");
        } else {
            tags["language"] = json!(language);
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
        if let Some(rx) = &self.lookup {
            use std::sync::mpsc::TryRecvError;
            match rx.try_recv() {
                Ok(found) => {
                    self.lookup = None;
                    match found {
                        Found::Audible(Ok(a)) => self.use_audible(b, a),
                        Found::Audible(Err(text)) | Found::Litres(text) => self.found = Some(text),
                    }
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(200))
                }
                Err(TryRecvError::Disconnected) => self.lookup = None,
            }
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
            if let Some(p) = &mut self.pending {
                let (parts, failed, finished) = p.poll();
                self.queue.extend(parts);
                if failed.is_some() {
                    self.problem = failed;
                }
                if finished {
                    self.pending = None;
                }
            }
            if self.result.is_none() && !self.error {
                if let Some(next) = self.queue.pop_front() {
                    self.load(b, next);
                }
            }
            if let Some(p) = &self.pending {
                let (stage, status) = (p.stage, p.status());
                let stop = ui.horizontal_wrapped(|ui| {
                    if stage != crate::desktop::Stage::Done {
                        ui.spinner();
                    }
                    ui.label(status);
                    ui.button(tr!("Остановить поиск", "Stop search")).clicked()
                }).inner;
                if stop {
                    self.pending = None;
                }
            }
            if let Some(p) = &mut self.pending {
                p.retry_ui(ui);
            }
            if !self.queue.is_empty() {
                ui.label(format!("{} {}", tr!("Ждут проверки частей:", "Parts waiting for review:"), self.queue.len()));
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
                    if self.pending.is_none() && ui.add_enabled(ready, action(tr!("Открыть в ChatGPT ↗", "Open in ChatGPT ↗"), true)).clicked() {
                        let requests = self.all_requests(b);
                        self.error = false;
                        self.problem = None;
                        self.result = None;
                        self.queue.clear();
                        self.chained = true;
                        self.pending = Some(crate::desktop::Pending::start(requests, ctx.clone()));
                    }
                    if self.pending.is_none() && page_count > 1 {
                        ui.label(RichText::new(format!("{} {page_count}. {}", tr!("Частей:", "Parts:"), tr!("ChatGPT обработает их в одном чате и дозапросит пропуски.", "ChatGPT handles them in one chat and follows up on missing tracks."))).color(MUTED));
                    }
                    let manual_open = self.problem.is_some() || !ready;
                    CollapsingHeader::new(tr!("Без плагина: скопировать запрос и вставить ответ", "Without the plugin: copy the request and paste the reply"))
                        .default_open(manual_open)
                        .show(ui, |ui| {
                            ui.label(RichText::new(tr!("Вставьте запрос в любой чат ChatGPT, затем вставьте сюда ответ JSON. Обрабатывается текущая часть.", "Paste the request into any ChatGPT chat, then paste the JSON reply here. Covers the current part.")).color(MUTED));
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(tr!("Скопировать запрос", "Copy request")).clicked() {
                                    ui.ctx().copy_text(crate::prompt::prompt(&self.request, crate::language::ru()));
                                }
                            });
                            ui.add(TextEdit::multiline(&mut self.manual).hint_text(tr!("Ответ ChatGPT", "ChatGPT reply")).desired_rows(4).desired_width(f32::INFINITY));
                            if ui.add_enabled(!self.manual.trim().is_empty() && self.pending.is_none(), Button::new(tr!("Сравнить", "Preview"))).clicked() {
                                self.problem = None;
                                self.chained = false;
                                self.paste(b);
                            }
                        });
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
                    if let Some(found)=&self.found{ui.label(found);}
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
                    // Suggestions left unselected count as declined, so a
                    // follow-up can ask for those tracks again.
                    for ch in self.request["chapters"].as_array().into_iter().flatten() {
                        if let Some(id) = ch["id"].as_str() {
                            if self.states.get(id) == Some(&State::Review)
                                && !edits.iter().any(|(k, _, _)| k == id)
                            {
                                self.states.insert(id.to_string(), State::Missing);
                            }
                        }
                    }
                    self.undo.push(edits);
                    if !self.queue.is_empty() || self.pending.is_some() {
                        continuing = true;
                    } else if more && !self.chained {
                     self.batch+=1;self.build(b,false);continuing=true;
                    }
                    changed = true
                }
                if (self.result.is_some() || self.error) && !self.queue.is_empty() && ui.add(Button::new(format!("{} ›", tr!("Следующая часть", "Next part")))).clicked() {
                    self.result = None;
                    self.error = false;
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

                if ui.add_enabled(self.pending.is_none() && self.queue.is_empty(), action(tr!("Новый запрос", "New request"), false)).clicked() {
                    self.start(b)
                }
                // Received parts must be reviewed or skipped before the layout changes.
                // Audible chapters with durations; LitRes confirms Russian editions.
                if !changed && self.result.is_some() && self.queue.is_empty() {
                    let busy = self.lookup.is_some();
                    if ui
                        .add_enabled(!busy, Button::new(tr!("Главы Audible", "Audible chapters")))
                        .on_hover_text(tr!(
                            "Ищет издание в каталоге Audible по названию, автору и длительности (или по ASIN из ответа) и сопоставляет главы с дорожками по длительности.",
                            "Finds the edition in the Audible catalog by title, author and runtime (or the ASIN from the reply) and matches chapters to tracks by duration."
                        ))
                        .clicked()
                    {
                        self.look(b, false)
                    }
                    if matches!(self.request["book"]["language"].as_str(), Some("ru" | "uk"))
                        && ui
                            .add_enabled(!busy, Button::new(tr!("Сверить с ЛитРес", "Check LitRes")))
                            .clicked()
                    {
                        self.look(b, true)
                    }
                    if busy {
                        ui.spinner();
                    }
                }
                if !changed && self.pending.is_none() && self.queue.is_empty() {
                    let open = self.to_ask();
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
                if !changed && self.pending.is_none() && self.queue.is_empty() && page_count > 1 {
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
        // Closing the window keeps a running search. Parts wait in the queue
        // and the plugin job expires after 30 minutes.
        self.visible = open && (!changed || continuing) && !modal.should_close();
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

#[test]
fn manual_reply_with_compact_rows() {
    let mut q: Value = serde_json::from_str(include_str!("../web/example.json")).unwrap();
    q["count"] = json!(106);
    let raw = format!(
        "```json\n{}\n```",
        json!({"v":1,"request":q["request"],"revision":q["revision"],"batch":1,"count":106,
            "trackSource":"https://example.org/toc","trackReason":"Index",
            "changes":[{"id":"narrator","value":"N","reason":"Credits","source":"https://example.org/a"},
                [1,"Prologue",60],[2,"One",null,"Order"],[9,"Outside",60]]})
    );
    let (json, skipped) = expand(&raw, &q).unwrap();
    assert_eq!(skipped, 1);
    let r = parse(&json, &q).unwrap();
    assert_eq!(r.changes.len(), 3);
    assert_eq!(r.changes[1].id, "c0-0");
    assert_eq!(r.changes[2].basis.as_deref(), Some("order"));
    // A row without the shared source cannot be expanded.
    assert!(expand(
        &raw.replace("\"trackSource\":\"https://example.org/toc\",", ""),
        &q
    )
    .is_none());
    // A single object is wrapped.
    let one = json!({"v":1,"request":q["request"],"revision":q["revision"],"batch":1,"count":106,
        "changes":{"id":"title","value":"T","reason":"R","source":"https://example.org/a"}});
    assert_eq!(
        parse(&expand(&one.to_string(), &q).unwrap().0, &q)
            .unwrap()
            .changes
            .len(),
        1
    );
    // A note sent as a list of sentences is joined, a long one is shortened.
    let mut listed = one.clone();
    listed["note"] = json!(["First sentence.", "x".repeat(1200)]);
    let r = parse(&expand(&listed.to_string(), &q).unwrap().0, &q).unwrap();
    let note = r.note.unwrap();
    assert!(note.starts_with("First sentence. x") && note.ends_with('…'));
    assert_eq!(note.encode_utf16().count(), NOTE);
    // orderTitles map to input positions and must cover every one of them.
    let n = q["chapters"].as_array().unwrap().len();
    let mut titled = json!({"v":1,"request":q["request"],"revision":q["revision"],"batch":1,"count":106,
        "trackSource":"https://example.org/toc","trackReason":"Contents align","changes":[]});
    let mut names: Vec<Value> = (0..n).map(|i| json!(format!("Chapter {i}"))).collect();
    names[0] = Value::Null;
    titled["orderTitles"] = json!(names);
    let r = parse(&expand(&titled.to_string(), &q).unwrap().0, &q).unwrap();
    assert_eq!(r.changes.len(), n - 1);
    assert!(r
        .changes
        .iter()
        .all(|c| c.basis.as_deref() == Some("order")));
    names.pop();
    titled["orderTitles"] = json!(names);
    assert!(expand(&titled.to_string(), &q).is_none());
    // contents align only when there is one entry per book track.
    let mut toc = json!({"v":1,"request":q["request"],"revision":q["revision"],"batch":1,"count":106,
        "contentsSource":"https://example.org/toc","changes":[[1,"Timed",60]],
        "trackSource":"https://example.org/times","trackReason":"Timings"});
    toc["contents"] = json!((0..106).map(|i| format!("Entry {i}")).collect::<Vec<_>>());
    let r = parse(&expand(&toc.to_string(), &q).unwrap().0, &q).unwrap();
    assert_eq!(r.changes.len(), n);
    assert_eq!(r.changes[0].value, "Timed");
    assert_eq!(r.changes[1].value, "Entry 1");
    toc["contents"] = json!(["Only one"]);
    let r = parse(&expand(&toc.to_string(), &q).unwrap().0, &q).unwrap();
    assert_eq!(r.changes.len(), 1);
}
