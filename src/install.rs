// Install via the client's supported commands. Never edit the user's config directly.
use crate::tr;
use serde_json::Value;
use std::{path::PathBuf, process::Command, sync::mpsc};

pub fn command(path: impl AsRef<std::ffi::OsStr>) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new(path);
        c.creation_flags(0x08000000);
        c
    }
    #[cfg(not(windows))]
    Command::new(path)
}
fn home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            Some(
                PathBuf::from(std::env::var_os(if cfg!(windows) {
                    "USERPROFILE"
                } else {
                    "HOME"
                })?)
                .join(".codex"),
            )
        })
}
pub const VERSION: &str = "0.2.1";
// Relays with the same major.minor speak the same tool protocol.
fn compatible(version: &str) -> bool {
    fn protocol(v: &str) -> Vec<&str> {
        v.splitn(3, '.').take(2).collect()
    }
    protocol(version) == protocol(VERSION)
}
/// The thin relay installed in ChatGPT, if its protocol matches.
pub fn installed_relay() -> Option<PathBuf> {
    let base = home()?.join("plugins/cache/booksplice-local/booksplice");
    let mut dirs: Vec<_> = base.read_dir().ok()?.flatten().map(|e| e.path()).collect();
    dirs.sort();
    dirs.into_iter().rev().find_map(|dir| {
        let file = dir.join("web/plugin/relay.mjs");
        let manifest: Value =
            serde_json::from_slice(&std::fs::read(dir.join("plugin.json")).ok()?).ok()?;
        (file.is_file()
            && manifest["name"] == "booksplice"
            && manifest["version"].as_str().is_some_and(compatible))
        .then_some(file)
    })
}
/// Search sessions run from the app bundle, so app updates never need a plugin update.
pub fn owner() -> Option<PathBuf> {
    let file = resources()?.join("BookSplice-Runtime/owner/web/plugin/server.mjs");
    file.is_file().then_some(file)
}
/// ChatGPT Desktop in /Applications or ~/Applications.
#[cfg(not(windows))]
fn chatgpt() -> Option<PathBuf> {
    let user = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Applications"));
    [Some(PathBuf::from("/Applications")), user]
        .into_iter()
        .flatten()
        .map(|d| d.join("ChatGPT.app/Contents/Resources"))
        .find(|p| p.is_dir())
}
#[cfg(windows)]
fn find(exe: &str) -> Option<PathBuf> {
    let mut dirs = Vec::new();
    for var in ["ProgramFiles", "LOCALAPPDATA"] {
        if let Some(p) = std::env::var_os(var) {
            let p = PathBuf::from(p);
            for folder in [
                "nodejs",
                "ChatGPT/resources",
                "ChatGPT/resources/codex-cli/bin",
                "Programs/ChatGPT/resources/codex-cli/bin",
                "Microsoft/WindowsApps",
                "npm",
            ] {
                dirs.push(p.join(folder));
            }
        }
    }
    dirs.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    dirs.into_iter()
        .filter(|p| p.is_absolute())
        .map(|p| p.join(exe))
        .find(|p| p.is_file())
}
pub fn node() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        find("node.exe")
    }
    #[cfg(not(windows))]
    {
        let p = chatgpt()?.join("node");
        p.is_file().then_some(p)
    }
}
// Reuse a previously registered, byte-identical local catalog after moving the app.
// Reject extra files, links and different releases instead of replacing another source.
fn same_tree(a: &std::path::Path, b: &std::path::Path) -> std::io::Result<bool> {
    let meta = a.symlink_metadata()?;
    if meta.file_type() != b.symlink_metadata()?.file_type() {
        return Ok(false);
    }
    if meta.is_file() {
        return Ok(std::fs::read(a)? == std::fs::read(b)?);
    }
    if !meta.is_dir() {
        return Ok(false);
    }
    let mut count = 0;
    for entry in a.read_dir()? {
        let entry = entry?;
        if !same_tree(&entry.path(), &b.join(entry.file_name()))? {
            return Ok(false);
        }
        count += 1;
    }
    Ok(count == b.read_dir()?.count())
}
fn known_catalog(cli: &std::path::Path) -> Option<PathBuf> {
    let result = command(cli)
        .args(["plugin", "marketplace", "list", "--json"])
        .output()
        .ok()?;
    let json: Value = serde_json::from_slice(&result.stdout).ok()?;
    let row = json["marketplaces"].as_array()?.iter().find(|r| {
        r["name"] == "booksplice-local" && r["marketplaceSource"]["sourceType"] == "local"
    })?;
    let existing = PathBuf::from(row["root"].as_str()?);
    Some(existing)
}
fn cli() -> Option<PathBuf> {
    #[cfg(windows)]
    return find("codex.exe");
    #[cfg(not(windows))]
    Some(chatgpt()?.join("codex-cli/bin/codex")).filter(|p| p.is_file())
}
fn install() -> Result<(), &'static str> {
    #[cfg(windows)]
    let cli = find("codex.exe").ok_or(tr!(
        "Установите Codex CLI для Windows (codex.exe) и перезапустите BookSplice.",
        "Install Codex CLI for Windows (codex.exe) and restart BookSplice."
    ))?;
    #[cfg(not(windows))]
    let cli = cli().unwrap_or_default();
    if !cli.is_file() {
        return Err(tr!(
            "Установите ChatGPT Desktop в «Программы».",
            "Install ChatGPT Desktop in Applications."
        ));
    }
    if node().is_none() {
        return Err(tr!(
            "Не найден Node.js. Проверьте ChatGPT Desktop и Node.js.",
            "Node.js not found. Check ChatGPT Desktop and Node.js."
        ));
    }
    let missing = tr!(
        "Не найден каталог плагина. Распакуйте приложение целиком.",
        "Plugin catalog missing. Extract the complete application."
    );
    let catalog = resources().ok_or(missing)?.join("BookSplice-Local");
    if !catalog.join(".agents/plugins/marketplace.json").is_file() {
        return Err(missing);
    }
    let fail = tr!(
        "Не удалось установить плагин. Проверьте разрешения и версию ChatGPT Desktop.",
        "Installation failed. Check permissions and the ChatGPT Desktop version."
    );
    let previous = known_catalog(&cli);
    let mut source = &catalog;
    let mut switching = false;
    if let Some(old) = &previous {
        if old == &catalog || same_tree(&catalog, old).unwrap_or(false) {
            source = old;
        } else if can_upgrade(old, &catalog) {
            // Only a single-plugin BookSplice catalog matching the installed old
            // release can be migrated. Remove its registration, never its files.
            if !unregister(&cli) {
                return Err(fail);
            }
            switching = true;
        }
    }
    let result = register_and_install(&cli, source, fail);
    if result.is_err() && switching {
        if known_catalog(&cli).as_ref() == Some(&catalog) {
            unregister(&cli);
        }
        if let Some(old) = previous {
            let _ = register(&cli, &old);
        }
    }
    result
}
fn resources() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    Some(if cfg!(target_os = "macos") {
        dir.parent()?.join("Resources")
    } else {
        dir.to_owned()
    })
}
fn can_upgrade(old: &std::path::Path, new: &std::path::Path) -> bool {
    let manifest = ".agents/plugins/marketplace.json";
    if !same_tree(&old.join(manifest), &new.join(manifest)).unwrap_or(false) {
        return false;
    }
    let Some(home) = home() else { return false };
    let base = home.join("plugins/cache/booksplice-local/booksplice");
    [
        "0.1.3", "0.1.4", "0.1.5", "0.1.6", "0.1.7", "0.1.8", "0.1.9", "0.1.10", "0.1.11", "0.2.0",
    ]
    .iter()
    .any(|version| same_tree(&base.join(version), &old.join("plugins/booksplice")).unwrap_or(false))
}
fn register(cli: &std::path::Path, catalog: &std::path::Path) -> bool {
    command(cli)
        .args(["plugin", "marketplace", "add"])
        .arg(catalog)
        .arg("--json")
        .output()
        .is_ok_and(|o| o.status.success())
}
fn unregister(cli: &std::path::Path) -> bool {
    command(cli)
        .args([
            "plugin",
            "marketplace",
            "remove",
            "booksplice-local",
            "--json",
        ])
        .output()
        .is_ok_and(|o| o.status.success())
}
fn register_and_install(
    cli: &std::path::Path,
    catalog: &std::path::Path,
    fail: &'static str,
) -> Result<(), &'static str> {
    if !register(cli, catalog) {
        return Err(tr!(
            "Не удалось добавить каталог. Проверьте источник booksplice-local.",
            "Cannot add catalog. Check the booksplice-local source."
        ));
    }
    let result = command(cli)
        .args(["plugin", "add", "booksplice@booksplice-local", "--json"])
        .output()
        .map_err(|_| fail)?;
    if !result.status.success() || installed_relay().is_none() {
        return Err(fail);
    }
    let check = command(cli)
        .args([
            "plugin",
            "list",
            "--marketplace",
            "booksplice-local",
            "--json",
        ])
        .output()
        .map_err(|_| fail)?;
    let list: Value = serde_json::from_slice(&check.stdout).map_err(|_| fail)?;
    if !check.status.success()
        || !list["installed"].as_array().is_some_and(|rows| {
            rows.iter().any(|r| {
                r["pluginId"] == "booksplice@booksplice-local"
                    && r["version"] == VERSION
                    && r["enabled"] == true
                    && r["installed"] == true
            })
        })
    {
        return Err(fail);
    }
    Ok(())
}
/// Step-by-step checks for the Diagnostics section. Never changes anything.
pub type Report = Vec<(&'static str, bool, String)>;
pub fn diagnose() -> Report {
    let run = |p: &std::path::Path, arg: &str| {
        command(p)
            .arg(arg)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .chars()
                    .take(80)
                    .collect::<String>()
            })
    };
    let show = |p: &Option<PathBuf>| {
        p.as_ref()
            .map_or(String::new(), |p| p.display().to_string())
    };
    let mut rows = vec![];
    #[cfg(not(windows))]
    rows.push((
        tr!("ChatGPT Desktop", "ChatGPT Desktop"),
        chatgpt().is_some(),
        show(&chatgpt()),
    ));
    let cli = cli();
    let version = cli.as_deref().and_then(|c| run(c, "--version"));
    rows.push((
        tr!("Codex CLI", "Codex CLI"),
        version.is_some(),
        version.unwrap_or(show(&cli)),
    ));
    let node = node();
    let version = node.as_deref().and_then(|n| run(n, "--version"));
    rows.push(("Node.js", version.is_some(), version.unwrap_or(show(&node))));
    let catalog = cli.as_deref().and_then(known_catalog);
    rows.push((
        tr!("Каталог booksplice-local", "booksplice-local catalog"),
        catalog.is_some(),
        show(&catalog),
    ));
    let relay = installed_relay();
    let installed = relay.as_ref().and_then(|r| {
        r.ancestors()
            .nth(3)?
            .file_name()
            .map(|v| v.to_string_lossy().into_owned())
    });
    rows.push((
        tr!("Плагин установлен", "Plugin installed"),
        installed.is_some(),
        installed.unwrap_or_else(|| format!("{} {VERSION}", tr!("нужен", "need"))),
    ));
    let runtime = Runtime::check(false);
    rows.push((
        tr!("Плагин активен в ChatGPT", "Plugin active in ChatGPT"),
        runtime == Runtime::Active,
        match runtime {
            Runtime::Active => String::new(),
            Runtime::Stale(v) => v,
            Runtime::Unknown => tr!("не подтверждено", "not confirmed").into(),
        },
    ));
    rows.push((
        tr!("Файлы поиска в приложении", "Search files in the app"),
        owner().is_some(),
        show(&owner()),
    ));
    let free = std::net::TcpListener::bind("127.0.0.1:37855").is_ok();
    rows.push((
        tr!("Порт 37855 свободен", "Port 37855 free"),
        free,
        if free {
            String::new()
        } else {
            tr!(
                "занят: идёт поиск или открыта другая копия BookSplice",
                "busy: a search is running or another BookSplice window is open"
            )
            .into()
        },
    ));
    rows
}
#[derive(Default, Debug, PartialEq)]
enum Runtime {
    #[default]
    Unknown,
    Active,
    Stale(String),
}
impl Runtime {
    fn parse(data: &[u8]) -> Self {
        let Ok(v) = serde_json::from_slice::<Value>(data) else {
            return Self::Unknown;
        };
        match (v["state"].as_str(), v["version"].as_str()) {
            (Some("active"), Some(ver)) if compatible(ver) => Self::Active,
            (Some("stale"), Some(ver))
                if !compatible(ver)
                    && ver.len() <= 24
                    && ver.bytes().all(|b| b.is_ascii_digit() || b == b'.') =>
            {
                Self::Stale(ver.to_owned())
            }
            _ => Self::Unknown,
        }
    }
    fn check(reload: bool) -> Self {
        let (Some(node), Some(dir)) = (node(), resources()) else {
            return Self::Unknown;
        };
        let mut c = command(node);
        c.arg(dir.join("BookSplice-Runtime/status.cjs"))
            .arg(VERSION);
        if reload {
            c.arg("reload");
        }
        c.output()
            .ok()
            .filter(|o| o.status.success())
            .map_or(Self::Unknown, |o| Self::parse(&o.stdout))
    }
}
#[derive(Default)]
pub struct Installer {
    running: Option<mpsc::Receiver<Result<Runtime, &'static str>>>,
    message: Option<&'static str>,
    runtime: Option<Runtime>,
    installing: bool,
    refresh_attempted: bool,
    diagnosing: Option<mpsc::Receiver<Report>>,
    report: Option<Report>,
}
impl Installer {
    pub fn invalidate(&mut self) {
        if self.running.is_none() {
            self.runtime = None;
            self.message = None;
        }
    }
    fn start(&mut self, ctx: eframe::egui::Context, install_now: bool, reload: bool) {
        let (tx, rx) = mpsc::channel();
        self.running = Some(rx);
        self.installing = install_now;
        self.refresh_attempted = reload;
        self.message = None;
        std::thread::spawn(move || {
            let result = if install_now { install() } else { Ok(()) };
            let _ = tx.send(result.map(|_| Runtime::check(reload)));
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ui: &mut eframe::egui::Ui) -> bool {
        let ready = installed_relay().is_some() && owner().is_some();
        if ready && self.running.is_none() && self.runtime.is_none() {
            self.start(ui.ctx().clone(), false, false);
        }
        if let Some(rx) = &self.running {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if self.installing {
                            tr!(
                                "Установка и проверка плагина…",
                                "Installing and checking plugin…"
                            )
                        } else {
                            tr!("Проверка плагина в ChatGPT…", "Checking plugin in ChatGPT…")
                        });
                    });
                    return false;
                }
                result => {
                    self.running = None;
                    match result {
                        Ok(Ok(status)) => self.runtime = Some(status),
                        e => {
                            self.runtime = Some(Runtime::Unknown);
                            self.message = Some(match e {
                                Ok(Err(msg)) => msg,
                                _ => tr!("Проверка прервана.", "Check interrupted."),
                            });
                        }
                    }
                }
            }
        }
        if ready {
            match &self.runtime {
                Some(Runtime::Active) => {
                    ui.label(tr!(
                        "В ChatGPT активен BookSplice 0.2",
                        "BookSplice 0.2 is active in ChatGPT"
                    ));
                }
                Some(Runtime::Stale(old)) => {
                    // Verified on ChatGPT 26.1212: a new chat starts the installed
                    // relay without a restart. Old chats cannot reach protocol 0.2.
                    ui.label(crate::trf!(
                        "Установлен BookSplice 0.2. Открытые ранее чаты используют {}. Поиск откроет новый чат с новой версией.",
                        "BookSplice 0.2 installed. Earlier chats use {}. The search opens a new chat with the new version.",
                        old
                    ));
                }
                _ => {
                    ui.label(tr!(
                        "Установлен BookSplice 0.2. Активная версия пока не подтверждена.",
                        "BookSplice 0.2 installed. Active version not yet verified."
                    ));
                }
            }
        } else {
            ui.label(tr!(
                "Для поиска нужен локальный плагин ChatGPT.",
                "Search requires a local ChatGPT plugin."
            ));
        }
        ui.horizontal_wrapped(|ui| {
            if ready
                && crate::theme::btn(ui, tr!("Проверить версию", "Check version"), false).clicked()
            {
                self.start(ui.ctx().clone(), false, false);
            }
            if crate::theme::btn(
                ui,
                if ready {
                    tr!("Переустановить", "Reinstall")
                } else {
                    tr!("Установить или обновить плагин", "Install or update plugin")
                },
                !ready,
            )
            .clicked()
            {
                self.start(ui.ctx().clone(), true, true);
            }
        });
        if let Some(msg) = self.message {
            ui.label(msg);
        }
        self.diagnostics(ui);
        ready && self.running.is_none()
    }
    fn diagnostics(&mut self, ui: &mut eframe::egui::Ui) {
        if let Some(rows) = self.diagnosing.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.diagnosing = None;
            self.report = Some(rows);
        }
        ui.collapsing(tr!("Диагностика", "Diagnostics"), |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.diagnosing.is_some() {
                    ui.spinner();
                } else if ui
                    .button(tr!("Проверить связь с ChatGPT", "Check ChatGPT connection"))
                    .clicked()
                {
                    let (tx, rx) = mpsc::channel();
                    let ctx = ui.ctx().clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(diagnose());
                        ctx.request_repaint();
                    });
                    self.diagnosing = Some(rx);
                }
                if let Some(rows) = &self.report {
                    if ui.button(tr!("Скопировать отчёт", "Copy report")).clicked()
                    {
                        let text = rows
                            .iter()
                            .map(|(k, ok, v)| format!("{} {k}: {v}", if *ok { "✓" } else { "✗" }))
                            .collect::<Vec<_>>()
                            .join("\n");
                        ui.ctx()
                            .copy_text(format!("BookSplice {}\n{text}", env!("CARGO_PKG_VERSION")));
                    }
                }
            });
            for (k, ok, v) in self.report.iter().flatten() {
                let color = if *ok {
                    eframe::egui::Color32::from_rgb(0, 100, 71)
                } else {
                    eframe::egui::Color32::DARK_RED
                };
                ui.colored_label(color, format!("{} {k} {v}", if *ok { "✓" } else { "✗" }));
            }
        });
    }
}
#[test]
fn distinguishes_active_and_installed() {
    assert_eq!(
        Runtime::parse(br#"{"state":"active","version":"0.2.0"}"#),
        Runtime::Active
    );
    assert_eq!(
        Runtime::parse(br#"{"state":"active","version":"0.2.7"}"#),
        Runtime::Active
    );
    assert_eq!(
        Runtime::parse(br#"{"state":"stale","version":"0.1.11"}"#),
        Runtime::Stale("0.1.11".into())
    );
    assert_eq!(
        Runtime::parse(br#"{"state":"stale","version":"0.1.4"}"#),
        Runtime::Stale("0.1.4".into())
    );
    assert_eq!(Runtime::parse(br#"{"state":"unknown"}"#), Runtime::Unknown);
}
#[cfg(test)]
#[test]
#[ignore = "run in an isolated CODEX_HOME with bundled catalog"]
fn bundled_install() {
    assert!(std::env::var_os("CODEX_HOME").is_some());
    install().unwrap();
    install().unwrap();
}

#[cfg(test)]
#[test]
#[ignore = "requires a packaged runtime and a running ChatGPT with BookSplice"]
fn desktop_runtime() {
    let status = Runtime::check(false);
    eprintln!("Desktop plugin status: {status:?}");
    assert_ne!(status, Runtime::Unknown);
}
