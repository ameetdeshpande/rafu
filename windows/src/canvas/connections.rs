//! A saved link describes the user's intent. Only the transient message broker
//! knows whether two current sessions can exchange messages.
use super::*;
use board::{Edge, LinkEditor};

impl board::Sheet {
    fn peers(&self, e: &Edge) -> Option<(u64, u64)> {
        self.cards
            .get(e.from)?
            .peer()
            .zip(self.cards.get(e.to)?.peer())
    }
    fn live(&self, e: &Edge) -> bool {
        e.message
            && self
                .peers(e)
                .is_some_and(|(a, b)| self.links.connected(a, b))
    }
    fn link_state(&self, e: &Edge) -> &'static str {
        if !e.message {
            "Visual only"
        } else if self.peers(e).is_none() {
            "Offline"
        } else if !self.live(e) {
            "Paused"
        } else if !self.links.messaging_enabled() {
            "Off"
        } else if self.peers(e).is_some_and(|(a, b)| !self.links.ready(a, b)) {
            "Connecting"
        } else {
            "Live"
        }
    }
    fn endpoint_title(&self, i: usize) -> String {
        let title = match &self.cards[i].content {
            Content::Terminal(shell) => self.cards[i].terminal_title(*shell),
            Content::Note(text) => text
                .lines()
                .find(|s| !s.trim().is_empty())
                .unwrap_or("Note")
                .chars()
                .take(60)
                .collect(),
            Content::Web(_) => "Web link".into(),
            Content::Generated(_) => "Generated view".into(),
            Content::Diagram(_) => "Diagram".into(),
            Content::Drawing(_) => "Whiteboard".into(),
            Content::File(path) | Content::Image(path) => file_name(path),
        };
        format!("#{}  {title}", i + 1)
    }
    fn link_display(&self, e: &Edge) -> LinkDisplay {
        let state = self.link_state(e);
        let activity = self
            .peers(e)
            .filter(|_| state == "Live")
            .and_then(|(a, b)| {
                self.links
                    .activity(a, b)
                    .map(|m| (m, m.from == b && m.to == a))
            });
        let reverse = activity.is_some_and(|(_, back)| back);
        let (from, to) = if reverse {
            (e.to, e.from)
        } else {
            (e.from, e.to)
        };
        let role = |i: usize| {
            let name = self.cards[i]
                .identity
                .as_ref()
                .map(|id| id.role.trim())
                .unwrap_or("");
            if name.is_empty() {
                format!("#{}", i + 1)
            } else {
                format!("#{} {}", i + 1, name)
            }
        };
        let arrow = if activity.is_some() || !e.message {
            "to"
        } else {
            "↔"
        };
        let direction = format!("{}  {arrow}  {}", role(from), role(to));
        let status = match activity {
            Some((m, _)) if m.reply => format!("Reply · {}", m.status),
            Some((m, _)) => m.status.to_owned(),
            None if state == "Live" => "Live · Idle".into(),
            None => state.into(),
        };
        let detail = if e.label.is_empty() {
            status
        } else {
            format!("{status}  ·  {}", e.label)
        };
        LinkDisplay {
            direction,
            detail,
            state,
            reverse,
            activity: activity.map(|(m, _)| m),
        }
    }
    fn link_description(&self, e: &Edge) -> String {
        self.link_display(e).title()
    }
}

struct LinkDisplay {
    direction: String,
    detail: String,
    state: &'static str,
    reverse: bool,
    activity: Option<crate::links::Activity>,
}
impl LinkDisplay {
    fn title(&self) -> String {
        format!("{}  ·  {}", self.direction, self.detail)
    }
}

impl App {
    // The Terminals page uses the same saved connection. Disconnect pauses it
    // rather than erasing the user's label or changing the arrow direction.
    pub(super) fn toggle_message_link(&mut self, a: usize, b: usize) {
        let Some((x, y)) = self.board.cards[a].peer().zip(self.board.cards[b].peer()) else {
            return;
        };
        let i = match self.board.edge_index(a, b) {
            Some(i) => i,
            None if self.board.edges.len() < 200 && a != b => {
                self.board.edges.push([a, b].into());
                self.board.edges.len() - 1
            }
            None => {
                self.status = "Remove a link first.".into();
                return;
            }
        };
        self.board.edges[i].message = true;
        self.board.links.toggle(x, y);
        self.board_dirty = true;
        self.status = format!(
            "Message link · {}",
            self.board.link_state(&self.board.edges[i])
        );
    }

