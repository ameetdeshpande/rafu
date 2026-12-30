//! Canvas visuals are inert data. Only the diagram statements and native
//! components below are interpreted. No WebView, expression or file resolver.
use crate::view::*;
use eframe::egui::*;
use regex::Regex;
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::{HashSet, VecDeque},
    rc::Rc,
    sync::LazyLock,
};

pub const LIMIT: usize = 65_536;
pub const DIAGRAM: &str = "flowchart LR\n  A[Draft] --> B{Review}\n  B -->|Ready| C[Publish]\n  B -->|Changes| D[Revise]\n  D --> B";
pub const GENERATED: &str = r#"{
  "root": "panel",
  "elements": {
    "panel": {"type":"Card","props":{"title":"Release checklist"},"children":["summary","chart"]},
    "summary": {"type":"Stack","props":{"direction":"horizontal"},"children":["done","todo"]},
    "done": {"type":"Stat","props":{"label":"Complete","value":{"$state":"/complete"}}},
    "todo": {"type":"Stat","props":{"label":"Remaining","value":{"$state":"/remaining"}}},
    "chart": {"type":"BarChart","props":{"data":{"$state":"/work"},"x":"area","y":"tasks"}}
  },
  "state": {
    "complete": 12, "remaining": 6,
    "work": [{"area":"Design","tasks":3},{"area":"Build","tasks":8},{"area":"Test","tasks":5},{"area":"Docs","tasks":2}]
  }
}"#;

type Parsed = Result<Visual, String>;
enum Visual {
    Graph(Graph),
    Chart(Chart),
    Group {
        title: String,
        row: bool,
        children: Vec<Visual>,
    },
    Text(String, bool),
    Stat(String, String),
    Table {
        rows: Vec<Vec<String>>,
        header: bool,
    },
    Progress(String, f32),
    Rule,
}

struct Node {
    id: String,
    label: String,
    shape: Kind,
    fields: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Box,
    Decision,
    Round,
    Terminal,
}

struct Edge {
    source: usize,
    target: usize,
    label: String,
    arrow: bool,
    dashed: bool,
}

#[derive(Default)]
struct Graph {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    horizontal: bool,
    reverse: bool,
    sequence: bool,
    layers: Vec<Vec<usize>>,
}

#[derive(Default)]
struct Chart {
    title: String,
    labels: Vec<String>,
    series: Vec<(bool, Vec<f32>)>,
    bounds: Option<(f32, f32)>,
}

fn short(value: &str) -> String {
    let s = value.trim().trim_matches('"');
    let mut chars = s.chars();
    let mut result: String = chars
        .by_ref()
        .take(100)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}

fn parse(source: &str, generated: bool) -> Parsed {
    if source.len() > LIMIT {
        return Err("Source exceeds 64 KiB.".into());
    }
    if generated {
        let spec: Value = serde_json::from_str(source)
            .map_err(|e| format!("Invalid JSON on line {}.", e.line()))?;
        let root = spec["root"].as_str().ok_or("Expected a root element ID.")?;
        if !spec["elements"].as_object().is_some_and(|v| v.len() <= 96) {
            return Err("Expected up to 96 elements.".into());
        }
        Model {
            spec: &spec,
            seen: HashSet::new(),
            cells: 0,
        }
        .component(root, 0)
    } else {
        diagram(source)
    }
}

pub fn validate(source: &str, generated: bool) -> Result<(), String> {
    match cached(source, generated).as_ref() {
        Ok(_) => Ok(()),
        Err(e) => Err(e.clone()),
    }
}

struct Cached {
    generated: bool,
    source: String,
    parsed: Rc<Parsed>,
}

thread_local! {
    static CACHE: RefCell<VecDeque<Cached>> = const { RefCell::new(VecDeque::new()) };
}

fn cached(source: &str, generated: bool) -> Rc<Parsed> {
    CACHE.with_borrow_mut(|cache| {
        if source.len() > LIMIT {
            return Rc::new(Err("Source exceeds 64 KiB.".into()));
        }
        if let Some(hit) = cache
            .iter()
            .position(|entry| entry.generated == generated && entry.source == source)
        {
            let item = cache.remove(hit).unwrap();
            cache.push_front(item);
        } else {
            cache.truncate(15);
            cache.push_front(Cached {
                generated,
                source: source.into(),
                parsed: Rc::new(parse(source, generated)),
            });
        }
        cache[0].parsed.clone()
    })
}

pub fn paint(painter: &Painter, rect: Rect, source: &str, generated: bool) {
    if !rect.is_positive() || !rect.is_finite() || !painter.clip_rect().intersects(rect) {
        return;
    }
    let value = cached(source, generated);
    let painter = painter.with_clip_rect(rect);
    let pad = (rect.width().min(rect.height()) * 0.035).min(22.);
    let body = rect.shrink(pad);
    match value.as_ref() {
        Ok(visual) => visual.draw(&painter, body),
        Err(error) => {
            let mid = body.center().y;
            label(
                &painter,
                Rect::from_min_max(body.min, pos2(body.right(), mid)),
                "Check the source",
                18.,
                accent_color(),
            );
            label(
                &painter,
                Rect::from_min_max(pos2(body.left(), mid), body.max),
                error,
                14.,
                secondary_color(),
            );
        }
    }
}

