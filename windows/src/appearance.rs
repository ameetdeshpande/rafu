use super::*;
use std::cell::Cell;

const THEMES: [(&str, &str); 7] = [
    ("Indigo", include_str!("../../Resources/Themes/indigo.json")),
    ("Khadi", include_str!("../../Resources/Themes/khadi.json")),
    (
        "Dracula",
        include_str!("../../Resources/Themes/dracula.json"),
    ),
    (
        "GitHub Dark",
        include_str!("../../Resources/Themes/github-dark.json"),
    ),
    (
        "GitHub Light",
        include_str!("../../Resources/Themes/github-light.json"),
    ),
    (
        "Notion Dark",
        include_str!("../../Resources/Themes/notion-dark.json"),
    ),
    (
        "Notion Light",
        include_str!("../../Resources/Themes/notion-light.json"),
    ),
];
#[derive(Clone, Copy)]
struct Colors {
    ui: [Color32; 11],
    light: bool,
}
impl Colors {
    fn from_theme(i: usize) -> Self {
        let data: serde_json::Value = serde_json::from_str(THEMES[i].1).expect("bundled theme");
        let light = data["appearance"] == "light";
        let fallback: serde_json::Value =
            serde_json::from_str(THEMES[usize::from(light)].1).expect("base theme");
        let ui = [
            "editorBackground",
            "appBackground",
            "tabBarBackground",
            "borderSubtle",
            "textPrimary",
            "textSecondary",
            "accent",
            "info",
            "success",
            "onAccent",
            "selection",
        ]
        .map(|key| {
            let color = data["ui"][key]
                .as_str()
                .or_else(|| match key {
                    "tabBarBackground" => data["ui"]["editorBackground"].as_str(),
                    "info" => data["ui"]["accent"].as_str(),
                    _ => None,
                })
                .or_else(|| fallback["ui"][key].as_str())
                .expect(key);
            Color32::from_hex(color).expect("hex color")
        });
        Self { ui, light }
    }
}
// Each window runs on its own UI thread. Rendering reads a precomputed palette.
thread_local! {static COLORS:Cell<Colors>=Cell::new(Colors::from_theme(0));}
pub fn light_mode() -> bool {
    COLORS.get().light
}
pub fn background_color() -> Color32 {
    COLORS.get().ui[0]
}
pub fn panel_color() -> Color32 {
    COLORS.get().ui[1]
}
pub fn tile_color() -> Color32 {
    COLORS.get().ui[2]
}
pub fn border_color() -> Color32 {
    COLORS.get().ui[3]
}
pub fn text_color() -> Color32 {
    COLORS.get().ui[4]
}
pub fn secondary_color() -> Color32 {
    COLORS.get().ui[5]
}
pub fn accent_color() -> Color32 {
    COLORS.get().ui[6]
}
pub fn info_color() -> Color32 {
    COLORS.get().ui[7]
}
pub fn success_color() -> Color32 {
    COLORS.get().ui[8]
}
pub fn contrast_color() -> Color32 {
    COLORS.get().ui[9]
}
pub fn selection_color() -> Color32 {
    COLORS.get().ui[10]
}
pub fn accent_fill() -> Color32 {
    panel_color().lerp_to_gamma(accent_color(), 0.16)
}
#[derive(Default)]
pub struct Appearance(usize);
fn preference() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os(if cfg!(windows) {
            "LOCALAPPDATA"
        } else {
            "HOME"
        })?)
        .join("Rafu")
        .join("theme.txt"),
    )
}
impl Appearance {
    pub fn load() -> Self {
        let i = preference()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| THEMES.iter().position(|(name, _)| *name == s))
            .unwrap_or(0);
        COLORS.set(Colors::from_theme(i));
        Self(i)
    }
    pub fn menu(&mut self, ui: &mut Ui) {
        ui.menu_button(THEMES[self.0].0, |ui| {
            ui.label("Appearance");
            for (i, (title, _)) in THEMES.iter().enumerate() {
                if ui.selectable_label(i == self.0, *title).clicked() {
                    self.0 = i;
                    COLORS.set(Colors::from_theme(i));
                    view::apply_colors(ui.ctx());
                    if let Some(p) = preference() {
                        let _ = std::fs::create_dir_all(p.parent().unwrap());
                        let _ = std::fs::write(p, title);
                    }
                    ui.close();
                }
            }
            ui.separator();
            ui.label("Interface scale");
            let mut scale = ui.ctx().zoom_factor();
            if ui
                .add(Slider::new(&mut scale, 0.8..=1.5).step_by(0.05))
                .changed()
            {
                ui.ctx().set_zoom_factor(scale);
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_colors() {
        for i in 0..THEMES.len() {
            let c = Colors::from_theme(i);
            assert_ne!(c.ui[0], c.ui[4]);
        }
    }
}
