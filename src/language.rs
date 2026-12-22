use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::atomic::{AtomicU8, Ordering},
};
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum Language {
    #[default]
    System,
    English,
    Russian,
}
static MODE: AtomicU8 = AtomicU8::new(0);
static SYSTEM_RU: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

#[cfg(any(not(windows), test))]
fn russian_tag(tag: &str) -> bool {
    tag.split(['-', '_', '.'])
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("ru"))
}
#[cfg(target_os = "macos")]
fn system_ru() -> bool {
    objc2_foundation::NSLocale::preferredLanguages()
        .firstObject()
        .is_some_and(|s| russian_tag(&s.to_string()))
}
#[cfg(windows)]
fn system_ru() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // SAFETY: Win32 returns the UI LANGID with no pointer arguments.
    let id = unsafe { GetUserDefaultUILanguage() };
    id & 0x3ff == 0x19
}
#[cfg(not(any(target_os = "macos", windows)))]
fn system_ru() -> bool {
    russian_tag(&std::env::var("LANG").unwrap_or_default())
}

fn settings() -> io::Result<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base =
        std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"));
    Ok(base
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?
        .join("BookSplice")
        .join("language"))
}
pub fn current() -> Language {
    match MODE.load(Ordering::Relaxed) {
        1 => Language::English,
        2 => Language::Russian,
        _ => Language::System,
    }
}
#[cfg(test)]
thread_local! {
    /// Lets one test switch languages without touching parallel tests.
    pub static TEST_RU: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}
pub fn ru() -> bool {
    #[cfg(test)]
    if let Some(ru) = TEST_RU.get() {
        return ru;
    }
    match current() {
        Language::English => false,
        Language::Russian => true,
        Language::System => *SYSTEM_RU.get_or_init(system_ru),
    }
}
/// Sets the language for this run only, without saving it (screenshots).
#[cfg(test)]
pub fn force(value: Language) {
    MODE.store(value as u8, Ordering::Relaxed);
}
fn decode(s: &str) -> Language {
    match s.trim() {
        "ru" => Language::Russian,
        "en" => Language::English,
        _ => Language::System,
    }
}
pub fn init() {
    SYSTEM_RU.get_or_init(system_ru);
    let pref = settings().and_then(fs::read_to_string).unwrap_or_default();
    MODE.store(decode(&pref) as u8, Ordering::Relaxed)
}
pub fn select(value: Language) -> io::Result<()> {
    MODE.store(value as u8, Ordering::Relaxed);
    let file = settings()?;
    let dir = file.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(match value {
        Language::System => b"system",
        Language::English => b"en",
        Language::Russian => b"ru",
    })?;
    temp.persist(file)?;
    Ok(())
}
#[macro_export]
macro_rules! tr {
    ($ru:literal,$en:literal) => {
        if $crate::language::ru() {
            $ru
        } else {
            $en
        }
    };
}
#[macro_export]
macro_rules! trf {($ru:literal,$en:literal $(,$arg:expr)* $(,)?)=>{if $crate::language::ru(){format!($ru $(,$arg)*)}else{format!($en $(,$arg)*)}}}
#[test]
fn preferences() {
    assert_eq!(decode(""), Language::System);
    assert_eq!(decode("unknown"), Language::System);
    assert_eq!(decode("en"), Language::English);
    assert_eq!(decode("ru"), Language::Russian);
    assert!(russian_tag("ru-RU"));
    assert!(russian_tag("ru_GE"));
    assert!(!russian_tag("en-RU"));
    assert!(!russian_tag("de"));
}