fn diagram(source: &str) -> Parsed {
    let mut source = source.trim();
    if source.starts_with("---") {
        let mut lines = source.split_inclusive('\n');
        let first = lines.next().unwrap();
        if first.trim() == "---" {
            let mut size = first.len();
            for line in lines {
                size += line.len();
                if line.trim() == "---" {
                    break;
                }
            }
            source = &source[size..];
        }
    }
    let lines = source
        .split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with("%%"))
        .take(514)
        .collect::<Vec<_>>();
    let Some((&header, body)) = lines.split_first() else {
        return Err("Enter a Mermaid diagram.".into());
    };
    if body.len() > 512 {
        return Err("Use at most 512 statements.".into());
    }
    let mut words = header.split_whitespace();
    let name = words.next().unwrap();
    if matches!(name, "xychart-beta" | "xychart") {
        return Chart::parse(body);
    }
    if !matches!(
        name,
        "graph"
            | "flowchart"
            | "sequenceDiagram"
            | "classDiagram"
            | "stateDiagram"
            | "stateDiagram-v2"
            | "erDiagram"
    ) {
        return Err("Use flowchart, sequence, state, class, ER or XY syntax.".into());
    }
    let mut graph = Graph {
        sequence: name == "sequenceDiagram",
        ..Default::default()
    };
    graph.direction(words.next().unwrap_or("TD"))?;
    let mut fields = None;
    for &line in body {
        if let Some(index) = fields {
            if line == "}" {
                fields = None;
                continue;
            }
            let node: &mut Node = &mut graph.nodes[index];
            if node.fields.len() >= 12 {
                return Err("Use at most 12 members per node.".into());
            }
            node.fields.push(short(line));
        } else if let Some(direction) = line.strip_prefix("direction ") {
            graph.direction(direction.trim())?;
        } else if graph.sequence {
            graph.message(line)?;
        } else if matches!(name, "classDiagram" | "erDiagram") && line.ends_with('{') {
            let id = line
                .trim_end_matches('{')
                .trim()
                .trim_start_matches("class ")
                .trim();
            fields = Some(graph.node(id, None, Kind::Box)?);
        } else if let Some(item) = line.strip_prefix("state ")
            && let Some((label, id)) = item.split_once(" as ")
        {
            graph.node(id.trim(), Some(label), Kind::Round)?;
        } else if let Some((id, member)) = line.split_once(':')
            && !line.contains("--")
            && !line.contains("..")
            && matches!(name, "classDiagram" | "stateDiagram" | "stateDiagram-v2")
        {
            let index = graph.node(id.trim(), None, Kind::Box)?;
            if graph.nodes[index].fields.len() >= 12 {
                return Err("Too many members.".into());
            }
            graph.nodes[index].fields.push(short(member));
        } else {
            graph.connect(line.strip_prefix("class ").unwrap_or(line))?;
        }
    }
    if fields.is_some() {
        return Err("Close the node with }.".into());
    }
    if graph.nodes.is_empty() {
        return Err("Add at least one node.".into());
    }
    if !graph.sequence {
        graph.layers = graph.layout();
    }
    Ok(Visual::Graph(graph))
}

impl Graph {
    fn direction(&mut self, dir: &str) -> Result<(), String> {
        self.horizontal = matches!(dir, "LR" | "RL");
        self.reverse = matches!(dir, "BT" | "RL");
        if !matches!(dir, "TD" | "TB" | "BT" | "LR" | "RL") {
            return Err("Use LR, RL, TD, TB or BT for direction.".into());
        }
        Ok(())
    }

    fn node(&mut self, id: &str, label: Option<&str>, shape: Kind) -> Result<usize, String> {
        if id.is_empty()
            || id.len() > 128
            || !id.chars().all(|c| c.is_alphanumeric() || "._-".contains(c))
        {
            return Err("Invalid node ID.".into());
        }
        if let Some(i) = self.nodes.iter().position(|n| n.id == id) {
            if let Some(text) = label {
                self.nodes[i].label = short(text);
                self.nodes[i].shape = shape;
            }
            return Ok(i);
        }
        if self.nodes.len() >= 64 {
            return Err("Use at most 64 nodes.".into());
        }
        self.nodes.push(Node {
            id: id.into(),
            label: short(label.unwrap_or(id)),
            shape,
            fields: vec![],
        });
        Ok(self.nodes.len() - 1)
    }

    fn edge(
        &mut self,
        source: usize,
        target: usize,
        link: &str,
        label: &str,
    ) -> Result<(), String> {
        if self.edges.len() >= 128 {
            return Err("Use at most 128 connections.".into());
        }
        let (source, target) = if link.starts_with('<') {
            (target, source)
        } else {
            (source, target)
        };
        self.edges.push(Edge {
            source,
            target,
            label: short(label),
            arrow: link.contains(['<', '>']),
            dashed: link.contains('.') || self.sequence && link.starts_with("--"),
        });
        Ok(())
    }

