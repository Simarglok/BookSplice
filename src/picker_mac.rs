use objc2::{sel, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem, NSModalResponseOK, NSOpenPanel};
use objc2_foundation::ns_string;
use std::path::PathBuf;

// Winit's default menu lacks Edit. Route Cmd+A through AppKit's responder
// chain so it reaches the active list, including the modal open panel.
fn ensure_edit_menu(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    let Some(bar) = app.mainMenu() else { return };
    let title = if crate::language::ru() {
        ns_string!("Правка")
    } else {
        ns_string!("Edit")
    };
    if let Some(old) = bar.itemWithTag(44101) {
        if &*old.title() == title {
            return;
        }
        bar.removeItem(&old);
    }
    let item = NSMenuItem::new(mtm);
    item.setTitle(title);
    item.setTag(44101);
    let edit = NSMenu::initWithTitle(mtm.alloc(), title);
    // SAFETY: these are standard AppKit target-action methods taking one sender.
    unsafe {
        for (label, action, key) in [
            (
                if crate::language::ru() {
                    ns_string!("Вырезать")
                } else {
                    ns_string!("Cut")
                },
                sel!(cut:),
                ns_string!("x"),
            ),
            (
                if crate::language::ru() {
                    ns_string!("Копировать")
                } else {
                    ns_string!("Copy")
                },
                sel!(copy:),
                ns_string!("c"),
            ),
            (
                if crate::language::ru() {
                    ns_string!("Вставить")
                } else {
                    ns_string!("Paste")
                },
                sel!(paste:),
                ns_string!("v"),
            ),
            (
                if crate::language::ru() {
                    ns_string!("Выделить всё")
                } else {
                    ns_string!("Select all")
                },
                sel!(selectAll:),
                ns_string!("a"),
            ),
        ] {
            edit.addItemWithTitle_action_keyEquivalent(label, Some(action), key);
        }
    }
    item.setSubmenu(Some(&edit));
    bar.addItem(&item);
}
pub fn choose() -> Vec<PathBuf> {
    let mtm = MainThreadMarker::new().expect("AppKit main thread");
    ensure_edit_menu(mtm);
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(true);
    panel.setAllowsMultipleSelection(true);
    panel.setCanCreateDirectories(false);
    panel.setPrompt(Some(if crate::language::ru() {
        ns_string!("Добавить")
    } else {
        ns_string!("Add")
    }));
    panel.setMessage(Some(if crate::language::ru() {
        ns_string!("Выберите папку или файлы одной книги. ⌘A — выделить всё.")
    } else {
        ns_string!("Choose a folder or files for one book. Press ⌘A to select all.")
    }));
    if panel.runModal() != NSModalResponseOK {
        return vec![];
    }
    panel
        .URLs()
        .iter()
        .filter_map(|url| url.path().map(|s| PathBuf::from(s.to_string())))
        .collect()
}

pub fn refresh_menu() {
    if let Some(mtm) = MainThreadMarker::new() {
        ensure_edit_menu(mtm)
    }
}
