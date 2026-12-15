//! Infer audiobook roles without treating a translator or a series as a reader.
fn same(a: &str, b: &str) -> bool {
    fn parts(s: &str) -> Vec<String> {
        let mut v = s
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
        v.sort();
        v
    }
    parts(a) == parts(b)
}
fn usable(value: &str, series: &str) -> bool {
    let lower = value.trim().to_lowercase();
    !lower.is_empty()
        && !same(value, series)
        && ![
            "перевод",
            "перевёл",
            "перевел",
            "translator",
            "translated by",
            "translation",
            "серия:",
            "series:",
            "музыка:",
            "music by",
            "various artists",
            "разные исполнители",
        ]
        .iter()
        .any(|s| lower.starts_with(s))
}
pub fn resolve(tag: impl Fn(&[&str]) -> String, mp4: bool) -> (String, String) {
    let explicit = tag(&["author", "book_author", "bookauthor", "автор"]);
    let artist = tag(&["artist"]);
    let album = tag(&["album_artist", "albumartist", "album artist"]);
    let series = tag(&["series", "series_name"]);
    let mut reader = tag(&[
        "narrator",
        "narrators",
        "narrated by",
        "read by",
        "reader",
        "чтец",
        "исполнитель",
    ]);
    if reader.is_empty() {
        let composer = tag(&["composer"]);
        if let Some((label, person)) = composer.split_once(':') {
            if matches!(
                label.trim().to_lowercase().as_str(),
                "чтец" | "читает" | "narrator" | "read by"
            ) {
                reader = person.trim().to_owned()
            }
        } else if mp4
            && usable(&composer, &series)
            && !same(&composer, &explicit)
            && (!same(&composer, &artist) || artist == album)
        {
            reader = composer;
        }
    }
    if !usable(&reader, &series) {
        reader.clear()
    }
    let author = if !explicit.is_empty() {
        explicit
    } else if mp4 && artist == album && usable(&artist, &series) {
        // M4B credits can deliberately assign both roles to the same people.
        artist.clone()
    } else {
        [&artist, &album]
            .into_iter()
            .find(|s| usable(s, &series) && !same(s, &reader))
            .cloned()
            .unwrap_or_default()
    };
    if reader.is_empty() && !author.is_empty() {
        let original = tag(&["TOPE", "original_artist"]);
        if !same(&artist, &author) && usable(&artist, &series) {
            reader = artist
        } else if !same(&album, &author)
            && usable(&album, &series)
            && (!mp4 || same(&album, &original))
        {
            reader = album
        }
    }
    (author, reader)
}
#[test]
fn roles() {
    for (tags, mp4, want) in [
        (
            vec![
                ("artist", "Participants"),
                ("album_artist", "Participants"),
                ("narrator", "Participants"),
            ],
            true,
            ("Participants", "Participants"),
        ),
        (
            vec![
                ("artist", "Author"),
                ("album_artist", "Author"),
                ("composer", "Author"),
            ],
            true,
            ("Author", "Author"),
        ),
        (
            vec![
                ("artist", "Автор Книги"),
                ("album_artist", "Чтец Книги"),
                ("NARRATOR", "Чтец Книги"),
                ("composer", "Переводчик: Другой Человек"),
            ],
            false,
            ("Автор Книги", "Чтец Книги"),
        ),
        (
            vec![
                ("artist", "Writer"),
                ("album_artist", "Reader"),
                ("composer", "Translated by: Someone"),
            ],
            false,
            ("Writer", "Reader"),
        ),
        (
            vec![
                ("author", "Author"),
                ("artist", "Actor"),
                ("album_artist", "Publisher"),
                ("narrator", "Voice"),
            ],
            false,
            ("Author", "Voice"),
        ),
        (
            vec![
                ("artist", "Actor"),
                ("album_artist", "Author"),
                ("narrator", "Actor"),
            ],
            false,
            ("Author", "Actor"),
        ),
        (
            vec![("artist", "Author"), ("composer", "Переводчик: Имя")],
            true,
            ("Author", ""),
        ),
        (
            vec![
                ("artist", "Author"),
                ("composer", "Series"),
                ("series", "Series"),
            ],
            true,
            ("Author", ""),
        ),
        (
            vec![("artist", "Author"), ("composer", "Reader")],
            true,
            ("Author", "Reader"),
        ),
        (
            vec![
                ("artist", "Reader Name"),
                ("album_artist", "Name Reader"),
                ("narrator", "Reader Name"),
            ],
            false,
            ("", "Reader Name"),
        ),
        (
            vec![("author", "Self"), ("narrator", "Self")],
            false,
            ("Self", "Self"),
        ),
    ] {
        let got = resolve(
            |keys| {
                keys.iter()
                    .find_map(|k| {
                        tags.iter()
                            .find(|(n, _)| k.eq_ignore_ascii_case(n))
                            .map(|(_, v)| v.to_string())
                    })
                    .unwrap_or_default()
            },
            mp4,
        );
        assert_eq!((got.0.as_str(), got.1.as_str()), want, "{tags:?}");
    }
}