    fn message(&mut self, line: &str) -> Result<(), String> {
        if let Some(entry) = line
            .strip_prefix("participant ")
            .or_else(|| line.strip_prefix("actor "))
        {
            let (id, label) = entry.split_once(" as ").unwrap_or((entry, entry));
            self.node(id.trim(), Some(label), Kind::Round)?;
            return Ok(());
        }
        static MSG: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^([\w.-]+?)\s*(--?>>?)\s*[+-]?([\w.-]+)\s*:\s*(.*)$").unwrap()
        });
        let m = MSG
            .captures(line)
            .ok_or("Expected a participant or message.")?;
        let a = self.node(&m[1], None, Kind::Round)?;
        let b = self.node(&m[3], None, Kind::Round)?;
        self.edge(a, b, &m[2], &m[4])
    }

    fn token<'a>(&mut self, raw: &'a str, first: bool) -> Result<(usize, &'a str), String> {
        let raw = raw.trim_start();
        if let Some(rest) = raw.strip_prefix("[*]") {
            let node = self.node(
                if first { "_start_" } else { "_end_" },
                Some(""),
                Kind::Terminal,
            )?;
            return Ok((node, rest.trim_start()));
        }
        let end = raw
            .char_indices()
            .find(|&(i, c)| {
                (!c.is_alphanumeric() && !"._-".contains(c))
                    || ["--", "-.", ".."]
                        .iter()
                        .any(|prefix| raw[i..].starts_with(prefix))
            })
            .map_or(raw.len(), |(i, _)| i);
        let id = &raw[..end];
        let mut rest = raw[end..].trim_start();
        let mut shape = Kind::Box;
        let mut label = None;
        for (open, close, kind) in [
            ("((", "))", Kind::Round),
            ("([", "])", Kind::Round),
            ("[", "]", Kind::Box),
            ("{", "}", Kind::Decision),
            ("(", ")", Kind::Round),
        ] {
            if let Some(body) = rest.strip_prefix(open) {
                let (text, next) = body.split_once(close).ok_or("Unclosed node label.")?;
                shape = kind;
                label = Some(text);
                rest = next.trim_start();
                break;
            }
        }
        Ok((self.node(id, label, shape)?, rest))
    }

    fn connect(&mut self, line: &str) -> Result<(), String> {
        static LINK: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^(?:[|o}]{2}(?:--|\.\.)[|o{]{2}|<\|--|--\|>|<-->|-->|==>|-\.->|---|<--|\*--|o--|--\*|--o|\.\.>|\.\.|--)").unwrap()
        });
        let (mut a, mut rest) = self.token(line, true)?;
        while !rest.is_empty() {
            let link = LINK
                .find(rest)
                .ok_or("Expected a Mermaid connection.")?
                .as_str();
            rest = rest[link.len()..].trim_start();
            let mut label = "";
            let mut link = link;
            if let Some(tail) = rest.strip_prefix('|') {
                (label, rest) = tail.split_once('|').ok_or("Unclosed edge label.")?;
            } else if link == "--"
                && let Some((text, next)) = rest.split_once("-->")
            {
                label = text;
                rest = next;
                link = "-->";
            }
            let (b, next) = self.token(rest, false)?;
            rest = next;
            if let Some(description) = rest.strip_prefix(':') {
                label = description;
                rest = "";
            }
            if link.starts_with(['|', '}']) || link.ends_with('{') {
                self.edge(a, b, link, &format!("{link}  {label}"))?;
            } else {
                self.edge(a, b, link, label)?;
            }
            a = b;
        }
        Ok(())
    }

    // Directed layers with a deterministic cycle break for feedback edges.
    fn layout(&self) -> Vec<Vec<usize>> {
        let mut rank = vec![0; self.nodes.len()];
        let mut visited = vec![false; self.nodes.len()];
        for _ in &self.nodes {
            let unused = || (0..self.nodes.len()).filter(|&i| !visited[i]);
            let next = unused()
                .find(|&i| {
                    !self
                        .edges
                        .iter()
                        .any(|e| e.target == i && !visited[e.source])
                })
                .or_else(|| unused().next())
                .unwrap();
            visited[next] = true;
            for edge in self
                .edges
                .iter()
                .filter(|e| e.source == next && !visited[e.target])
            {
                rank[edge.target] = rank[edge.target].max(rank[next] + 1);
            }
        }
        let mut levels = vec![vec![]; rank.iter().max().unwrap() + 1];
        for (i, level) in rank.into_iter().enumerate() {
            levels[level].push(i);
        }
        if self.reverse {
            levels.reverse();
        }
        levels
    }
}

fn number(n: f64) -> Result<f32, String> {
    if !n.is_finite() || n.abs() > 1e12 {
        return Err("Invalid chart value.".into());
    }
    Ok(n as f32)
}

fn values(line: &str) -> Result<Vec<&str>, String> {
    let (_, body) = line.split_once('[').ok_or("Expected a list in brackets.")?;
    let items = body
        .strip_suffix(']')
        .ok_or("Unclosed list.")?
        .split(',')
        .map(str::trim)
        .collect::<Vec<_>>();
    if items.len() > 48 {
        return Err("Use at most 48 chart values.".into());
    }
    Ok(items)
}

