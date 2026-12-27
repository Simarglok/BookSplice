// WebAssembly entry points for src/epub.rs. One book at a time, called from
// the page. Text crosses the boundary as records: key \x1f value \x1e.
#[path = "../src/epub.rs"]
#[allow(dead_code)]
mod epub;
#[path = "../src/fb2.rs"]
#[allow(dead_code)]
mod fb2;
#[path = "../src/pack.rs"]
#[allow(dead_code)]
mod pack;
#[path = "../src/headings.rs"]
#[allow(dead_code)]
mod headings;
#[path = "../src/html.rs"]
mod html;
#[path = "../src/mobi.rs"]
#[allow(dead_code)]
mod mobi;
#[path = "../src/kfx.rs"]
#[allow(dead_code)]
mod kfx;
#[path = "../src/jxr.rs"]
#[allow(dead_code)]
mod jxr;
#[path = "../src/office.rs"]
#[allow(dead_code)]
mod office;
#[path = "../src/rtf.rs"]
#[allow(dead_code)]
mod rtf;
#[path = "../src/txt.rs"]
#[allow(dead_code)]
mod txt;
#[path = "../src/fb3.rs"]
#[allow(dead_code)]
mod fb3;
#[path = "../src/check.rs"]
#[allow(dead_code)]
mod check;
#[path = "../src/comic.rs"]
#[allow(dead_code)]
mod comic;
#[path = "../src/webpage.rs"]
#[allow(dead_code)]
mod webpage;
use std::sync::Mutex;

struct State {
    data: Vec<u8>,
    book: Option<epub::Book>,
    out: Vec<u8>,
}
static STATE: Mutex<State> = Mutex::new(State { data: vec![], book: None, out: vec![] });

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}
#[no_mangle]
pub extern "C" fn release(ptr: *mut u8, len: usize) {
    // SAFETY: ptr and len come from alloc.
    unsafe { drop(Vec::from_raw_parts(ptr, 0, len)) }
}
#[no_mangle]
pub extern "C" fn result_ptr() -> *const u8 {
    STATE.lock().unwrap().out.as_ptr()
}
#[no_mangle]
pub extern "C" fn result_len() -> usize {
    STATE.lock().unwrap().out.len()
}

fn records(pairs: &[(&str, String)]) -> Vec<u8> {
    let mut s = String::new();
    for (k, v) in pairs {
        s.push_str(k);
        s.push('\x1f');
        s.push_str(&v.replace(['\x1e', '\x1f'], " "));
        s.push('\x1e');
    }
    s.into_bytes()
}
fn meta_records(m: &epub::Meta) -> Vec<(&'static str, String)> {
    let mut r = vec![
        ("title", m.title.clone()),
        ("series", m.series.clone()),
        ("series_index", m.series_index.clone()),
        ("language", m.language.clone()),
        ("publisher", m.publisher.clone()),
        ("date", m.date.clone()),
        ("isbn", m.isbn.clone()),
        ("description", m.description.clone()),
    ];
    r.extend(m.authors.iter().map(|a| ("author", a.clone())));
    r.extend(m.subjects.iter().map(|a| ("subject", a.clone())));
    r
}