    pub(super) fn link_menu(&mut self, ui: &mut Ui) {
        let count = self.board.edges.len();
        ui.menu_button(format!("Links  {count}"), |ui| {
            ui.set_max_width(350.);
            if ui
                .add_enabled(
                    self.board.cards.len() >= 2 && count < 200,
                    Button::new("Connect cards…"),
                )
                .clicked()
            {
                self.board.edit_link(None, 0, 1);
                ui.close();
            }
            if count == 0 {
                return;
            }
            ui.separator();
            ui.small("Select a link to edit it");
            ScrollArea::vertical()
                .max_height(245.)
                .show(ui, |ui| {
                    for i in 0..count {
                        let e = &self.board.edges[i];
                        let label = self.board.link_description(e);
                        if ui
                            .add(Button::new(&label).truncate())
                            .on_hover_text(&label)
                            .clicked()
                        {
                            self.board.edit_link(Some(i), 0, 0);
                            ui.close();
                        }
                    }
                })
                .name_scrollbars(ui, "Ensemble links");
        })
        .response
        .named("Ensemble links");
    }

    fn apply_link(&mut self, editor: LinkEditor, remove: bool) {
        let LinkEditor {
            index, mut draft, ..
        } = editor;
        draft.label = draft.label.trim().to_owned();
        if let Some(i) = index {
            let old = &self.board.edges[i];
            if (remove || !draft.message || !old.joins(draft.from, draft.to))
                && self.board.live(old)
                && let Some((x, y)) = self.board.peers(old)
            {
                self.board.links.toggle(x, y);
            }
            if remove {
                self.board.edges.remove(i);
            } else {
                self.board.edges[i] = draft;
            }
        } else {
            self.board.edges.push(draft);
            if self.board.edges.len() == 1 {
                let view = Rect::from_min_size(Pos2::ZERO, self.viewport);
                if self.board.cards.iter().all(|card| {
                    view.contains_rect(bounds(card, self.board.offset.into(), self.board.zoom))
                }) {
                    self.board.fit(self.viewport);
                }
            }
        }
        self.board_dirty = true;
        self.status = if remove {
            "Link removed."
        } else {
            "Link saved. Select its label or open Links to edit it."
        }
        .into();
    }