impl Chart {
    fn parse(body: &[&str]) -> Parsed {
        let mut chart = Self::default();
        for &line in body {
            match line.split_whitespace().next().unwrap_or_default() {
                "title" => chart.title = short(&line[5..]),
                "x-axis" => chart.labels = values(line)?.into_iter().map(short).collect(),
                "y-axis" => {
                    if let Some((low, high)) = line.split_once("-->") {
                        let low = number(
                            low.split_whitespace()
                                .next_back()
                                .ok_or("Missing lower bound.")?
                                .parse()
                                .map_err(|_| "Invalid lower bound.")?,
                        )?;
                        let high =
                            number(high.trim().parse().map_err(|_| "Invalid upper bound.")?)?;
                        if high <= low {
                            return Err("Invalid chart range.".into());
                        }
                        chart.bounds = Some((low, high));
                    }
                }
                "bar" | "line" => {
                    if chart.series.len() >= 4 {
                        return Err("Use at most four series.".into());
                    }
                    let data = values(line)?
                        .into_iter()
                        .map(|s| number(s.parse().map_err(|_| "Expected a number.")?))
                        .collect::<Result<Vec<_>, String>>()?;
                    chart.series.push((line.starts_with("line"), data));
                }
                _ => return Err("Expected title, axes, bar or line.".into()),
            }
        }
        let n = chart.series.first().ok_or("Add chart data.")?.1.len();
        if chart.labels.is_empty() {
            chart.labels = (1..=n).map(|x| x.to_string()).collect();
        }
        if chart.labels.len() != n || chart.series.iter().any(|(_, v)| v.len() != n) {
            return Err("Labels and series must have the same length.".into());
        }
        Ok(Visual::Chart(chart))
    }
}

struct Model<'a> {
    spec: &'a Value,
    seen: HashSet<String>,
    cells: usize,
}

fn string(v: &Value) -> Result<String, String> {
    match v {
        Value::String(text) => Ok(short(text)),
        Value::Number(_) | Value::Bool(_) => Ok(v.to_string()),
        Value::Null => Ok(String::new()),
        _ => Err("Expected a text or number property.".into()),
    }
}

impl<'a> Model<'a> {
    fn component(&mut self, id: &str, depth: usize) -> Parsed {
        if depth > 10 || !self.seen.insert(id.to_owned()) {
            return Err("Nested or repeated element reference.".into());
        }
        let el = &self.spec["elements"][id];
        let kind = el["type"]
            .as_str()
            .ok_or("Element not found or missing type.")?;
        if ["on", "action", "actions", "events", "repeat", "watch"]
            .iter()
            .any(|key| el.get(*key).is_some())
        {
            return Err("Only static components are supported.".into());
        }
        let props = &el["props"];
        let get = |name: &str| -> Result<&Value, String> {
            let v = &props[name];
            if let Some(path) = v["$state"].as_str() {
                return self.spec["state"]
                    .pointer(path)
                    .ok_or_else(|| "State value not found.".into());
            }
            Ok(v)
        };
        let title = string(get("title")?)?;
        let label = string(get("label")?)?;
        match kind {
            "Stack" | "Card" | "Grid" | "Row" | "Column" => {
                let ids = el["children"]
                    .as_array()
                    .ok_or("Container needs children.")?;
                if ids.is_empty() || ids.len() > 48 {
                    return Err("Use 1 to 48 children.".into());
                }
                let mut children = Vec::with_capacity(ids.len());
                for item in ids {
                    children.push(
                        self.component(item.as_str().ok_or("Expected a child ID.")?, depth + 1)?,
                    );
                }
                let row = kind == "Row" || props["direction"] == "horizontal";
                Ok(Visual::Group {
                    title,
                    row,
                    children,
                })
            }
            "Heading" | "Text" | "Badge" | "Callout" | "Markdown" | "Code" | "FileLink"
            | "CardLink" => {
                let mut text = string(get("text")?)?;
                if text.is_empty() {
                    text = label;
                }
                if text.is_empty() {
                    text = string(get("source")?)?;
                }
                if text.is_empty() {
                    text = title;
                }
                Ok(Visual::Text(text, kind == "Heading"))
            }
            "Stat" => Ok(Visual::Stat(label, string(get("value")?)?)),
            "Progress" | "ProgressBar" => {
                let max = number(get("max")?.as_f64().unwrap_or(100.))?;
                let value = number(get("value")?.as_f64().ok_or("Expected a progress value.")?)?;
                if max <= 0. || value < 0. || value > max {
                    return Err("Progress is outside its range.".into());
                }
                Ok(Visual::Progress(label, value / max))
            }
            "Separator" | "Divider" => Ok(Visual::Rule),
            "Mermaid" => {
                let src = get("source")?.as_str().ok_or("Expected diagram source.")?;
                self.cells += src.len() / 8;
                if self.cells > 768 {
                    return Err("Nested diagram limit exceeded.".into());
                }
                diagram(src)
            }
            "KeyValue" | "Checklist" | "Table" => {
                let header = kind == "Table";
                let data = get(if header { "rows" } else { "items" })?
                    .as_array()
                    .ok_or("Expected table data.")?;
                if data.is_empty() || data.len() > 64 {
                    return Err("Use 1 to 64 rows.".into());
                }
                let mut rows = vec![];
                let cols = if header {
                    let values = get("columns")?.as_array().ok_or("Expected columns.")?;
                    if values.is_empty() || values.len() > 8 {
                        return Err("Use 1 to 8 columns.".into());
                    }
                    rows.push(values.iter().map(string).collect::<Result<Vec<_>, _>>()?);
                    values.len()
                } else {
                    2
                };
                self.cells += data.len() * cols;
                if self.cells > 768 {
                    return Err("Too many cells.".into());
                }
                for v in data {
                    let row = match kind {
                        "KeyValue" => vec![string(&v["key"])?, string(&v["value"])?],
                        "Checklist" => vec![
                            string(&v["text"])?,
                            if v["done"] == true { "Done" } else { "Open" }.into(),
                        ],
                        _ => {
                            let cells = v.as_array().ok_or("Expected an array per row.")?;
                            if cols != cells.len() {
                                return Err("Column count mismatch.".into());
                            }
                            cells.iter().map(string).collect::<Result<Vec<_>, _>>()?
                        }
                    };
                    rows.push(row);
                }
                Ok(Visual::Table { rows, header })
            }
            "BarChart" | "LineChart" => {
                let items = get("data")?.as_array().ok_or("Chart needs a data array.")?;
                self.cells += items.len();
                if items.is_empty() || items.len() > 48 || self.cells > 768 {
                    return Err("Use 1 to 48 chart points.".into());
                }
                let x = props["x"].as_str().unwrap_or("label");
                let y = props["y"].as_str().unwrap_or("value");
                let mut labels = vec![];
                let mut values = vec![];
                for item in items {
                    labels.push(string(&item[x])?);
                    values.push(number(item[y].as_f64().ok_or("Missing numeric data.")?)?);
                }
                Ok(Visual::Chart(Chart {
                    title,
                    labels,
                    series: vec![(kind == "LineChart", values)],
                    bounds: None,
                }))
            }
            _ => Err(format!("Unsupported component: {}", short(kind))),
        }
    }
}

