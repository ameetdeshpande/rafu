use crate::workspace::{invalid, read};
use eframe::egui::*;
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
pub enum Content {
    File(PathBuf),
    Image(PathBuf),
    Diagram(String),
    Generated(String),
    Web(String),
    Note(String),
    Drawing(Vec<Vec<[f32; 2]>>),
    Terminal(crate::Shell),
}

#[derive(Serialize, Deserialize)]
pub struct Card {
    pub content: Content,
    pub pos: [f32; 2],
    pub size: [f32; 2],
    #[serde(skip)]
    pub preview: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<crate::agents::Identity>,
    #[serde(skip)]
    pub texture: Option<TextureHandle>,
    #[serde(skip)]
    pub terminal: Option<crate::Terminal>,
}

#[derive(Serialize, Deserialize)]
pub struct Board {
    pub root: PathBuf,
    #[serde(default)]
    pub others: Vec<Sheet>,
    #[serde(flatten)]
    pub sheet: Sheet,
}
// Before 0.2.4 links were sorted index pairs without names or saved types.
// They had no direction metadata. Preserve the stored order as a visual link.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub message: bool,
}
impl From<[usize; 2]> for Edge {
    fn from([from, to]: [usize; 2]) -> Self {
        Self {
            from,
            to,
            label: String::new(),
            message: false,
        }
    }
}
impl Edge {
    pub fn joins(&self, a: usize, b: usize) -> bool {
        (self.from == a && self.to == b) || (self.from == b && self.to == a)
    }
    pub fn valid(&self, cards: &[Card]) -> bool {
        self.from != self.to
            && self.label.chars().count() <= 120
            && !self.label.contains(char::is_control)
            && [self.from, self.to].into_iter().all(|i| {
                cards
                    .get(i)
                    .is_some_and(|c| !self.message || matches!(c.content, Content::Terminal(_)))
            })
    }
}

fn read_edges<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Edge>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Legacy([usize; 2]),
        Named(Edge),
    }
    Ok(Vec::<Stored>::deserialize(d)?
        .into_iter()
        .map(|v| match v {
            Stored::Legacy(pair) => pair.into(),
            Stored::Named(edge) => edge,
        })
        .collect())
}

pub struct LinkEditor {
    pub index: Option<usize>,
    pub draft: Edge,
    pub focus: bool,
}

#[derive(Serialize, Deserialize)]
pub struct Sheet {
    #[serde(default = "default_name")]
    pub name: String,
    pub cards: Vec<Card>,
    #[serde(default)]
    pub groups: Vec<crate::groups::Pane>,
    #[serde(deserialize_with = "read_edges")]
    pub edges: Vec<Edge>,
    #[serde(skip)]
    pub link_editor: Option<LinkEditor>,
    pub offset: [f32; 2],
    pub zoom: f32,
    // Only layouts created by this app can be reflowed. Old saves and
    // custom layouts keep their coordinates until the user requests Tidy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grid: Option<usize>,
    #[serde(skip)]
    pub links: crate::links::Hub,
    #[serde(skip)]
    undo: Vec<Vec<([f32; 2], [f32; 2])>>,
}

fn default_name() -> String {
    "Ensemble 1".into()
}
impl std::ops::Deref for Board {
    type Target = Sheet;
    fn deref(&self) -> &Self::Target {
        &self.sheet
    }
}
impl std::ops::DerefMut for Board {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.sheet
    }
}
impl Sheet {
    fn valid(&self) -> bool {
        self.cards.len() <= 100
            && self.edges.len() <= 200
            && self.name.len() <= 160
            && self.groups_valid()
            && (0.0000001..=2.).contains(&self.zoom)
            && self.edges.iter().all(|e| e.valid(&self.cards))
            && self.cards.iter().all(|c| {
                c.pos
                    .iter()
                    .chain(self.offset.iter())
                    .all(|x| x.abs() <= 1e7)
                    && c.size.iter().all(|v| (120.0..=1400.).contains(v))
                    && match &c.content {
                        Content::Note(s) | Content::Diagram(s) | Content::Generated(s) => {
                            s.len() <= 65536
                        }
                        Content::Web(s) => s.len() <= 8192,
                        Content::Drawing(lines) => {
                            lines.len() <= 1024
                                && lines.iter().map(Vec::len).sum::<usize>() <= 32000
                                && lines
                                    .iter()
                                    .flatten()
                                    .flatten()
                                    .all(|v| (0.0..=1.).contains(v))
                        }
                        _ => true,
                    }
            })
    }
}
const TERMINAL_SIZE: Vec2 = vec2(704., 410.);
const GAP: Vec2 = Vec2::splat(48.);

fn fit_area(viewport: Vec2) -> Vec2 {
    // Reserve space below for the overview caption and keep the edges clear.
    (viewport - vec2(40., 72.)).max(Vec2::splat(4.))
}

