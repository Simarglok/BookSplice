// Screenshots of the desktop window without a screen: egui draws into
// triangles, and these are filled in software. For layout checks when no
// display is available (CI, a locked Mac).
//
// BOOKSPLICE_SHOTS=<folder> [BOOKSPLICE_SHOT_EPUB=<book.epub>]
//   cargo test shots -- --ignored
use super::*;
use std::collections::HashMap;

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}
impl Canvas {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            px: vec![[0., 0., 0., 1.]; w * h],
        }
    }
    fn mesh(&mut self, m: &epaint::Mesh, clip: Rect, tex: &ColorImage, ppp: f32) {
        let clip = Rect::from_min_max(
            (clip.min.to_vec2() * ppp).to_pos2(),
            (clip.max.to_vec2() * ppp).to_pos2(),
        )
        .intersect(Rect::from_min_size(
            Pos2::ZERO,
            vec2(self.w as f32, self.h as f32),
        ));
        let sample = |uv: Pos2| -> [f32; 4] {
            let x = ((uv.x * tex.size[0] as f32) as usize).min(tex.size[0] - 1);
            let y = ((uv.y * tex.size[1] as f32) as usize).min(tex.size[1] - 1);
            let c = tex.pixels[y * tex.size[0] + x];
            [c.r(), c.g(), c.b(), c.a()].map(|v| v as f32 / 255.)
        };
        for t in m.indices.chunks_exact(3) {
            let v = [0, 1, 2].map(|i| &m.vertices[t[i] as usize]);
            let p = v.map(|v| v.pos.to_vec2() * ppp);
            let area = (p[1] - p[0]).x * (p[2] - p[0]).y - (p[1] - p[0]).y * (p[2] - p[0]).x;
            if area.abs() < 1e-6 {
                continue;
            }
            let lo = p[0].min(p[1]).min(p[2]);
            let hi = p[0].max(p[1]).max(p[2]);
            let (x0, y0) = (
                lo.x.max(clip.min.x).floor() as i32,
                lo.y.max(clip.min.y).floor() as i32,
            );
            let (x1, y1) = (
                hi.x.min(clip.max.x).ceil() as i32,
                hi.y.min(clip.max.y).ceil() as i32,
            );
            for y in y0.max(0)..y1 {
                for x in x0.max(0)..x1 {
                    let c = vec2(x as f32 + 0.5, y as f32 + 0.5);
                    let edge = |a: Vec2, b: Vec2| (b - a).x * (c - a).y - (b - a).y * (c - a).x;
                    let w0 = edge(p[1], p[2]) / area;
                    let w1 = edge(p[2], p[0]) / area;
                    let w2 = 1. - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    if (x as usize) >= self.w || (y as usize) >= self.h {
                        continue;
                    }
                    let mix = |f: fn(&epaint::Vertex) -> [f32; 4]| {
                        let (a, b, c) = (f(v[0]), f(v[1]), f(v[2]));
                        [0, 1, 2, 3].map(|i| a[i] * w0 + b[i] * w1 + c[i] * w2)
                    };
                    let col = mix(|v| {
                        let c = v.color;
                        [c.r(), c.g(), c.b(), c.a()].map(|x| x as f32 / 255.)
                    });
                    let uv = mix(|v| [v.uv.x, v.uv.y, 0., 0.]);
                    let s = sample(pos2(uv[0], uv[1]));
                    // Premultiplied colours, blended in sRGB like most UIs.
                    let src = [0, 1, 2, 3].map(|i| col[i] * s[i]);
                    let d = &mut self.px[y as usize * self.w + x as usize];
                    for i in 0..4 {
                        d[i] = src[i] + d[i] * (1. - src[3]);
                    }
                }
            }
        }
    }
    fn save(&self, path: &std::path::Path) {
        let mut im = image::RgbImage::new(self.w as u32, self.h as u32);
        for (i, p) in self.px.iter().enumerate() {
            im.put_pixel(
                (i % self.w) as u32,
                (i / self.w) as u32,
                image::Rgb([0, 1, 2].map(|c| (p[c].clamp(0., 1.) * 255.) as u8)),
            );
        }
        im.save(path).unwrap();
    }
}