// All geometry is in logical points and derived from the current card rect.
// Text is measured at its intended scale, then fitted to the available width.
fn label(p: &Painter, rect: Rect, text: &str, size: f32, color: Color32) {
    if !rect.is_positive() || text.is_empty() {
        return;
    }
    let size = size.min(rect.height() * 0.76).clamp(3., 70.);
    let mut galley = p.layout_no_wrap(text.into(), FontId::proportional(size), color);
    if galley.size().x > rect.width() {
        let size = (size * rect.width() / galley.size().x).max(3.);
        galley = p.layout_no_wrap(text.into(), FontId::proportional(size), color);
    }
    let at = rect.center() - galley.size() * 0.5;
    p.with_clip_rect(rect).galley(at, galley, color);
}

fn slice(r: Rect, a: f32, b: f32, row: bool) -> Rect {
    if row {
        Rect::from_x_y_ranges(lerp(r.x_range(), a)..=lerp(r.x_range(), b), r.y_range())
    } else {
        Rect::from_x_y_ranges(r.x_range(), lerp(r.y_range(), a)..=lerp(r.y_range(), b))
    }
}

fn cell(r: Rect, index: usize, n: usize, row: bool) -> Rect {
    slice(
        r,
        index as f32 / n as f32,
        (index + 1) as f32 / n as f32,
        row,
    )
}

fn panel(p: &Painter, r: Rect, radius: f32, bg: Color32, border: Color32) {
    p.rect_filled(r, radius, bg);
    p.rect_stroke(
        r,
        radius,
        Stroke::new((radius * 0.14).clamp(0.65, 2.5), border),
        StrokeKind::Inside,
    );
}

fn title_strip(p: &Painter, mut r: Rect, title: &str) -> Rect {
    if !title.is_empty() {
        let h = (r.width() * 0.09).min(r.height() * 0.25);
        label(
            p,
            Rect::from_min_size(r.min, vec2(r.width(), h)),
            title,
            h * 0.58,
            text_color(),
        );
        r.min.y += h * 1.12;
    }
    r
}

impl Visual {
    fn weight(&self) -> f32 {
        match self {
            Self::Graph(_) | Self::Chart(_) => 4.5,
            Self::Stat(..) => 2.,
            Self::Table { rows, .. } => (rows.len() as f32).clamp(1., 10.),
            Self::Group { children, row, .. } => {
                if *row {
                    children.iter().map(Self::weight).fold(0., f32::max)
                } else {
                    children.iter().map(Self::weight).sum::<f32>().min(10.)
                }
            }
            Self::Rule => 0.24,
            _ => 1.,
        }
    }

