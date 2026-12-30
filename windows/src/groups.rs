//! Saved split groups are layout references into one sheet. They never own a
//! shell or contain a command. A card and its pane use the same live session.
use super::*;
use serde::{Deserialize, Serialize};
use view::*;

#[derive(Clone, Serialize, Deserialize)]
pub enum Pane {
    Leaf(usize),
    Split {
        down: bool,
        ratio: f32,
        children: Box<[Pane; 2]>,
    },
}
// Logical points, independent of display scale. Leave space for a title,
// at least six rows of text, and the active cursor after each split.
const PANE_MIN: Vec2 = Vec2::new(260., 150.);
const DIVIDER: f32 = 6.;

impl Pane {
    fn minimum(&self) -> Vec2 {
        match self {
            Self::Leaf(_) => PANE_MIN,
            Self::Split { down, children, .. } => {
                let axis = usize::from(*down);
                let a = children[0].minimum();
                let b = children[1].minimum();
                let mut size = a.max(b);
                size[axis] = a[axis] + DIVIDER + b[axis];
                size
            }
        }
    }

    pub fn contains(&self, id: usize) -> bool {
        match self {
            Self::Leaf(i) => *i == id,
            Self::Split { children, .. } => children.iter().any(|p| p.contains(id)),
        }
    }
    pub fn first(&self) -> usize {
        match self {
            Self::Leaf(i) => *i,
            Self::Split { children, .. } => children[0].first(),
        }
    }
    fn count(&self) -> usize {
        match self {
            Self::Leaf(_) => 1,
            Self::Split { children, .. } => children[0].count() + children[1].count(),
        }
    }
    fn split(&mut self, id: usize, new: usize, down: bool) {
        match self {
            Self::Leaf(i) if *i == id => {
                *self = Self::Split {
                    down,
                    ratio: 0.5,
                    children: Box::new([Self::Leaf(id), Self::Leaf(new)]),
                }
            }
            Self::Leaf(_) => {}
            Self::Split { children, .. } => {
                for c in children.iter_mut() {
                    c.split(id, new, down)
                }
            }
        }
    }
    // Return false if this entire subtree was removed.
    fn remove(&mut self, id: usize) -> bool {
        match self {
            Self::Leaf(i) if *i == id => return false,
            Self::Leaf(i) => {
                if *i > id {
                    *i -= 1;
                }
            }
            Self::Split { children, .. } => {
                let left = children[0].remove(id);
                let right = children[1].remove(id);
                if !left || !right {
                    *self = children[usize::from(!left)].clone();
                }
            }
        }
        true
    }
    fn valid(&self, cards: &[board::Card], used: &mut HashSet<usize>) -> bool {
        match self {
            Self::Leaf(i) => {
                used.insert(*i)
                    && cards
                        .get(*i)
                        .is_some_and(|c| matches!(c.content, Content::Terminal(_)))
            }
            Self::Split {
                ratio, children, ..
            } => (0.1..=0.9).contains(ratio) && children.iter().all(|c| c.valid(cards, used)),
        }
    }
    fn place(&mut self, ui: &mut Ui, rect: Rect, areas: &mut Vec<(usize, Rect)>, dirty: &mut bool) {
        match self {
            Self::Leaf(i) => areas.push((*i, rect)),
            Self::Split {
                ratio,
                down,
                children,
            } => {
                let axis = usize::from(*down);
                let mut a = rect;
                let mut b = rect;
                // Preserve the saved ratio when the window shrinks. Reserve
                // the minimum for the *entire* nested tree on each side.
                let min = rect.min[axis] + children[0].minimum()[axis] + DIVIDER / 2.;
                let max = rect.max[axis] - children[1].minimum()[axis] - DIVIDER / 2.;
                let center = (rect.min[axis] + rect.size()[axis] * *ratio).clamp(min, max.max(min));
                a.max[axis] = center - DIVIDER / 2.;
                b.min[axis] = center + DIVIDER / 2.;
                let mut handle = rect;
                handle.min[axis] = a.max[axis];
                handle.max[axis] = b.min[axis];
                let res = ui
                    .interact(
                        handle,
                        ui.id().with(("divider", children[1].first())),
                        Sense::drag(),
                    )
                    .on_hover_cursor(if *down {
                        CursorIcon::ResizeVertical
                    } else {
                        CursorIcon::ResizeHorizontal
                    });
                ui.ctx().accesskit_node_builder(res.id, |node| {
                    node.set_role(accesskit::Role::Splitter);
                    node.set_label(format!(
                        "Resize split before terminal {}",
                        children[1].first() + 1
                    ));
                    node.set_orientation(if *down {
                        accesskit::Orientation::Horizontal
                    } else {
                        accesskit::Orientation::Vertical
                    });
                    node.set_numeric_value(center as f64);
                    node.set_min_numeric_value(min as f64);
                    node.set_max_numeric_value(max.max(min) as f64);
                });
                let step = canvas::arrow_delta(&res)[axis];
                if step != 0. {
                    let next = (center + step).clamp(min, max.max(min));
                    *ratio = ((next - rect.min[axis]) / rect.size()[axis]).clamp(0.1, 0.9);
                    *dirty = true;
                }
                if res.dragged()
                    && let Some(pos) = res.interact_pointer_pos()
                {
                    *ratio =
                        ((pos[axis] - rect.min[axis]) / rect.size()[axis].max(1.)).clamp(0.1, 0.9);
                    *dirty = true;
                }
                if res.double_clicked() {
                    *ratio = 0.5;
                    *dirty = true;
                }
                ui.painter().rect_filled(
                    handle.shrink(1.),
                    2,
                    if res.hovered() || res.has_focus() {
                        accent_color()
                    } else {
                        border_color()
                    },
                );
                children[0].place(ui, a, areas, dirty);
                children[1].place(ui, b, areas, dirty);
            }
        }
    }
}

