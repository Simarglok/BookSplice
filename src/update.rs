// Desktop updates from GitHub Releases. There are two separate channels: stable
// builds follow stable releases, beta builds follow betas, and neither ever
// becomes the other. Nothing is downloaded until the user
// asks. The archive is checked against the release's SHA256.txt, then the
// app is replaced and restarted. Sources: the GitHub API and release assets.
use serde_json::Value;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    thread,
};

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
// BOOKSPLICE_UPDATE_FROM pretends an older version, to test updating.
fn installed() -> String {
    std::env::var("BOOKSPLICE_UPDATE_FROM").unwrap_or_else(|_| CURRENT.into())
}
const REPO: &str = "Simarglok/BookSplice";

// "0.4.0" is newer than "0.4.0-beta.27".
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
pub struct Version {
    core: (u64, u64, u64),
    stable: bool,
    beta: u64,
}
pub fn parse(s: &str) -> Option<Version> {
    let s = s.trim().trim_start_matches('v');
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let mut n = core.split('.').map(|x| x.parse::<u64>().ok());
    let core = (n.next()??, n.next()??, n.next()??);
    if n.next().is_some() {
        return None;
    }
    let beta = match pre {
        None => 0,
        Some(p) => p.strip_prefix("beta.")?.parse().ok()?,
    };
    Some(Version {
        core,
        stable: pre.is_none(),
        beta,
    })
}
// Shown next to the name: "0.4.0" or "0.4.0 beta 27".
pub fn label(s: &str) -> String {
    s.replacen("-beta.", " beta ", 1)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub page: String,
    pub asset: String,
    pub sums: String,
    pub name: String,
}
fn asset_suffix() -> &'static str {
    if cfg!(windows) {
        "Windows-x64.zip"
    } else {
        "macOS-arm64.zip"
    }
}
// The newest release this build may update to.
pub fn pick(list: &Value, current: &str, suffix: &str) -> Option<Release> {
    let now = parse(current)?;
    let mut best: Option<(Version, Release)> = None;
    for r in list.as_array()? {
        if r["draft"].as_bool() == Some(true) {
            continue;
        }
        let Some(tag) = r["tag_name"].as_str() else {
            continue;
        };
        let Some(v) = parse(tag) else { continue };
        // Each build stays in its own channel, even when the other is newer.
        if now.stable != v.stable || v <= now {
            continue;
        }
        if best.as_ref().is_some_and(|(b, _)| *b >= v) {
            continue;
        }
        let assets = r["assets"].as_array();
        let url = |f: &dyn Fn(&str) -> bool| {
            assets?.iter().find_map(|a| {
                let name = a["name"].as_str()?;
                f(name).then(|| {
                    (
                        name.to_string(),
                        a["browser_download_url"].as_str().map(str::to_string),
                    )
                })
            })
        };
        let Some((name, Some(asset))) = url(&|n| n.ends_with(suffix)) else {
            continue;
        };
        let Some((_, Some(sums))) = url(&|n| n == "SHA256.txt") else {
            continue;
        };
        if !asset.starts_with("https://github.com/") || !sums.starts_with("https://github.com/") {
            continue;
        }
        best = Some((
            v,
            Release {
                version: tag.trim_start_matches('v').into(),
                page: r["html_url"].as_str().unwrap_or("").into(),
                asset,
                sums,
                name,
            },
        ));
    }
    best.map(|(_, r)| r)
}

pub fn check() -> Result<Option<Release>, ()> {
    let (data, _) = crate::covers::request(
        &format!("https://api.github.com/repos/{REPO}/releases?per_page=30"),
        8 << 20,
    )
    .ok_or(())?;
    let list: Value = serde_json::from_slice(&data).map_err(|_| ())?;
    Ok(pick(&list, &installed(), asset_suffix()))
}