    fn draw(&self, p: &Painter, r: Rect) {
        if r.width() < 2. || r.height() < 2. {
            return;
        }
        let p = &p.with_clip_rect(r);
        let h = r.height();
        let unit = h.min(r.width());
        match self {
            Self::Graph(g) => g.draw(p, r),
            Self::Chart(c) => c.draw(p, r),
            Self::Text(t, heading) => label(
                p,
                r,
                t,
                h.min(r.width() * if *heading { 0.086 } else { 0.06 }),
                if *heading {
                    accent_color()
                } else {
                    text_color()
                },
            ),
            Self::Group {
                title,
                row,
                children,
            } => {
                let r = title_strip(p, r, title);
                let sum = if *row {
                    children.len() as f32
                } else {
                    children.iter().map(Self::weight).sum()
                };
                let mut start = 0.;
                for child in children {
                    let end = start + if *row { 1. } else { child.weight() };
                    let area = slice(r, start / sum, end / sum, *row);
                    let gap = (unit * 0.012).min(area.width().min(area.height()) * 0.1);
                    child.draw(p, area.shrink(gap));
                    start = end;
                }
            }
            Self::Stat(name, value) => {
                panel(p, r, unit * 0.11, accent_fill(), border_color());
                let inner = r.shrink(unit * 0.05);
                label(
                    p,
                    slice(inner, 0., 0.38, false),
                    name,
                    unit * 0.22,
                    secondary_color(),
                );
                label(
                    p,
                    slice(inner, 0.36, 1., false),
                    value,
                    unit * 0.44,
                    accent_color(),
                );
            }
            Self::Progress(name, value) => {
                label(
                    p,
                    slice(r, 0., 0.6, false),
                    &format!("{name}   {:.0}%", value * 100.),
                    unit * 0.37,
                    text_color(),
                );
                let bar = slice(r, 0.71, 0.9, false);
                p.rect_filled(bar, bar.height() * 0.5, border_color());
                if *value > 0. {
                    p.rect_filled(
                        slice(bar, 0., *value, true),
                        bar.height() * 0.5,
                        success_color(),
                    );
                }
            }
            Self::Table { rows, header } => {
                for (i, items) in rows.iter().enumerate() {
                    let area = cell(r, i, rows.len(), false);
                    let head = *header && i == 0;
                    if head || i % 2 == 1 {
                        p.rect_filled(area, 2., if head { accent_fill() } else { tile_color() });
                    }
                    for (j, item) in items.iter().enumerate() {
                        let column =
                            cell(area, j, items.len(), true).shrink2(vec2(r.width() * 0.01, 0.));
                        label(
                            p,
                            column,
                            item,
                            (area.height() * 0.6).min(unit * 0.15),
                            if head { accent_color() } else { text_color() },
                        );
                    }
                }
            }
            Self::Rule => {
                p.hline(
                    r.x_range(),
                    r.center().y,
                    Stroke::new(1_f32, border_color()),
                );
            }
        }
    }
}

