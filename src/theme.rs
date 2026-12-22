use eframe::egui::*;
pub const INK: Color32 = Color32::from_rgb(21, 54, 56);
pub const MUTED: Color32 = Color32::from_rgb(93, 115, 115);
pub const BG: Color32 = Color32::from_rgb(246, 245, 239);
pub const LINE: Color32 = Color32::from_rgb(220, 227, 222);
pub const TEAL: Color32 = Color32::from_rgb(0, 107, 96);
pub const WHITE: Color32 = Color32::WHITE;
pub const PALE: Color32 = Color32::from_rgb(234, 240, 235);
pub fn configure(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let mut family = |name: &str, mac: &str, win: &str, kind: FontFamily| {
        let file = if cfg!(windows) {
            std::path::PathBuf::from(
                std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()),
            )
            .join("Fonts")
            .join(win)
        } else {
            std::path::PathBuf::from("/System/Library/Fonts/Supplemental").join(mac)
        };
        let mut ids = fonts.families[&FontFamily::Proportional].clone();
        if let Ok(data) = std::fs::read(file) {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(data).into());
            ids.insert(0, name.into());
        }
        fonts.families.insert(kind, ids);
    };
    family("body", "Arial.ttf", "segoeui.ttf", FontFamily::Proportional);
    family(
        "display",
        "Georgia.ttf",
        "georgia.ttf",
        FontFamily::Name("serif".into()),
    );
    family(
        "bold",
        "Arial Bold.ttf",
        "seguisb.ttf",
        FontFamily::Name("bold".into()),
    );
    ctx.set_fonts(fonts);
    let mut v = Visuals::light();
    v.override_text_color = Some(INK);
    v.extreme_bg_color = Color32::from_rgb(253, 253, 252);
    v.window_fill = WHITE;
    v.panel_fill = WHITE;
    v.hyperlink_color = TEAL;
    v.selection.bg_fill = TEAL;
    v.selection.stroke.color = WHITE;
    v.widgets.inactive.bg_fill = WHITE;
    v.widgets.inactive.weak_bg_fill = WHITE;
    v.widgets.inactive.bg_stroke = Stroke::new(1., LINE);
    v.widgets.hovered.bg_stroke = Stroke::new(1., TEAL);
    v.widgets.hovered.weak_bg_fill = PALE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1., LINE);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
    ] {
        w.corner_radius = CornerRadius::same(9)
    }
    ctx.set_theme(Theme::Light);
    ctx.set_visuals_of(Theme::Light, v);
    ctx.style_mut_of(Theme::Light, |s| {
        s.spacing.button_padding = vec2(13., 8.);
        s.spacing.item_spacing = vec2(9., 6.);
        s.spacing.icon_width = 19.;
        s.spacing.interact_size.y = 26.;
        for k in [TextStyle::Body, TextStyle::Button, TextStyle::Monospace] {
            s.text_styles.insert(k, FontId::proportional(15.));
        }
    });
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn serif(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("serif".into()))
}
pub fn card(ui: &Ui, r: Rect) {
    ui.painter()
        .rect(r, 19., WHITE, Stroke::new(1., LINE), StrokeKind::Inside);
}
pub fn child(ui: &mut Ui, rect: Rect, id: &str) -> Ui {
    ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    )
}
pub fn action(s: &str, primary: bool) -> Button<'_> {
    Button::new(
        RichText::new(s)
            .size(14.)
            .color(if primary { WHITE } else { INK }),
    )
    .min_size(vec2(0., 40.))
    .corner_radius(10)
    .fill(if primary { TEAL } else { WHITE })
    .stroke(Stroke::new(
        1.,
        if primary {
            TEAL
        } else {
            Color32::from_rgb(207, 218, 212)
        },
    ))
}
pub fn btn(ui: &mut Ui, s: &str, primary: bool) -> Response {
    ui.add(action(s, primary))
        .on_hover_cursor(CursorIcon::PointingHand)
}
/// A row of small buttons that wraps in a narrow card; a wider row would
/// widen the fields below it past the card.
pub fn chips<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        let s = ui.spacing_mut();
        s.item_spacing = vec2(6., 6.);
        s.button_padding = vec2(10., 3.);
        s.interact_size.y = 23.;
        ui.horizontal_wrapped(add).inner
    })
    .inner
}
pub fn label(ui: &mut Ui, s: &str) {
    ui.add(Label::new(RichText::new(s).size(13.).color(MUTED)).truncate())
        .on_hover_text(s);
}
/// Name a widget for screen readers when its visible text is a symbol,
/// a hint or nothing at all.
pub fn name(r: &Response, text: &str) {
    r.ctx.accesskit_node_builder(r.id, |node| {
        // A label widget would win over the name given here.
        node.clear_labelled_by();
        node.set_label(text)
    });
}
/// egui does not report the selected item of a combo box.
pub fn name_choice(r: &Response, text: &str, value: &str) {
    name(r, text);
    r.ctx
        .accesskit_node_builder(r.id, |node| node.set_value(value));
}
/// Role and name of a widget that is painted by hand.
pub fn describe(ui: &Ui, r: &Response, kind: WidgetType, text: &str) {
    r.widget_info(|| WidgetInfo::labeled(kind, ui.is_enabled(), text));
}
/// One of a group, like a catalog result: the reader also says if it is on.
pub fn name_option(ui: &Ui, r: &Response, text: &str, on: bool) {
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), on, text));
}
pub fn name_tab(ui: &Ui, r: &Response, text: &str, on: bool) {
    describe(ui, r, WidgetType::Button, text);
    r.ctx.accesskit_node_builder(r.id, |node| {
        node.set_role(accesskit::Role::Tab);
        node.set_selected(on);
    });
}
/// Painted text is invisible to screen readers without a node of its own.
pub fn readable(ui: &Ui, rect: Rect, text: &str) {
    let r = ui.interact(rect, ui.id().with(("readable", text)), Sense::hover());
    describe(ui, &r, WidgetType::Label, text);
}
pub fn field(ui: &mut Ui, title: &str, value: &mut String, hint: &str) -> Response {
    let label = ui.label(RichText::new(title).size(14.));
    ui.add(
        TextEdit::singleline(value)
            .desired_width(f32::INFINITY)
            .hint_text(hint)
            .margin(Margin::symmetric(11, 9))
            .font(FontId::proportional(15.)),
    )
    .labelled_by(label.id)
}
pub fn texture(ctx: &Context, name: &str, bytes: &[u8]) -> TextureHandle {
    let im = image::load_from_memory(bytes)
        .expect("bundled artwork")
        .to_rgba8();
    ctx.load_texture(
        name,
        ColorImage::from_rgba_unmultiplied(
            [im.width() as usize, im.height() as usize],
            im.as_raw(),
        ),
        TextureOptions::LINEAR,
    )
}
pub fn draw(p: &Painter, tex: &TextureHandle, r: Rect) {
    let size = tex.size_vec2();
    let ratio = (r.width() / size.x).min(r.height() / size.y);
    p.image(
        tex.id(),
        Rect::from_center_size(r.center(), size * ratio),
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        WHITE,
    );
}
pub fn picture(p: &Painter, c: Pos2) {
    let s = Stroke::new(1.6, Color32::from_rgb(66, 108, 99));
    p.rect_stroke(
        Rect::from_center_size(c, vec2(27., 27.)),
        4.,
        s,
        StrokeKind::Inside,
    );
    p.circle_stroke(c - vec2(5., 5.), 2.7, s);
    p.line(
        vec![
            c + vec2(-12., 8.),
            c + vec2(-5., 1.),
            c + vec2(-1., 5.),
            c + vec2(6., -3.),
            c + vec2(12., 3.),
        ],
        s,
    );
}
pub fn globe(p: &Painter, c: Pos2) {
    let stroke = Stroke::new(1.3, INK);
    p.circle_stroke(c, 8., stroke);
    p.line_segment([c - vec2(8., 0.), c + vec2(8., 0.)], stroke);
    p.add(Shape::ellipse_stroke(c, vec2(3.6, 8.), stroke));
}
pub fn lock(p: &Painter, c: Pos2) {
    let s = Stroke::new(1.25, TEAL);
    p.rect_stroke(
        Rect::from_center_size(c - vec2(0., 3.), vec2(7., 9.)),
        4.,
        s,
        StrokeKind::Inside,
    );
    p.rect(
        Rect::from_center_size(c + vec2(0., 3.), vec2(11., 9.)),
        2.,
        BG,
        s,
        StrokeKind::Inside,
    );
    p.line_segment([c + vec2(0., 2.), c + vec2(0., 4.)], s);
}
/// Like `Ui::columns`, but text is left-aligned. egui columns justify text,
/// and justified egui text spreads the letters of every wrapped line.
pub fn columns<R>(ui: &mut Ui, n: usize, add: impl FnOnce(&mut [Ui]) -> R) -> R {
    let spacing = ui.spacing().item_spacing.x;
    let width = (ui.available_width() - spacing * (n as f32 - 1.)) / n as f32;
    let top_left = ui.cursor().min;
    let bottom = ui.max_rect().bottom();
    let mut cols: Vec<Ui> = (0..n)
        .map(|i| {
            let x = top_left.x + i as f32 * (width + spacing);
            let rect = Rect::from_min_max(pos2(x, top_left.y), pos2(x + width, bottom));
            let mut col = ui.new_child(
                UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::LEFT)),
            );
            col.set_width(width);
            col
        })
        .collect();
    let result = add(&mut cols);
    let height = cols.iter().map(|c| c.min_size().y).fold(0., f32::max);
    let used = cols
        .iter()
        .map(|c| c.min_rect().width())
        .fold(width, f32::max);
    let total = spacing * (n as f32 - 1.) + used * n as f32;
    ui.advance_cursor_after_rect(Rect::from_min_size(
        top_left,
        vec2(ui.available_width().max(total), height),
    ));
    result
}
#[test]
fn columns_keep_text_left_aligned() {
    let ctx = Context::default();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600., 400.))),
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let before = ui.cursor().min.y;
            let text = "Audible chapter list for ASIN B00HWF0MHW, chapters 1–3 merged by duration.";
            columns(ui, 3, |cols| {
                for col in cols.iter_mut() {
                    assert!(!col.layout().horizontal_justify());
                    col.label(text);
                }
            });
            // The row reserves the height of its tallest column.
            assert!(ui.cursor().min.y > before + 20.);
        });
    });
}
