use super::*;
use view::*;

fn bounds(c: &board::Card, origin: Pos2, z: f32) -> Rect {
    Rect::from_min_size(origin + Vec2::from(c.pos) * z, Vec2::from(c.size) * z)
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
        ui.horizontal(|ui| {
            ui.heading("Terminals");
            if primary(ui, "New terminal   Ctrl+T").clicked() {
                self.new_terminal(ui.ctx());
            }
            if button(ui, "View Canvas", false).clicked() {
                self.active = None;
                self.expanded_terminal = None;
                self.page = Page::Workbench;
            }
        });
        ui.separator();
        let mut fresh = None;
        ScrollArea::vertical().show(ui, |ui| {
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
            for (i, card) in self.board.cards.iter_mut().enumerate() {
                if let Content::Terminal(shell) = card.content {
                    ui.horizontal(|ui| {
                        let name = card.terminal_title(shell);
                        if button(ui, &format!("Terminal {}   /   {name}", i + 1), false).clicked()
                        {
                            self.active = None;
                            self.expanded_terminal = Some(i);
                            self.page = Page::Workbench;
                            self.revealed_tab = None;
                            if let Some(t) = &mut card.terminal {
                                t.request_focus();
                            }
                        }
                        if let Some(t) = &card.terminal {
                            ui.colored_label(
                                if t.end.is_some() {
                                    secondary_color()
                                } else {
                                    success_color()
                                },
                                t.end.as_deref().unwrap_or("Running"),
                            );
                        } else {
                            ui.colored_label(secondary_color(), "Saved");
                        }
                        if let Some(id) = card.peer() {
                            ui.label(format!("Ready #{id}"));
                        } else if card.terminal.as_ref().is_some_and(|t| t.endpoint.is_some()) {
                            ui.label("Waiting for MCP");
                        }
                        if card.terminal.as_ref().is_none_or(|t| t.end.is_some()) {
                            if card.identity.is_some() && ui.button("Fresh agent").clicked() {
                                fresh = Some(i);
                            }
                            if ui.button("Start shell").clicked() {
                                self.board_dirty |= card.identity.take().is_some();
                                card.terminal = Some(Terminal::start(
                                    self.root.as_ref().unwrap(),
                                    shell,
                                    ui.ctx(),
                                ));
                            }
                        }
                        if button(ui, "Close", false).clicked() {
                            self.confirm = Some(Close::Terminal(i));
                        }
                    });
                }
            }
        });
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
        ui.horizontal(|ui| {
            self.sheet_menu(ui);
            #[cfg(windows)]
            if ui.available_width() > 540. {
                ComboBox::from_id_salt("shell")
                    .selected_text(self.shell.label())
                    .width(130.)
                    .show_ui(ui, |ui| {
                        for shell in [Shell::Command, Shell::PowerShell] {
                            ui.selectable_value(&mut self.shell, shell, shell.label());
                        }
                    });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
                    if button(ui, label, false).clicked() {
                        let scale = if factor == 0. {
                            1.
                        } else {
                            self.board.zoom * factor
                        };
                        self.board.zoom_at(self.viewport * 0.5, scale);
                        self.board_dirty = true;
                    }
                }
            });
        });
        ui.add_space(5.);
        let (r, bg) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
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
        if bg.dragged() {
            self.board.offset = (Vec2::from(self.board.offset) + bg.drag_delta()).into();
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
                "Start a canvas",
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
        let mut remove = None;
        let mut open = None;
        let mut edit = None;
        let mut connect = None;
        for (i, card) in self.board.cards.iter_mut().enumerate() {
            let rect = bounds(card, origin, z);
            if !r.intersects(rect) {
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
                painter.text(
                    rect.left_center() + vec2(6., 0.),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(13.),
                    text_color(),
                );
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
            if drag.dragged() {
                card.pos = (Vec2::from(card.pos) + drag.drag_delta() / z).into();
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
            painter
                .with_clip_rect(header.with_max_x(header.right() - 80. * z))
                .text(
                    title_pos + vec2(12., 0.) * z,
                    Align2::LEFT_CENTER,
                    title,
                    FontId::proportional(14. * z),
                    text_color(),
                );
            let action = |offset: f32, label: &str, hint: &str| {
                let c = header.right_center() - vec2(offset, 0.) * z;
                let response = ui
                    .interact(
                        Rect::from_center_size(c, vec2(32., 30.) * z).intersect(r),
                        id.with(label),
                        Sense::click(),
                    )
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
            if action(19., "×", "Remove from canvas") {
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
                        painter.text(
                            strip.left_center(),
                            Align2::LEFT_CENTER,
                            message,
                            FontId::proportional(13.),
                            secondary_color(),
                        );
                        let start = Rect::from_center_size(
                            strip.right_center() - vec2(48., 0.),
                            vec2(94., 30.),
                        );
                        if r.contains_rect(start)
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
                    for line in lines.iter() {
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
                    ScrollArea::vertical().id_salt(id).show(&mut child, |ui| {
                        let res = ui.add_sized(
                            body.size(),
                            TextEdit::multiline(text)
                                .frame(false)
                                .text_color(text_color())
                                .hint_text("Write a note…")
                                .font(FontId::proportional(16. * z))
                                .char_limit(16384),
                        );
                        if res.changed() {
                            self.board_dirty = true;
                        }
                        if res.has_focus() {
                            self.selected = Some(i);
                        }
                    });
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
                    if ui
                        .interact(body.intersect(r), id.with("image"), Sense::click())
                        .on_hover_cursor(CursorIcon::ZoomIn)
                        .clicked()
                    {
                        open = Some(path.clone());
                    }
                }
                Content::File(path) => {
                    let response = ui
                        .interact(body.intersect(r), id.with("file"), Sense::click())
                        .on_hover_text(path.display().to_string())
                        .on_hover_cursor(CursorIcon::PointingHand);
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
            let res = ui
                .interact(
                    Rect::from_center_size(grip, vec2(24., 24.)).intersect(r),
                    id.with("resize"),
                    Sense::drag(),
                )
                .on_hover_cursor(CursorIcon::ResizeNwSe);
            if res.dragged() {
                card.size = (Vec2::from(card.size) + res.drag_delta() / z)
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
        let caption = Rect::from_min_size(r.left_bottom() + vec2(12., -40.), vec2(410., 28.));
        p.rect_filled(caption, 6, panel_color());
        p.text(
            caption.center(),
            Align2::CENTER_CENTER,
            hint,
            FontId::proportional(12.),
            if self.link.is_some() {
                accent_color()
            } else {
                secondary_color()
            },
        );
    }
}
