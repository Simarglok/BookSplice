//! Unified Windows picker. A single native IFileOpenDialog in folder mode
//! would exclude individual files, so use one list for both.
use eframe::egui::*;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
pub struct Picker {
    dir: PathBuf,
    address: String,
    entries: Vec<(PathBuf, bool)>,
    selected: BTreeSet<usize>,
    anchor: Option<usize>,
    error: String,
}
impl Picker {
    pub fn new(previous: Option<&Path>) -> Self {
        let dir = previous
            .and_then(Path::parent)
            .map(Path::to_owned)
            .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        let mut picker = Self {
            dir: PathBuf::new(),
            address: String::new(),
            entries: vec![],
            selected: BTreeSet::new(),
            anchor: None,
            error: String::new(),
        };
        picker.open(dir);
        picker
    }
    fn open(&mut self, dir: PathBuf) {
        let entries = fs::read_dir(&dir).and_then(|items| {
            items
                .map(|item| {
                    let item = item?;
                    Ok((item.path(), item.file_type()?.is_dir()))
                })
                .collect::<std::io::Result<Vec<_>>>()
        });
        match entries {
            Ok(mut list) => {
                list.sort_by(|(p, a), (q, b)| {
                    b.cmp(a)
                        .then_with(|| natord::compare(&p.to_string_lossy(), &q.to_string_lossy()))
                });
                self.entries = list;
                self.address = dir.display().to_string();
                self.dir = dir;
                self.selected.clear();
                self.anchor = None;
                self.error.clear();
            }
            Err(e) => self.error = e.to_string(),
        }
    }
    fn select(&mut self, i: usize, shift: bool, ctrl: bool) {
        if !ctrl {
            self.selected.clear()
        }
        if shift {
            let a = self.anchor.unwrap_or(i);
            self.selected.extend(i.min(a)..=i.max(a))
        } else {
            if !self.selected.insert(i) {
                self.selected.remove(&i);
            }
            self.anchor = Some(i)
        }
    }
    fn paths(&self) -> Vec<PathBuf> {
        if self.selected.is_empty() {
            vec![self.dir.clone()]
        } else {
            self.selected
                .iter()
                .map(|i| self.entries[*i].0.clone())
                .collect()
        }
    }
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn show(&mut self, ctx: &Context) -> Option<Vec<PathBuf>> {
        let mut result = None;
        let modal = Modal::new(Id::new("parts")).show(ctx, |ui| {
            ui.set_width(620.);
            ui.heading(crate::tr!(
                "Добавить папку или файлы",
                "Add a folder or files"
            ));
            let mut navigate = None;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.dir.parent().is_some(),
                        Button::new(crate::tr!("Вверх", "Up")),
                    )
                    .clicked()
                {
                    navigate = self.dir.parent().map(Path::to_owned)
                }
                let path = ui.add(TextEdit::singleline(&mut self.address).desired_width(425.));
                crate::theme::name(&path, crate::tr!("Путь к папке", "Folder path"));
                if ui.button(crate::tr!("Перейти", "Go")).clicked()
                    || (path.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                {
                    navigate = Some(PathBuf::from(self.address.trim_matches('"')))
                }
                if ui.button(crate::tr!("Обзор…", "Browse…")).clicked() {
                    navigate = rfd::FileDialog::new()
                        .set_directory(&self.dir)
                        .pick_folder()
                }
            });
            if let Some(p) = navigate.take() {
                self.open(p)
            }
            if !self.error.is_empty() {
                ui.colored_label(Color32::DARK_RED, &self.error);
            }
            ui.horizontal(|ui| {
                if ui
                    .button(crate::tr!("Выделить всё", "Select all"))
                    .clicked()
                    || (!ctx.wants_keyboard_input()
                        && ctx.input(|i| i.modifiers.command && i.key_pressed(Key::A)))
                {
                    self.selected = (0..self.entries.len()).collect();
                    self.anchor = Some(0);
                }
                if ui
                    .button(crate::tr!("Снять выделение", "Clear selection"))
                    .clicked()
                {
                    self.selected.clear();
                    self.anchor = None;
                }
                ui.label(crate::tr!(
                    "Ctrl — по одному, Shift — диапазон",
                    "Ctrl to toggle, Shift for a range"
                ));
            });
            ui.separator();
            ScrollArea::vertical()
                .id_salt(&self.dir)
                .auto_shrink([false, false])
                .max_height(300.)
                .show_rows(ui, 25., self.entries.len(), |ui, indices| {
                    for i in indices {
                        let (p, dir) = &self.entries[i];
                        let name = p.file_name().unwrap_or_default().to_string_lossy();
                        let label = if *dir {
                            format!("[ {name} ]")
                        } else {
                            name.to_string()
                        };
                        let r = ui.add_sized(
                            [ui.available_width(), 25.],
                            SelectableLabel::new(self.selected.contains(&i), label),
                        );
                        if r.double_clicked() && *dir {
                            navigate = Some(p.clone())
                        } else if r.clicked() {
                            let m = ui.input(|i| i.modifiers);
                            self.select(i, m.shift, m.command)
                        }
                    }
                });
            if let Some(p) = navigate {
                self.open(p)
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(crate::tr!("Отмена", "Cancel")).clicked() {
                    result = Some(vec![])
                }
                let text = if self.selected.is_empty() {
                    crate::tr!("Добавить текущую папку", "Add current folder").into()
                } else {
                    crate::trf!(
                        "Добавить выбранное ({})",
                        "Add selection ({})",
                        self.selected.len()
                    )
                };
                if ui
                    .add_enabled(
                        self.error.is_empty() && !self.dir.as_os_str().is_empty(),
                        Button::new(text),
                    )
                    .clicked()
                {
                    result = Some(self.paths())
                }
            });
        });
        if modal.should_close() {
            return Some(vec![]);
        }
        result
    }
}
#[test]
fn mixed_selection() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("1.mp3");
    fs::write(&file, []).unwrap();
    fs::write(dir.path().join("2.mp3"), []).unwrap();
    let sub = dir.path().join("disc");
    fs::create_dir(&sub).unwrap();
    let mut p = Picker::new(Some(&file));
    assert_eq!(p.paths(), [dir.path()]);
    p.select(1, false, false);
    p.select(2, true, false);
    assert_eq!(p.paths().len(), 2);
    p.select(0, false, true);
    assert_eq!(p.paths().len(), 3);
    p.select(0, false, false);
    assert_eq!(p.paths(), [sub]);
}