    pub(crate) fn edit_link_ui(&mut self, ctx: &Context) {
        let Some(mut editor) = self.board.link_editor.take() else {
            return;
        };
        let mut save = false;
        let mut remove = false;
        let mut cancel = false;
        let modal = Modal::new("edit-link".into()).show(ctx, |ui| {
            ui.set_width(410.);
            ui.spacing_mut().interact_size.y = 32.;
            ui.heading(if editor.index.is_some() {
                "Edit link"
            } else {
                "Connect cards"
            });
            let draft = &mut editor.draft;
            for (label, end) in [("From", &mut draft.from), ("To", &mut draft.to)] {
                ui.horizontal(|ui| {
                    ui.add_sized([54., 32.], Label::new(label));
                    ComboBox::from_id_salt(label)
                        .width(345.)
                        .truncate()
                        .selected_text(self.board.endpoint_title(*end))
                        .show_ui(ui, |ui| {
                            for i in 0..self.board.cards.len() {
                                ui.selectable_value(end, i, self.board.endpoint_title(i));
                            }
                        })
                        .response
                        .named(label);
                });
            }
            let field = ui
                .add(
                    TextEdit::singleline(&mut draft.label)
                        .char_limit(120)
                        .hint_text("Link label (optional)")
                        .desired_width(f32::INFINITY),
                )
                .named("Link label");
            if editor.focus {
                field.request_focus();
                editor.focus = false;
            }
            let submit = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let terminals = [draft.from, draft.to]
                .iter()
                .all(|&i| matches!(self.board.cards[i].content, Content::Terminal(_)));
            if !terminals {
                draft.message = false;
            }
            ui.horizontal(|ui| {
                if ui.button("Reverse").clicked() {
                    std::mem::swap(&mut draft.from, &mut draft.to);
                }
                if terminals {
                    ui.selectable_value(&mut draft.message, false, "Visual only");
                    ui.selectable_value(&mut draft.message, true, "Message link");
                }
            });
            if draft.message {
                let saved = editor.index.is_some_and(|i| self.board.edges[i] == *draft);
                if !saved {
                    ui.label(
                        "Messages go both ways. Save the link, then select it to resume messaging.",
                    );
                } else if self.board.peers(draft).is_none() {
                    ui.label("Offline. Start both terminals with Rafu MCP to enable messaging.");
                } else {
                    let live = self.board.live(draft);
                    ui.horizontal(|ui| {
                        ui.label(format!(
                            "Messages both ways · {}",
                            self.board.link_state(draft)
                        ));
                        if ui
                            .add_enabled(
                                live || self.board.links.messaging_enabled(),
                                Button::new(if live {
                                    "Pause messages"
                                } else {
                                    "Resume messages"
                                }),
                            )
                            .clicked()
                        {
                            self.toggle_message_link(draft.from, draft.to);
                            cancel = true;
                        }
                    });
                    if !self.board.links.messaging_enabled() {
                        ui.small("Agent control is Off. Change it in Terminals.");
                    }
                }
            } else {
                ui.label(
                    "A visual arrow points from the first card to the second. No messages pass.",
                );
            }
            let error = if draft.from == draft.to {
                Some("Choose two different cards.")
            } else if self
                .board
                .edge_index(draft.from, draft.to)
                .is_some_and(|i| Some(i) != editor.index)
            {
                Some("This pair already has a link. Edit it in Links.")
            } else if !draft.valid(&self.board.cards) {
                Some("Use up to 120 characters without control characters.")
            } else if editor.index.is_none() && self.board.edges.len() >= 200 {
                Some("Remove a link first.")
            } else {
                None
            };
            if let Some(text) = error {
                ui.colored_label(accent_color(), text);
            }
            ui.horizontal(|ui| {
                save = ui
                    .add_enabled(error.is_none(), Button::new("Save link"))
                    .clicked()
                    || (submit && error.is_none());
                cancel |= ui.button("Cancel").clicked();
                if editor.index.is_some() {
                    remove = ui.button("Remove link").clicked();
                }
            });
        });
        if save || remove {
            self.apply_link(editor, remove);
        } else if !cancel && !modal.should_close() {
            self.board.link_editor = Some(editor);
        }
    }
}

// Try both axes. A lane between the endpoints gives a short route. The
// outside lanes keep a long link visible even when a third card blocks it.
struct Route {
    points: [Pos2; 4],
    label: Option<Rect>,
}

