// A new EPUB 3 from finished pages, shared by the FB2 and MOBI converters
// and the web app. The metadata goes through epub::save, so a converted book
// reads back like any edited one, and the result is verified.
use crate::epub::{self, Error, Meta};
use std::fmt::Write as _;

/// A table of contents entry: href is relative to OEBPS.
pub struct Toc {
    pub title: String,
    pub href: String,
    pub depth: usize,
}
/// A file inside OEBPS.
pub struct Item {
    pub path: String,
    pub media: String,
    pub bytes: Vec<u8>,
}
pub struct Pack {
    pub uid: String,
    pub lang: String,
    pub meta: Meta,
    pub modified: String,
    /// XHTML pages in reading order.
    pub pages: Vec<Item>,
    /// Pictures, styles and fonts.
    pub files: Vec<Item>,
    /// The path of the cover picture among the files.
    pub cover: Option<String>,
    /// A page that shows the cover, read first.
    pub cover_page: Option<String>,
    pub toc: Vec<Toc>,
}

/// The EPUB. `wrap` turns the body of the navigation page into a page.
pub fn build(p: Pack, wrap: &dyn Fn(&str) -> String) -> Result<Vec<u8>, Error> {
    let Pack {
        uid,
        lang,
        meta,
        modified,
        pages,
        files,
        cover,
        cover_page,
        toc,
    } = p;
    let title = meta.title.clone();
    let mut manifest = String::new();
    let mut spine = String::new();
    let mut entries: Vec<(String, Vec<u8>)> = vec![];
    if let Some(c) = cover_page {
        entries.push(("OEBPS/cover.xhtml".into(), c.into_bytes()));
        manifest.push_str(
            "<item id=\"cover-page\" href=\"cover.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
        );
        spine.push_str("<itemref idref=\"cover-page\"/>\n");
    }
    for (k, page) in pages.into_iter().enumerate() {
        let id = format!("t{k}");
        let _ = writeln!(
            manifest,
            "<item id=\"{id}\" href=\"{}\" media-type=\"{}\"/>",
            epub::escape(&page.path),
            page.media
        );
        let _ = writeln!(spine, "<itemref idref=\"{id}\"/>");
        entries.push((format!("OEBPS/{}", page.path), page.bytes));
    }
    for (k, f) in files.into_iter().enumerate() {
        let is_cover = cover.as_deref() == Some(f.path.as_str());
        let _ = writeln!(
            manifest,
            "<item id=\"{}\" href=\"{}\" media-type=\"{}\"{}/>",
            if is_cover {
                "cover-image".to_string()
            } else {
                format!("f{k}")
            },
            epub::escape(&f.path),
            f.media,
            if is_cover {
                " properties=\"cover-image\""
            } else {
                ""
            }
        );
        entries.push((format!("OEBPS/{}", f.path), f.bytes));
    }

    // Navigation: nav.xhtml for EPUB 3 readers, toc.ncx for older ones.
    let mut nav = String::from("<nav epub:type=\"toc\" id=\"toc\"><ol>\n");
    let mut ncx = String::new();
    let base = toc.iter().map(|x| x.depth).min().unwrap_or(0);
    let mut level = 0;
    let mut open_li = [false; 64];
    let mut n_open = 0;
    for (k, e) in toc.iter().enumerate() {
        let d = (e.depth - base).min(level + 1).min(8);
        // Close deeper levels.
        while level > d {
            nav.push_str("</li></ol>\n");
            level -= 1;
        }
        if d > level {
            nav.push_str("<ol>\n");
            level = d;
        } else if open_li[level] {
            nav.push_str("</li>\n");
        }
        let _ = write!(
            nav,
            "<li><a href=\"{}\">{}</a>",
            epub::escape(&e.href),
            epub::escape(&e.title)
        );
        open_li[level] = true;
        // NCX: flat order with depth by nesting.
        while n_open > d {
            ncx.push_str("</navPoint>\n");
            n_open -= 1;
        }
        if n_open == d + 1 {
            ncx.push_str("</navPoint>\n");
            n_open -= 1;
        }
        let _ = writeln!(
            ncx,
            "<navPoint id=\"n{k}\" playOrder=\"{}\"><navLabel><text>{}</text></navLabel><content src=\"{}\"/>",
            k + 1,
            epub::escape(&e.title),
            epub::escape(&e.href)
        );
        n_open += 1;
    }
    while level > 0 {
        nav.push_str("</li></ol>\n");
        level -= 1;
    }
    if open_li[0] {
        nav.push_str("</li>\n");
    }
    nav.push_str("</ol></nav>");
    while n_open > 0 {
        ncx.push_str("</navPoint>\n");
        n_open -= 1;
    }
    entries.push(("OEBPS/nav.xhtml".into(), wrap(&nav).into_bytes()));
    manifest.push_str("<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n<item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>\n");
    let ncx = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"><head><meta name=\"dtb:uid\" content=\"{}\"/></head><docTitle><text>{}</text></docTitle><navMap>\n{ncx}</navMap></ncx>\n",
        epub::escape(&uid),
        epub::escape(&title)
    );
    entries.push(("OEBPS/toc.ncx".into(), ncx.into_bytes()));
    let cover_meta = if cover.is_some() {
        "<meta name=\"cover\" content=\"cover-image\"/>\n"
    } else {
        ""
    };
    let opf = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"uid\" xml:lang=\"{lang}\">\n<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n<dc:identifier id=\"uid\">{}</dc:identifier>\n<dc:title>{}</dc:title>\n<dc:language>{}</dc:language>\n<meta property=\"dcterms:modified\">{modified}</meta>\n{cover_meta}</metadata>\n<manifest>\n{manifest}</manifest>\n<spine toc=\"ncx\">\n{spine}</spine>\n</package>\n",
        epub::escape(&uid),
        epub::escape(if title.is_empty() { "?" } else { &title }),
        epub::escape(&lang)
    );
    let container = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>\n";
    let mut all: Vec<(&str, &[u8])> = vec![
        ("META-INF/container.xml", container.as_bytes()),
        ("OEBPS/content.opf", opf.as_bytes()),
    ];
    for (n, b) in &entries {
        all.push((n, b));
    }
    let skeleton = epub::zip_new(&all)?;
    // The metadata goes through the same writer as edits.
    let book = epub::open(&skeleton)?;
    let out = epub::save(
        &skeleton,
        &book,
        &epub::Change {
            meta: &meta,
            cover: None,
        },
    )?;
    epub::verify(&out, &meta, &[])?;
    Ok(out)
}

