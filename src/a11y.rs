// VoiceOver and Narrator read the AccessKit tree. Every control in it needs a
// spoken name in both languages, including painted ones and icon buttons.
use super::*;
use accesskit::{Action, Node, NodeId, Role};

fn tree(app: &mut App) -> Vec<(NodeId, Node)> {
    let ctx = Context::default();
    configure(&ctx);
    ctx.enable_accesskit();
    let mut frame = eframe::Frame::_new_kittest();
    let mut nodes = vec![];
    // Modals settle on their second frame.
    for _ in 0..3 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1060., 840.))),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| eframe::App::update(app, ctx, &mut frame));
        nodes = out.platform_output.accesskit_update.unwrap().nodes;
    }
    nodes
}
/// Names of all controls. Fails on a control without a readable one.
fn names(app: &mut App, ru: bool) -> Vec<(Role, String)> {
    language::TEST_RU.set(Some(ru));
    let nodes = tree(app);
    let text = |id: &NodeId| {
        let node = &nodes.iter().find(|n| n.0 == *id).unwrap().1;
        node.label().or(node.value()).unwrap_or_default().to_owned()
    };
    let mut found = vec![];
    for (_, node) in &nodes {
        let control = node.supports_action(Action::Click)
            || matches!(
                node.role(),
                Role::Button
                    | Role::Link
                    | Role::Tab
                    | Role::RadioButton
                    | Role::CheckBox
                    | Role::ComboBox
                    | Role::Slider
                    | Role::TextInput
                    | Role::MultilineTextInput
                    | Role::ProgressIndicator
            );
        if !control || node.role() == Role::Label {
            continue;
        }
        // egui's own scroll bars take clicks but have no role.
        let narrow = node.bounds().is_some_and(|b| b.x1 - b.x0 < 12.);
        if node.role() == Role::Unknown && narrow {
            continue;
        }
        let name = match node.label() {
            Some(s) => s.to_owned(),
            None => node.labelled_by().iter().map(text).collect(),
        };
        assert!(
            name.chars().any(char::is_alphabetic),
            "unnamed {:?} {name:?} at {:?}",
            node.role(),
            node.bounds()
        );
        assert_ne!(node.role(), Role::Unknown, "{name}");
        found.push((node.role(), name));
    }
    found
}
fn app() -> App {
    let track = |title: &str| {
        let mut t = Track::default();
        t.path = PathBuf::from(format!("/{title}.mp3"));
        t.title = title.into();
        t.codec = "mp3".into();
        t.seconds = 60.;
        t
    };
    App {
        updater: Some(update::Updater::fixed(update::State::Current)),
        book: Book {
            tracks: vec![track("One"), track("Two")],
            ..Default::default()
        },
        ..Default::default()
    }
}
fn expect(app: &mut App, wanted: &[(Role, &str, &str)]) {
    for ru in [false, true] {
        let found = names(app, ru);
        for (role, en, russian) in wanted {
            let name = if ru { russian } else { en };
            assert!(
                found.iter().any(|(r, n)| r == role && n == name),
                "{role:?} {name:?} not in {found:#?}"
            );
        }
    }
}
#[test]
fn main_window_is_named() {
    let mut empty = App {
        updater: Some(update::Updater::fixed(update::State::Current)),
        ..Default::default()
    };
    expect(
        &mut empty,
        &[
            (Role::Button, "Add cover", "Добавить обложку"),
            (Role::TextInput, "Title", "Название"),
            (Role::TextInput, "Author", "Автор"),
            (Role::TextInput, "Narrator", "Чтец"),
            (Role::ComboBox, "Interface language", "Язык интерфейса"),
            (Role::Tab, "Audiobooks", "Аудиокниги"),
            (Role::Tab, "Ebooks", "Электронные книги"),
        ],
    );
    let mut full = app();
    full.book.cover = include_bytes!("../web/icon-192.png").to_vec();
    expect(
        &mut full,
        &[
            (Role::Button, "Replace cover", "Заменить обложку"),
            (Role::Button, "Move down: One", "Ниже: One"),
            (Role::Button, "Move up: Two", "Выше: Two"),
            (
                Role::Button,
                "Remove from list: Two",
                "Убрать из списка: Two",
            ),
            (Role::Button, "Chapter titles: One", "Названия глав: One"),
        ],
    );
    let (_tx, rx) = mpsc::channel();
    full.rx = Some(rx);
    expect(
        &mut full,
        &[(Role::ProgressIndicator, "Progress", "Ход обработки")],
    );
}
#[test]
fn dialogs_are_named() {
    let mut search = app();
    search.covers = covers::Search::sample(&Context::default());
    expect(
        &mut search,
        &[
            (Role::Button, "Close", "Закрыть"),
            (Role::TextInput, "Title and author", "Название и автор"),
            (Role::ComboBox, "Book", "Книга"),
            (Role::ComboBox, "Edition language", "Язык издания"),
            (
                Role::Button,
                "Preview cover: Sample, 2020, 192 × 192",
                "Просмотр обложки: Sample, 2020, 192 × 192",
            ),
        ],
    );
    let mut edit = app();
    edit.covers.edit(include_bytes!("../web/icon-192.png"));
    expect(&mut edit, &[(Role::Button, "Close", "Закрыть")]);
    let mut metadata = app();
    metadata.exchange = exchange::Exchange::sample(&metadata.book);
    expect(
        &mut metadata,
        &[
            (Role::Button, "Close", "Закрыть"),
            (
                Role::MultilineTextInput,
                "New value: Title",
                "Новое значение: Название",
            ),
        ],
    );
    let mut reset = app();
    reset.reset_ask = true;
    expect(&mut reset, &[(Role::Button, "Clear", "Сбросить")]);
    // The file browser used on Windows.
    for ru in [false, true] {
        language::TEST_RU.set(Some(ru));
        let ctx = Context::default();
        ctx.enable_accesskit();
        let mut picker = picker::Picker::new(None);
        let mut nodes = vec![];
        for _ in 0..3 {
            let out = ctx.run(RawInput::default(), |ctx| {
                picker.show(ctx);
            });
            nodes = out.platform_output.accesskit_update.unwrap().nodes;
        }
        let wanted = if ru {
            "Путь к папке"
        } else {
            "Folder path"
        };
        assert!(nodes.iter().any(|(_, n)| n.label() == Some(wanted)));
    }
}
#[test]
fn ebooks_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Book.docx");
    std::fs::write(&file, crate::office::tests::sample_docx()).unwrap();
    let ebooks = || {
        let mut app = app();
        app.ebooks = true;
        app
    };
    expect(
        &mut ebooks(),
        &[
            (Role::Button, "Choose book", "Выбрать книгу"),
            (Role::Button, "Add cover", "Добавить обложку"),
        ],
    );
    let mut book = ebooks();
    book.books.request_open(file);
    for ru in [false, true] {
        // Opens the section with more fields for one run.
        book.books.demo_edit();
        let found = names(&mut book, ru);
        for (role, en, russian) in [
            (Role::TextInput, "Authors", "Авторы"),
            (Role::TextInput, "Number in the series", "Номер в серии"),
            (Role::MultilineTextInput, "Description", "Аннотация"),
        ] {
            let name = if ru { russian } else { en };
            assert!(found.iter().any(|(r, n)| *r == role && n == name), "{name}");
        }
    }
    for ru in [false, true] {
        let start = if ru { "Глава 1: " } else { "Chapter 1: " };
        let found = names(&mut book, ru);
        assert!(found
            .iter()
            .any(|(r, n)| *r == Role::TextInput && n.starts_with(start)));
    }
    book.books.demo_find();
    book.books.demo_cover();
    for ru in [false, true] {
        let start = if ru {
            "Издательство: "
        } else {
            "publisher: "
        };
        let found = names(&mut book, ru);
        assert!(
            found.iter().any(|(r, n)| *r == Role::CheckBox
                && n.to_lowercase().starts_with(&start.to_lowercase())),
            "{found:#?}"
        );
        assert!(found
            .iter()
            .any(|(r, n)| *r == Role::Button && n.starts_with("Words of Radiance. ")));
    }
    for finished in [false, true] {
        let mut batch = ebooks();
        batch.books.demo_batch(finished);
        names(&mut batch, false);
        names(&mut batch, true);
    }
}
