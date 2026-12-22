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
    // Experiment: words heard at the start of each chapter, by chapter id.
    heard: BTreeMap<String, String>,
    listening: Option<std::sync::Arc<crate::listen::Progress>>,
    // The catalog search runs once when a new book's window opens.
    auto: bool,
    // The user asked for ChatGPT after reviewing catalog results.
    ask: bool,
}
enum Found {
    Direct(Box<crate::sources::Direct>),
    Litres(String),
    Heard(Result<BTreeMap<String, String>, String>),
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
// Tracks that hold the text: credits or very short tracks at either end are
// skipped. Mirrors narrative() in web/metadata.js.
fn narrative(chapters: &[Value]) -> &[Value] {
    let edge = |c: &Value| {
        c["name"].as_str().is_some_and(service_track)
            || c["seconds"].as_f64().is_some_and(|s| s < 90.0)
    };
    let (mut a, mut b) = (0, chapters.len());
    while a < b && edge(&chapters[a]) {
        a += 1;
    }
    while b > a && edge(&chapters[b - 1]) {
        b -= 1;
    }
    &chapters[a..b]
}
type Placed = (u64, String, String);
// Titles from a table of contents: one entry per track, one per track once
// credits are skipped, or an estimate from page numbers at an even pace.
// Mirrors tocPlan() in web/metadata.js.
fn toc_plan(
    q: &Value,
    entries: &[&str],
    pages: Option<&[u64]>,
    end: Option<u64>,
) -> Option<(&'static str, Vec<Placed>)> {
    let chapters = q["chapters"].as_array()?;
    let count = q["count"].as_u64()?;
    let n = entries.len();
    let pos = |c: &Value| c["position"].as_u64();
    if n as u64 == count {
        let rows = chapters
            .iter()
            .map(|c| {
                let p = pos(c)?;
                Some((
                    p,
                    entries.get(p as usize - 1)?.to_string(),
                    format!("Table of contents entry {p} of {n}, one entry per track."),
                ))
            })
            .collect::<Option<_>>()?;
        return Some(("count", rows));
    }
    if chapters.len() as u64 != count {
        return None;
    }
    let body = narrative(chapters);
    if body.len() == n {
        let rows = body
            .iter()
            .zip(entries)
            .enumerate()
            .map(|(k, (c, e))| {
                Some((
                    pos(c)?,
                    e.to_string(),
                    format!(
                        "Table of contents entry {} of {n}; credits at the ends skipped.",
                        k + 1
                    ),
                ))
            })
            .collect::<Option<_>>()?;
        return Some(("credits", rows));
    }
    let (pages, end) = (pages?, end?);
    if pages.len() != n
        || pages.windows(2).any(|w| w[1] < w[0])
        || end <= *pages.last()?
        || body.is_empty()
    {
        return None;
    }
    let secs: Vec<f64> = body
        .iter()
        .map(|c| c["seconds"].as_f64().filter(|s| *s > 0.0))
        .collect::<Option<_>>()?;
    let ru = matches!(q["book"]["language"].as_str(), Some("ru" | "uk"));
    let total: f64 = secs.iter().sum();
    let first = pages[0] as f64;
    let span = end as f64 - first;
    let starts: Vec<f64> = pages.iter().map(|p| (*p as f64 - first) / span).collect();
    let mut t = 0.0;
    let bounds: Vec<(f64, f64)> = secs
        .iter()
        .map(|s| {
            let a = t / total;
            t += s;
            (a, t / total)
        })
        .collect();
    // A chapter that starts in the last sixth of a track usually starts the
    // next track: reading pace varies.
    let claim: Vec<f64> = bounds.iter().map(|(a, b)| a - (b - a) / 6.0).collect();
    let (mut e, mut current) = (0, None);
    let mut rows = vec![];
    for (i, c) in body.iter().enumerate() {
        let until = claim.get(i + 1).copied().unwrap_or(f64::INFINITY);
        let from = e;
        while e < n && starts[e] < until {
            e += 1;
        }
        let value = match e - from {
            1 => entries[from].to_string(),
            0 => match current {
                Some(k) => format!(
                    "{}{}",
                    entries[k],
                    if ru {
                        " (продолжение)"
                    } else {
                        " (continued)"
                    }
                ),
                None => continue,
            },
            _ => format!("{} … {}", entries[from], entries[e - 1]),
        };
        if e > from {
            current = Some(e - 1);
        }
        let (a, b) = bounds[i];
        let value: String = value
            .chars()
            .take(250)
            .collect::<String>()
            .trim()
            .to_string();
        rows.push((
            pos(c)?,
            value,
            format!(
                "Estimated from table of contents page numbers at an even pace: pages {}–{} of {end}.",
                (first + a * span).round(),
                (first + b * span).round()
            ),
        ));
    }
    (!rows.is_empty()).then_some(("pages", rows))
}
fn expand(raw: &str, q: &Value) -> Option<(String, usize, Option<&'static str>)> {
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
    // contents: the edition's table of contents as plain facts, placed by
    // toc_plan. Same rules as web/metadata.js.
    let toc = top.remove("contents");
    let toc_source = top.remove("contentsSource");
    let toc_pages = top.remove("contentsPages");
    let toc_end = top.remove("contentsEnd");
    let mut mode = None;
    if let Some(toc) = toc {
        let toc = toc.as_array()?;
        let toc_source = toc_source?;
        let entries: Vec<&str> = toc.iter().filter_map(Value::as_str).collect();
        if entries.is_empty() || entries.len() != toc.len() || !entries.iter().all(|t| valid(t)) {
            return None;
        }
        let pages: Option<Vec<u64>> = toc_pages
            .as_ref()
            .and_then(Value::as_array)
            .and_then(|p| p.iter().map(Value::as_u64).collect());
        let end = toc_end.as_ref().and_then(Value::as_u64);
        if let Some((m, plan)) = toc_plan(q, &entries, pages.as_deref(), end) {
            mode = Some(m);
            let rows = top.get_mut("changes")?.as_array_mut()?;
            let taken: HashSet<u64> = rows
                .iter()
                .filter_map(|r| match r.as_array() {
                    Some(cells) => cells.first()?.as_u64(),
                    None => r.get("position")?.as_u64(),
                })
                .collect();
            for (p, value, reason) in plan {
                if taken.contains(&p) {
                    continue;
                }
                let ch = chapters
                    .iter()
                    .find(|c| c["position"].as_u64() == Some(p))?;
                rows.push(json!({
                    "id": ch["id"],
                    "position": p,
                    "value": value,
                    "source": toc_source,
                    "reason": reason,
                    "basis": "order",
                }));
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
    Some((v.to_string(), skipped, mode))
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
    /// One suggestion waiting for review, without the network.
    #[cfg(test)]
    pub fn sample(b: &Book) -> Self {
        let mut this = Self::default();
        this.start(b);
        this.visible = true;
        this.result = Some(Reply {
            v: 1,
            request: String::new(),
            revision: String::new(),
            batch: 1,
            count: 2,
            note: None,
            asin: None,
            changes: vec![Change {
                id: "title".into(),
                value: "New".into(),
                reason: "Sample".into(),
                source: "https://example.org/".into(),
                position: None,
                duration: None,
                basis: None,
                matched: false,
                selected: true,
                blocked: false,
                delta: 0,
            }],
        });
        this
    }
    pub fn open(&mut self, b: &Book) {
        self.visible = true;
        self.installer.invalidate();
        if self.layout.is_empty() {
            self.start(b)
        }
        // Catalogs first; ChatGPT is the fallback when they find nothing.
        if std::mem::take(&mut self.auto) && self.result.is_none() && self.lookup.is_none() {
            self.look(b, false)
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
        self.ask = false;
        self.build(b, true);
        self.auto = true;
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
        let Some((raw, skipped, mode)) = expand(&self.manual, &self.request) else {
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
        let mut notice = (skipped > 0).then(|| {
            format!(
                "{} {skipped}",
                tr!(
                    "Пропущено строк вне этой части:",
                    "Rows outside this part skipped:"
                )
            )
        });
        let placed = match mode {
            Some("pages") => Some(tr!(
                "Названия по оглавлению оценены по номерам страниц при ровном темпе чтения. Проверьте начало каждой главы.",
                "Table of contents titles were estimated from page numbers at an even reading pace. Check where each chapter starts."
            )),
            Some("credits") => Some(tr!(
                "Титры по краям книги пропущены, оглавление сопоставлено с остальными дорожками.",
                "Credits at the ends were skipped and the contents matched to the other tracks."
            )),
            _ => None,
        };
        if let Some(placed) = placed {
            notice = Some(match notice {
                Some(n) => format!("{n}. {placed}"),
                None => placed.to_string(),
            });
        }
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
        if pending == self.layout.len() {
            return format!(
                "{} {}. {}",
                tr!("Глав:", "Chapters:"),
                self.layout.len(),
                tr!("Запрос ещё не отправлен", "Request not sent yet")
            );
        }
        let mut parts = vec![format!(
            "{} {} {} {} {}",
            tr!("Готово", "Done"),
            count(State::Matched) + count(State::Renamed),
            tr!("из", "of"),
            self.layout.len(),
            tr!("глав", "chapters")
        )];
        for (n, label) in [
            (count(State::Renamed), tr!("переименовано", "renamed")),
            (count(State::Matched), tr!("уже верно", "already correct")),
            (
                count(State::Review),
                tr!("ждут вашей проверки", "waiting for your review"),
            ),
            (
                count(State::Missing),
                tr!("ChatGPT не нашёл", "not found by ChatGPT"),
            ),
            (pending, tr!("ещё не запрошено", "not requested yet")),
        ] {
            if n > 0 {
                parts.push(format!("{label}: {n}"))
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
                ". {} {}",
                tr!(
                    "Без названия пока: дорожки",
                    "Still without a title: tracks"
                ),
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
        // ASIN from the ChatGPT reply, otherwise from the file tags.
        let asin = self
            .result
            .as_ref()
            .and_then(|r| r.asin.clone())
            .or_else(|| {
                b.tracks.iter().find_map(|t| {
                    t.extra
                        .iter()
                        .find(|(k, _)| k == "asin")
                        .map(|(_, v)| v.clone())
                })
            });
        let language = self.request["book"]["language"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let title = self
            .result
            .as_ref()
            .and_then(|r| {
                r.changes
                    .iter()
                    .find(|c| c.id == "title")
                    .map(|c| c.value.clone())
            })
            .unwrap_or_else(|| self.base["title"].clone());
        let author = self.base["author"].clone();
        let tracks = self.durations(b);
        std::thread::spawn(move || {
            let found = if litres {
                Found::Litres(crate::sources::litres(&title, &author, &tracks))
            } else {
                Found::Direct(Box::new(crate::sources::direct(
                    asin.as_deref(),
                    &language,
                    &title,
                    &author,
                    &tracks,
                )))
            };
            let _ = tx.send(found);
        });
        self.lookup = Some(rx);
        self.found = None;
    }
    // Results of the search without ChatGPT replace ChatGPT's suggestions for
    // the same fields and tracks.
    fn use_direct(&mut self, b: &Book, d: crate::sources::Direct) {
        use crate::sources::*;
        let total: f64 = self.durations(b).iter().sum();
        let mut found: Vec<Value> = vec![];
        let mut aligned = None;
        let mut origin = "";
        if let Some(a) = &d.audible {
            found.extend(fields(a, total));
            if let Some(al) = &a.aligned {
                found.extend(changes(&self.request, al, &a.asin, a.region));
                aligned = Some(al.clone());
                origin = "Audible";
            }
        }
        if aligned.is_none() {
            if let Some(r) = &d.release {
                let name = format!(
                    "MusicBrainz release {}{}",
                    r.title,
                    if r.date.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", r.date)
                    }
                );
                found.extend(aligned_changes(
                    &self.request,
                    &r.aligned,
                    &release_url(&r.id),
                    |a| {
                        if a.first == a.last {
                            format!("{name}, track {}", a.first)
                        } else {
                            format!("{name}, tracks {}–{} merged by duration", a.first, a.last)
                        }
                    },
                ));
                aligned = Some(r.aligned.clone());
                origin = "MusicBrainz";
            }
        }
        let mut messages = d.messages;
        if found.is_empty() {
            messages.push(if d.busy {
                tr!(
                    "MusicBrainz сейчас перегружен и не ответил, а в Audible подходящего издания нет. Повторите поиск через минуту или спросите ChatGPT ниже.",
                    "MusicBrainz is busy and did not answer, and Audible has no matching edition. Search again in a minute or ask ChatGPT below."
                )
            } else {
                tr!(
                    "В Audible и MusicBrainz нет издания с подходящими длительностями. Спросите ChatGPT ниже.",
                    "Audible and MusicBrainz have no edition with matching durations. Ask ChatGPT below."
                )
            }.into());
            self.found = Some(messages.join(" "));
            return;
        }
        let ids: HashSet<String> = found
            .iter()
            .filter_map(|c| c["id"].as_str().map(String::from))
            .collect();
        let mut all: Vec<Value> = self
            .result
            .iter()
            .flat_map(|r| &r.changes)
            .filter(|c| !ids.contains(&c.id))
            .map(|c| {
                let mut v = json!({"id":c.id,"value":c.value,"reason":c.reason,"source":c.source});
                for (k, x) in [
                    ("position", c.position.map(|p| json!(p))),
                    ("duration", c.duration.map(|p| json!(p))),
                    ("basis", c.basis.clone().map(|p| json!(p))),
                ] {
                    if let Some(x) = x {
                        v[k] = x;
                    }
                }
                v
            })
            .collect();
        all.extend(found);
        let mut raw = json!({"v":1,"request":self.request["request"],"revision":self.request["revision"],
            "batch":self.request["batch"],"count":self.request["count"],"changes":all});
        if let Some(a) = &d.audible {
            raw["asin"] = json!(a.asin);
        }
        if let Some(note) = self.result.as_ref().and_then(|r| r.note.clone()) {
            raw["note"] = json!(note);
        }
        if let Some(al) = &aligned {
            let order = al.iter().filter(|x| !x.timed).count();
            messages.insert(
                0,
                crate::trf!(
                    "{}: все {} дорожек сопоставлены по длительности, только по порядку — {}.",
                    "{}: all {} tracks matched by duration, {} by order only.",
                    origin,
                    self.layout.len(),
                    order
                ),
            );
        }
        self.review(b, &raw.to_string(), Some(messages.join(" ")), None);
    }
    fn listen(&mut self, b: &Book) {
        let (tx, rx) = std::sync::mpsc::channel();
        let language = self.request["book"]["language"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let starts = crate::listen::starts(b, &self.layout);
        let progress = std::sync::Arc::new(crate::listen::Progress::default());
        self.listening = Some(progress.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Found::Heard(crate::listen::listen(
                &language, starts, &progress,
            )));
        });
        self.lookup = Some(rx);
        self.found = None;
    }
    fn build(&mut self, b: &Book, new: bool) {
        self.found = None;
        self.heard.clear();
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
                    self.listening = None;
                    match found {
                        Found::Direct(d) => self.use_direct(b, *d),
                        Found::Litres(text) => self.found = Some(text),
                        Found::Heard(Ok(heard)) => {
                            self.found = Some(crate::trf!(
                                "Распознано начало {} из {} глав. Услышанное показано в строках предложений.",
                                "Heard the opening of {} of {} chapters. What was heard is shown next to each suggestion.",
                                heard.len(),
                                self.layout.len()
                            ));
                            self.heard = heard;
                        }
                        Found::Heard(Err(e)) => self.found = Some(e),
                    }
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(200))
                }
                Err(TryRecvError::Disconnected) => {
                    self.lookup = None;
                    self.listening = None;
                }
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
                ui.label(RichText::new(tr!("Найти метаданные", "Find metadata")).font(serif(26.)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let button = ui.button("×");
                    name(&button, tr!("Закрыть", "Close"));
                    if button.clicked() {
                        open = false
                    }
                });
            });
            ui.label(RichText::new(tr!(
                "Предложения могут быть неполными или ошибочными. Проверяйте каждое перед применением.",
                "Suggestions can be incomplete or wrong. Check each one before applying."
            )).color(MUTED));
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
            if self.lookup.is_some() {
                if let Some(p) = &self.listening {
                    use std::sync::atomic::Ordering::Relaxed;
                    let (done, total) = (p.done.load(Relaxed), p.total.load(Relaxed).max(1));
                    let text = if p.recognising.load(Relaxed) {
                        if done == 0 {
                            tr!("Распознаю речь… При первом запуске macOS может скачивать модель", "Recognising speech… On first use macOS may download the model").to_string()
                        } else {
                            crate::trf!("Распознано глав: {} из {}", "Recognised {} of {} chapters", done, total)
                        }
                    } else {
                        crate::trf!("Вырезаю начало глав: {} из {}", "Cutting chapter openings: {} of {}", done, total)
                    };
                    let bar = ui.add(ProgressBar::new(done as f32 / total as f32).text(&text).animate(true));
                    name(&bar, &text);
                } else {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr!("Ищем издание в Audible и MusicBrainz…", "Searching Audible and MusicBrainz…"));
                    });
                }
            }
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
                    if let Some(found) = &self.found {
                        ui.label(found);
                    }
                    let force = self.ask || self.pending.is_some() || self.problem.is_some() || self.error
                        || !self.states.is_empty() || (self.lookup.is_none() && self.found.is_some());
                    let mut header = CollapsingHeader::new(RichText::new(tr!("Спросить ChatGPT · эксперимент", "Ask ChatGPT · experimental")).font(bold(15.)))
                        .id_salt("chatgpt")
                        .default_open(force);
                    if force {
                        header = header.open(Some(true));
                    }
                    header.show(ui, |ui| {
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
                                let text = ui.add(TextEdit::multiline(&mut self.prompt.as_str()).desired_width(f32::INFINITY));
                                name(&text, tr!("Текст запроса", "Request text"));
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
                                let reply = ui.add(TextEdit::multiline(&mut self.manual).hint_text(tr!("Ответ ChatGPT", "ChatGPT reply")).desired_rows(4).desired_width(f32::INFINITY));
                                name(&reply, tr!("Ответ ChatGPT", "ChatGPT reply"));
                                if ui.add_enabled(!self.manual.trim().is_empty() && self.pending.is_none(), Button::new(tr!("Сравнить", "Preview"))).clicked() {
                                    self.problem = None;
                                    self.chained = false;
                                    self.paste(b);
                                    // A reply cut off for length means the request
                                    // was too large: halve the part and ask again.
                                    let cut = serde_json::from_str::<Value>(self.manual.trim()).err().is_some_and(|e| e.is_eof())
                                        && self.manual.contains("\"changes\"");
                                    if self.error && cut && part.len() > 1 {
                                        if let Some(groups) = halve(&self.pages(), self.batch) {
                                            let batch = self.batch;
                                            self.regroup(b, groups, batch);
                                            self.manual.clear();
                                            self.found = Some(tr!(
                                                "Ответ ChatGPT оборвался: запрос был слишком длинным. BookSplice разделил его на части поменьше — скопируйте новый запрос.",
                                                "ChatGPT's reply was cut off: the request was too long. BookSplice split it into smaller parts. Copy the new request."
                                            ).into());
                                        }
                                    }
                                }
                            });
                        if let Some(problem) = self.problem {
                            ui.colored_label(Color32::DARK_RED,problem);
                        }
                        if self.error {
                            ui.colored_label(Color32::DARK_RED,tr!("Неверный или неполный ответ. Повторите поиск.", "Invalid or incomplete reply. Try again."));
                        }
                    });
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
                      crate::theme::columns(ui, 3, |cols| {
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
                            crate::theme::columns(ui, 3, |cols| {
                                cols[0].add_enabled_ui(allowed, |ui| {
                                    ui.checkbox(&mut c.selected, RichText::new(&label).font(bold(14.)));
                                    ui.label(if old.is_empty() { "—" } else { old });
                                });
                                cols[1].add_enabled_ui(allowed, |ui| {
                                    let value = ui.add(TextEdit::multiline(&mut c.value).desired_rows(1).desired_width(f32::INFINITY).margin(Margin::same(8)).char_limit(250));
                                    name(&value, &format!("{}: {label}", tr!("Новое значение", "New value")));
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
                                if let Some(heard) = self.heard.get(&c.id) {
                                    let short: String = heard.chars().take(140).collect();
                                    cols[2].label(RichText::new(format!("{} «{short}»", tr!("Слышно в начале:", "Heard at the start:"))).size(14.));
                                }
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
                    // A ChatGPT search that never started has nothing left to
                    // do once every track is done some other way, for example
                    // with Find without ChatGPT. Stop it so the window closes.
                    if self.queue.is_empty()
                        && self.unfinished().is_empty()
                        && self.pending.as_ref().is_some_and(|p| {
                            matches!(p.stage, crate::desktop::Stage::Starting | crate::desktop::Stage::Waiting)
                        })
                    {
                        self.pending = None;
                    }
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
                    self.start(b);
                    self.auto = false;
                }
                // Received parts must be reviewed or skipped before the layout changes.
                // Audible chapters with durations; LitRes confirms Russian editions.
                if !changed && self.queue.is_empty() && self.request.is_object() {
                    let busy = self.lookup.is_some();
                    if ui
                        .add_enabled(!busy, Button::new(tr!("Искать в Audible и MusicBrainz", "Search Audible and MusicBrainz")))
                        .on_hover_text(tr!(
                            "Ищет издание Audible по ASIN из ответа или тегов, иначе в каталоге Audible по названию, автору и длительности, затем в MusicBrainz. Главы сопоставляются с дорожками по длительности.",
                            "Looks up the Audible edition by the ASIN from the reply or tags, otherwise in the Audible catalog by title, author and runtime, then in MusicBrainz. Chapters are matched to tracks by duration."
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
                    if self.result.is_some()
                        && crate::listen::helper().is_some()
                        && ui
                            .add_enabled(!busy, Button::new(tr!("Послушать начало глав (эксперимент)", "Listen to chapter openings (experiment)")))
                            .on_hover_text(tr!(
                                "Распознаёт первые 12 секунд каждой главы на этом Mac (macOS 26+), чтобы сверить предложенные названия со звуком. Звук не покидает компьютер.",
                                "Recognises the first 12 seconds of each chapter on this Mac (macOS 26+) to check suggested titles against the audio. Audio never leaves the computer."
                            ))
                            .clicked()
                    {
                        self.listen(b)
                    }
                    if self.result.is_some()
                        && self.pending.is_none()
                        && ui
                            .add_enabled(!busy, Button::new(tr!("Спросить ChatGPT (эксперимент)", "Ask ChatGPT (experimental)")))
                            .on_hover_text(tr!(
                                "Если каталоги не нашли нужное издание. Невыбранные предложения будут закрыты.",
                                "When the catalogs did not find the right edition. Unselected suggestions are closed."
                            ))
                            .clicked()
                    {
                        self.result = None;
                        self.notice = None;
                        self.found = None;
                        self.ask = true;
                    }
                }
                if !changed && self.pending.is_none() && self.queue.is_empty() {
                    let open = self.to_ask();
                    if !self.states.is_empty() && !open.is_empty()
                        && ui.button(format!("{} ({})", tr!("Дозапросить оставшиеся", "Request remaining"), open.len())).clicked()
                    {
                        self.regroup(b, vec![open], 0);
                    }
                }
                if !changed && self.pending.is_none() && self.queue.is_empty() && page_count > 1 {
                    let previous = ui.add_enabled(self.batch > 0, Button::new("‹"));
                    name(&previous, tr!("Предыдущая часть", "Previous part"));
                    if previous.clicked() {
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
    let (json, skipped, _) = expand(&raw, &q).unwrap();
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
    // Credits at the ends are skipped; page numbers place entries over the whole book.
    let mut whole = q.clone();
    whole["count"] = json!(10);
    whole["book"]["language"] = json!("en");
    whole["chapters"] = json!((0..10)
        .map(|i| {
            let mut c = json!({"position":i+1,"id":format!("c{i}-0"),"seconds":if i == 0 || i == 9 {30} else {1000}});
            if i == 0 {
                c["name"] = json!("Opening Credits");
            }
            c
        })
        .collect::<Vec<_>>());
    let mut toc = json!({"v":1,"request":q["request"],"revision":q["revision"],"batch":1,"count":10,
        "contentsSource":"https://example.org/toc","changes":[]});
    toc["contents"] = json!((1..=8).map(|i| format!("Chapter {i}")).collect::<Vec<_>>());
    let (raw, _, mode) = expand(&toc.to_string(), &whole).unwrap();
    assert_eq!(mode, Some("credits"));
    let r = parse(&raw, &whole).unwrap();
    assert_eq!(r.changes.len(), 8);
    assert_eq!(r.changes[0].value, "Chapter 1");
    toc["contents"] = json!(["A", "B", "C", "D", "E"]);
    toc["contentsPages"] = json!([1, 10, 40, 41, 70]);
    toc["contentsEnd"] = json!(100);
    let (raw, _, mode) = expand(&toc.to_string(), &whole).unwrap();
    assert_eq!(mode, Some("pages"));
    let values: Vec<String> = parse(&raw, &whole)
        .unwrap()
        .changes
        .into_iter()
        .map(|c| c.value)
        .collect();
    assert_eq!(
        values,
        [
            "A … B",
            "B (continued)",
            "B (continued)",
            "C … D",
            "D (continued)",
            "E",
            "E (continued)",
            "E (continued)"
        ]
    );
    toc["contentsEnd"] = json!(70);
    assert_eq!(expand(&toc.to_string(), &whole).unwrap().2, None);
}
