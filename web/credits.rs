#[path = "../src/credits.rs"]
mod credits;
use std::sync::Mutex;

static BUFFER: Mutex<[u8; 65536]> = Mutex::new([0; 65536]);

// Synchronous calls from one worker. Input is a sequence of NUL-separated
// tag names and values. The output uses the same buffer for the two roles.
#[no_mangle]
pub extern "C" fn buffer() -> *mut u8 {
    BUFFER.lock().unwrap().as_mut_ptr()
}

#[no_mangle]
pub extern "C" fn resolve(len: usize, mp4: bool) -> usize {
    let mut mem = BUFFER.lock().unwrap();
    let fields: Vec<_> = std::str::from_utf8(&mem[..len])
        .unwrap()
        .split('\0')
        .collect();
    let (author, narrator) = credits::resolve(
        |keys| {
            keys.iter()
                .find_map(|key| {
                    fields
                        .chunks_exact(2)
                        .find(|t| t[0].eq_ignore_ascii_case(key) && !t[1].is_empty())
                        .map(|t| t[1].to_owned())
                })
                .unwrap_or_default()
        },
        mp4,
    );
    let result = format!("{author}\0{narrator}");
    if result.len() > mem.len() {
        return 0;
    }
    mem[..result.len()].copy_from_slice(result.as_bytes());
    result.len()
}