impl Chart {
    fn draw(&self, p: &Painter, r: Rect) {
        let r = title_strip(p, r, &self.title);
        let (mut low, mut high) = self.bounds.unwrap_or_else(|| {
            self.series
                .iter()
                .flat_map(|(_, v)| v)
                .fold((0f32, 0f32), |(a, b), &v| (a.min(v), b.max(v)))
        });
        if high - low < 1e-12 {
            low = -1.;
            high = 1.;
        }
        let area = slice(slice(r, 0.13, 0.98, true), 0.11, 0.8, false);
        let unit = r.width().min(r.height());
        let y = |v: f32| area.bottom() - ((v - low) / (high - low)).clamp(0., 1.) * area.height();
        let step = area.width() / self.labels.len() as f32;
        for i in 0..=4 {
            let value = low + (high - low) * (i as f32 / 4.);
            let at = y(value);
            p.hline(area.x_range(), at, Stroke::new(1_f32, border_color()));
            let number = format!("{value:.2}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned();
            label(
                p,
                Rect::from_center_size(
                    pos2(r.left() + 0.05 * r.width(), at),
                    vec2(r.width() * 0.1, unit * 0.11),
                ),
                &number,
                unit * 0.066,
                secondary_color(),
            );
        }
        let bar_count = self.series.iter().filter(|(line, _)| !*line).count();
        let mut bar = 0;
        for (i, (line, values)) in self.series.iter().enumerate() {
            let color = [accent_color(), success_color(), info_color(), text_color()][i];
            let mut points = vec![];
            for (j, value) in values.iter().enumerate() {
                let center = area.left() + (j as f32 + 0.5) * step;
                let at = y(*value);
                if *line {
                    points.push(pos2(center, at));
                } else {
                    let width = step * 0.68 / bar_count as f32;
                    let x = center - step * 0.34 + bar as f32 * width;
                    p.rect_filled(
                        Rect::from_two_pos(pos2(x, y(0.)), pos2(x + width * 0.94, at)),
                        (unit * 0.018).min(width * 0.18),
                        color,
                    );
                }
            }
            if *line {
                let radius = unit * 0.017;
                for &at in &points {
                    p.circle_filled(at, radius, color);
                }
                if points.len() > 1 {
                    p.line(points, Stroke::new(radius.max(0.8), color));
                }
            } else {
                bar += 1;
            }
        }
        for (i, name) in self.labels.iter().enumerate() {
            let bottom = slice(
                Rect::from_min_max(
                    pos2(area.left(), area.bottom()),
                    pos2(area.right(), r.bottom()),
                ),
                0.08,
                1.,
                false,
            );
            label(
                p,
                cell(bottom, i, self.labels.len(), true),
                name,
                unit * 0.08,
                secondary_color(),
            );
        }
    }
}

fn wire(p: &Painter, points: Vec<Pos2>, stroke: Stroke, arrow: bool, dashed: bool) {
    if arrow {
        let tip = points[points.len() - 1];
        let delta = tip - points[points.len() - 2];
        let unit = delta.normalized();
        let length = (stroke.width * 4.4).min(delta.length() * 0.55);
        let base = tip - unit * length;
        let wing = unit.rot90() * length * 0.5;
        p.add(Shape::convex_polygon(
            vec![base - wing, tip, base + wing],
            stroke.color,
            Stroke::NONE,
        ));
    }
    if dashed {
        p.extend(Shape::dashed_line(
            &points,
            stroke,
            stroke.width * 3.,
            stroke.width * 2.,
        ));
    } else {
        p.line(points, stroke);
    }
}

impl Graph {
    fn draw(&self, p: &Painter, r: Rect) {
        if self.sequence {
            self.draw_sequence(p, r);
            return;
        }
        let layers = &self.layers;
        let mut boxes = vec![Rect::NOTHING; self.nodes.len()];
        let area = if self.horizontal {
            slice(r, 0.015, 0.985, true)
        } else {
            slice(r, 0.02, 0.98, false)
        };
        for (rank, layer) in layers.iter().enumerate() {
            let row = cell(area, rank, layers.len(), self.horizontal);
            for (index, &node) in layer.iter().enumerate() {
                let slot = cell(row, index, layer.len(), !self.horizontal);
                let mut width = slot.width() * if self.horizontal { 0.71 } else { 0.83 };
                let mut height = slot.height() * if self.horizontal { 0.68 } else { 0.66 };
                let aspect = if self.nodes[node].fields.is_empty() {
                    2.25
                } else {
                    1.25
                };
                width = width.min(height * aspect);
                height = height.min(width / aspect);
                if self.nodes[node].shape == Kind::Terminal {
                    width = height * 0.68;
                    height = width;
                }
                boxes[node] = Rect::from_center_size(slot.center(), vec2(width, height));
            }
        }
        let unit = r.width().min(r.height());
        let thick = (unit * 0.007).clamp(0.8, 3.);
        for edge in &self.edges {
            let a = boxes[edge.source];
            let b = boxes[edge.target];
            let stroke = Stroke::new(thick, info_color());
            let (path, center, label_width) = if edge.source == edge.target {
                let offset = vec2(a.width() * 0.16, 0.);
                let start = a.right_center() - vec2(0., a.height() * 0.22);
                let end = a.right_center() + vec2(0., a.height() * 0.22);
                (
                    vec![start, start + offset, end + offset, end],
                    a.right_center() + offset,
                    a.width() * 0.4,
                )
            } else {
                let delta = b.center() - a.center();
                let x = delta.x.abs() > 0.1 && (self.horizontal || delta.y.abs() < 0.1);
                let d = if x {
                    vec2(delta.x.signum(), 0.)
                } else {
                    vec2(0., delta.y.signum())
                };
                let adjust = if self
                    .edges
                    .iter()
                    .any(|e| e.source == edge.target && e.target == edge.source)
                {
                    d.rot90() * a.height().min(b.height()) * 0.13
                } else {
                    Vec2::ZERO
                };
                let start = a.center() + a.size() * d * 0.5 + adjust;
                let end = b.center() - b.size() * d * 0.5 + adjust;
                let mid = start.lerp(end, 0.5);
                let corner = if x {
                    vec2((end.x - start.x) * 0.5, 0.)
                } else {
                    vec2(0., (end.y - start.y) * 0.5)
                };
                let path = if (start + corner).distance(end - corner) < 0.2 {
                    vec![start, end]
                } else {
                    vec![start, start + corner, end - corner, end]
                };
                let width = if x {
                    (end.x - start.x).abs() * 0.95
                } else {
                    a.width().min(b.width()).max(unit * 0.25)
                };
                (path, mid, width)
            };
            wire(p, path, stroke, edge.arrow, edge.dashed);
            if !edge.label.is_empty() {
                let height = (unit * 0.10).min(label_width * 0.42);
                let area = Rect::from_center_size(center, vec2(label_width, height));
                p.rect_filled(area, height * 0.15, panel_color());
                label(p, area, &edge.label, height * 0.65, secondary_color());
            }
        }
        for (node, area) in self.nodes.iter().zip(boxes) {
            if !area.is_positive() {
                continue;
            }
            let h = area.height();
            let fill = accent_fill();
            let border = Stroke::new(thick, accent_color());
            match node.shape {
                Kind::Decision => {
                    p.add(Shape::convex_polygon(
                        vec![
                            area.center_top(),
                            area.right_center(),
                            area.center_bottom(),
                            area.left_center(),
                        ],
                        fill,
                        border,
                    ));
                }
                Kind::Terminal => {
                    p.circle_filled(area.center(), h * 0.42, text_color());
                    if node.id == "_end_" {
                        p.circle_stroke(area.center(), h * 0.56, border);
                    }
                    continue;
                }
                _ => panel(
                    p,
                    area,
                    h * if node.shape == Kind::Round { 0.5 } else { 0.14 },
                    fill,
                    accent_color(),
                ),
            }
            if node.fields.is_empty() {
                let bounds = area.shrink2(
                    area.size()
                        * if node.shape == Kind::Decision {
                            0.21
                        } else {
                            0.06
                        },
                );
                label(p, bounds, &node.label, h * 0.34, text_color());
            } else {
                let top = cell(area, 0, node.fields.len() + 1, false);
                label(p, top, &node.label, top.height() * 0.66, text_color());
                p.hline(area.x_range(), top.bottom(), border);
                for (i, field) in node.fields.iter().enumerate() {
                    label(
                        p,
                        cell(area, i + 1, node.fields.len() + 1, false),
                        field,
                        top.height() * 0.56,
                        secondary_color(),
                    );
                }
            }
        }
    }