// Takes ownership of the bytes at ptr. Returns 0 or an error code; the
// result holds the book description or the error text.
#[no_mangle]
pub extern "C" fn open(
    ptr: *mut u8,
    len: usize,
    ru: bool,
    now: f64,
    name_ptr: *mut u8,
    name_len: usize,
) -> u32 {
    // SAFETY: ptr and len come from alloc and were filled by the caller.
    let data = unsafe { Vec::from_raw_parts(ptr, len, len) };
    let name = if name_len > 0 {
        // SAFETY: name_ptr and name_len come from alloc as well.
        String::from_utf8(unsafe { Vec::from_raw_parts(name_ptr, name_len, name_len) })
            .unwrap_or_default()
    } else {
        String::new()
    };
    let mut st = STATE.lock().unwrap();
    st.book = None;
    // FB2 and Kindle books are converted first; the page saves the result
    // as a new EPUB.
    let mut from = None;
    let data = match pack::to_epub(&data, &name, &fb2::iso_time(now.max(0.) as u64), ru) {
        Some(Ok((e, f))) => {
            from = Some(f);
            e
        }
        Some(Err(msg)) => {
            st.out = msg.into_bytes();
            st.data = vec![];
            return 5;
        }
        None => data,
    };
    match epub::open(&data) {
        Ok(b) => {
            let mut r = meta_records(&b.meta);
            if let Some(f) = from {
                r.push(("from", f.into()));
            }
            r.push(("size", data.len().to_string()));
            r.push(("version", b.version.clone()));
            r.push(("chapters", b.chapters.to_string()));
            if let Some(c) = &b.cover {
                r.push(("cover", c.media.clone()));
            }
            r.extend(b.toc.iter().map(|t| ("toc", format!("{} {}", t.depth, t.title))));
            // Better titles for the contents: the entry's place and the title.
            r.extend(
                headings::improve(&data, &b)
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, h)| Some(("heading", format!("{i} {}", h?)))),
            );
            r.extend(b.damaged.iter().map(|d| ("damaged", d.clone())));
            // The quick check, in both languages: kind, Russian, English.
            r.extend(
                check::check(&data, &b)
                    .into_iter()
                    .map(|i| ("issue", format!("{}\x1d{}\x1d{}", i.kind, i.ru, i.en))),
            );
            st.out = records(&r);
            st.book = Some(b);
            st.data = data;
            0
        }
        Err(e) => {
            st.out = e.message(ru).into_bytes();
            st.data = vec![];
            match e {
                epub::Error::NotZip => 1,
                epub::Error::Drm | epub::Error::Encrypted => 2,
                epub::Error::NoPackage => 3,
                epub::Error::Broken(_) => 4,
            }
        }
    }
}

// The current cover image, or nothing.
#[no_mangle]
pub extern "C" fn cover() -> usize {
    let mut st = STATE.lock().unwrap();
    let bytes = st.book.as_ref().and_then(|b| {
        let c = b.cover.as_ref()?;
        let e = b.entries.iter().find(|e| e.name == c.path)?;
        epub::read(&st.data, e).ok()
    });
    st.out = bytes.unwrap_or_default();
    st.out.len()
}

// Metadata records at meta_ptr; an optional new cover at cover_ptr with its
// media type in the "cover" record. Returns 0 and the new EPUB in the
// result, or an error code and its text.
#[no_mangle]
pub extern "C" fn save(meta_ptr: *mut u8, meta_len: usize, cover_ptr: *mut u8, cover_len: usize, ru: bool) -> u32 {
    // SAFETY: both buffers come from alloc and were filled by the caller.
    let meta = unsafe { Vec::from_raw_parts(meta_ptr, meta_len, meta_len) };
    let image = if cover_len > 0 {
        unsafe { Vec::from_raw_parts(cover_ptr, cover_len, cover_len) }
    } else {
        vec![]
    };
    let text = String::from_utf8_lossy(&meta);
    let mut m = epub::Meta::default();
    let mut media = String::new();
    let mut toc: Vec<String> = vec![];
    for rec in text.split('\x1e').filter(|r| !r.is_empty()) {
        let (k, v) = rec.split_once('\x1f').unwrap_or((rec, ""));
        let v = v.to_string();
        match k {
            "title" => m.title = v,
            "author" => m.authors.push(v),
            "series" => m.series = v,
            "series_index" => m.series_index = v,
            "language" => m.language = v,
            "publisher" => m.publisher = v,
            "date" => m.date = v,
            "isbn" => m.isbn = v,
            "description" => m.description = v,
            "subject" => m.subjects.push(v),
            "cover" => media = v,
            "toc" => toc.push(v),
            _ => {}
        }
    }
    let mut st = STATE.lock().unwrap();
    let Some(book) = st.book.clone() else {
        st.out = b"no book".to_vec();
        return 3;
    };
    let cover = (!image.is_empty()).then(|| (image.as_slice(), media.as_str()));
    let toc = (!toc.is_empty()).then_some(&toc[..]);
    let result = epub::save_checked(&st.data, &book, &epub::Change { meta: &m, cover, toc });
    match result {
        Ok(out) => {
            st.out = out;
            0
        }
        Err(e) => {
            st.out = e.message(ru).into_bytes();
            4
        }
    }
}
