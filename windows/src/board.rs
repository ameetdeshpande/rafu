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
#[derive(Serialize, Deserialize)]
pub struct Sheet {
    #[serde(default = "default_name")]
    pub name: String,
    pub cards: Vec<Card>,
    #[serde(default)]
    pub groups: Vec<crate::groups::Pane>,
    pub edges: Vec<[usize; 2]>,
    pub offset: [f32; 2],
    pub zoom: f32,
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
            && (0.25..=2.).contains(&self.zoom)
            && self.edges.iter().flatten().all(|&i| i < self.cards.len())
            && self.cards.iter().all(|c| {
                c.size.iter().all(|v| (120.0..=1400.).contains(v))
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
                offset: [0., 0.],
                zoom: 1.,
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
            return Err(invalid("Canvas exceeds 2 MiB. Remove a card."));
        }
        Ok(s)
    }
    pub fn zoom_at(&mut self, anchor: Vec2, scale: f32) {
        let new = scale.clamp(0.25, 2.);
        self.offset = (anchor + (Vec2::from(self.offset) - anchor) * (new / self.zoom)).into();
        self.zoom = new;
    }
    pub fn fit(&mut self, size: Vec2) {
        let mut bounds = Rect::NOTHING;
        for c in &self.cards {
            bounds = bounds.union(Rect::from_min_size(c.pos.into(), c.size.into()));
        }
        if bounds.is_positive() {
            let scale = (size - vec2(90., 110.)) / bounds.size();
            self.zoom = scale.x.min(scale.y).clamp(0.25, 1.25);
            self.offset = (size * 0.5 - bounds.center().to_vec2() * self.zoom).into();
        }
    }
    pub fn add(&mut self, content: Content, preview: String, viewport: Vec2) -> io::Result<()> {
        if self.cards.len() >= 100 {
            return Err(invalid("Canvas limit is 100 cards."));
        }
        let size = if matches!(
            content,
            Content::Diagram(_) | Content::Generated(_) | Content::Drawing(_)
        ) {
            vec2(520., 340.)
        } else if matches!(content, Content::Terminal(_)) {
            vec2(704., 410.)
        } else {
            vec2(312., 222.)
        };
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
        let pos = candidates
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
            .unwrap_or(pos2(40., 42.));
        self.cards.push(Card {
            content,
            pos: pos.into(),
            size: size.into(),
            preview,
            terminal: None,
            texture: None,
        });
        self.fit(viewport);
        Ok(())
    }
    pub fn link(&mut self, a: usize, b: usize) {
        let edge = [a.min(b), a.max(b)];
        if let Some(i) = self.edges.iter().position(|e| e == &edge) {
            self.edges.remove(i);
        } else if a != b && self.edges.len() < 200 {
            self.edges.push(edge);
        }
    }
    pub fn remove(&mut self, i: usize) {
        self.remove_from_groups(i);
        self.cards.remove(i);
        self.edges.retain(|e| !e.contains(&i));
        for end in self.edges.iter_mut().flatten() {
            if *end > i {
                *end -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        b.link(2, 0);
        b.link(1, 2);
        b.remove(1);
        assert_eq!(b.edges, vec![[0, 1]]);
        b.link(1, 0);
        assert!(b.edges.is_empty());
        assert!(!b.encode().unwrap().contains("sensitive"));
    }
}