    fn draw_sequence(&self, p: &Painter, r: Rect) {
        let n = self.nodes.len();
        let head = slice(r, 0., 0.16, false);
        let body = slice(r, 0.17, 0.98, false);
        let width = r.width() / n as f32;
        let thick = (r.height() * 0.006).clamp(0.8, 3.);
        let x = |index: usize| r.left() + width * (index as f32 + 0.5);
        for (i, node) in self.nodes.iter().enumerate() {
            let box_rect = cell(head, i, n, true).shrink2(vec2(width * 0.06, 0.));
            panel(
                p,
                box_rect,
                head.height() * 0.16,
                accent_fill(),
                accent_color(),
            );
            label(
                p,
                box_rect.shrink(width * 0.016),
                &node.label,
                head.height() * 0.47,
                text_color(),
            );
            wire(
                p,
                vec![pos2(x(i), head.bottom()), pos2(x(i), r.bottom())],
                Stroke::new(thick, secondary_color()),
                false,
                true,
            );
        }
        for (i, edge) in self.edges.iter().enumerate() {
            let row = cell(body, i, self.edges.len(), false);
            let start = pos2(x(edge.source), row.center().y + row.height() * 0.15);
            let mut end = pos2(x(edge.target), start.y);
            let points = if edge.source == edge.target {
                let step = vec2(width * 0.34, 0.);
                end.y += row.height() * 0.2;
                vec![start, start + step, end + step, end]
            } else {
                vec![start, end]
            };
            wire(
                p,
                points,
                Stroke::new(thick, info_color()),
                true,
                edge.dashed,
            );
            let bounds = Rect::from_center_size(
                pos2((start.x + end.x) / 2., row.top() + row.height() * 0.32),
                vec2(
                    (start.x - end.x).abs().max(width) * 0.92,
                    row.height() * 0.48,
                ),
            );
            p.rect_filled(bounds, 1., panel_color());
            label(
                p,
                bounds,
                &edge.label,
                (row.height() * 0.32).min(r.height() * 0.084),
                text_color(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXAMPLES: &[&str] = &[
        DIAGRAM,
        "graph TB; root --> next --> finished",
        "stateDiagram-v2\n  [*] --> A\n  A --> [*]",
        "sequenceDiagram\nparticipant A as Client\nA->>B: hi\nB-->>A: OK",
        "classDiagram\n class Animal\n class Dog\n Animal <|-- Dog",
        "erDiagram\n RUN ||--o{ STEP : contains",
        "xychart-beta\n title \"t\"\n x-axis [a, b]\n y-axis \"v\" 0 --> 10\n bar [3, 7]",
    ];

    #[test]
    fn supported_diagrams_and_static_json_draw_at_several_scales() {
        let ctx = Context::default();
        for (source, generated) in EXAMPLES
            .iter()
            .copied()
            .map(|source| (source, false))
            .chain([(GENERATED, true)])
        {
            validate(source, generated).unwrap();
            let output = ctx.run(Default::default(), |ctx| {
                let painter = ctx.layer_painter(LayerId::background());
                for scale in [0.25, 1., 2.] {
                    paint(
                        &painter,
                        Rect::from_min_size(Pos2::ZERO, vec2(440., 280.) * scale),
                        source,
                        generated,
                    );
                }
            });
            assert!(output.shapes.len() >= 3);
        }
    }

    #[test]
    fn detects_cycles_missing_state_and_unsupported_content() {
        for src in [
            r#"{"root":"a","elements":{"a":{"type":"Card","children":["a"]}}}"#,
            r#"{"root":"a","elements":{"a":{"type":"Text","props":{"text":{"$state":"/missing"}}}}}"#,
            r#"{"root":"a","elements":{"a":{"type":"Script","props":{}}}}"#,
            r#"{"root":"a","elements":{"a":{"type":"Text","on":{"click":"run"}}}}"#,
        ] {
            assert!(validate(src, true).is_err());
        }
        assert!(validate("flowchart TD\n click A javascript:bad", false).is_err());
        assert!(validate("xychart-beta\n bar [NaN]", false).is_err());
        assert!(validate(&"x".repeat(LIMIT + 1), false).is_err());
        let many = format!(
            "graph TD\n{}",
            (0..65).map(|n| format!("n{n}\n")).collect::<String>()
        );
        assert!(validate(&many, false).is_err());
    }

    #[test]
    fn directed_layout_keeps_all_nodes_and_labels() {
        let Ok(Visual::Graph(graph)) = parse(DIAGRAM, false) else {
            panic!()
        };
        assert_eq!(graph.nodes.len(), 4);
        assert_eq!(graph.edges.len(), 4);
        assert_eq!(graph.edges[1].label, "Ready");
        assert_eq!(graph.nodes[1].label, "Review");
        assert_eq!(graph.layers.iter().flatten().count(), 4);
        let Ok(Visual::Graph(seq)) = parse(EXAMPLES[3], false) else {
            panic!()
        };
        assert_eq!(seq.nodes[0].label, "Client");
        assert!(seq.edges[1].dashed);
    }

    #[test]
    fn source_previews_share_a_bounded_cache() {
        let a = cached(DIAGRAM, false);
        let b = cached(DIAGRAM, false);
        assert!(Rc::ptr_eq(&a, &b));
        for i in 0..20 {
            validate(&format!("graph LR\n A --> b{i}"), false).unwrap();
        }
        CACHE.with_borrow(|c| assert_eq!(c.len(), 16));
    }

    #[test]
    fn charts_and_tables_use_the_declared_state() {
        let spec = r#"{"root":"t","elements":{"t":{"type":"Table","props":{"columns":["A","B"],"rows":{"$state":"/rows"}}}},"state":{"rows":[["foo",42]]}}"#;
        let Ok(Visual::Table { rows, .. }) = parse(spec, true) else {
            panic!()
        };
        assert_eq!(rows[1], ["foo", "42"]);
    }
}
