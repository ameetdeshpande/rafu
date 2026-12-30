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
impl Pane {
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
                let center = rect.min[axis] + rect.size()[axis] * *ratio;
                a.max[axis] = center - 3.;
                b.min[axis] = center + 3.;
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
                    if res.hovered() {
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
        let rect = ui.available_rect_before_wrap();
        let mut areas = vec![];
        if let Some(group) = self.board.groups.iter_mut().find(|p| p.contains(i)) {
            group.place(ui, rect, &mut areas, &mut self.board_dirty);
        } else {
            areas.push((i, rect));
        }
        let mut fresh = None;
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
            p.text(
                header.left_center() + vec2(8., 0.),
                Align2::LEFT_CENTER,
                format!("{}   {}   {}", n + 1, title, state),
                FontId::proportional(13.),
                if n == i {
                    accent_color()
                } else {
                    secondary_color()
                },
            );
            if c.terminal.as_ref().is_none_or(|t| t.end.is_some()) {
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
                    fresh = Some(n);
                }
                if ui
                    .put(
                        header.with_min_x((header.right() - 96.).max(header.left())),
                        Button::new("Start shell"),
                    )
                    .clicked()
                {
                    c.identity = None;
                    self.board_dirty = true;
                    c.terminal = Some(Terminal::start(
                        self.root.as_ref().unwrap(),
                        shell,
                        ui.ctx(),
                    ));
                }
            } else if ui
                .interact(header, id.with("title"), Sense::click())
                .clicked()
                && let Some(t) = &mut c.terminal
            {
                t.request_focus();
            }
            if let Some(t) = &mut c.terminal
                && t.show(ui, id, rect.with_min_y(header.bottom()), rect, 1.)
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
}