fn frame(
    app: &mut App,
    ctx: &Context,
    size: Vec2,
    textures: &mut HashMap<TextureId, ColorImage>,
    ppp: f32,
) -> FullOutput {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        ..Default::default()
    };
    input
        .viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(ppp);
    let mut f = eframe::Frame::_new_kittest();
    let out = ctx.run(input, |ctx| eframe::App::update(app, ctx, &mut f));
    for (id, delta) in &out.textures_delta.set {
        let img = match &delta.image {
            ImageData::Color(c) => (**c).clone(),
            ImageData::Font(f) => ColorImage {
                size: f.size,
                pixels: f.srgba_pixels(None).collect(),
            },
        };
        match delta.pos {
            None => {
                textures.insert(*id, img);
            }
            Some([x0, y0]) => {
                let t = textures.get_mut(id).unwrap();
                for y in 0..img.size[1] {
                    for x in 0..img.size[0] {
                        t.pixels[(y0 + y) * t.size[0] + x0 + x] = img.pixels[y * img.size[0] + x];
                    }
                }
            }
        }
    }
    out
}

fn shoot(
    app: &mut App,
    ctx: &Context,
    textures: &mut HashMap<TextureId, ColorImage>,
    size: Vec2,
    path: &std::path::Path,
) {
    let ppp = 2.;
    let mut out = frame(app, ctx, size, textures, ppp);
    // A few frames so layout, fonts and textures settle.
    for _ in 0..5 {
        std::thread::sleep(std::time::Duration::from_millis(60));
        out = frame(app, ctx, size, textures, ppp);
    }
    let prims = ctx.tessellate(out.shapes, ppp);
    let mut c = Canvas::new((size.x * ppp) as usize, (size.y * ppp) as usize);
    for p in prims {
        if let epaint::Primitive::Mesh(m) = &p.primitive {
            if let Some(tex) = textures.get(&m.texture_id) {
                c.mesh(m, p.clip_rect, tex, ppp);
            }
        }
    }
    c.save(path);
}

#[test]
#[ignore]
fn shots() {
    let Some(dir) = std::env::var_os("BOOKSPLICE_SHOTS").map(PathBuf::from) else {
        return;
    };
    let epub = std::env::var_os("BOOKSPLICE_SHOT_EPUB").map(PathBuf::from);
    if std::env::var_os("BOOKSPLICE_SHOT_RU").is_some() {
        language::force(language::Language::Russian);
    }
    // The narrow window also shows an available update, the widest header.
    for (name, size, update) in [
        ("wide", vec2(1060., 840.), false),
        ("middle", vec2(952., 856.), false),
        ("narrow", MIN_SIZE.into(), true),
    ] {
        let mut app = App {
            updater: Some(update::Updater::fixed(if update {
                update::State::Available(update::Release {
                    version: "0.5.0-beta.3".into(),
                    page: String::new(),
                    asset: String::new(),
                    sums: String::new(),
                    name: String::new(),
                })
            } else {
                update::State::Current
            })),
            ..Default::default()
        };
        // One context per window, as in the app: textures belong to it.
        let ctx = Context::default();
        ctx.set_pixels_per_point(2.);
        configure(&ctx);
        let mut textures = HashMap::new();
        shoot(
            &mut app,
            &ctx,
            &mut textures,
            size,
            &dir.join(format!("desk-audio-{name}.png")),
        );
        demo_audio(&mut app, &demo_png());
        shoot(
            &mut app,
            &ctx,
            &mut textures,
            size,
            &dir.join(format!("desk-audio-full-{name}.png")),
        );
        app.ebooks = true;
        shoot(
            &mut app,
            &ctx,
            &mut textures,
            size,
            &dir.join(format!("desk-ebook-empty-{name}.png")),
        );
        for (stage, finished) in [("ask", false), ("done", true)] {
            app.books.demo_batch(finished);
            shoot(
                &mut app,
                &ctx,
                &mut textures,
                size,
                &dir.join(format!("desk-batch-{stage}-{name}.png")),
            );
        }
        app.books = Default::default();
        if let Some(p) = &epub {
            app.books.request_open(p.clone());
            shoot(
                &mut app,
                &ctx,
                &mut textures,
                size,
                &dir.join(format!("desk-ebook-{name}.png")),
            );
            app.books.demo_edit();
            app.books.set_cover(&demo_png());
            shoot(
                &mut app,
                &ctx,
                &mut textures,
                size,
                &dir.join(format!("desk-ebook-edit-{name}.png")),
            );
            app.books.demo_find();
            shoot(
                &mut app,
                &ctx,
                &mut textures,
                size,
                &dir.join(format!("desk-ebook-find-{name}.png")),
            );
            app.books.demo_cover();
            shoot(
                &mut app,
                &ctx,
                &mut textures,
                size,
                &dir.join(format!("desk-ebook-find-cover-{name}.png")),
            );
            app.books.demo_apply();
            shoot(
                &mut app,
                &ctx,
                &mut textures,
                size,
                &dir.join(format!("desk-ebook-filled-{name}.png")),
            );
            if let Some(f) = std::env::var_os("BOOKSPLICE_SHOT_FB2") {
                app.books = Default::default();
                app.books.request_open(PathBuf::from(f));
                shoot(
                    &mut app,
                    &ctx,
                    &mut textures,
                    size,
                    &dir.join(format!("desk-ebook-fb2-{name}.png")),
                );
            }
        }
    }
}