fn curl() -> PathBuf {
    #[cfg(windows)]
    return PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default())
        .join("System32/curl.exe");
    #[cfg(not(windows))]
    PathBuf::from("/usr/bin/curl")
}
// Release assets redirect to GitHub's download host.
fn download(url: &str, out: &Path, limit: u64) -> Result<(), String> {
    let ok = crate::install::command(curl())
        .args([
            "-q",
            "--silent",
            "--globoff",
            "--fail",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "900",
            "--max-filesize",
            &limit.to_string(),
            "--user-agent",
            "BookSplice-updater",
            "--output",
        ])
        .arg(out)
        .arg("--")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if ok.success() {
        Ok(())
    } else {
        Err(crate::tr!(
            "Не удалось скачать обновление",
            "Could not download the update"
        )
        .into())
    }
}

pub fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0)
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    let mut w = [0u32; 64];
    for chunk in msg.chunks(64) {
        for (i, b) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y)
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

// Download the archive and check it against SHA256.txt of the same release.
fn fetch(r: &Release, dir: &Path) -> Result<PathBuf, String> {
    let zip = dir.join(&r.name);
    let sums = dir.join("SHA256.txt");
    download(&r.sums, &sums, 1 << 16)?;
    download(&r.asset, &zip, 400 << 20)?;
    let list = std::fs::read_to_string(&sums).map_err(|e| e.to_string())?;
    let want = list.lines().find_map(|l| {
        let (hash, name) = l.split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == r.name).then(|| hash.to_ascii_lowercase())
    });
    let mut data = vec![];
    std::fs::File::open(&zip)
        .and_then(|mut f| f.read_to_end(&mut data))
        .map_err(|e| e.to_string())?;
    if want.as_deref() != Some(sha256(&data).as_str()) {
        return Err(crate::tr!(
            "Контрольная сумма обновления не совпала, оно не установлено",
            "The update checksum did not match, so it was not installed"
        )
        .into());
    }
    Ok(zip)
}

// The running .app bundle, if this is one.
#[cfg(target_os = "macos")]
fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let app = exe.parent()?.parent()?.parent()?;
    (app.extension()? == "app").then(|| app.to_path_buf())
}
pub fn installable() -> bool {
    #[cfg(target_os = "macos")]
    return bundle().is_some();
    #[cfg(windows)]
    return std::env::current_exe().is_ok();
    #[allow(unreachable_code)]
    false
}

