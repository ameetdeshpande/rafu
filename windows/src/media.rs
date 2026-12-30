use super::*;
use crate::view::{button, file_name};
#[derive(Default)]
pub struct Media {
    loading: bool,
    pub viewer: Option<(PathBuf, TextureHandle)>,
    scale: f32,
}
pub fn supported(p: &Path) -> bool {
    p.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
        )
    })
}
fn read(root: &Path, path: &Path, full: bool) -> io::Result<ColorImage> {
    let file = std::fs::File::open(workspace::local(root, path)?)?;
    if file.metadata()?.len() > 16 * 1024 * 1024 {
        return Err(workspace::invalid("Images must be under 16 MiB."));
    }
    let mut reader = image::ImageReader::new(io::BufReader::new(file)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(64 * 1024 * 1024);
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let picture = reader.decode().map_err(io::Error::other)?;
    let max = if full { 2048 } else { 320 };
    let pixels = if picture.width().max(picture.height()) > max {
        picture.thumbnail(max, max)
    } else {
        picture
    }
    .into_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied(
        [pixels.width() as usize, pixels.height() as usize],
        &pixels,
    ))
}
impl App {
    pub fn load_picture(&mut self, ctx: &Context, path: PathBuf, full: bool) {
        if self.media.loading {
            self.status = "Wait for the current image to load.".into();
            return;
        }
        let Some(root) = self.root.clone() else {
            return;
        };
        self.media.loading = true;
        self.job(ctx, move || {
            let data = read(&root, &path, full);
            Ok(Event::Picture(path, full, data))
        });
    }
    pub fn next_picture(&mut self, ctx: &Context) {
        if !self.media.loading
            && let Some(path) = self.board.cards.iter().find_map(|c| {
                if let Content::Image(p) = &c.content
                    && c.texture.is_none()
                    && c.preview.is_empty()
                {
                    Some(p.clone())
                } else {
                    None
                }
            })
        {
            self.load_picture(ctx, path, false);
        }
    }
    pub fn picture_ready(
        &mut self,
        ctx: &Context,
        path: PathBuf,
        full: bool,
        data: io::Result<ColorImage>,
    ) {
        self.media.loading = false;
        let texture = match data {
            Ok(p) => Some(ctx.load_texture("image-preview", p, TextureOptions::LINEAR)),
            Err(e) => {
                self.status = e.to_string();
                None
            }
        };
        if full {
            self.media.viewer = texture.map(|t| (path, t));
            self.media.scale = 0.;
        } else {
            for c in self.board.all_cards_mut() {
                if matches!(&c.content, Content::Image(p) if p==&path) {
                    c.texture = texture.clone();
                    c.preview = "loaded".into();
                }
            }
        }
    }
    pub fn picture_ui(&mut self, ctx: &Context) {
        let Some((path, t)) = &self.media.viewer else {
            return;
        };
        let mut close = false;
        let modal = Modal::new("image-preview".into()).show(ctx, |ui| {
            ui.set_width(ctx.content_rect().width() * 0.76);
            ui.horizontal(|ui| {
                if button(ui, "Close", false).clicked() {
                    close = true;
                }
                for (label, scale) in [("Fit", 0.), ("100%", 1.), ("200%", 2.)] {
                    if button(ui, label, self.media.scale == scale).clicked() {
                        self.media.scale = scale;
                    }
                }
                ui.add(Label::new(file_name(path)).truncate());
            });
            let height = ctx.content_rect().height() * 0.72;
            let size = t.size_vec2();
            let scale = if self.media.scale == 0. {
                (ui.available_width() / size.x).min(height / size.y)
            } else {
                self.media.scale
            };
            ScrollArea::both().max_height(height).show(ui, |ui| {
                ui.image((t.id(), size * scale));
            });
        });
        if modal.should_close() || close {
            self.media.viewer = None;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thumbnail_uses_local_file_only() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../site/public");
        if root.exists() {
            assert!(
                read(&root, Path::new("apple-touch-icon.png"), false)
                    .unwrap()
                    .width()
                    <= 320
            );
        }
        assert!(read(&root, Path::new("../outside.png"), true).is_err());
    }
}