// Prefer complete rows when two grids would yield similar card sizes.
// Distribute the remainder across rows instead of leaving one orphan.
fn grid_rows(count: usize, area: Vec2, cell: Vec2) -> usize {
    let mut best = (0., 1);
    for rows in 1..=count {
        let columns = count.div_ceil(rows);
        let size = cell * vec2(columns as f32, rows as f32) - GAP;
        let occupancy = count as f32 / (columns * rows) as f32;
        let score = (area / size).min_elem() * occupancy;
        if score > best.0 {
            best = (score, rows);
        }
    }
    best.1
}

fn position(index: usize, count: usize, rows: usize, cell: Vec2) -> [f32; 2] {
    let long = count.div_ceil(rows);
    let filled = count % rows;
    let (x, y) = if filled == 0 || index < filled * long {
        ((index % long) as f32, index / long)
    } else {
        let remaining = index - filled * long;
        (
            (remaining % (long - 1)) as f32 + 0.5,
            filled + remaining / (long - 1),
        )
    };
    (vec2(40., 42.) + vec2(x, y as f32) * cell).into()
}

impl Sheet {
    // Validate the current geometry, including after deserialization. Even one
    // dragged or resized terminal means the user's layout takes precedence.
    fn automatic(&self) -> bool {
        let n = self.cards.len();
        self.grid.is_some_and(|rows| {
            (1..=n).contains(&rows)
                && self.cards.iter().enumerate().all(|(i, c)| {
                    matches!(c.content, Content::Terminal(_))
                        && Vec2::from(c.size) == TERMINAL_SIZE
                        && c.pos == position(i, n, rows, TERMINAL_SIZE + GAP)
                })
        })
    }

    fn arrange(&mut self, size: Vec2, cell: Vec2) {
        let n = self.cards.len();
        let rows = grid_rows(n, fit_area(size), cell);
        for (i, c) in self.cards.iter_mut().enumerate() {
            c.pos = position(i, n, rows, cell);
        }
        self.grid = Some(rows);
    }
}