impl board::Sheet {
    pub fn groups_valid(&self) -> bool {
        let mut used = HashSet::new();
        self.groups
            .iter()
            .all(|p| (2..=10).contains(&p.count()) && p.valid(&self.cards, &mut used))
    }
    pub fn remove_from_groups(&mut self, id: usize) {
        self.groups.retain_mut(|p| p.remove(id) && p.count() > 1);
    }
}
impl App {
    pub fn split_shell(&mut self, ctx: &Context, id: usize, down: bool) {
        let group = self.board.groups.iter().position(|p| p.contains(id));
        if group.is_some_and(|i| self.board.groups[i].count() >= 10) {
            self.status = "Maximum of 10 panes in one group.".into();
            return;
        }
        let n = self.board.cards.len();
        self.new_terminal(ctx);
        if self.board.cards.len() == n {
            return;
        }
        let i = group.unwrap_or_else(|| {
            self.board.groups.push(Pane::Leaf(id));
            self.board.groups.len() - 1
        });
        self.board.groups[i].split(id, n, down);
        self.expanded_terminal = Some(n);
    }
    pub fn terminal_tab(&mut self, ui: &mut Ui, i: usize) {
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Back to Ensemble", false).clicked() {
                self.expanded_terminal = None;
            }
            if button(ui, "Split right", false)
                .on_hover_text("Ctrl+T")
                .clicked()
            {
                self.split_shell(ui.ctx(), i, false);
            }
            if button(ui, "Split down", false).clicked() {
                self.split_shell(ui.ctx(), i, true);
            }
            if let Some(t) = &self.board.cards[i].terminal
                && button(ui, "Copy screen", false).clicked()
            {
                ui.ctx().copy_text(t.text());
            }
            if button(ui, "Close pane", false).clicked() {
                self.confirm = Some(Close::Terminal(i));
            }
        });
        // Splitting or leaving above can change the target in this very frame.
        let Some(mut i) = self.expanded_terminal else {
            return;
        };
        let rect = ui.available_rect_before_wrap();
        let mut areas = vec![];
        let sheet = &mut self.board.sheet;
        if let Some(group) = sheet.groups.iter_mut().find(|p| p.contains(i)) {
            let min = group.minimum();
            if rect.width() >= min.x && rect.height() >= min.y {
                group.place(ui, rect, &mut areas, &mut self.board_dirty);
            } else {
                // Keep the group and its running sessions intact. When the
                // splits cannot fit, switch panes in place at full width.
                ui.horizontal_wrapped(|ui| {
                    ui.label("Show pane");
                    for (n, card) in sheet.cards.iter_mut().enumerate() {
                        if !group.contains(n) {
                            continue;
                        }
                        let Content::Terminal(shell) = card.content else {
                            continue;
                        };
                        let name = format!("Terminal {} · {}", n + 1, card.terminal_title(shell));
                        let r = button(ui, &(n + 1).to_string(), n == i).on_hover_text(&name);
                        r.widget_info(|| {
                            WidgetInfo::selected(WidgetType::SelectableLabel, true, n == i, &name)
                        });
                        if r.clicked() {
                            i = n;
                            self.expanded_terminal = Some(n);
                            if let Some(t) = &mut card.terminal {
                                t.request_focus();
                            }
                        }
                    }
                });
                areas.push((i, ui.available_rect_before_wrap()));
            }
        } else {
            areas.push((i, rect));
        }
        let mut fresh = None;
        // Finish the toolbar and explorer before recycling draw buffers for
        // the much denser terminal rows on affected Windows GL drivers.
        if areas.len() > 1 {
            sync_gl(ui.painter());
        }
        for (n, rect) in areas {
            if rect.width() < 35. || rect.height() < 40. {
                continue;
            }
            let c = &mut self.board.cards[n];
            let Content::Terminal(shell) = c.content else {
                continue;
            };
            let title = c.terminal_title(shell);
            let header = rect.with_max_y(rect.top() + 32.);
            let id = ui.id().with(("terminal-tab", self.board_generation, n));
            let p = ui.painter_at(header);
            p.rect_filled(
                header,
                4,
                if n == i { border_color() } else { tile_color() },
            );
            let state = c
                .terminal
                .as_ref()
                .and_then(|t| t.end.as_deref())
                .unwrap_or_default();
            let stopped = c.terminal.as_ref().is_none_or(|t| t.end.is_some());
            let reserve = if !stopped {
                0.
            } else if c.identity.is_some() && header.width() > 210. {
                205.
            } else {
                96.
            };
            let area = header
                .shrink2(vec2(8., 0.))
                .with_max_x(header.right() - reserve - 8.);
            let label = format!("Terminal {} · {}   {}", n + 1, title, state);
            let number = (n + 1).to_string();
            canvas::card_text(
                &p,
                area,
                if area.width() < 96. { &number } else { &label },
                13.,
                if n == i {
                    accent_color()
                } else {
                    secondary_color()
                },
            );
            if stopped {
                if c.identity.is_some()
                    && header.width() > 210.
                    && ui
                        .put(
                            header
                                .with_min_x(header.right() - 205.)
                                .with_max_x(header.right() - 98.),
                            Button::new("Fresh agent"),
                        )
                        .clicked()
                {
                    self.expanded_terminal = Some(n);
                    fresh = Some(n);
                }
                if ui
                    .put(
                        header.with_min_x((header.right() - 96.).max(header.left())),
                        Button::new("Start shell"),
                    )
                    .clicked()
                {
                    self.expanded_terminal = Some(n);
                    i = n;
                    self.board_dirty |= c.identity.take().is_some();
                    c.terminal = Some(Terminal::start(
                        self.root.as_ref().unwrap(),
                        shell,
                        ui.ctx(),
                    ));
                }
            } else {
                let title_response = ui
                    .interact(header, id.with("title"), Sense::click())
                    .on_hover_text(&label);
                title_response.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::SelectableLabel,
                        true,
                        n == i,
                        format!("Terminal {} · {}", n + 1, title),
                    )
                });
                if title_response.clicked()
                    && let Some(t) = &mut c.terminal
                {
                    self.expanded_terminal = Some(n);
                    i = n;
                    t.request_focus();
                }
            }
            if let Some(t) = &mut c.terminal
                && t.show(ui, id, rect.with_min_y(header.bottom()), rect, 1., n == i)
            {
                self.expanded_terminal = Some(n);
            }
        }
        if let Some(n) = fresh {
            self.fresh_agent(n, ui.ctx());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removal_collapses_and_reindexes_panes() {
        let mut tree = Pane::Leaf(1);
        tree.split(1, 3, true);
        tree.split(3, 5, false);
        assert_eq!(tree.count(), 3);
        tree.remove(3);
        assert!(tree.contains(4));
        assert!(tree.contains(1));
        tree.remove(1);
        assert_eq!(tree.first(), 3);
        assert_eq!(tree.count(), 1);
    }

    #[test]
    fn nested_splits_reserve_space_without_changing_the_saved_layout() {
        let ctx = Context::default();
        let mut tree = Pane::Leaf(8);
        for n in 9..18 {
            tree.split(n - 1, n, n % 3 == 0);
        }
        let saved = serde_json::to_string(&tree).unwrap();
        let mut dirty = false;
        let size = tree.minimum();
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let mut areas = Vec::new();
                let rect = Rect::from_min_size(pos2(15., 33.), size);
                tree.place(ui, rect, &mut areas, &mut dirty);
                assert_eq!(areas.len(), 10);
                for (n, area) in &areas {
                    assert!(rect.contains_rect(*area));
                    assert!(area.width() >= PANE_MIN.x && area.height() >= PANE_MIN.y);
                    assert!(
                        areas
                            .iter()
                            .all(|(j, other)| j == n || !area.intersects(*other))
                    );
                }
            });
        });
        assert!(!dirty);
        assert_eq!(serde_json::to_string(&tree).unwrap(), saved);
    }

    #[test]
    fn terminal_14_alone_receives_markers_in_compact_and_wide_groups() {
        use eframe::egui::Event as Input;
        use std::fs;
        let folder = std::env::temp_dir().join(format!("Rafu group {}", std::process::id()));
        let ctx = Context::default();
        theme(&ctx);
        let mut app = App {
            root: Some(folder.clone()),
            board: Board::empty(folder.clone()),
            viewport: vec2(510., 360.),
            ..Default::default()
        };
        for _ in 0..8 {
            app.add(Content::Terminal(Shell::Command), String::new());
        }
        let key = |key, modifiers| Input::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let frame = |app: &mut App,
                     width: f32,
                     scale: f32,
                     target: usize,
                     events: Vec<Input>,
                     focused: bool| {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 440.))),
                focused,
                events,
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let _ = ctx.run(input, |ctx| {
                app.keys(ctx);
                CentralPanel::default().show(ctx, |ui| {
                    app.tabs(ui);
                    app.canvas(ui);
                    let id = ui.id().with(("terminal-tab", app.board_generation, target));
                    if focused {
                        assert_eq!(ctx.memory(|m| m.focused()), Some(id));
                    }
                    let rect = ctx.read_response(id).unwrap().interact_rect;
                    assert!(
                        rect.width() >= PANE_MIN.x && rect.height() >= PANE_MIN.y - 32.,
                        "{rect:?}"
                    );
                    assert!(rect.left() >= 0. && rect.right() <= width && rect.bottom() <= 440.);
                });
            });
            assert_eq!(app.expanded_terminal, Some(target));
            assert_eq!(ctx.pixels_per_point(), scale);
        };

        // Repeat Ctrl+T six times. Start in distinct directories to detect
        // even duplicate input to another pane by its on-disk side effects.
        let path = |i: usize| folder.join((i + 1).to_string());
        for i in 8..14 {
            fs::create_dir_all(path(i)).unwrap();
            app.root = Some(path(i));
            frame(
                &mut app,
                510.,
                2.,
                i,
                vec![key(Key::T, Modifiers::COMMAND | Modifiers::CTRL)],
                true,
            );
        }
        assert_eq!(app.board.groups.len(), 1);
        assert_eq!(app.board.groups[0].count(), 6);
        let saved = app.board.encode().unwrap();
        let line = |text: &str| vec![Input::Text(text.into()), key(Key::Enter, Modifiers::NONE)];
        frame(
            &mut app,
            510.,
            2.,
            13,
            line("echo first > group14.txt"),
            true,
        );
        frame(
            &mut app,
            510.,
            2.,
            13,
            line("echo wrong > unfocused.txt"),
            false,
        );
        // A hidden peer's pending focus request must not take input when
        // widening the window brings the other five panes back into view.
        app.board.cards[8]
            .terminal
            .as_mut()
            .unwrap()
            .request_focus();
        frame(
            &mut app,
            1700.,
            2.,
            13,
            line("echo second > second14.txt"),
            true,
        );

        // Re-select each shell, including an earlier pane while a later
        // one still has keyboard focus. Check every working directory.
        for i in 8..14 {
            app.expanded_terminal = Some(i);
            app.board.cards[i]
                .terminal
                .as_mut()
                .unwrap()
                .request_focus();
            frame(
                &mut app,
                1700.,
                1.,
                i,
                line(&format!("echo {i} > selected.txt")),
                true,
            );
            frame(&mut app, 740., 1., i, line("exit"), true);
        }
        for i in 8..14 {
            let t = app.board.cards[i].terminal.as_ref().unwrap();
            let status = t.wait_for_exit();
            assert!(status.starts_with("Shell exited"), "{status}");
            assert_eq!(
                fs::read_to_string(path(i).join("selected.txt"))
                    .unwrap()
                    .trim(),
                i.to_string()
            );
            assert!(!path(i).join("unfocused.txt").exists());
            for (file, expected) in [("group14.txt", "first"), ("second14.txt", "second")] {
                let marker = path(i).join(file);
                if i == 13 {
                    assert_eq!(fs::read_to_string(marker).unwrap().trim(), expected);
                } else {
                    assert!(!marker.exists());
                }
            }
        }
        assert_eq!(app.board.encode().unwrap(), saved);
        fs::remove_dir_all(folder).unwrap();
    }
}