fn demo_audio(app: &mut App, png: &[u8]) {
    app.book.title = "A rather long title of an audiobook".into();
    app.book.cover = png.to_vec();
    app.book.tracks = (1..9)
        .map(|i| {
            let mut t = Track::default();
            t.path = format!("/books/{i}.mp3").into();
            t.title = format!("Chapter {i}: a long name that has to be cut somewhere");
            t.codec = "mp3".into();
            t.seconds = 5000.;
            t
        })
        .collect();
}
fn demo_png() -> Vec<u8> {
    let mut png = vec![];
    image::DynamicImage::new_rgb8(320, 500)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png
}
/// Every card holds its contents at any window size the app allows, in both
/// languages. The language is global, so each one runs in its own process.
#[test]
fn cards_hold_their_contents() {
    let runs = ["en", "ru"].map(|l| {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "shot::layout", "--ignored", "--nocapture"])
            .env("BOOKSPLICE_LAYOUT", l)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    });
    for r in runs {
        let o = r.wait_with_output().unwrap();
        let text = String::from_utf8_lossy(&o.stderr);
        assert!(o.status.success(), "{text}");
    }
}
#[test]
#[ignore]
fn layout() {
    let Some(lang) = std::env::var_os("BOOKSPLICE_LAYOUT") else {
        return;
    };
    let ru = lang == "ru";
    language::force(if ru {
        language::Language::Russian
    } else {
        language::Language::English
    });
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("A book with quite a long file name.docx");
    std::fs::write(&book, crate::office::tests::sample_docx()).unwrap();
    let png = demo_png();
    let mut bad = vec![];
    for size in [
        MIN_SIZE,
        [820., 700.],
        [880., MIN_SIZE[1]],
        [952., 856.],
        [1060., 840.],
        [1400., 1000.],
    ] {
        for stage in [
            "audio-empty",
            "audio",
            "audio-confirm",
            "ebook-empty",
            "ebook",
            "ebook-edit",
            "ebook-find",
            "ebook-find-cover",
            "batch",
            "batch-done",
        ] {
            let ctx = Context::default();
            configure(&ctx);
            let mut app = App {
                updater: Some(update::Updater::fixed(update::State::Current)),
                ebooks: !stage.starts_with("audio"),
                ..Default::default()
            };
            if stage.starts_with("audio-c") || stage == "audio" {
                demo_audio(&mut app, &png);
            }
            if stage == "audio-confirm" {
                app.confirm = true;
                app.multiple_albums = true;
                app.skipped = vec!["a long file name (DRM)".into(); 3];
                app.msg = app.review_message();
            }
            if stage.starts_with("ebook-e") && stage != "ebook-empty"
                || stage == "ebook"
                || stage.starts_with("ebook-find")
            {
                app.books.request_open(book.clone());
            }
            match stage {
                "ebook-edit" => {
                    app.books.demo_edit();
                    assert!(app.books.set_cover(&png));
                }
                "ebook-find" => app.books.demo_find(),
                "ebook-find-cover" => {
                    app.books.demo_edit();
                    app.books.demo_find();
                    app.books.demo_cover()
                }
                "batch" => app.books.demo_batch(false),
                "batch-done" => app.books.demo_batch(true),
                _ => {}
            }
            let mut textures = HashMap::new();
            for _ in 0..6 {
                app.spill.clear();
                frame(&mut app, &ctx, size.into(), &mut textures, 1.);
            }
            assert_eq!(app.spill.len(), 3);
            for (card, used, room) in &app.spill {
                if !room.expand(1.).contains_rect(*used) {
                    bad.push(format!(
                        "{size:?} {stage} {card}: right {:.0}, bottom {:.0}, left {:.0}",
                        used.right() - room.right(),
                        used.bottom() - room.bottom(),
                        room.left() - used.left()
                    ));
                }
            }
        }
    }
    assert!(bad.is_empty(), "past the card (px):\n{}", bad.join("\n"));
}