// macOS: unpack next to the app, check the signature, swap the bundles in
// place and start the new one after this process exits.
#[cfg(target_os = "macos")]
fn install(r: &Release, relaunch: bool) -> Result<(), String> {
    use std::process::Command;
    let old = bundle().ok_or("not an app bundle")?;
    let parent = old.parent().ok_or("no folder")?.to_path_buf();
    let stage = parent.join(format!(".booksplice-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir(&stage).map_err(|_| {
        crate::tr!(
            "Нет прав на запись в папку приложения. Скачайте обновление со страницы релиза.",
            "No permission to write to the app folder. Download the update from the release page."
        )
        .to_string()
    })?;
    let result = (|| {
        let zip = fetch(r, &stage)?;
        let unpacked = stage.join("new");
        let ok = Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(&zip)
            .arg(&unpacked)
            .status()
            .is_ok_and(|s| s.success());
        let app = std::fs::read_dir(&unpacked)
            .ok()
            .and_then(|d| {
                d.flatten()
                    .map(|e| e.path())
                    .find(|p| p.extension().is_some_and(|e| e == "app"))
            })
            .filter(|_| ok)
            .ok_or("archive has no app")?;
        let signed = Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&app)
            .status()
            .is_ok_and(|s| s.success());
        if !signed {
            return Err("signature check failed".to_string());
        }
        // The old bundle goes into the stage folder, which is removed after
        // the restart. The new one takes exactly its place, so an update never
        // touches another app in the same folder.
        std::fs::rename(&old, stage.join("old.app")).map_err(|e| e.to_string())?;
        if let Err(e) = std::fs::rename(&app, &old) {
            let _ = std::fs::rename(stage.join("old.app"), &old);
            return Err(e.to_string());
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&stage);
        return Err(e);
    }
    Command::new("/bin/sh")
        .args([
            "-c",
            if relaunch {
                "while kill -0 \"$2\" 2>/dev/null; do sleep 0.2; done; /usr/bin/open \"$0\"; rm -rf \"$1\""
            } else {
                "while kill -0 \"$2\" 2>/dev/null; do sleep 0.2; done; rm -rf \"$1\""
            },
        ])
        .arg(&old)
        .arg(&stage)
        .arg(std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

// Windows: files of a running program cannot be replaced, so a PowerShell
// script waits for BookSplice to exit, unpacks the checked archive over the
// app folder and starts it again.
#[cfg(windows)]
fn install(r: &Release, relaunch: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("no folder")?.to_path_buf();
    let stage = std::env::temp_dir().join(format!("booksplice-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    let zip = fetch(r, &stage).inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&stage);
    })?;
    let script = stage.join("update.ps1");
    std::fs::write(
        &script,
        r#"param([int]$Id, [string]$Zip, [string]$Dest, [string]$Stage, [int]$Relaunch)
$ErrorActionPreference = 'Stop'
Wait-Process -Id $Id -ErrorAction SilentlyContinue
$new = Join-Path $Stage 'new'
try {
  Expand-Archive -LiteralPath $Zip -DestinationPath $new -Force
  $top = Get-ChildItem -LiteralPath $new -Directory | Select-Object -First 1
  if (-not (Test-Path -LiteralPath (Join-Path $top.FullName 'BookSplice.exe'))) { throw 'no BookSplice.exe' }
  Copy-Item -Path (Join-Path $top.FullName '*') -Destination $Dest -Recurse -Force
} finally {
  if ($Relaunch) { Start-Process -FilePath (Join-Path $Dest 'BookSplice.exe') -WorkingDirectory $Dest }
}
Remove-Item -LiteralPath $Stage -Recurse -Force -ErrorAction SilentlyContinue
"#,
    )
    .map_err(|e| e.to_string())?;
    let root = std::env::var_os("SystemRoot").ok_or("no SystemRoot")?;
    crate::install::command(
        PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe"),
    )
    .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
    .arg(&script)
    .arg("-Id")
    .arg(std::process::id().to_string())
    .arg("-Zip")
    .arg(&zip)
    .arg("-Dest")
    .arg(&dir)
    .arg("-Stage")
    .arg(&stage)
    .arg("-Relaunch")
    .arg(if relaunch { "1" } else { "0" })
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .spawn()
    .map_err(|e| e.to_string())?;
    Ok(())
}
#[cfg(not(any(target_os = "macos", windows)))]
fn install(_: &Release, _: bool) -> Result<(), String> {
    Err("unsupported".into())
}

pub fn open(link: &str) {
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        let _ = crate::install::command(PathBuf::from(root).join("System32/rundll32.exe"))
            .arg("url.dll,FileProtocolHandler")
            .arg(link)
            .spawn();
    }
    #[cfg(not(windows))]
    let _ = std::process::Command::new("/usr/bin/open")
        .arg(link)
        .spawn();
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Checking,
    Current,
    Offline,
    Available(Release),
    Installing(Release),
    Failed(Release, String),
    // Installed: quit so the new version can start.
    Restart,
}
#[derive(Clone)]
pub struct Updater(Arc<Mutex<State>>);
impl Updater {
    pub fn start(ctx: eframe::egui::Context) -> Self {
        let s = Arc::new(Mutex::new(State::Checking));
        let t = s.clone();
        thread::spawn(move || {
            let next = match check() {
                Ok(Some(r)) => State::Available(r),
                Ok(None) => State::Current,
                Err(()) => State::Offline,
            };
            *t.lock().unwrap() = next;
            ctx.request_repaint();
        });
        Self(s)
    }
    #[cfg(test)]
    pub fn fixed(state: State) -> Self {
        Self(Arc::new(Mutex::new(state)))
    }
    pub fn state(&self) -> State {
        self.0.lock().unwrap().clone()
    }
    pub fn install(&self, r: Release, ctx: eframe::egui::Context) {
        *self.0.lock().unwrap() = State::Installing(r.clone());
        let t = self.0.clone();
        thread::spawn(move || {
            let next = match install(&r, true) {
                Ok(()) => State::Restart,
                Err(e) => State::Failed(r, e),
            };
            *t.lock().unwrap() = next;
            ctx.request_repaint();
        });
    }
}

// `BookSplice --update` updates from the terminal without restarting.
pub fn run_cli() -> i32 {
    match check() {
        Err(()) => {
            eprintln!("Could not reach GitHub");
            1
        }
        Ok(None) => {
            println!("BookSplice {} is up to date", installed());
            0
        }
        Ok(Some(r)) => {
            println!("Updating BookSplice {} to {}…", installed(), r.version);
            match install(&r, false) {
                Ok(()) => {
                    println!("Installed {}. Start BookSplice again to use it.", r.version);
                    0
                }
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            }
        }
    }
}

#[test]
fn versions_and_release_choice() {
    assert!(parse("0.4.0").unwrap() > parse("0.4.0-beta.27").unwrap());
    assert!(parse("v0.4.0-beta.27").unwrap() > parse("0.4.0-beta.9").unwrap());
    assert!(parse("0.4.1-beta.1").unwrap() > parse("0.4.0").unwrap());
    assert!(parse("0.4.0-rc.1").is_none());
    assert_eq!(label("0.4.0-beta.27"), "0.4.0 beta 27");
    let rel = |tag: &str, pre: bool, name: &str| {
        serde_json::json!({
            "tag_name": tag, "prerelease": pre, "draft": false,
            "html_url": format!("https://github.com/{REPO}/releases/tag/{tag}"),
            "assets": [
                {"name": name, "browser_download_url": format!("https://github.com/{REPO}/releases/download/{tag}/{name}")},
                {"name": "SHA256.txt", "browser_download_url": format!("https://github.com/{REPO}/releases/download/{tag}/SHA256.txt")},
            ]
        })
    };
    let list = serde_json::json!([
        rel(
            "v0.4.1-beta.1",
            true,
            "BookSplice-0.4.1-beta.1-macOS-arm64.zip"
        ),
        rel("v0.4.0", false, "BookSplice-macOS-arm64.zip"),
        rel("v0.3.0", false, "BookSplice-macOS-arm64.zip"),
    ]);
    let s = "macOS-arm64.zip";
    assert_eq!(
        pick(&list, "0.4.0-beta.27", s).unwrap().version,
        "0.4.1-beta.1"
    );
    assert_eq!(pick(&list, "0.3.0", s).unwrap().version, "0.4.0");
    assert_eq!(
        pick(&list, "0.3.0", s).unwrap().name,
        "BookSplice-macOS-arm64.zip"
    );
    assert!(pick(&list, "0.4.0", s).is_none());
    // A beta stays a beta when only a newer stable release is out.
    let stable_only = serde_json::json!([
        rel("v0.4.0", false, "BookSplice-macOS-arm64.zip"),
        rel(
            "v0.4.0-beta.27",
            true,
            "BookSplice-0.4.0-beta.27-macOS-arm64.zip"
        ),
    ]);
    assert!(pick(&stable_only, "0.4.0-beta.27", s).is_none());
    assert_eq!(
        pick(&stable_only, "0.4.0-beta.26", s).unwrap().version,
        "0.4.0-beta.27"
    );
    assert!(pick(&list, "0.3.0", "Windows-x64.zip").is_none());
    assert_eq!(
        sha256(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256(&[b'a'; 1000]),
        "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
    );
}
