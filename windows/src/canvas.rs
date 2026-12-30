use super::*;
use view::*;

fn bounds(c: &board::Card, origin: Pos2, z: f32) -> Rect {
    Rect::from_min_size(origin + Vec2::from(c.pos) * z, Vec2::from(c.size) * z)
}

// Keep full names in accessibility and hover text. Ellipsize by measured
// glyph width, so even proportional and non-Latin names have a clear inset.
pub(super) fn card_text(p: &Painter, area: Rect, label: &str, size: f32, color: Color32) {
    if !area.is_positive() || area.height() < size {
        return;
    }
    let mut job = epaint::text::LayoutJob::simple_singleline(
        label.to_owned(),
        FontId::proportional(size),
        color,
    );
    job.wrap = epaint::text::TextWrapping::truncate_at_width(area.width());
    let galley = p.layout_job(job);
    p.with_clip_rect(area).galley(
        area.left_center() - vec2(0., galley.size().y * 0.5),
        galley,
        color,
    );
}

// Keyboard movement is expressed in screen points, just like a pointer drag.
pub(super) fn arrow_delta(response: &Response) -> Vec2 {
    if !response.has_focus() || !response.enabled() {
        return Vec2::ZERO;
    }
    response.ctx.memory_mut(|m| {
        m.set_focus_lock_filter(
            response.id,
            EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        )
    });
    response.ctx.input_mut(|input| {
        let mut step = |key| f32::from(input.consume_key(Modifiers::NONE, key)) * 8.;
        vec2(
            step(Key::ArrowRight) - step(Key::ArrowLeft),
            step(Key::ArrowDown) - step(Key::ArrowUp),
        )
    })
}

fn dots(p: &Painter, r: Rect, origin: Pos2, zoom: f32) {
    let spacing = 24.
        * if zoom < 0.25 {
            1.
        } else if zoom < 0.65 {
            zoom * 2.
        } else {
            zoom
        };
    let start = r.min
        + vec2(
            (origin.x - r.min.x).rem_euclid(spacing),
            (origin.y - r.min.y).rem_euclid(spacing),
        );
    for x in 0..=(r.width() / spacing) as i32 {
        for y in 0..=(r.height() / spacing) as i32 {
            p.circle_filled(
                start + vec2(x as f32, y as f32) * spacing,
                1.,
                border_color(),
            );
        }
    }
}

impl board::Card {
    pub fn terminal_title(&self, shell: Shell) -> String {
        self.terminal
            .as_ref()
            .map(|t| t.name.clone())
            .or_else(|| self.identity.as_ref().map(|id| id.label()))
            .unwrap_or_else(|| shell.label().to_owned())
    }
    pub fn peer(&self) -> Option<u64> {
        self.terminal.as_ref()?.peer()
    }
}
impl App {
    fn toggle_link(&mut self, a: usize, b: usize, live_menu: bool) {
        if a == b {
            return;
        }
        let edge = [a.min(b), a.max(b)];
        let visual = self.board.edges.contains(&edge);
        let mut change = true;
        if let (Some(x), Some(y)) = (self.board.cards[a].peer(), self.board.cards[b].peer()) {
            let live = self.board.links.connected(x, y);
            if live_menu || live || !visual {
                if !visual && self.board.edges.len() >= 200 {
                    self.status = "Remove a link first.".into();
                    return;
                }
                self.board.links.toggle(x, y);
                change = live || !visual;
                self.status = if live {
                    "Live link disconnected."
                } else {
                    "Live link connected. Review messages in Terminals."
                }
                .into();
            }
        } else if !visual {
            self.status =
                "Visual link only. For messages, prepare both agents before launch.".into();
        }
        if change {
            self.board.link(a, b);
            self.board_dirty = true;
        }
    }

