//! Editable local references and declarative cards. Rendering never fetches data.
use super::*;
use view::*;

pub struct CardSource {
    index: usize,
    generation: u64,
    draft: String,
}

fn address(text: &str) -> Option<url::Url> {
    let url = url::Url::parse(text.trim()).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

impl App {
    pub fn edit_card(&mut self, i: usize) {
        let text = match &self.board.cards[i].content {
            Content::Web(s) | Content::Diagram(s) | Content::Generated(s) => s,
            _ => return,
        };
        self.source = Some(CardSource {
            index: i,
            generation: self.board_generation,
            draft: text.clone(),
        });
    }
    pub fn source_ui(&mut self, ctx: &Context) {
        let Some(editor) = &mut self.source else {
            return;
        };
        let Some(card) = self
            .board
            .cards
            .get_mut(editor.index)
            .filter(|_| editor.generation == self.board_generation)
        else {
            self.source = None;
            return;
        };
        let kind = match &card.content {
            Content::Web(_) => "Web link",
            Content::Diagram(_) => "Diagram",
            Content::Generated(_) => "Generated view",
            _ => {
                self.source = None;
                return;
            }
        };
        let web = matches!(card.content, Content::Web(_));
        let generated = matches!(card.content, Content::Generated(_));
        let mut close = false;
        let modal = Modal::new("edit-card".into()).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() * 0.78).min(880.));
            ui.heading(kind);
            if web {
                ui.add(
                    TextEdit::singleline(&mut editor.draft)
                        .hint_text("https://…")
                        .char_limit(2048)
                        .desired_width(f32::INFINITY),
                )
                .named("Web address");
            } else {
                ui.horizontal(|ui| {
                    let size = vec2(
                        ui.available_width() * 0.49,
                        (ctx.content_rect().height() * 0.6).min(500.),
                    );
                    ui.allocate_ui(size, |ui| {
                        ScrollArea::vertical()
                            .max_height(size.y)
                            .show(ui, |ui| {
                                ui.add_sized(
                                    size,
                                    TextEdit::multiline(&mut editor.draft)
                                        .code_editor()
                                        .char_limit(visual::LIMIT),
                                )
                                .named(kind);
                            })
                            .name_scrollbars(ui, "Card source");
                    });
                    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                    visual::paint(&ui.painter_at(r), r, &editor.draft, generated);
                });
            }
            let check = if web {
                address(&editor.draft)
                    .map(|_| ())
                    .ok_or_else(|| "Enter an HTTP or HTTPS address without a password.".to_string())
            } else {
                visual::validate(&editor.draft, generated)
            };
            ui.horizontal(|ui| {
                if check.is_ok() && primary(ui, "Apply").clicked() {
                    let draft = std::mem::take(&mut editor.draft);
                    card.content = if web {
                        Content::Web(draft)
                    } else if generated {
                        Content::Generated(draft)
                    } else {
                        Content::Diagram(draft)
                    };
                    self.board_dirty = true;
                    close = true;
                }
                if button(ui, "Cancel", false).clicked() {
                    close = true;
                }
                if let Err(msg) = check {
                    ui.colored_label(accent_color(), msg);
                }
            });
        });
        if close || modal.should_close() {
            self.source = None;
        }
    }
}

pub fn render(ui: &mut Ui, p: &Painter, id: Id, body: Rect, c: &Content, z: f32) -> bool {
    let target = body.intersect(p.clip_rect());
    if let Content::Web(s) = c {
        if let Some(url) = address(s) {
            let host = url.host_str().unwrap_or_default();
            p.text(
                body.left_top(),
                Align2::LEFT_TOP,
                host,
                FontId::proportional(17. * z),
                text_color(),
            );
            p.text(
                body.left_top() + vec2(0., 30.) * z,
                Align2::LEFT_TOP,
                url.path(),
                FontId::monospace(12. * z),
                secondary_color(),
            );
            let bottom = body.with_min_y(body.bottom() - 34. * z);
            p.text(
                bottom.left_center(),
                Align2::LEFT_CENTER,
                "Open in browser",
                FontId::proportional(14. * z),
                info_color(),
            );
            let open = ui.interact(bottom.intersect(target), id.with("url"), Sense::click());
            open.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), "Open in browser")
            });
            if open
                .on_hover_text(url.as_str())
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                ui.ctx().open_url(OpenUrl::new_tab(url.as_str()));
            }
        } else {
            p.text(
                body.center(),
                Align2::CENTER_CENTER,
                "Select to set URL",
                FontId::proportional(15. * z),
                secondary_color(),
            );
        }
    } else if let Content::Generated(s) | Content::Diagram(s) = c {
        visual::paint(p, body, s, matches!(c, Content::Generated(_)));
    }
    let edit = if matches!(c, Content::Web(_)) {
        body.with_max_y(body.bottom() - 35. * z)
    } else {
        body
    };
    let source = ui.interact(edit.intersect(target), id.with("source"), Sense::click());
    source.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            ui.is_enabled(),
            match c {
                Content::Web(_) => "Edit web address",
                Content::Diagram(_) => "Edit diagram source",
                _ => "Edit generated view source",
            },
        )
    });
    source
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Edit source")
        .clicked()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn link_is_explicit_and_web_only() {
        for s in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://a:b@localhost",
        ] {
            assert!(address(s).is_none());
        }
        assert!(address("http://localhost:8000/app").is_some());
    }
}