impl Board {
    pub fn empty(root: PathBuf) -> Self {
        Self {
            root,
            others: Vec::new(),
            sheet: Sheet {
                name: default_name(),
                cards: vec![],
                groups: vec![],
                edges: vec![],
                link_editor: None,
                offset: [0., 0.],
                zoom: 1.,
                links: Default::default(),
                undo: vec![],
                grid: None,
            },
        }
    }
    pub fn load(path: &Path, root: &Path) -> io::Result<(Self, Option<String>)> {
        let data = match read(path, 2 * 1024 * 1024) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok((Self::empty(root.to_owned()), None));
            }
            other => other?,
        };
        let b: Self = serde_json::from_str(&data)?;
        if b.root != root
            || b.others.len() >= 10
            || std::iter::once(&b.sheet)
                .chain(&b.others)
                .any(|s| !s.valid())
        {
            return Err(invalid("Invalid or incompatible board."));
        }
        Ok((b, Some(data)))
    }
    pub fn encode(&self) -> io::Result<String> {
        let s = serde_json::to_string(self)?;
        if s.len() > 2 * 1024 * 1024 {
            return Err(invalid("Ensemble exceeds 2 MiB. Remove a card."));
        }
        Ok(s)
    }
    pub fn zoom_at(&mut self, anchor: Vec2, scale: f32) {
        let new = scale.clamp(self.zoom.min(0.25), 2.);
        self.offset = (anchor + (Vec2::from(self.offset) - anchor) * (new / self.zoom)).into();
        self.zoom = new;
    }
    pub fn fit(&mut self, size: Vec2) {
        if self.automatic() {
            self.arrange(size, TERMINAL_SIZE + GAP);
        }
        self.fit_bounds(size);
    }
    fn fit_bounds(&mut self, size: Vec2) {
        let mut bounds = Rect::NOTHING;
        for c in &self.cards {
            bounds = bounds.union(Rect::from_min_size(c.pos.into(), c.size.into()));
        }
        if bounds.is_positive() {
            let mut area = fit_area(size);
            if !self.edges.is_empty() {
                area.y = (area.y - 32.).max(4.);
            }
            let scale = area / bounds.size();
            self.zoom = scale.x.min(scale.y).clamp(0.0000001, 1.25);
            self.offset =
                (size * 0.5 - vec2(0., 16.) - bounds.center().to_vec2() * self.zoom).into();
        }
    }
    pub fn remember_layout(&mut self) {
        let positions = self.cards.iter().map(|c| (c.pos, c.size)).collect();
        if self.undo.len() == 20 {
            self.undo.remove(0);
        }
        self.undo.push(positions);
    }
    pub fn undo_layout(&mut self, viewport: Vec2) {
        if let Some(layout) = self.undo.pop() {
            for (card, (pos, size)) in self.cards.iter_mut().zip(layout) {
                card.pos = pos;
                card.size = size;
            }
            self.grid = None;
            self.fit(viewport);
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn tidy(&mut self, viewport: Vec2) {
        self.remember_layout();
        let cell = self
            .cards
            .iter()
            .fold(Vec2::ZERO, |cell, c| cell.max(Vec2::from(c.size) + GAP));
        self.arrange(viewport, cell);
        self.fit_bounds(viewport);
    }
    pub fn add(&mut self, content: Content, preview: String, viewport: Vec2) -> io::Result<()> {
        if self.cards.len() >= 100 {
            return Err(invalid("Ensemble limit is 100 cards."));
        }
        let size = if matches!(
            content,
            Content::Diagram(_) | Content::Generated(_) | Content::Drawing(_)
        ) {
            vec2(520., 340.)
        } else if matches!(content, Content::Terminal(_)) {
            TERMINAL_SIZE
        } else {
            vec2(312., 222.)
        };
        let automatic =
            matches!(content, Content::Terminal(_)) && (self.cards.is_empty() || self.automatic());
        let pos = if automatic {
            Pos2::ZERO
        } else {
            self.free_position(size, viewport)
        };
        self.grid = None;
        self.undo.clear();
        self.cards.push(Card {
            content,
            pos: pos.into(),
            size: size.into(),
            preview,
            terminal: None,
            identity: None,
            texture: None,
        });
        if automatic {
            self.arrange(viewport, TERMINAL_SIZE + GAP);
        }
        self.fit_bounds(viewport);
        Ok(())
    }
    fn free_position(&self, size: Vec2, viewport: Vec2) -> Pos2 {
        let mut candidates = vec![pos2(40., 42.)];
        let existing = self
            .cards
            .iter()
            .map(|c| Rect::from_min_size(c.pos.into(), c.size.into()))
            .collect::<Vec<_>>();
        for r in &existing {
            candidates.push(r.right_top() + vec2(32., 0.));
            candidates.push(r.left_bottom() + vec2(0., 32.));
        }
        let mut area = Rect::NOTHING;
        for r in &existing {
            area = area.union(*r);
        }
        candidates
            .into_iter()
            .filter(|p| {
                let proposed = Rect::from_min_size(*p, size);
                !existing
                    .iter()
                    .any(|other| other.expand(10.).intersects(proposed))
            })
            .min_by_key(|p| {
                let total = area.union(Rect::from_min_size(*p, size)).size()
                    / viewport.max(Vec2::splat(1.));
                (
                    (total.x.max(total.y) * 10000.) as i64,
                    p.y as i64,
                    p.x as i64,
                )
            })
            .unwrap_or(pos2(40., 42.))
    }

    pub fn edge_index(&self, a: usize, b: usize) -> Option<usize> {
        self.edges.iter().position(|e| e.joins(a, b))
    }
    pub fn edit_link(&mut self, index: Option<usize>, a: usize, b: usize) {
        let draft = index.map_or_else(|| [a, b].into(), |i| self.edges[i].clone());
        self.link_editor = Some(LinkEditor {
            index,
            draft,
            focus: true,
        });
    }
    pub fn remove(&mut self, i: usize) {
        self.undo.clear();
        self.remove_from_groups(i);
        self.cards.remove(i);
        self.grid = None;
        self.link_editor = None;
        self.edges.retain(|e| e.from != i && e.to != i);
        for edge in &mut self.edges {
            edge.from -= usize::from(edge.from > i);
            edge.to -= usize::from(edge.to > i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fit_and_add_leave_manual_or_legacy_positions_intact() {
        let mut b = Board::empty("repo".into());
        let wide = vec2(1500., 480.);
        let narrow = vec2(410., 650.);
        let add = |b: &mut Board| {
            b.add(
                Content::Terminal(crate::Shell::Command),
                String::new(),
                wide,
            )
            .unwrap()
        };
        for _ in 0..14 {
            add(&mut b);
        }
        assert!(b.automatic());
        let saved = b.encode().unwrap();
        let positions = |b: &Board| b.cards.iter().map(|c| (c.pos, c.size)).collect::<Vec<_>>();
        for variant in 0..4 {
            let mut restored: Board = serde_json::from_str(&saved).unwrap();
            assert!(restored.automatic());
            match variant {
                0 => restored.cards[13].pos[0] += 32.,
                1 => restored.cards[5].size[1] -= 8.,
                2 => restored.grid = None,
                _ => restored.grid = Some(0),
            }
            let mut restored: Board = serde_json::from_str(&restored.encode().unwrap()).unwrap();
            assert!(!restored.automatic());
            let original = positions(&restored);
            restored.fit(narrow);
            assert_eq!(positions(&restored), original);
            restored.tidy(narrow);
            assert_ne!(positions(&restored), original);
            restored.undo_layout(narrow);
            assert_eq!(positions(&restored), original);
            add(&mut restored);
            assert_eq!(&positions(&restored)[..14], original);
        }
    }
    #[test]
    fn overview_and_layout_undo_keep_fourteen_cards_reachable() {
        let mut b = Board::empty("repo".into());
        for n in 0..14 {
            b.add(
                match n {
                    0 => Content::Drawing(vec![]),
                    1 => Content::Generated("{}".into()),
                    2 => Content::Diagram("a --> b".into()),
                    _ => Content::Terminal(crate::Shell::Command),
                },
                String::new(),
                vec2(1000., 700.),
            )
            .unwrap();
            b.cards[n].pos = [(n % 4) as f32 * 800., (n / 4) as f32 * 520.];
        }
        for viewport in [
            vec2(560., 220.),
            vec2(840., 220.),
            vec2(1100., 560.),
            vec2(1600., 960.),
        ] {
            b.fit(viewport);
            if viewport.y < 230. {
                assert!(b.zoom < 0.25);
            }
            let visible = Rect::from_min_size(Pos2::ZERO, viewport);
            for card in &b.cards {
                assert!(visible.contains_rect(Rect::from_min_size(
                    Pos2::from(b.offset) + Vec2::from(card.pos) * b.zoom,
                    Vec2::from(card.size) * b.zoom
                )));
            }
            assert!(b.valid());
            let pos = b.cards[13].pos;
            b.tidy(viewport);
            b.undo_layout(viewport);
            assert_eq!(b.cards[13].pos, pos);
        }
    }
    #[test]
    fn zoom_keeps_cursor_stationary() {
        let mut b = Board::empty("repo".into());
        b.offset = [18., -23.];
        let cursor = vec2(142., 280.);
        let world = cursor - Vec2::from(b.offset);
        b.zoom_at(cursor, 10.);
        assert_eq!(b.zoom, 2.);
        assert_eq!(world * b.zoom + Vec2::from(b.offset), cursor);
    }
    #[test]
    fn legacy_workspace_with_split_and_links_restores_inertly() {
        // The old schema carried no agent identity. Never infer an account
        // from lineup order, a text label or the current default profile.
        let old = r#"{"root":"repo","name":"Review","others":[],"offset":[0,0],"zoom":0.7,
          "cards":[{"content":{"Terminal":"Command"},"pos":[40,42],"size":[704,410]},
                   {"content":{"Terminal":"Command"},"pos":[776,42],"size":[704,410]},
                   {"content":{"Note":"Release checklist"},"pos":[40,500],"size":[312,222]},
                   {"content":{"File":"edited.md"},"pos":[412,500],"size":[312,222]}],
          "groups":[{"Split":{"down":false,"ratio":0.5,"children":[{"Leaf":0},{"Leaf":1}]}}],
          "edges":[[0,1],[2,3]]}"#;
        let mut b: Board = serde_json::from_str(old).unwrap();
        assert!(b.valid() && b.groups[0].contains(1));
        assert_eq!(b.links.pending(), 0);
        assert!(
            b.all_cards()
                .all(|c| c.terminal.is_none() && c.identity.is_none())
        );
        b.cards[0].identity = Some(
            serde_json::from_value(
                serde_json::json!({"tool":"Codex","role":"Builder","profile":"Work"}),
            )
            .unwrap(),
        );
        b.cards[1].identity = Some(
            serde_json::from_value(
                serde_json::json!({"tool":"Claude","role":"Reviewer","profile":"Other"}),
            )
            .unwrap(),
        );
        let saved: Board = serde_json::from_str(&b.encode().unwrap()).unwrap();
        assert_eq!(
            saved.cards[0].identity.as_ref().unwrap().label(),
            "Builder · Codex · Work"
        );
        assert_eq!(
            saved.cards[1].identity.as_ref().unwrap().label(),
            "Reviewer · Claude Code · Other"
        );
        assert_eq!(saved.edges, b.edges);
        assert!(saved.all_cards().all(|c| c.terminal.is_none()));
    }
    #[test]
    fn edges_and_private_preview() {
        let mut b = Board::empty("repo".into());
        for n in 0..3 {
            b.add(
                Content::File(format!("{n}.rs").into()),
                "sensitive".into(),
                vec2(950., 650.),
            )
            .unwrap();
        }
        b.edges.push([2, 0].into());
        b.edges.push([1, 2].into());
        b.remove(1);
        assert_eq!(b.edges, vec![Edge::from([1, 0])]);
        assert_eq!(b.edge_index(1, 0), Some(0));
        assert!(!b.encode().unwrap().contains("sensitive"));
    }
}