    pub fn terminal_list(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.heading("Terminals");
            if primary(ui, "New terminal   Ctrl+T").clicked() {
                self.new_terminal(ui.ctx());
            }
            if button(ui, "View Ensemble", false).clicked() {
                self.active = None;
                self.expanded_terminal = None;
                self.page = Page::Workbench;
            }
        });
        ui.separator();
        let mut fresh = None;
        ScrollArea::vertical()
            .show(ui, |ui| {
                let peers: Vec<_> = self
                    .board
                    .cards
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| Some((i, c.peer()?)))
                    .collect();
                if let Some((a, b)) = self.board.links.show(ui, &peers) {
                    self.toggle_link(a, b, true);
                }
                ui.separator();
                let sheet = &mut self.board.sheet;
                let width = ui.available_width();
                let compact = width < 775.;
                let gap = ui.spacing().item_spacing.x;
                // Use the same name and status columns even for stopped shells.
                // Close stays against the trailing edge in both layouts.
                let name_width = (width - if compact { 300. } else { 594. }).max(80.);
                for (i, card) in sheet.cards.iter_mut().enumerate() {
                    let Content::Terminal(shell) = card.content else {
                        continue;
                    };
                    let endpoint = if let Some(id) = card.peer() {
                        format!("#{id} · {}", sheet.links.readiness(id))
                    } else if card.terminal.as_ref().is_some_and(|t| t.endpoint.is_some()) {
                        "Waiting for MCP".into()
                    } else {
                        String::new()
                    };
                    let title = format!("Terminal {}   /   {}", i + 1, card.terminal_title(shell));
                    let mut actions = |ui: &mut Ui, card: &mut board::Card| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let close = button(ui, "Close", false)
                                .named(&format!("Close terminal {}", i + 1));
                            if close.clicked() {
                                self.confirm = Some(Close::Terminal(i));
                            }
                            if card.terminal.as_ref().is_none_or(|t| t.end.is_some()) {
                                let start = ui
                                    .button("Start shell")
                                    .named(&format!("Start shell in terminal {}", i + 1));
                                if start.clicked() {
                                    self.board_dirty |= card.identity.take().is_some();
                                    card.terminal = Some(Terminal::start(
                                        self.root.as_ref().unwrap(),
                                        shell,
                                        ui.ctx(),
                                    ));
                                }
                                if card.identity.is_some()
                                    && ui
                                        .button("Fresh agent")
                                        .named(&format!("Start fresh agent in terminal {}", i + 1))
                                        .clicked()
                                {
                                    fresh = Some(i);
                                }
                            }
                        });
                    };
                    ui.horizontal(|ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(name_width, 34.), Sense::click());
                        let response = response
                            .on_hover_text(&title)
                            .on_hover_cursor(CursorIcon::PointingHand);
                        response
                            .widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &title));
                        let hot = response.has_focus() || response.hovered();
                        ui.painter().rect_filled(
                            rect,
                            5,
                            if hot { accent_fill() } else { tile_color() },
                        );
                        card_text(
                            ui.painter(),
                            rect.shrink2(vec2(9., 0.)),
                            &title,
                            14.,
                            if hot { accent_color() } else { text_color() },
                        );
                        if response.clicked() {
                            self.active = None;
                            self.expanded_terminal = Some(i);
                            self.page = Page::Workbench;
                            if let Some(t) = &mut card.terminal {
                                t.request_focus();
                            }
                        }
                        let (status, color) = match &card.terminal {
                            None => ("Saved", secondary_color()),
                            Some(t) => t
                                .end
                                .as_deref()
                                .map_or(("Running", success_color()), |s| (s, secondary_color())),
                        };
                        for (value, color, size) in [
                            (status, color, 100.),
                            (endpoint.as_str(), text_color(), 188. - 2. * gap),
                        ] {
                            ui.add_sized(
                                [size, 34.],
                                Label::new(RichText::new(value).color(color))
                                    .halign(Align::Min)
                                    .truncate(),
                            )
                            .on_hover_text(value);
                        }
                        if !compact {
                            actions(ui, card);
                        }
                    });
                    if compact {
                        ui.horizontal(|ui| actions(ui, card));
                        ui.separator();
                    }
                }
            })
            .name_scrollbars(ui, "Terminals");
        if let Some(i) = fresh {
            self.fresh_agent(i, ui.ctx());
        }
    }

    pub fn remove_card(&mut self, i: usize) {
        let replacement = self.expanded_terminal.filter(|&n| n == i).and_then(|_| {
            let group = self.board.groups.iter().find(|g| g.contains(i))?;
            (0..self.board.cards.len()).find(|&n| n != i && group.contains(n))
        });
        self.expanded_terminal = replacement.map(|n| n - usize::from(n > i));
        self.board.remove(i);
        self.board_dirty = true;
        self.link = None;
        self.selected = None;
        // A shifted card must never inherit another note's undo history.
        self.board_generation += 1;
    }

    pub fn canvas(&mut self, ui: &mut Ui) {
        if let Some(index) = self.expanded_terminal {
            self.terminal_tab(ui, index);
            return;
        }
        let compact = ui.available_width() < 730.;
        let selectors = |ui: &mut Ui, app: &mut Self| {
            let width = ((ui.available_width() - ui.spacing().item_spacing.x) * 0.5).min(160.);
            let size = vec2(width, 34.);
            let layout = Layout::left_to_right(Align::Center);
            ui.allocate_ui_with_layout(size, layout, |ui| app.sheet_menu(ui));
            #[cfg(any(windows, test))]
            ui.allocate_ui_with_layout(size, layout, |ui| {
                let selector = ComboBox::from_id_salt("shell")
                    .selected_text(app.shell.label())
                    .width(width)
                    .truncate()
                    .show_ui(ui, |ui| {
                        for shell in [
                            Shell::Command,
                            #[cfg(windows)]
                            Shell::PowerShell,
                        ] {
                            ui.selectable_value(&mut app.shell, shell, shell.label());
                        }
                    })
                    .response;
                selector.widget_info(|| {
                    WidgetInfo::labeled(
                        WidgetType::ComboBox,
                        true,
                        format!("Choose shell · {}", app.shell.label()),
                    )
                });
            });
        };
        ui.scope(|ui| {
            // Reserve the complete row before placing the first control.
            // Otherwise each taller widget shifts the center for later ones.
            ui.spacing_mut().interact_size.y = 34.;
            if compact {
                ui.horizontal(|ui| selectors(ui, self));
            }
            ui.horizontal(|ui| {
                if !compact {
                    selectors(ui, self);
                }
                if ui.available_width() < 400. {
                    ui.spacing_mut().button_padding.x = 5.;
                    ui.spacing_mut().item_spacing.x = 4.;
                }
                ui.with_layout(
                    Layout::right_to_left(Align::Center).with_main_wrap(true),
                    |ui| {
                        if primary(ui, "+  Terminal")
                            .on_hover_text("New terminal   Ctrl+T")
                            .clicked()
                        {
                            self.new_terminal(ui.ctx());
                        }
                        if button(ui, "+   Note", false)
                            .on_hover_text("Ctrl+N")
                            .clicked()
                        {
                            self.add(Content::Note(String::new()), String::new());
                        }
                        if button(ui, "Fit all", false).clicked() && !self.board.cards.is_empty() {
                            self.board.fit(self.viewport);
                            self.board_dirty = true;
                        }
                        for (label, factor) in [
                            ("+", 1.2),
                            (&format!("{:.0}%", 100. * self.board.zoom)[..], 0.),
                            ("−", 1. / 1.2),
                        ] {
                            let name = if factor == 0. {
                                "Reset zoom"
                            } else if factor > 1. {
                                "Zoom in"
                            } else {
                                "Zoom out"
                            };
                            let response = button(ui, label, false).named(name).on_hover_text(name);
                            if response.clicked() {
                                let scale = if factor == 0. {
                                    1.
                                } else {
                                    self.board.zoom * factor
                                };
                                self.board.zoom_at(self.viewport * 0.5, scale);
                                self.board_dirty = true;
                            }
                        }
                    },
                );
            });
        });
        ui.add_space(5.);
        let (r, bg) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        bg.widget_info(|| WidgetInfo::labeled(WidgetType::Panel, true, "Pan Ensemble"));
        if !r.is_positive() || !r.is_finite() {
            return;
        }
        // Retain the view centre when panels move. If all cards fitted before
        // the resize, keep them visible on a smaller monitor as well.
        if self.viewport != r.size() && !self.board.cards.is_empty() && self.viewport.x > 0. {
            let before = Rect::from_min_size(Pos2::ZERO, self.viewport);
            let origin = Pos2::from(self.board.offset);
            if self
                .board
                .cards
                .iter()
                .all(|c| before.contains_rect(bounds(c, origin, self.board.zoom)))
            {
                self.board.fit(r.size());
            } else {
                self.board.offset =
                    (Vec2::from(self.board.offset) + (r.size() - self.viewport) * 0.5).into();
            }
        }
        self.viewport = r.size();
        let p = ui.painter_at(r);
        p.rect_filled(r, 9, background_color().lerp_to_gamma(panel_color(), 0.42));
        p.rect_stroke(r, 9, Stroke::new(1_f32, border_color()), StrokeKind::Inside);
        let pan = bg.drag_delta() + arrow_delta(&bg);
        if pan != Vec2::ZERO {
            self.board.offset = (Vec2::from(self.board.offset) + pan).into();
            self.board_dirty = true;
        }
        if bg.clicked() {
            self.selected = None;
            self.link = None;
        }
        if let Some(mouse) = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|pos| r.contains(*pos))
        {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            let over_note = self.board.cards.iter().any(|c| {
                matches!(&c.content, Content::Note(_) | Content::Terminal(_))
                    && bounds(c, r.min + Vec2::from(self.board.offset), self.board.zoom)
                        .contains(mouse)
            });
            if scroll != 0. && !over_note && !self.board.cards.is_empty() {
                self.board
                    .zoom_at(mouse - r.min, self.board.zoom * (scroll * 0.004).exp());
                self.board_dirty = true;
            }
        }
        let z = self.board.zoom;
        let origin = r.min + Vec2::from(self.board.offset);
        dots(&p, r.shrink(4.), origin, z);
        if self.board.cards.is_empty() {
            let c = r.center();
            let well = Rect::from_center_size(c, vec2(392., 230.));
            p.rect_filled(well, 16, panel_color());
            p.rect_stroke(
                well,
                16,
                Stroke::new(1_f32, border_color()),
                StrokeKind::Inside,
            );
            mark(&p, c - vec2(0., 65.), 37.);
            p.text(
                c - vec2(0., 13.),
                Align2::CENTER_CENTER,
                "Start an Ensemble",
                FontId::proportional(24.),
                text_color(),
            );
            p.text(
                c + vec2(0., 23.),
                Align2::CENTER_CENTER,
                "Drop a file here or use + beside a file.",
                FontId::proportional(15.),
                secondary_color(),
            );
            if ui
                .put(
                    Rect::from_center_size(c + vec2(-79., 68.), vec2(154., 36.)),
                    Button::new(RichText::new("+   New terminal").color(contrast_color()))
                        .fill(accent_color())
                        .corner_radius(6),
                )
                .clicked()
            {
                self.new_terminal(ui.ctx());
            }
            if ui
                .put(
                    Rect::from_center_size(c + vec2(87., 68.), vec2(142., 36.)),
                    Button::new(RichText::new("+   Add a note").color(text_color()))
                        .fill(border_color())
                        .corner_radius(6),
                )
                .clicked()
            {
                self.add(Content::Note(String::new()), String::new());
            }
            return;
        }

        for &[a, b] in &self.board.edges {
            let live = self.board.cards[a]
                .peer()
                .zip(self.board.cards[b].peer())
                .is_some_and(|(x, y)| self.board.links.connected(x, y));
            let a = bounds(&self.board.cards[a], origin, z);
            let b = bounds(&self.board.cards[b], origin, z);
            if !r.intersects(a.union(b).expand(34.)) {
                continue;
            }
            let (left, right) = if a.center().x < b.center().x {
                (a, b)
            } else {
                (b, a)
            };
            let (s, t) = (left.right_center(), right.left_center());
            let dx = vec2(((t.x - s.x) * 0.45).max(30.), 0.);
            p.add(epaint::CubicBezierShape::from_points_stroke(
                [s, s + dx, t - dx, t],
                false,
                Color32::TRANSPARENT,
                Stroke::new(2_f32, accent_color()),
            ));
            if live {
                p.text(
                    s.lerp(t, 0.5),
                    Align2::CENTER_BOTTOM,
                    "Live",
                    FontId::proportional(13.),
                    success_color(),
                );
            }
            for point in [s, t] {
                p.circle_filled(point, 4., accent_color());
            }
        }
        let mut fresh = None;
        let mut focus_card = None;
        let mut highlighted = None;
        let mut remove = None;
        let mut open = None;
        let mut edit = None;
        let mut connect = None;
        for (i, card) in self.board.cards.iter_mut().enumerate() {
            let rect = bounds(card, origin, z);
            if !rect.is_finite() || !r.intersect(rect).is_positive() {
                continue;
            }
            let id = ui.id().with(("card", self.board_generation, i));
            let note = matches!(card.content, Content::Note(_));
            let accent = if note { accent_color() } else { info_color() };
            let painter = p.with_clip_rect(r.intersect(rect));
            let selected = self.selected == Some(i) || self.link == Some(i);
            if z < 0.45 {
                let label = format!(
                    "{} · {}",
                    i + 1,
                    match &card.content {
                        Content::Terminal(shell) => card.terminal_title(*shell),
                        Content::Note(_) => "Note".into(),
                        Content::Drawing(_) => "Whiteboard".into(),
                        Content::File(p) | Content::Image(p) => file_name(p),
                        Content::Diagram(_) => "Diagram".into(),
                        Content::Generated(_) => "Generated view".into(),
                        Content::Web(_) => "Web link".into(),
                    }
                );
                let response = ui
                    .interact(rect.intersect(r), id, Sense::click())
                    .on_hover_text(&label);
                response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
                painter.rect_filled(rect, 4, tile_color());
                painter.rect_stroke(
                    rect,
                    4,
                    Stroke::new(
                        if response.has_focus() || response.hovered() {
                            3_f32
                        } else {
                            1.
                        },
                        accent,
                    ),
                    StrokeKind::Inside,
                );
                let inset = rect.shrink2(vec2(7., 2.));
                if inset.width() < 48. {
                    let size = (inset.height() * 0.72).clamp(9., 13.);
                    if inset.height() >= size {
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            i + 1,
                            FontId::proportional(size),
                            text_color(),
                        );
                    }
                } else if inset.height() >= 36.
                    && let Content::Terminal(shell) = card.content
                {
                    let mut title = format!("#{}", i + 1);
                    let detail = if let Some(identity) = &card.identity {
                        // At 64 cards the role can still fit on its own line.
                        // The full identity remains available on focus and hover.
                        if inset.width() < 104. && !identity.role.is_empty() {
                            identity.role.clone()
                        } else {
                            if !identity.role.is_empty() {
                                title.push_str(" · ");
                                title.push_str(&identity.role);
                            }
                            if identity.profile.is_empty() {
                                identity.agent().to_owned()
                            } else {
                                format!("{} · {}", identity.agent(), identity.profile)
                            }
                        }
                    } else if cfg!(windows) && shell == Shell::Command && inset.width() < 110. {
                        "cmd.exe".into()
                    } else {
                        shell.label().into()
                    };
                    let y = inset.center().y;
                    card_text(
                        &painter,
                        inset.with_min_y(y - 18.).with_max_y(y),
                        &title,
                        13.,
                        text_color(),
                    );
                    card_text(
                        &painter,
                        inset.with_min_y(y).with_max_y(y + 18.),
                        &detail,
                        12.,
                        accent,
                    );
                } else {
                    card_text(&painter, inset, &label, 13., text_color());
                }
                if response.hovered() || (response.has_focus() && highlighted.is_none()) {
                    highlighted = Some(label);
                }
                if response.clicked() {
                    focus_card = Some(i);
                }
                continue;
            }
            let header = Rect::from_min_size(rect.min, vec2(rect.width(), 38. * z));
            let body = rect
                .shrink2(vec2(14., 10.) * z)
                .with_min_y(header.bottom() + 10. * z);
            let drag = ui
                .interact(
                    header.intersect(r),
                    id.with("header"),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::Grab);
            let movement = drag.drag_delta() + arrow_delta(&drag);
            if movement != Vec2::ZERO {
                card.pos = (Vec2::from(card.pos) + movement / z).into();
                self.board_dirty = true;
                self.selected = Some(i);
            }
            if drag.clicked() {
                self.selected = Some(i);
                if self.link.is_some() {
                    connect = Some(i);
                }
            }
            p.rect_filled(
                rect.translate(vec2(1., 5.)),
                10,
                Color32::from_black_alpha(50),
            );
            p.rect_filled(
                rect,
                10,
                if note {
                    panel_color().lerp_to_gamma(accent_color(), 0.09)
                } else {
                    panel_color()
                },
            );
            painter.rect_filled(
                header,
                CornerRadius {
                    nw: 10,
                    ne: 10,
                    sw: 0,
                    se: 0,
                },
                if note { accent_fill() } else { tile_color() },
            );
            p.rect_stroke(
                rect,
                10,
                Stroke::new(
                    if selected { 1.7_f32 } else { 1. },
                    if selected { accent } else { border_color() },
                ),
                StrokeKind::Inside,
            );
            let title = match &card.content {
                Content::Web(_) => "Web link".into(),
                Content::Generated(_) => "Generated view".into(),
                Content::Diagram(_) => "Diagram".into(),
                Content::Drawing(_) => "Whiteboard".into(),
                Content::Terminal(shell) => {
                    format!("Terminal {}   /   {}", i + 1, card.terminal_title(*shell))
                }
                Content::Note(_) => "Note".to_owned(),
                Content::File(path) | Content::Image(path) => file_name(path),
            };
            drag.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    true,
                    format!("Card {} · {title}", i + 1),
                )
            });
            if drag.has_focus() {
                painter.rect_stroke(header, 2, Stroke::new(2_f32, accent), StrokeKind::Inside);
            }
            let title_pos = header.left_center() + vec2(15., 0.) * z;
            painter.circle_filled(title_pos, 3.5 * z, accent);
            card_text(
                &painter,
                header
                    .with_min_x(title_pos.x + 12. * z)
                    .with_max_x(header.right() - 80. * z),
                &title,
                (14. * z).max(12.),
                text_color(),
            );
            let drag = drag.on_hover_text(&title);
            let action = |offset: f32, label: &str, hint: &str| {
                let c = header.right_center() - vec2(offset, 0.) * z;
                let area = Rect::from_center_size(c, vec2(32., 30.) * z).intersect(r);
                if !area.is_positive() {
                    return false;
                }
                let response = ui
                    .interact(area, id.with(label), Sense::click())
                    .on_hover_text(hint)
                    .on_hover_cursor(CursorIcon::PointingHand);
                response.widget_info(|| {
                    WidgetInfo::labeled(
                        WidgetType::Button,
                        true,
                        format!("{hint} · card {}", i + 1),
                    )
                });
                if response.has_focus() {
                    painter.rect_stroke(
                        response.rect,
                        2,
                        Stroke::new(2_f32, accent),
                        StrokeKind::Inside,
                    );
                }
                painter.text(
                    c,
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(14. * z),
                    if response.hovered() {
                        text_color()
                    } else {
                        accent
                    },
                );
                response.clicked()
            };
            if action(57., "Link", "Choose another card to add or remove a link") {
                connect = Some(i);
            }
            if action(19., "×", "Remove from Ensemble") {
                remove = Some(i);
            }
            match &mut card.content {
                Content::Terminal(shell) => {
                    if drag.double_clicked() {
                        self.expanded_terminal = Some(i);
                        if let Some(t) = &mut card.terminal {
                            t.request_focus();
                        }
                    } else if let Some(t) = &mut card.terminal
                        && t.show(ui, id.with("terminal"), body, r, z, true)
                    {
                        self.selected = Some(i);
                    }
                    if card.terminal.as_ref().is_none_or(|t| t.end.is_some()) {
                        let message = card
                            .terminal
                            .as_ref()
                            .and_then(|t| t.end.as_deref())
                            .unwrap_or("Saved terminal");
                        let strip = body.with_min_y(body.bottom() - 40.);
                        painter.rect_filled(strip, 4, background_color());
                        let reserve = if card.identity.is_some() { 225. } else { 104. };
                        card_text(
                            &painter,
                            strip.with_max_x(strip.right() - reserve),
                            message,
                            13.,
                            secondary_color(),
                        );
                        let start = Rect::from_center_size(
                            strip.right_center() - vec2(48., 0.),
                            vec2(94., 30.),
                        );
                        if body.contains_rect(start)
                            && r.contains_rect(start)
                            && ui.put(start, Button::new("Start shell")).clicked()
                        {
                            self.board_dirty |= card.identity.take().is_some();
                            card.terminal = Some(Terminal::start(
                                self.root.as_ref().unwrap(),
                                *shell,
                                ui.ctx(),
                            ));
                        }
                        let agent = start.translate(vec2(-112., 0.)).expand2(vec2(8., 0.));
                        if card.identity.is_some()
                            && body.contains_rect(agent)
                            && r.contains_rect(agent)
                            && ui.put(agent, Button::new("Fresh agent")).clicked()
                        {
                            fresh = Some(i);
                        }
                    }
                }
                content @ (Content::Diagram(_) | Content::Web(_) | Content::Generated(_)) => {
                    if card_source::render(ui, &painter.with_clip_rect(body), id, body, content, z)
                    {
                        edit = Some(i);
                    }
                }
                Content::Drawing(lines) => {
                    let draw = ui
                        .interact(body.intersect(r), id.with("pen"), Sense::click_and_drag())
                        .on_hover_cursor(CursorIcon::Crosshair);
                    draw.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Other,
                            true,
                            format!("Draw on whiteboard {}", i + 1),
                        )
                    });
                    if draw.drag_started() && lines.len() < 1024 {
                        lines.push(vec![]);
                    }
                    if draw.dragged()
                        && let Some(pt) = draw.interact_pointer_pos()
                        && body.contains(pt)
                        && lines.iter().map(Vec::len).sum::<usize>() < 32000
                        && let Some(last) = lines.last_mut()
                    {
                        last.push(((pt - body.min) / body.size()).into());
                        self.board_dirty = true;
                    }
                    if draw.secondary_clicked() {
                        lines.pop();
                        self.board_dirty = true;
                    }
                    for line in lines.iter().filter(|line| line.len() >= 2) {
                        painter.line(
                            line.iter()
                                .map(|xy| body.min + body.size() * Vec2::from(*xy))
                                .collect(),
                            Stroke::new(2. * z, success_color()),
                        );
                    }
                    draw.on_hover_text("Drag to draw. Right click to undo a stroke.");
                }
                Content::Note(text) => {
                    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(body));
                    child.set_clip_rect(body.intersect(r));
                    ScrollArea::vertical()
                        .id_salt(id)
                        .show(&mut child, |ui| {
                            let res = ui.add_sized(
                                body.size(),
                                TextEdit::multiline(text)
                                    .frame(false)
                                    .text_color(text_color())
                                    .hint_text("Write a note…")
                                    .font(FontId::proportional(16. * z))
                                    .char_limit(16384),
                            );
                            ui.ctx().accesskit_node_builder(res.id, |node| {
                                node.set_label(format!("Edit note {}", i + 1))
                            });
                            if res.changed() {
                                self.board_dirty = true;
                            }
                            if res.has_focus() {
                                self.selected = Some(i);
                            }
                        })
                        .name_scrollbars(&child, &format!("Note {}", i + 1));
                }
                Content::Image(path) => {
                    if let Some(t) = &card.texture {
                        let size = t.size_vec2();
                        let ratio = body.size() / size;
                        let target =
                            Rect::from_center_size(body.center(), size * ratio.x.min(ratio.y));
                        painter.image(
                            t.id(),
                            target,
                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                            Color32::WHITE,
                        );
                    } else {
                        painter.text(
                            body.center(),
                            Align2::CENTER_CENTER,
                            if card.preview.is_empty() {
                                "Loading…"
                            } else {
                                "Image unavailable"
                            },
                            FontId::proportional(14. * z),
                            secondary_color(),
                        );
                    }
                    let image = ui
                        .interact(body.intersect(r), id.with("image"), Sense::click())
                        .on_hover_cursor(CursorIcon::ZoomIn);
                    image.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            true,
                            format!("Open image {}", file_name(path)),
                        )
                    });
                    if image.clicked() {
                        open = Some(path.clone());
                    }
                }
                Content::File(path) => {
                    let response = ui
                        .interact(body.intersect(r), id.with("file"), Sense::click())
                        .on_hover_text(path.display().to_string())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    response.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            true,
                            format!("Open file {}", file_name(path)),
                        )
                    });
                    let content = painter.with_clip_rect(body.with_max_y(body.bottom() - 26. * z));
                    for (n, line) in card.preview.lines().enumerate() {
                        content.text(
                            body.min + vec2(0., n as f32 * 18. * z),
                            Align2::LEFT_TOP,
                            line,
                            FontId::monospace(12.5 * z),
                            if n == 0 {
                                text_color()
                            } else {
                                secondary_color()
                            },
                        );
                    }
                    painter.text(
                        body.left_bottom(),
                        Align2::LEFT_BOTTOM,
                        "Open file",
                        FontId::proportional(13. * z),
                        if response.hovered() {
                            text_color()
                        } else {
                            info_color()
                        },
                    );
                    if response.clicked() {
                        if self.link.is_some() {
                            connect = Some(i);
                        } else {
                            open = Some(path.clone());
                        }
                    }
                }
            }
            let grip = rect.right_bottom() - vec2(12., 12.);
            for shift in [0., 5.] {
                painter.line_segment(
                    [grip + vec2(-4. + shift, 5.), grip + vec2(5., -4. + shift)],
                    Stroke::new(1.4_f32, secondary_color()),
                );
            }
            let handle = Rect::from_center_size(grip, vec2(24., 24.)).intersect(r);
            if !handle.is_positive() {
                continue;
            }
            let res = ui
                .interact(handle, id.with("resize"), Sense::drag())
                .on_hover_cursor(CursorIcon::ResizeNwSe);
            ui.ctx().accesskit_node_builder(res.id, |node| {
                node.set_role(accesskit::Role::Splitter);
                node.set_label(format!("Resize card {}", i + 1));
                node.set_description("Use arrow keys to change the width or height.");
            });
            if res.has_focus() {
                painter.rect_stroke(
                    res.rect,
                    2,
                    Stroke::new(1.5_f32, accent),
                    StrokeKind::Inside,
                );
            }
            let resize = res.drag_delta() + arrow_delta(&res);
            if resize != Vec2::ZERO {
                card.size = (Vec2::from(card.size) + resize / z)
                    .clamp(vec2(220., 140.), Vec2::splat(1400.))
                    .into();
                self.board_dirty = true;
            }
        }
        if let Some(i) = fresh {
            self.fresh_agent(i, ui.ctx());
        }
        if let Some(i) = focus_card {
            let card = &self.board.cards[i];
            let zoom = (r.size() / Vec2::from(card.size)).min_elem().clamp(0.5, 1.);
            let center = Vec2::from(card.pos) + Vec2::from(card.size) * 0.5;
            self.board.zoom = zoom;
            self.board.offset = (r.size() * 0.5 - center * zoom).into();
            self.selected = Some(i);
            self.board_dirty = true;
        }
        if let Some(i) = connect {
            if let Some(a) = self.link.take() {
                self.toggle_link(a, i, false);
            } else {
                self.link = Some(i);
            }
        }
        if let Some(i) = remove {
            if self.board.cards[i]
                .terminal
                .as_ref()
                .is_some_and(|t| t.end.is_none())
            {
                self.confirm = Some(Close::Terminal(i));
            } else if matches!(&self.board.cards[i].content,Content::Note(text)|Content::Generated(text)|Content::Diagram(text)|Content::Web(text) if !text.is_empty())
                || matches!(&self.board.cards[i].content,Content::Drawing(lines) if !lines.is_empty())
            {
                self.confirm = Some(Close::Note(i));
            } else {
                self.remove_card(i);
            }
        }
        if let Some(i) = edit {
            self.edit_card(i);
        }
        if let Some(path) = open {
            self.open(ui.ctx(), path, false);
        }
        let hint = if z < 0.45 {
            "Overview   ·   Select a card to zoom in"
        } else if self.link.is_some() {
            "Select a second card header to toggle a link   •   Esc cancels"
        } else {
            "Drag background to pan    /    Scroll to zoom    /    Drag header to move"
        };
        let width = (r.width() - 24.).min(if highlighted.is_some() { 640. } else { 440. });
        if width > 50. && r.height() >= 90. {
            let caption = Rect::from_min_size(r.left_bottom() + vec2(12., -40.), vec2(width, 28.));
            p.rect_filled(caption, 6, panel_color());
            card_text(
                &p,
                caption.shrink2(vec2(10., 0.)),
                highlighted.as_deref().unwrap_or(hint),
                12.,
                if highlighted.is_some() {
                    text_color()
                } else if self.link.is_some() {
                    accent_color()
                } else {
                    secondary_color()
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(size: Vec2, scale: f32) -> RawInput {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        input
    }

    fn terminals(count: usize) -> App {
        let mut app = App {
            viewport: vec2(960., 480.),
            ..Default::default()
        };
        for i in 0..count {
            app.add(Content::Terminal(Shell::Command), String::new());
            if i % 2 == 1 {
                app.board.cards[i].identity=Some(serde_json::from_value(
                    serde_json::json!({"tool":"Claude","role":"A very long title for code review","profile":"Development"})).unwrap());
            }
        }
        app.board = serde_json::from_str(&app.board.encode().unwrap()).unwrap();
        app
    }

    fn control(tree: &accesskit::TreeUpdate, name: &str) -> accesskit::Rect {
        tree.nodes
            .iter()
            .find(|(_, n)| n.label().is_some_and(|s| s.starts_with(name)))
            .unwrap_or_else(|| panic!("Missing control {name}"))
            .1
            .bounds()
            .unwrap()
    }

    #[test]
    fn restored_ensemble_fit_keeps_balanced_rows_padding_and_valid_meshes() {
        let ctx = Context::default();
        theme(&ctx);
        ctx.enable_accesskit();
        for count in [4, 14, 20, 64] {
            let mut app = terminals(count);
            for scale in [1., 1.5, 2.] {
                for size in [
                    vec2(1280., 709.),
                    vec2(420., 360.),
                    vec2(980., 310.),
                    vec2(1600., 900.),
                ] {
                    let output = ctx.run(input(size, scale), |ctx| {
                        CentralPanel::default().show(ctx, |ui| app.canvas(ui));
                    });
                    assert_eq!(ctx.pixels_per_point(), scale);
                    let tree = output.platform_output.accesskit_update.unwrap();
                    let a = control(&tree, "Choose Ensemble");
                    let b = control(&tree, "Choose shell");
                    assert!(a.x1 <= b.x0 && b.x1 <= size.x as f64);
                    assert_eq!((a.y0, a.y1), (b.y0, b.y1));
                    for name in [
                        "Fit all",
                        "Zoom in",
                        "Zoom out",
                        "Reset zoom",
                        "+  Terminal",
                    ] {
                        let button = control(&tree, name);
                        assert!(button.x0 >= 0. && button.x1 <= size.x as f64, "{button:?}");
                    }
                    let area = Rect::from_min_max(
                        pos2(19., 19.),
                        (app.viewport - vec2(19., 51.)).to_pos2(),
                    );
                    let rects: Vec<_> = app
                        .board
                        .cards
                        .iter()
                        .map(|c| bounds(c, app.board.offset.into(), app.board.zoom))
                        .collect();
                    let mut rows = Vec::new();
                    for (i, rect) in rects.iter().enumerate() {
                        assert!(
                            area.contains_rect(*rect),
                            "{size:?} {count} {rect:?} in {area:?}"
                        );
                        assert!(rects[..i].iter().all(|r| !r.intersects(*rect)));
                        if i == 0 || rect.top() != rects[i - 1].top() {
                            rows.push(0);
                        }
                        *rows.last_mut().unwrap() += 1;
                    }
                    assert!(rows.iter().max().unwrap() - rows.iter().min().unwrap() <= 1);
                    if count == 64 {
                        assert!(*rows.iter().min().unwrap() >= 4, "{rows:?}");
                    }
                    for primitive in ctx.tessellate(output.shapes, output.pixels_per_point) {
                        if let epaint::Primitive::Mesh(m) = primitive.primitive {
                            assert!(m.is_valid());
                            assert!(
                                m.vertices
                                    .iter()
                                    .all(|v| v.pos.is_finite() && v.uv.is_finite())
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn keyboard_activation_targets_the_last_terminal_without_starting_a_shell() {
        let ctx = Context::default();
        theme(&ctx);
        ctx.enable_accesskit();
        let mut app = terminals(64);
        app.selected = None;
        let frame = |app: &mut App, key: Option<Key>| {
            let mut raw = input(vec2(1000., 520.), 2.);
            if let Some(key) = key {
                raw.events.push(eframe::egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
            ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    if key.is_none() && app.selected.is_none() {
                        let target = ui.id().with(("card", app.board_generation, 63usize));
                        ctx.memory_mut(|m| m.request_focus(target));
                    }
                    app.canvas(ui);
                });
            })
        };
        frame(&mut app, None);
        let output = frame(&mut app, Some(Key::Enter));
        assert_eq!(app.selected, Some(63));
        assert!(app.board.zoom >= 0.5);
        let tree = output.platform_output.accesskit_update.unwrap();
        let _ = control(
            &tree,
            "64 · A very long title for code review · Claude Code",
        );
        let expanded = frame(&mut app, None)
            .platform_output
            .accesskit_update
            .unwrap();
        let _ = control(&expanded, "Resize card 64");
        assert!(app.board.cards.iter().all(|c| c.terminal.is_none()));
    }

    #[test]
    fn terminal_actions_keep_their_columns_when_names_change() {
        let ctx = Context::default();
        theme(&ctx);
        ctx.enable_accesskit();
        let mut app = terminals(4);
        for scale in [1., 1.5, 2.] {
            for width in [465., 800., 1280.] {
                let output = ctx.run(input(vec2(width, 780.), scale), |ctx| {
                    CentralPanel::default().show(ctx, |ui| app.terminal_list(ui));
                });
                let tree = output.platform_output.accesskit_update.unwrap();
                for name in ["Close terminal", "Start shell in terminal", "Terminal"] {
                    let first = control(&tree, &format!("{name} 1"));
                    for i in 2..=4 {
                        let next = control(&tree, &format!("{name} {i}"));
                        assert_eq!((next.x0, next.x1), (first.x0, first.x1), "{name}");
                        assert!(next.y0 > first.y1 && next.x1 <= width as f64);
                    }
                }
            }
        }
    }
}