/// The format of a book that is converted before editing: "FB2", "KFX" or
/// "Kindle", or None for an EPUB.
pub fn source_kind(d: &[u8]) -> Option<&'static str> {
    if crate::fb2::is_fb2(d) {
        Some("FB2")
    } else if crate::kfx::is_kfx(d) {
        Some("KFX")
    } else if crate::mobi::is_mobi(d) || crate::mobi::is_topaz(d) {
        Some("Kindle")
    } else {
        None
    }
}
/// A book in another format as EPUB 3 and the name of its format, or None
/// for an EPUB. The error text is in one language, with the format named.
pub fn to_epub(
    d: &[u8],
    modified: &str,
    ru: bool,
) -> Option<Result<(Vec<u8>, &'static str), String>> {
    let kind = source_kind(d)?;
    let out = if kind == "FB2" {
        crate::fb2::convert(d, modified, ru).map(|e| (e, "FB2"))
    } else if kind == "KFX" {
        crate::kfx::convert(d, modified, ru).map(|e| (e, "KFX"))
    } else {
        crate::mobi::convert(d, modified, ru)
    };
    Some(out.map_err(|e| {
        let detail = match &e {
            Error::Broken(s) => s.clone(),
            e => e.message(ru),
        };
        match (ru, kind) {
            (true, "FB2") => format!("Не удалось сконвертировать FB2: {detail}"),
            (true, _) => format!("Не удалось сконвертировать книгу Kindle: {detail}"),
            (false, "FB2") => format!("Could not convert the FB2: {detail}"),
            (false, _) => format!("Could not convert the Kindle book: {detail}"),
        }
    }))
}
