//! Moves a file to the Trash (the Recycle Bin on Windows). Fails rather than
//! deleting it for good.
use std::path::Path;

#[cfg(target_os = "macos")]
pub fn trash(p: &Path) -> Result<(), String> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let path = NSString::from_str(p.to_str().ok_or("the path is not Unicode")?);
    let url = NSURL::fileURLWithPath(&path);
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| e.localizedDescription().to_string())
}

#[cfg(windows)]
pub fn trash(p: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::*;
    let p = std::path::absolute(p).map_err(|e| e.to_string())?;
    // The list of names ends with an empty one.
    let from: Vec<u16> = p.as_os_str().encode_wide().chain([0, 0]).collect();
    // SAFETY: all fields may be zero; `from` outlives the call.
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    // Windows asks first when the drive has no Recycle Bin.
    op.fFlags =
        (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_SILENT | FOF_NOERRORUI)
            as u16;
    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 {
        Err(format!("Recycle Bin error {code}"))
    } else if op.fAnyOperationsAborted != 0 || p.exists() {
        Err("the Recycle Bin did not take the file".into())
    } else {
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn trash(p: &Path) -> Result<(), String> {
    match std::process::Command::new("gio")
        .arg("trash")
        .arg("--")
        .arg(p)
        .status()
    {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(s.to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// Puts `tmp` in the place of `out`. A file already there goes to `trash`
/// first; if anything fails it is still there afterwards.
pub fn replace(
    tmp: &Path,
    out: &Path,
    trash: impl Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if !out.exists() {
        return std::fs::rename(tmp, out).map_err(|e| e.to_string());
    }
    let old = std::fs::read(out).map_err(|e| e.to_string())?;
    trash(out)?;
    std::fs::rename(tmp, out).map_err(|e| {
        let _ = std::fs::write(out, &old);
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replaces_or_leaves_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let [tmp, out, bin] = ["tmp", "out", "bin"].map(|n| dir.path().join(n));
        let moved = |p: &Path| std::fs::rename(p, &bin).map_err(|e| e.to_string());
        let text = |p: &Path| std::fs::read_to_string(p).unwrap();
        std::fs::write(&tmp, "1").unwrap();
        replace(&tmp, &out, |_| panic!("nothing to move")).unwrap();
        std::fs::write(&tmp, "2").unwrap();
        assert!(replace(&tmp, &out, |_| Err("full".into())).is_err());
        assert_eq!(text(&out), "1");
        replace(&tmp, &out, moved).unwrap();
        assert_eq!((text(&out), text(&bin)), ("2".into(), "1".into()));
        // The new file is gone: the old one is written back.
        assert!(replace(&tmp, &out, moved).is_err());
        assert_eq!(text(&out), "2");
    }
    #[test]
    #[cfg_attr(not(windows), ignore = "puts a file in the real Trash")]
    fn moves_to_the_trash() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("BookSplice trash test ё.txt");
        std::fs::write(&p, "test").unwrap();
        trash(&p).unwrap();
        assert!(!p.exists());
        assert!(trash(&p).is_err());
    }
}