fn route(cards: &[Rect], e: &Edge, view: Rect, occupied: &[Rect], size: Vec2) -> Route {
    let a = cards[e.from];
    let b = cards[e.to];
    let pair = a.union(b);
    let all = cards.iter().copied().fold(pair, Rect::union);
    let mut best = f32::INFINITY;
    let mut chosen = Route {
        points: [a.center(); 4],
        label: None,
    };
    for axis in 0..2 {
        let cross = 1 - axis;
        let mut start = a.center();
        let mut end = b.center();
        // Offset the ports towards the other card. Consecutive links on
        // a row must not put an outgoing dot on top of the incoming arrow.
        let shift = ((end[cross] - start[cross]) * 0.16).clamp(-36., 36.);
        start[cross] += shift.clamp(-a.size()[cross] * 0.25, a.size()[cross] * 0.25);
        end[cross] -= shift.clamp(-b.size()[cross] * 0.25, b.size()[cross] * 0.25);
        let span = (end[cross] - start[cross]).abs();
        let clearance = size[axis] * 0.5 + 7.;
        let between = (a.center()[axis] + b.center()[axis]) * 0.5;
        for lane in [
            between,
            pair.min[axis] - clearance,
            pair.max[axis] + clearance,
            all.min[axis] - 18.,
            all.max[axis] + 18.,
        ] {
            if a.min[axis] <= lane && lane <= a.max[axis]
                || b.min[axis] <= lane && lane <= b.max[axis]
            {
                continue;
            }
            start[axis] = if lane < a.min[axis] {
                a.min[axis]
            } else {
                a.max[axis]
            };
            end[axis] = if lane < b.min[axis] {
                b.min[axis]
            } else {
                b.max[axis]
            };
            let mut p = start;
            p[axis] = lane;
            let mut q = end;
            q[axis] = lane;
            let points = [start, p, q, end];
            let mut cost = span + (start[axis] - lane).abs() + (end[axis] - lane).abs();
            if span < 1. && start[axis] == end[axis] {
                continue;
            }
            if !view.contains(p) || !view.contains(q) {
                cost += 15000.;
            }
            for segment in points.windows(2) {
                let line = Rect::from_two_pos(segment[0], segment[1]);
                cost += cards
                    .iter()
                    .filter(|c| c.shrink(0.1).intersects(line))
                    .count() as f32
                    * 25000.;
                if occupied.iter().any(|r| r.intersects(line)) {
                    cost += 1200.;
                }
            }
            if cost >= best {
                continue;
            }
            let label = [0.5, 0.3, 0.7]
                .into_iter()
                .map(|t| Rect::from_center_size(p.lerp(q, t), size))
                .find(|r| {
                    view.contains_rect(*r)
                        && !cards
                            .iter()
                            .chain(occupied)
                            .any(|c| c.expand(2.).intersects(*r))
                });
            if label.is_none() {
                cost += 3000.;
            }
            if cost < best {
                best = cost;
                chosen = Route { points, label };
            }
        }
    }
    chosen
}

fn arrow(p: &Painter, tip: Pos2, tail: Pos2, color: Color32, filled: bool) {
    let delta = tip - tail;
    let length = delta.length().min(12.);
    if length < 1. {
        return;
    }
    let base = tip - delta.normalized() * length;
    let wing = delta.normalized().rot90() * (length * 0.5);
    let points = vec![base + wing, tip, base - wing];
    if filled {
        p.add(Shape::convex_polygon(points, color, Stroke::NONE));
    } else {
        p.line(points, Stroke::new(2_f32, color));
    }
}

