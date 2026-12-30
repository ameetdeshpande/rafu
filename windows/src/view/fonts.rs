//! egui only searches its own font list. Keep the native Windows fonts
//! first and use a shared, memory-mapped fallback for CJK text.
use super::*;

pub(super) fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    #[cfg(windows)]
    if let Some(base) = std::env::var_os("WINDIR") {
        for (name, family) in [
            ("segoeui.ttf", FontFamily::Proportional),
            ("consola.ttf", FontFamily::Monospace),
        ] {
            if let Ok(data) = std::fs::read(PathBuf::from(&base).join("Fonts").join(name)) {
                fonts
                    .font_data
                    .insert(name.into(), FontData::from_owned(data).into());
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .insert(0, name.into());
            }
        }
    }
    // Borrow the same static font in both families. egui rasterizes only
    // the glyphs it uses. No font installation or language pack is required.
    let fallback = "Rafu CJK";
    let data = FontData::from_static(include_bytes!("../../assets/RafuCJK.otf"));
    fonts.font_data.insert(fallback.into(), data.into());
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push(fallback.into());
    }
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinct_cjk_filenames_rasterize_in_ui_and_terminal() {
        for scale in [1., 2.] {
            let ctx = Context::default();
            theme(&ctx);
            let mut input = RawInput::default();
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let mut rectangles = Vec::new();
            let frame = ctx.run(input, |ctx| {
                assert_eq!(ctx.pixels_per_point(), scale);
                ctx.fonts_mut(|fonts| {
                    for id in [FontId::proportional(14.), FontId::monospace(14.)] {
                        assert!(fonts.has_glyphs(&id, "工作日本語カナ한글"));
                        for name in ["工.txt", "作.txt"] {
                            let galley =
                                fonts.layout_no_wrap(name.into(), id.clone(), Color32::WHITE);
                            let uv = galley.rows[0].glyphs[0].uv_rect;
                            assert!(!uv.is_nothing());
                            rectangles.push(uv);
                        }
                    }
                });
            });
            // Check actual atlas pixels. Different input strings alone were
            // insufficient when both files displayed the same placeholder.
            let (_, delta) = frame
                .textures_delta
                .set
                .iter()
                .find(|(id, _)| *id == TextureId::default())
                .unwrap();
            let ImageData::Color(image) = &delta.image;
            let masks: Vec<_> = rectangles
                .iter()
                .map(|uv| {
                    let mut mask = vec![];
                    for y in uv.min[1]..uv.max[1] {
                        for x in uv.min[0]..uv.max[0] {
                            mask.push(image[(x as usize, y as usize)].a());
                        }
                    }
                    assert!(mask.iter().any(|a| *a != 0));
                    mask
                })
                .collect();
            for pair in masks.chunks_exact(2) {
                assert_ne!(pair[0], pair[1]);
            }
        }
    }

    #[test]
    fn save_targets_only_the_selected_cjk_tab() {
        use std::{fs, time::Duration};
        let root = std::env::temp_dir().join(format!("rafu-cjk-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("工.txt"), "one").unwrap();
        fs::write(root.join("作.txt"), "two").unwrap();
        let ctx = Context::default();
        let mut app = App {
            root: Some(root.clone()),
            ..Default::default()
        };
        for (path, _) in workspace::files(&root, Path::new("")).unwrap() {
            app.docs.push(Document::load(&root, path).unwrap());
        }
        assert_eq!(app.docs.len(), 2);
        for doc in &mut app.docs {
            doc.text.push('!');
            doc.dirty = true;
        }
        app.open(&ctx, "作.txt".into(), false);
        app.save(&ctx);
        let event = app
            .tasks
            .pop()
            .unwrap()
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
            .unwrap();
        assert!(matches!(event, crate::Event::Saved(p, Ok(_)) if p == Path::new("作.txt")));
        assert_eq!(fs::read_to_string(root.join("工.txt")).unwrap(), "one");
        assert_eq!(fs::read_to_string(root.join("作.txt")).unwrap(), "two!");
        workspace::cleanup_fixture(&root).unwrap();
    }
}