impl App {
    pub(super) fn draw_links(&mut self, ui: &mut Ui, p: &Painter, r: Rect, origin: Pos2, z: f32) {
        if self.board.edges.is_empty() {
            return;
        }
        let cards: Vec<_> = self
            .board
            .cards
            .iter()
            .map(|c| bounds(c, origin, z))
            .collect();
        let mut occupied = vec![Rect::from_min_size(
            r.left_bottom() + vec2(12., -40.),
            vec2(440., 28.),
        )];
        let mut labels = Vec::new();
        for (i, e) in self.board.edges.iter().enumerate() {
            let display = self.board.link_display(e);
            let active = display.activity.is_some_and(|m| m.active);
            let color = if active {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(1));
                accent_color()
            } else if display.state == "Live"
                && display.activity.is_none_or(|m| m.status == "Delivered")
            {
                success_color()
            } else if e.message {
                info_color()
            } else {
                accent_color()
            };
            let measure = |s: &str, size: f32| {
                p.layout_no_wrap(s.to_owned(), FontId::proportional(size), color)
                    .size()
                    .x
            };
            let width = (measure(&display.direction, 13.).max(measure(&display.detail, 12.)) + 22.)
                .min(270.)
                .min((r.width() * 0.46).max(90.));
            let route = route(&cards, e, r, &occupied, vec2(width, 42.));
            let [a, b, c, d] = route.points;
            for segment in route.points.windows(2) {
                if segment[0] != segment[1] {
                    p.line_segment(
                        [segment[0], segment[1]],
                        Stroke::new(if active { 3_f32 } else { 2. }, color),
                    );
                }
            }
            let (source, target, tail) = if display.reverse {
                (d, a, b)
            } else {
                (a, d, c)
            };
            if display.activity.is_some() || !e.message {
                arrow(p, target, tail, color, true);
                p.circle_filled(source, 4., color);
            } else {
                arrow(p, d, c, color, false);
                arrow(p, a, b, color, false);
            }
            if let Some(rect) = route.label {
                occupied.push(rect);
                labels.push((i, rect, display, color));
            }
        }
        for (i, rect, display, color) in labels {
            let title = display.title();
            let response = ui
                .interact(rect, ui.id().with(("ensemble-link", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!("Edit link · {title}"));
            response.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, format!("Edit link · {title}"))
            });
            let hot = response.hovered() || response.has_focus();
            p.rect_filled(rect, 10, if hot { tile_color() } else { panel_color() });
            p.rect_stroke(
                rect,
                10,
                Stroke::new(if hot { 2_f32 } else { 1_f32 }, color),
                StrokeKind::Inside,
            );
            let inner = rect.shrink2(vec2(10., 2.));
            card_text(
                p,
                inner.with_max_y(inner.center().y),
                &display.direction,
                13.,
                text_color(),
            );
            card_text(
                p,
                inner.with_min_y(inner.center().y),
                &display.detail,
                12.,
                color,
            );
            if response.clicked() {
                self.board.edit_link(Some(i), 0, 0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_link_clears_middle_card_and_all_three_labels_stay_separate() {
        let cards: Vec<_> = (0..3)
            .map(|i| Rect::from_min_size(pos2(30. + i as f32 * 300., 85.), vec2(266., 180.)))
            .collect();
        let view = Rect::from_min_size(Pos2::ZERO, vec2(1000., 400.));
        let mut labels = Vec::new();
        for pair in [[0, 1], [1, 2], [2, 0]] {
            let path = route(&cards, &pair.into(), view, &labels, vec2(150., 24.));
            for segment in path.points.windows(2) {
                assert!(!cards.iter().any(|c| {
                    c.shrink(0.2)
                        .intersects(Rect::from_two_pos(segment[0], segment[1]))
                }));
            }
            let label = path.label.expect("visible editable label");
            assert!(!labels.iter().chain(&cards).any(|r| r.intersects(label)));
            if pair == [2, 0] {
                assert_ne!(labels[0].center().y, label.center().y);
            }
            labels.push(label);
            assert!(cards[pair[0]].contains(path.points[0]));
            assert!(cards[pair[1]].contains(path.points[3]));
        }
    }

    #[test]
    fn three_roles_fit_in_a_row_and_triangle_with_full_message_labels() {
        let view = Rect::from_min_size(Pos2::ZERO, vec2(1004., 502.));
        let mut app = App {
            viewport: view.size(),
            ..App::default()
        };
        for (i, name) in ["Builder", "Tester", "Review and docs"]
            .into_iter()
            .enumerate()
        {
            app.add(Content::Terminal(Shell::Command), String::new());
            app.board.cards[i].identity = Some(
                serde_json::from_value(serde_json::json!({
                    "tool":if i==0 {"Claude"} else {"Grok"}, "role":name,"profile":"",
                    "role_model":if i==2 {"gpt-6.2-sol"} else {""}
                }))
                .unwrap(),
            );
        }
        for [from, to] in [[0, 1], [0, 2], [1, 2]] {
            app.board.edges.push(Edge {
                from,
                to,
                label: "Test cases".into(),
                message: true,
            });
        }
        for triangle in [false, true] {
            if triangle {
                app.board.cards[2].pos = [416., 500.];
            }
            app.board.fit(view.size());
            let card_rects: Vec<_> = app
                .board
                .cards
                .iter()
                .map(|c| bounds(c, app.board.offset.into(), app.board.zoom))
                .collect();
            let mut occupied = vec![Rect::from_min_size(
                view.left_bottom() + vec2(12., -40.),
                vec2(440., 28.),
            )];
            for e in &app.board.edges {
                let path = route(&card_rects, e, view, &occupied, vec2(235., 42.));
                let label = path
                    .label
                    .unwrap_or_else(|| panic!("missing badge {e:?}, triangle {triangle}"));
                for segment in path.points.windows(2) {
                    assert!(!card_rects.iter().any(|c| {
                        c.shrink(0.2)
                            .intersects(Rect::from_two_pos(segment[0], segment[1]))
                    }));
                }
                assert!(
                    !occupied
                        .iter()
                        .chain(&card_rects)
                        .any(|r| r.intersects(label))
                );
                occupied.push(label);
            }
            assert!(
                app.board
                    .link_description(&app.board.edges[1])
                    .contains("Review and docs")
            );
            assert!(
                app.board.cards[2]
                    .terminal_title(Shell::Command)
                    .contains("gpt-6.2-sol")
            );
        }
    }

    #[test]
    fn all_three_link_badges_can_be_clicked_after_fit_at_windows_scales() {
        use eframe::egui::Event as Input;
        let ctx = Context::default();
        theme(&ctx);
        ctx.enable_accesskit();
        let mut app = App {
            viewport: vec2(980., 540.),
            ..App::default()
        };
        for i in 0..3 {
            app.add(Content::Terminal(Shell::Command), String::new());
            app.board.cards[i].pos = [i as f32 * 765., 42.];
        }
        for [from, to] in [[0, 1], [1, 2], [2, 0]] {
            app.board.edges.push(Edge {
                from,
                to,
                label: format!("Review {}", from + 1),
                message: from == 1,
            });
        }
        app.board.fit(app.viewport);
        for scale in [1., 1.5, 2.] {
            let frame = |app: &mut App, events| {
                let mut input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(980., 600.))),
                    events,
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                ctx.run(input, |ctx| {
                    CentralPanel::default().show(ctx, |ui| app.canvas(ui));
                })
            };
            for i in 0..3 {
                let tree = frame(&mut app, vec![])
                    .platform_output
                    .accesskit_update
                    .unwrap();
                let name = format!(
                    "Edit link · {}",
                    app.board.link_description(&app.board.edges[i])
                );
                let rect = tree
                    .nodes
                    .iter()
                    .find(|(_, n)| n.label() == Some(&name))
                    .unwrap_or_else(|| panic!("missing {name}"))
                    .1
                    .bounds()
                    .unwrap();
                let pos = pos2(
                    (rect.x0 + rect.x1) as f32 * 0.5,
                    (rect.y0 + rect.y1) as f32 * 0.5,
                );
                let click = |pressed| Input::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                };
                frame(
                    &mut app,
                    vec![Input::PointerMoved(pos), click(true), click(false)],
                );
                assert_eq!(app.board.link_editor.take().unwrap().index, Some(i));
            }
        }
    }

    #[test]
    fn link_label_keyboard_save_cancel_and_restore_keep_direction() {
        use eframe::egui::Event as Input;
        let ctx = Context::default();
        theme(&ctx);
        let mut app = App {
            viewport: vec2(960., 540.),
            ..App::default()
        };
        for _ in 0..3 {
            app.add(Content::Terminal(Shell::Command), String::new());
        }
        let frame = |app: &mut App, events: Vec<Input>| {
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| app.edit_link_ui(ctx),
            );
        };
        let key = |key| Input::Key {
            key,
            physical_key: None,
            modifiers: Modifiers::NONE,
            pressed: true,
            repeat: false,
        };
        app.board.edit_link(None, 2, 0);
        frame(&mut app, vec![]);
        frame(
            &mut app,
            vec![Input::Text("  Review results  ".into()), key(Key::Enter)],
        );
        assert!(app.board.link_editor.is_none());
        assert_eq!(app.board.edges[0].label, "Review results");
        app.board.edit_link(Some(0), 0, 0);
        frame(&mut app, vec![]);
        frame(&mut app, vec![Input::Text("bad".into()), key(Key::Escape)]);
        assert!(app.board.link_editor.is_none());
        assert_eq!(app.board.edges[0].label, "Review results");
        app.board.edges[0].message = true;
        let mut restored: Board = serde_json::from_str(&app.board.encode().unwrap()).unwrap();
        assert_eq!(restored.edges, app.board.edges);
        assert_eq!(restored.link_state(&restored.edges[0]), "Offline");
        restored.remove(1);
        let edge = &restored.edges[0];
        assert_eq!((edge.from, edge.to), (1, 0));
        assert_eq!(edge.label, "Review results");
    }
}
