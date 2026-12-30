//! Editor state is window-local. The text widget uses character offsets. Regex
//! searches and disk data use UTF-8 byte offsets, converted at the boundary.
mod language;
mod lsp;

use super::{
    App,
    view::*,
    workspace::{Document, LIMIT},
};
use eframe::egui::{
    text::{CCursor, CCursorRange, LayoutJob},
    text_edit::TextEditState,
    *,
};
use pulldown_cmark::{Event as MarkdownEvent, Options, Parser, Tag, TagEnd};
use regex::{Regex, RegexBuilder};
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::LazyLock,
};

#[derive(Clone, Copy, Default, PartialEq)]
enum Mode {
    #[default]
    Edit,
    Split,
    Preview,
}

#[derive(Default)]
pub(super) struct Editing {
    disk_pending: Option<std::sync::mpsc::Receiver<std::io::Result<Document>>>,
    disk: Option<Document>,
    primary: Option<PathBuf>,
    secondary: Option<PathBuf>,
    focus_secondary: bool,
    stacked: bool,
    view: std::collections::HashMap<PathBuf, Mode>,
    jump: Option<(PathBuf, usize)>,
    goto: Option<String>,
    search: Search,
    language: language::Language,
    carets: Carets,
    wrap: bool,
    font_delta: i8,
    syntax: [Option<Highlight>; 2],
    preview: [Option<Markdown>; 2],
}

impl Editing {
    pub(super) fn replace_buffer(
        &mut self,
        ctx: &Context,
        doc: &mut Document,
        updated: String,
    ) -> Result<(), String> {
        let id = text_id(&doc.path);
        let mut state = TextEditState::load(ctx, id).unwrap_or_default();
        commit_change(doc, &mut state, updated, 0..0)?;
        state.store(ctx, id);
        self.carets.clear();
        self.search.matches = None;
        self.search.current = None;
        self.language.forget(&doc.path);
        Ok(())
    }

    pub(super) fn primary_path(&self) -> Option<&Path> {
        self.primary.as_deref()
    }

    pub(super) fn focused_path(&self) -> Option<&Path> {
        if self.focus_secondary {
            self.secondary.as_deref()
        } else {
            self.primary.as_deref()
        }
    }

    pub(super) fn go_to(&mut self, path: PathBuf, line: usize) {
        self.jump = Some((path, line));
    }

    pub(super) fn forget(&mut self, ctx: &Context, path: &Path) {
        ctx.data_mut(|d| d.remove::<TextEditState>(text_id(path)));
        self.view.remove(path);
        self.language.forget(path);
        if self.jump.as_ref().is_some_and(|(p, _)| p == path) {
            self.jump = None;
        }
        if self.primary.as_deref() == Some(path) {
            self.primary = None;
            self.focus_secondary = false;
        }
        if self.secondary.as_deref() == Some(path) {
            self.secondary = None;
            self.focus_secondary = false;
        }
        self.syntax = [None, None];
        self.preview = [None, None];
        self.search.matches = None;
        self.carets.clear();
    }
}

const MAX_CARETS: usize = 512;

/// Sorted, non-overlapping UTF-8 ranges. The text widget owns the main
/// selection. The editor paints and applies simultaneous edits to the others.
#[derive(Default)]
struct Carets(Vec<Range<usize>>);

impl Carets {
    fn clear(&mut self) {
        self.0.clear();
    }

    fn add(&mut self, range: Range<usize>) -> bool {
        if self.0.len() >= MAX_CARETS
            || self
                .0
                .iter()
                .any(|r| r.start == range.start || (r.start < range.end && range.start < r.end))
        {
            return false;
        }
        self.0
            .insert(self.0.partition_point(|r| r.start < range.start), range);
        true
    }

    fn occurrences(&mut self, text: &str, mut selected: Range<usize>, all: bool) -> Range<usize> {
        let at_cursor = selected.is_empty();
        if at_cursor {
            let word = |c: char| c.is_alphanumeric() || c == '_';
            selected.start = text[..selected.start].trim_end_matches(word).len();
            selected.end = text.len() - text[selected.end..].trim_start_matches(word).len();
        }
        if selected.is_empty() {
            return selected;
        }
        if !self.0.contains(&selected) || all {
            self.clear();
            self.add(selected.clone());
        }
        let word = &text[selected.clone()];
        let start = selected.end;
        let after = text[start..].match_indices(word).map(|(i, _)| i + start);
        let before = text[..selected.start].match_indices(word).map(|(i, _)| i);
        let mut primary = selected;
        if !at_cursor || all {
            for pos in after.chain(before) {
                let range = pos..pos + word.len();
                if self.add(range.clone()) && !all {
                    primary = range;
                    break;
                }
                if self.0.len() == MAX_CARETS {
                    break;
                }
            }
        }
        if self.0.len() < 2 {
            self.clear();
        }
        primary
    }

    fn replace(&mut self, text: &str, insert: &str, delete: Option<Key>) -> Option<String> {
        let mut out = String::with_capacity(text.len());
        let mut prev = 0;
        let mut next = Vec::with_capacity(self.0.len());
        for mut r in self.0.iter().cloned() {
            if r.is_empty() {
                match delete {
                    Some(Key::Backspace) => {
                        r.start -= text[..r.start]
                            .chars()
                            .next_back()
                            .map_or(0, char::len_utf8)
                    }
                    Some(Key::Delete) => {
                        r.end += text[r.end..].chars().next().map_or(0, char::len_utf8)
                    }
                    _ => {}
                }
            }
            if r.start > prev {
                out.push_str(&text[prev..r.start]);
            }
            if out.len() + insert.len() > LIMIT as usize {
                return None;
            }
            out.push_str(insert);
            let offset = out.len();
            if next.last() != Some(&(offset..offset)) {
                next.push(offset..offset);
            }
            prev = prev.max(r.end);
        }
        out.push_str(&text[prev..]);
        if out.len() > LIMIT as usize {
            return None;
        }
        self.0 = next;
        Some(out)
    }

    fn input(
        &mut self,
        ui: &Ui,
        doc: &mut Document,
        state: &mut TextEditState,
        status: &mut String,
    ) -> bool {
        if self.0.len() < 2 {
            return false;
        }
        if self
            .0
            .iter()
            .any(|r| !doc.text.is_char_boundary(r.start) || !doc.text.is_char_boundary(r.end))
        {
            self.clear();
            return false;
        }
        let mut commands = Vec::new();
        ui.input_mut(|input| {
            let moved = input.events.iter().any(|event| match event {
                Event::Key {
                    key:
                        Key::Escape
                        | Key::ArrowUp
                        | Key::ArrowDown
                        | Key::ArrowLeft
                        | Key::ArrowRight
                        | Key::Home
                        | Key::End
                        | Key::PageUp
                        | Key::PageDown,
                    pressed: true,
                    ..
                } => true,
                Event::Key {
                    key: Key::A | Key::Z | Key::Y,
                    pressed: true,
                    modifiers,
                    ..
                } => modifiers.command,
                _ => false,
            });
            if moved || input.pointer.any_pressed() && !input.modifiers.alt {
                self.clear();
                return;
            }
            input.events.retain(|event| {
                match event {
                    Event::Paste(_)
                    | Event::Text(_)
                    | Event::Cut
                    | Event::Copy
                    | Event::Key {
                        key: Key::Backspace | Key::Delete | Key::Enter | Key::Tab,
                        pressed: true,
                        ..
                    } => commands.push(event.clone()),
                    _ => return true,
                }
                false
            });
        });
        if commands.is_empty() {
            return false;
        }
        let mut text = doc.text.clone();
        let main = selection(&doc.text, state);
        let index = self.0.iter().position(|r| r == &main).unwrap_or(0);
        for event in commands {
            let mut delete = None;
            let insert = match &event {
                Event::Text(s) | Event::Paste(s) => s.replace("\r\n", "\n"),
                Event::Copy | Event::Cut => {
                    ui.ctx().copy_text(
                        self.0
                            .iter()
                            .map(|r| &text[r.clone()])
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                    if matches!(event, Event::Copy) {
                        continue;
                    }
                    String::new()
                }
                Event::Key {
                    key: Key::Enter, ..
                } => "\n".to_owned(),
                Event::Key { key: Key::Tab, .. } => "\t".to_owned(),
                Event::Key { key, .. } => {
                    delete = Some(*key);
                    String::new()
                }
                _ => continue,
            };
            let Some(out) = self.replace(&text, &insert, delete) else {
                *status = "Edit exceeds the file size limit.".into();
                self.clear();
                return false;
            };
            text = out;
        }
        let main = self.0[index.min(self.0.len() - 1)].clone();
        if self.0.len() < 2 {
            self.clear();
        }
        if let Err(e) = commit_change(doc, state, text, main) {
            *status = e;
            self.clear();
        }
        true
    }

    fn paint(&self, ui: &Ui, text: &str, output: &eframe::egui::text_edit::TextEditOutput) {
        if self.0.is_empty() {
            return;
        }
        let mut previous = 0;
        let mut index = 0;
        let mut ranges = Vec::with_capacity(self.0.len());
        for range in &self.0 {
            index += text[previous..range.start].chars().count();
            let end = index + text[range.clone()].chars().count();
            ranges.push(index..end);
            index = end;
            previous = range.end;
        }
        let painter = ui.painter().with_clip_rect(output.text_clip_rect);
        let mut row_start = 0;
        for row in &output.galley.rows {
            let rect = row.rect().translate(output.galley_pos.to_vec2());
            if rect.top() > painter.clip_rect().bottom() {
                break;
            }
            let end = row_start + row.char_count_excluding_newline();
            if rect.bottom() >= painter.clip_rect().top() {
                let first = ranges.partition_point(|r| r.end < row_start);
                for r in ranges[first..].iter().take_while(|r| r.start <= end) {
                    let x1 = rect.left() + row.x_offset(r.start.saturating_sub(row_start));
                    let x2 = rect.left() + row.x_offset(r.end.min(end) - row_start);
                    if x1 < x2 {
                        painter.rect_filled(
                            Rect::from_x_y_ranges(x1..=x2, rect.y_range()),
                            0.,
                            info_color().gamma_multiply(0.28),
                        );
                    }
                    if r.end <= end {
                        painter.vline(x2, rect.y_range(), Stroke::new(1.5_f32, accent_color()));
                    }
                }
            }
            row_start += row.char_count_including_newline();
        }
    }
}

fn text_id(path: &Path) -> Id {
    Id::new(("document", path))
}

fn byte_at(text: &str, character: usize) -> usize {
    text.char_indices()
        .nth(character)
        .map_or(text.len(), |(offset, _)| offset)
}

fn cursor_for(text: &str, range: Range<usize>) -> CCursorRange {
    let start = text[..range.start].chars().count();
    let end = start + text[range].chars().count();
    CCursorRange::two(CCursor::new(start), CCursor::new(end))
}

fn selection(text: &str, state: &TextEditState) -> Range<usize> {
    let range = state
        .cursor
        .char_range()
        .unwrap_or_default()
        .as_sorted_char_range();
    let start = byte_at(text, range.start);
    start..start + byte_at(&text[start..], range.len())
}

fn address(text: &str, line: usize, column: usize) -> Option<usize> {
    if line == 0 || column == 0 {
        return None;
    }
    let start = if line == 1 {
        0
    } else {
        text.match_indices('\n').nth(line - 2)?.0 + 1
    };
    let current = text[start..].split('\n').next()?;
    Some(start + byte_at(current, column - 1))
}

fn location(text: &str, index: usize) -> (usize, usize) {
    let before = &text[..byte_at(text, index)];
    (
        1 + before.bytes().filter(|&c| c == b'\n').count(),
        1 + before
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .chars()
            .count(),
    )
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct FindOptions {
    case: bool,
    word: bool,
    pattern: bool,
}

impl FindOptions {
    fn compile(self, query: &str) -> Result<Regex, String> {
        let mut source = if self.pattern {
            query.to_owned()
        } else {
            regex::escape(query)
        };
        if self.word {
            source = format!(r"\b(?:{source})\b");
        }
        RegexBuilder::new(&source)
            .size_limit(2 * 1024 * 1024)
            .multi_line(true)
            .case_insensitive(!self.case)
            .build()
            .map_err(|e| e.to_string())
    }
}

#[derive(Default)]
struct Search {
    options: FindOptions,
    replacement: String,
    replacing: bool,
    matches: Option<Result<Matches, String>>,
    current: Option<usize>,
}

struct Matches {
    regex: Regex,
    ranges: Vec<Range<usize>>,
    limited: bool,
}

const MAX_HITS: usize = 25_000;

impl Matches {
    fn find(options: FindOptions, query: &str, text: &str) -> Result<Self, String> {
        let regex = options.compile(query)?;
        let mut ranges = regex
            .find_iter(text)
            .take(MAX_HITS + 1)
            .map(|m| m.range())
            .collect::<Vec<_>>();
        let limited = ranges.len() > MAX_HITS;
        ranges.truncate(MAX_HITS);
        Ok(Self {
            regex,
            ranges,
            limited,
        })
    }

    fn rewrite(
        &self,
        text: &str,
        replacement: &str,
        pattern: bool,
        one: Option<usize>,
    ) -> Result<(String, Range<usize>), String> {
        if self.limited && one.is_none() {
            return Err("Narrow the search before replacing all matches.".into());
        }
        let mut output = String::new();
        let mut previous = 0;
        let mut last = 0..0;
        let targets = if let Some(n) = one {
            &self.ranges[n..=n]
        } else {
            self.ranges.as_slice()
        };
        for target in targets {
            output.push_str(&text[previous..target.start]);
            let offset = output.len();
            if pattern {
                let captures = self
                    .regex
                    .captures_at(text, target.start)
                    .ok_or("Search results changed.")?;
                captures.expand(replacement, &mut output);
            } else {
                output.push_str(replacement);
            }
            if output.len() > LIMIT as usize {
                return Err("Replacement exceeds the 4 MiB file limit.".into());
            }
            previous = target.end;
            last = offset..output.len();
        }
        output.push_str(&text[previous..]);
        if output.len() > LIMIT as usize {
            return Err("Replacement exceeds the 4 MiB file limit.".into());
        }
        Ok((output, last))
    }
}

#[derive(Clone, Copy)]
enum Edit {
    MoveUp,
    MoveDown,
    Duplicate,
    Delete,
    ToggleComment,
    Indent,
    Outdent,
    Upper,
    Lower,
    Sort,
    Trim,
}

const COMMANDS: &[(Edit, &str, &str)] = &[
    (Edit::MoveUp, "Move lines up", "Alt+Up"),
    (Edit::MoveDown, "Move lines down", "Alt+Down"),
    (Edit::Duplicate, "Duplicate lines", "Shift+Alt+Down"),
    (Edit::Delete, "Delete lines", "Ctrl+Shift+K"),
    (Edit::ToggleComment, "Toggle line comments", "Ctrl+/"),
    (Edit::Indent, "Indent", "Ctrl+]"),
    (Edit::Outdent, "Outdent", "Ctrl+["),
    (Edit::Sort, "Sort selected lines", ""),
    (Edit::Upper, "Uppercase selection", ""),
    (Edit::Lower, "Lowercase selection", ""),
    (Edit::Trim, "Trim trailing spaces in file", ""),
];

fn line_range(text: &str, selection: &Range<usize>) -> Range<usize> {
    let start = text[..selection.start].rfind('\n').map_or(0, |n| n + 1);
    let end = if !selection.is_empty() && text[..selection.end].ends_with('\n') {
        selection.end - 1
    } else {
        selection.end
            + text[selection.end..]
                .find('\n')
                .unwrap_or(text.len() - selection.end)
    };
    start..end
}

fn comment_marker(ext: &str) -> &'static str {
    match ext {
        "py" | "rb" | "pl" | "sh" | "bash" | "zsh" | "fish" | "toml" | "ini" | "yaml" | "yml"
        | "ps1" | "r" | "env" | "conf" | "dockerfile" | "makefile" => "#",
        "sql" | "hs" | "lua" => "--",
        "bat" | "cmd" => "REM",
        _ => "//",
    }
}

fn transform(
    edit: Edit,
    text: &str,
    selection: Range<usize>,
    ext: &str,
) -> Option<(String, Range<usize>)> {
    let range = line_range(text, &selection);
    let lines = &text[range.clone()];
    let start = range.start;
    let end = range.end;
    let mut result = text.to_owned();
    let chosen = match edit {
        Edit::MoveUp => {
            if start == 0 {
                return None;
            }
            let before = text[..start - 1].rfind('\n').map_or(0, |p| p + 1);
            result.replace_range(
                before..end,
                &format!("{lines}\n{}", &text[before..start - 1]),
            );
            before..before + lines.len()
        }
        Edit::MoveDown => {
            if end == text.len() {
                return None;
            }
            let after = end + 1 + text[end + 1..].find('\n').unwrap_or(text.len() - end - 1);
            result.replace_range(start..after, &format!("{}\n{lines}", &text[end + 1..after]));
            after - lines.len()..after
        }
        Edit::Duplicate => {
            result.insert_str(end, &format!("\n{lines}"));
            end + 1..end + 1 + lines.len()
        }
        Edit::Delete => {
            let offset = if end < text.len() {
                start
            } else {
                start.saturating_sub(1)
            };
            result.replace_range(offset..(end + 1).min(text.len()), "");
            offset..offset
        }
        Edit::Upper | Edit::Lower => {
            if selection.is_empty() {
                return None;
            }
            let replace = match edit {
                Edit::Upper => text[selection.clone()].to_uppercase(),
                _ => text[selection.clone()].to_lowercase(),
            };
            result.replace_range(selection.clone(), &replace);
            selection.start..selection.start + replace.len()
        }
        Edit::Trim => {
            result = text
                .split('\n')
                .map(|line| line.trim_end_matches([' ', '\t']))
                .collect::<Vec<_>>()
                .join("\n");
            let (line, col) = location(text, text[..selection.start].chars().count());
            let new = address(&result, line, col)?;
            new..new
        }
        Edit::Sort | Edit::Indent | Edit::Outdent | Edit::ToggleComment => {
            let marker = comment_marker(ext);
            let mut rows = lines.split('\n').collect::<Vec<_>>();
            if matches!(edit, Edit::Sort) {
                rows.sort();
            }
            let uncomment = rows
                .iter()
                .filter(|s| !s.trim().is_empty())
                .all(|line| line.trim_start().starts_with(marker));
            let replacement = rows
                .into_iter()
                .map(|line| {
                    let body = line.trim_start();
                    let indent = &line[..line.len() - body.len()];
                    match edit {
                        Edit::Indent => format!("    {line}"),
                        Edit::Outdent => line
                            .strip_prefix('\t')
                            .unwrap_or(
                                &line[indent.bytes().take(4).take_while(|&b| b == b' ').count()..],
                            )
                            .to_owned(),
                        Edit::ToggleComment if !body.is_empty() => {
                            if uncomment {
                                let stripped = &body[marker.len()..];
                                format!(
                                    "{indent}{}",
                                    stripped.strip_prefix(' ').unwrap_or(stripped)
                                )
                            } else {
                                format!("{indent}{marker} {body}")
                            }
                        }
                        _ => line.to_owned(),
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            result.replace_range(range, &replacement);
            start..start + replacement.len()
        }
    };
    Some((result, chosen))
}

// Reformat whitespace only. Serializing a Value could reorder keys, collapse
// duplicate members, or round numbers and reinterpret escape sequences.
fn format_json(source: &str) -> Result<String, String> {
    serde_json::from_str::<serde::de::IgnoredAny>(source)
        .map_err(|e| format!("Invalid JSON. {e}"))?;
    let mut output = String::with_capacity(source.len());
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    let mut newline = false;
    let mut previous = ' ';
    for c in source.chars() {
        if output.len() > LIMIT as usize {
            return Err("Formatted JSON exceeds the text limit.".into());
        }
        if quoted {
            output.push(c);
            if !escaped && c == '"' {
                quoted = false;
            }
            escaped = !escaped && c == '\\';
            continue;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        if matches!(c, '}' | ']') {
            depth -= 1;
            newline = !matches!(previous, '{' | '[');
        }
        if newline {
            output.push('\n');
            output.push_str(&"  ".repeat(depth));
            newline = false;
        }
        output.push(c);
        match c {
            '"' => quoted = true,
            '{' | '[' => {
                depth += 1;
                if depth > 128 {
                    return Err("JSON nesting exceeds 128 levels.".into());
                }
                newline = true;
            }
            ':' => output.push(' '),
            ',' => newline = true,
            _ => {}
        }
        previous = c;
    }
    if source.ends_with('\n') {
        output.push('\n');
    }
    Ok(output)
}

fn accept_disk(
    ctx: &Context,
    editing: &mut Editing,
    doc: &mut Document,
    disk: Document,
) -> Result<(), String> {
    if doc.saving || doc.path != disk.path {
        return Err("The current tab changed. Compare again.".into());
    }
    let baseline = disk.baseline();
    editing.replace_buffer(ctx, doc, disk.text)?;
    doc.encoding = disk.encoding;
    doc.saved(baseline);
    Ok(())
}

impl App {
    fn compare_disk(&mut self, ctx: &Context, path: PathBuf) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.editing.disk_pending = Some(rx);
        self.editing.disk = None;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Document::load(&root, path));
            ctx.request_repaint();
        });
    }

    fn disk_dialog(&mut self, ctx: &Context) {
        if let Some(pending) = &self.editing.disk_pending {
            match pending.try_recv() {
                Ok(Ok(disk)) => self.editing.disk = Some(disk),
                Ok(Err(err)) => self.status = err.to_string(),
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => self.status = "Disk comparison interrupted.".into(),
            }
            self.editing.disk_pending = None;
        }
        let Some(disk) = self.editing.disk.take() else {
            return;
        };
        let Some(doc) = self.docs.iter_mut().find(|d| d.path == disk.path) else {
            return;
        };
        let mut reload = false;
        let mut cancel = false;
        Modal::new("compare-disk".into()).show(ctx, |ui| {
            let size = ctx.content_rect().size() * 0.8;
            ui.set_width(size.x);
            ui.heading(format!("Compare · {}", doc.path.display()));
            if doc.encoding != disk.encoding || doc.baseline() != disk.baseline() {
                ui.colored_label(
                    accent_color(),
                    "File changed on disk. Copy any edits you need before reloading.",
                );
            } else {
                ui.label("The saved version still matches this tab’s original file.");
            }
            ui.columns(2, |columns| {
                for (i, (label, source)) in [("Current tab", &*doc), ("Disk snapshot", &disk)]
                    .into_iter()
                    .enumerate()
                {
                    let ui = &mut columns[i];
                    ui.strong(format!("{label} · {}", source.encoding.label()));
                    if source.text.len() > 128 * 1024 {
                        ui.weak("Preview limited to 128 KiB");
                    }
                    ScrollArea::both()
                        .id_salt(("compare", i))
                        .max_height(size.y * 0.65)
                        .show(ui, |ui| {
                            let end = source
                                .text
                                .floor_char_boundary(source.text.len().min(128 * 1024));
                            ui.add(
                                Label::new(RichText::new(&source.text[..end]).monospace())
                                    .extend()
                                    .selectable(true),
                            );
                        })
                        .name_scrollbars(ui, "Code block");
                }
            });
            ui.horizontal(|ui| {
                cancel = ui.button("Keep current tab").clicked()
                    || ui.input(|i| i.key_pressed(Key::Escape));
                reload = ui
                    .add_enabled(!doc.saving, Button::new("Reload disk snapshot · undoable"))
                    .clicked();
            });
        });
        if reload {
            self.status = match accept_disk(ctx, &mut self.editing, doc, disk) {
                Ok(()) => {
                    "Disk snapshot loaded. Use Ctrl+Z in the editor to recover prior edits.".into()
                }
                Err(error) => error,
            };
            self.invalidate_search("Reloaded file. Run Find again.");
        } else if !cancel {
            self.editing.disk = Some(disk);
        }
    }
}

fn commit_change(
    doc: &mut Document,
    state: &mut TextEditState,
    updated: String,
    chosen: Range<usize>,
) -> Result<(), String> {
    if updated.len() > LIMIT as usize || updated.contains('\0') {
        return Err("Edit exceeds the text file limit or contains a NUL character.".into());
    }
    if updated != doc.text {
        let mut undo = state.undoer();
        undo.add_undo(&(
            state.cursor.char_range().unwrap_or_default(),
            std::mem::replace(&mut doc.text, updated),
        ));
        state.set_undoer(undo);
        doc.revision = doc.revision.wrapping_add(1);
        doc.dirty = true;
    }
    state
        .cursor
        .set_char_range(Some(cursor_for(&doc.text, chosen)));
    Ok(())
}

// Cache the active document's colored runs. Skip lexical analysis on large
// files, leaving the text widget's native undo, selection and search intact.
struct Highlight {
    ext: String,
    job: LayoutJob,
    size: f32,
    focus: Option<Range<usize>>,
}

const PURPLE: Color32 = Color32::from_rgb(207, 158, 247);
const CORAL: Color32 = Color32::from_rgb(244, 144, 140);

fn token_color(token: &str, marker: &str) -> Color32 {
    if token.starts_with(marker) || token.starts_with("/*") {
        return secondary_color();
    }
    if token.starts_with(['"', '\'', '`']) {
        return success_color();
    }
    if token.as_bytes()[0].is_ascii_digit() {
        return CORAL;
    }
    match token {
        "true" | "false" | "null" | "undefined" | "nil" | "None" | "Some" | "True" | "False" => {
            CORAL
        }
        "as" | "async" | "await" | "break" | "case" | "catch" | "class" | "const" | "continue"
        | "crate" | "default" | "def" | "defer" | "do" | "else" | "enum" | "except" | "export"
        | "extends" | "final" | "finally" | "fn" | "for" | "from" | "func" | "function" | "go"
        | "guard" | "if" | "impl" | "import" | "in" | "interface" | "is" | "let" | "loop"
        | "match" | "mod" | "move" | "mut" | "namespace" | "new" | "override" | "package"
        | "private" | "pub" | "public" | "raise" | "ref" | "return" | "self" | "static"
        | "struct" | "super" | "switch" | "throw" | "trait" | "try" | "type" | "typeof"
        | "unsafe" | "use" | "using" | "var" | "void" | "where" | "while" | "with" | "yield"
        | "SELECT" | "FROM" | "WHERE" | "INSERT" | "UPDATE" | "INTO" | "AND" | "OR" | "JOIN"
        | "ORDER" | "BY" | "LIMIT" => PURPLE,
        "bool" | "char" | "int" | "long" | "float" | "double" | "string" | "number" | "str"
        | "u8" | "u16" | "u32" | "u64" | "usize" | "i8" | "i16" | "i32" | "i64" | "f32" | "f64" => {
            info_color()
        }
        _ if token.as_bytes()[0].is_ascii_uppercase() => info_color(),
        _ => text_color(),
    }
}

fn lexer(marker: &str) -> &'static Regex {
    fn compile(comment: &str) -> Regex {
        let body = r#"(?s:/\*.*?\*/)|"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*'|`[^`\n]*`|[a-zA-Z_][a-zA-Z0-9_]*|[0-9][a-zA-Z0-9_.]*"#;
        Regex::new(&format!("{comment}[^\n]*|{body}")).unwrap()
    }
    static C: LazyLock<Regex> = LazyLock::new(|| compile("//"));
    static HASH: LazyLock<Regex> = LazyLock::new(|| compile("#"));
    static DASH: LazyLock<Regex> = LazyLock::new(|| compile("--"));
    match marker {
        "#" => &HASH,
        "--" => &DASH,
        _ => &C,
    }
}

fn highlight(text: &str, ext: &str, size: f32, hit: Option<Range<usize>>) -> LayoutJob {
    let mut job = LayoutJob::default();
    let marker = comment_marker(ext);
    let font_id = FontId::monospace(size);
    let mut append = |start: usize, end: usize, color: Color32| {
        let mut pos = start;
        while pos < end {
            let (next, highlight) = match &hit {
                Some(r) if pos < r.start => (end.min(r.start), false),
                Some(r) if pos < r.end => (end.min(r.end), true),
                _ => (end, false),
            };
            job.append(
                &text[pos..next],
                0.,
                TextFormat {
                    font_id: font_id.clone(),
                    color: if highlight { background_color() } else { color },
                    background: if highlight {
                        accent_color()
                    } else {
                        Color32::TRANSPARENT
                    },
                    ..Default::default()
                },
            );
            pos = next;
        }
    };
    let mut start = 0;
    if text.len() <= 256 * 1024 && !matches!(ext, "txt" | "log" | "" | "md" | "markdown" | "mdx") {
        for token in lexer(marker).find_iter(text) {
            let color = token_color(token.as_str(), marker);
            if color != text_color() {
                append(start, token.start(), text_color());
                append(token.start(), token.end(), color);
                start = token.end();
            }
        }
    }
    append(start, text.len(), text_color());
    if text.is_empty() {
        job.append("", 0., TextFormat::simple(font_id, text_color()));
    }
    job
}

struct Markdown {
    source: String,
    blocks: Vec<LayoutJob>,
}

impl Markdown {
    fn parse(source: &str) -> Self {
        let mut blocks = Vec::new();
        let mut block = LayoutJob::default();
        let mut style = TextFormat::simple(FontId::proportional(16.), text_color());
        let mut stack = Vec::new();
        let mut lists = Vec::new();
        let mut quote = 0;
        let flush = |block: &mut LayoutJob, blocks: &mut Vec<LayoutJob>| {
            if !block.text.is_empty() {
                blocks.push(std::mem::take(block));
            }
        };
        let opts = Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TABLES
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_GFM;
        for event in Parser::new_ext(source, opts) {
            match event {
                MarkdownEvent::Start(tag) => {
                    stack.push(style.clone());
                    match tag {
                        Tag::Heading { level, .. } => {
                            style.font_id = FontId::proportional(match level as u8 {
                                1 => 28.,
                                2 => 24.,
                                3 => 21.,
                                _ => 18.,
                            });
                            style.color = accent_color();
                        }
                        Tag::CodeBlock(_) => {
                            style.font_id = FontId::monospace(14.);
                            style.background = panel_color();
                            style.color = success_color();
                        }
                        Tag::BlockQuote(_) => {
                            quote += 1;
                            style.color = secondary_color();
                            style.italics = true;
                        }
                        Tag::Paragraph if quote > 0 => block.append("│  ", 0., style.clone()),
                        Tag::Emphasis => style.italics = true,
                        Tag::Strong => {
                            style.color = accent_color();
                            style.font_id.size += 1.;
                        }
                        Tag::Strikethrough => {
                            style.strikethrough = Stroke::new(1_f32, secondary_color())
                        }
                        Tag::Link { .. } | Tag::Image { .. } => {
                            style.color = info_color();
                            style.underline = Stroke::new(1_f32, info_color());
                        }
                        Tag::TableHead => style.color = accent_color(),
                        Tag::List(number) => {
                            flush(&mut block, &mut blocks);
                            lists.push(number);
                        }
                        Tag::Item => {
                            let marker = if let Some(Some(n)) = lists.last_mut() {
                                let value = format!("{n}.  ");
                                *n += 1;
                                value
                            } else {
                                "•  ".to_owned()
                            };
                            block.append(&marker, 16. * lists.len() as f32, style.clone());
                        }
                        _ => {}
                    }
                }
                MarkdownEvent::End(tag) => {
                    match tag {
                        TagEnd::List(_) => {
                            lists.pop();
                        }
                        TagEnd::BlockQuote(_) => quote -= 1,
                        TagEnd::TableCell => block.append("   │   ", 0., style.clone()),
                        TagEnd::TableHead
                        | TagEnd::TableRow
                        | TagEnd::Heading(_)
                        | TagEnd::Item
                        | TagEnd::CodeBlock
                        | TagEnd::Paragraph
                        | TagEnd::HtmlBlock => flush(&mut block, &mut blocks),
                        _ => {}
                    }
                    if let Some(previous) = stack.pop() {
                        style = previous;
                    }
                }
                MarkdownEvent::Text(s)
                | MarkdownEvent::Html(s)
                | MarkdownEvent::InlineHtml(s)
                | MarkdownEvent::InlineMath(s)
                | MarkdownEvent::DisplayMath(s)
                | MarkdownEvent::FootnoteReference(s) => block.append(&s, 0., style.clone()),
                MarkdownEvent::Code(s) => block.append(
                    &s,
                    0.,
                    TextFormat {
                        font_id: FontId::monospace(14.),
                        color: success_color(),
                        background: tile_color(),
                        ..Default::default()
                    },
                ),
                MarkdownEvent::Rule => {
                    flush(&mut block, &mut blocks);
                    blocks.push(LayoutJob::default());
                }
                MarkdownEvent::TaskListMarker(checked) => {
                    block.append(if checked { "[x] " } else { "[ ] " }, 0., style.clone())
                }
                MarkdownEvent::HardBreak => block.append("\n", 0., style.clone()),
                MarkdownEvent::SoftBreak => block.append(" ", 0., style.clone()),
            }
        }
        flush(&mut block, &mut blocks);
        Self {
            source: source.to_owned(),
            blocks,
        }
    }
}

fn markdown(ui: &mut Ui, doc: &Document, cache: &mut Option<Markdown>) {
    if cache.as_ref().is_none_or(|p| p.source != doc.text) {
        *cache = Some(Markdown::parse(&doc.text));
    }
    ScrollArea::vertical()
        .id_salt(("preview", &doc.path))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.;
            for block in &cache.as_ref().unwrap().blocks {
                if block.text.is_empty() {
                    ui.separator();
                } else {
                    ui.add(Label::new(block.clone()).wrap().selectable(true));
                }
            }
        })
        .name_scrollbars(ui, "Markdown preview");
}

fn shortcut(ui: &Ui, mods: Modifiers, key: Key) -> bool {
    ui.input_mut(|i| i.consume_key(mods, key))
}

fn edit_shortcut(ui: &Ui) -> Option<Edit> {
    for (mods, key, action) in [
        (
            Modifiers::ALT | Modifiers::SHIFT,
            Key::ArrowDown,
            Edit::Duplicate,
        ),
        (Modifiers::ALT, Key::ArrowUp, Edit::MoveUp),
        (Modifiers::ALT, Key::ArrowDown, Edit::MoveDown),
        (Modifiers::COMMAND | Modifiers::SHIFT, Key::K, Edit::Delete),
        (Modifiers::COMMAND, Key::Slash, Edit::ToggleComment),
        (Modifiers::COMMAND, Key::CloseBracket, Edit::Indent),
        (Modifiers::COMMAND, Key::OpenBracket, Edit::Outdent),
    ] {
        if shortcut(ui, mods, key) {
            return Some(action);
        }
    }
    None
}

impl Search {
    fn show(
        &mut self,
        ui: &mut Ui,
        doc: &mut Document,
        query: &mut String,
        offset: &mut usize,
        focus: &mut bool,
        selection: &mut TextEditState,
        status: &mut String,
    ) -> (bool, bool) {
        let mut close = false;
        let mut next = false;
        let mut prev = false;
        let mut replace = false;
        let mut all = false;
        let old = self.options;
        let mut changed = *focus;
        ui.horizontal_wrapped(|ui| {
            let r = ui
                .add(
                    TextEdit::singleline(query)
                        .hint_text("Find in file")
                        .desired_width(180.),
                )
                .named("Find in file");
            if *focus {
                r.request_focus();
                *focus = false;
            }
            changed |= r.changed();
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                prev = ui.input(|i| i.modifiers.shift);
                next = !prev;
                r.request_focus();
            }
            ui.toggle_value(&mut self.options.case, "Aa")
                .named("Match case")
                .on_hover_text("Match case");
            ui.toggle_value(&mut self.options.word, "Word")
                .named("Whole words")
                .on_hover_text("Whole words");
            ui.toggle_value(&mut self.options.pattern, ".*")
                .named("Regular expression")
                .on_hover_text("Regular expression");
            prev |= ui
                .small_button("Previous")
                .on_hover_text("Shift+F3")
                .clicked();
            next |= ui.small_button("Next").on_hover_text("F3").clicked();
            if let Some(Ok(found)) = &self.matches {
                let index = self.current.map_or(0, |n| n + 1);
                let total = found.ranges.len();
                ui.colored_label(
                    secondary_color(),
                    format!("{index}/{total}{}", if found.limited { "+" } else { "" }),
                );
            }
            ui.toggle_value(&mut self.replacing, "Replace");
            close = ui
                .small_button("×")
                .named("Close search")
                .on_hover_text("Close search   Esc")
                .clicked();
        });
        if self.replacing {
            ui.horizontal_wrapped(|ui| {
                let field = ui
                    .add(
                        TextEdit::singleline(&mut self.replacement)
                            .desired_width(180.)
                            .hint_text(if self.options.pattern {
                                "Replace with, e.g. $1"
                            } else {
                                "Replace with"
                            }),
                    )
                    .named("Replace with");
                replace = ui.small_button("Replace").clicked()
                    || (field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                all = ui.small_button("Replace all").clicked();
            });
        }
        if query.is_empty() {
            self.matches = None;
            self.current = None;
            return (false, close);
        }
        if changed || old != self.options || self.matches.is_none() {
            self.matches = Some(Matches::find(self.options, query, &doc.text));
            self.current = None;
            *offset = 0;
            next = true;
        }
        let found = match self.matches.as_ref().unwrap() {
            Ok(m) if !m.ranges.is_empty() => m,
            Ok(_) => {
                ui.colored_label(secondary_color(), "No matches");
                return (false, close);
            }
            Err(e) => {
                ui.colored_label(CORAL, e);
                return (false, close);
            }
        };
        prev |= shortcut(ui, Modifiers::SHIFT, Key::F3);
        next |= shortcut(ui, Modifiers::NONE, Key::F3);
        let len = found.ranges.len();
        if prev || next {
            let index = if prev {
                self.current.unwrap_or(0).checked_sub(1).unwrap_or(len - 1)
            } else {
                self.current.map_or(0, |n| (n + 1) % len)
            };
            self.current = Some(index);
            *offset = found.ranges[index].end;
            selection
                .cursor
                .set_char_range(Some(cursor_for(&doc.text, found.ranges[index].clone())));
        }
        if replace || all {
            let one = if all { None } else { self.current };
            if one.is_some() || all {
                match found
                    .rewrite(&doc.text, &self.replacement, self.options.pattern, one)
                    .and_then(|(new, chosen)| {
                        *offset = chosen.end;
                        commit_change(doc, selection, new, chosen)
                    }) {
                    Ok(()) => {
                        *status = format!("{} replaced", if all { len } else { 1 });
                        self.matches = Some(Matches::find(self.options, query, &doc.text));
                        self.current = None;
                        if let Some(Ok(fresh)) = &self.matches
                            && !fresh.ranges.is_empty()
                        {
                            let idx = fresh.ranges.partition_point(|r| r.start < *offset)
                                % fresh.ranges.len();
                            self.current = Some(idx);
                            *offset = fresh.ranges[idx].end;
                            selection.cursor.set_char_range(Some(cursor_for(
                                &doc.text,
                                fresh.ranges[idx].clone(),
                            )));
                        }
                        return (true, close);
                    }
                    Err(msg) => *status = msg,
                }
            }
        }
        (prev || next, close)
    }

    fn highlight(&self) -> Option<Range<usize>> {
        self.matches
            .as_ref()?
            .as_ref()
            .ok()?
            .ranges
            .get(self.current?)
            .cloned()
    }
}

impl Editing {
    fn source(
        &mut self,
        ui: &mut Ui,
        doc: &mut Document,
        pane: usize,
        ext: &str,
        scroll: bool,
        hit: Option<Range<usize>>,
    ) {
        let size = 15. + self.font_delta as f32;
        let id = text_id(&doc.path);
        let font = FontId::monospace(size);
        let wrap = self.wrap;
        let active = pane == usize::from(self.focus_secondary);
        let adding = active && ui.input(|i| i.modifiers.alt && i.pointer.primary_pressed());
        let old = if adding {
            TextEditState::load(ui.ctx(), id).map(|s| selection(&doc.text, &s))
        } else {
            None
        };
        let cache = &mut self.syntax[pane];
        let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, width: f32| {
            let text = buffer.as_str();
            let focus = hit
                .clone()
                .filter(|r| text.is_char_boundary(r.start) && text.is_char_boundary(r.end));
            if cache.as_ref().is_none_or(|c| {
                c.job.text != text || c.ext != ext || c.size != size || c.focus != focus
            }) {
                *cache = Some(Highlight {
                    ext: ext.to_owned(),
                    job: highlight(text, ext, size, focus.clone()),
                    size,
                    focus,
                });
            }
            let mut job = cache.as_ref().unwrap().job.clone();
            if wrap {
                job.wrap.max_width = width;
            }
            ui.fonts_mut(|f| f.layout_job(job))
        };
        ScrollArea::new([!wrap, true])
            .id_salt(("source", &doc.path))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let gutter = 54.;
                let start = ui.cursor().min;
                ui.horizontal_top(|ui| {
                    ui.add_space(gutter);
                    let output = TextEdit::multiline(&mut doc.text)
                        .id(id)
                        .code_editor()
                        .font(font.clone())
                        .frame(false)
                        .cursor_at_end(false)
                        .desired_width(f32::INFINITY)
                        .desired_rows(30)
                        .char_limit(LIMIT as usize)
                        .layouter(&mut layouter)
                        .show(ui);
                    ui.ctx().accesskit_node_builder(id, |node| {
                        node.set_label(format!("Editor · {}", doc.path.display()))
                    });
                    let cursor = output.state.cursor.char_range().unwrap_or_default().primary;
                    if output.response.changed() {
                        doc.revision = doc.revision.wrapping_add(1);
                        doc.dirty = true;
                        if active {
                            self.carets.clear();
                        }
                        self.search.matches = None;
                        self.search.current = None;
                    }
                    if active {
                        if let Some(old) = old
                            && output.response.contains_pointer()
                            && !output.response.changed()
                        {
                            let added = selection(&doc.text, &output.state);
                            if self.carets.0.is_empty() {
                                self.carets.add(old);
                            }
                            if !self.carets.add(added) {
                                self.carets.clear();
                            }
                        }
                        self.carets.paint(ui, &doc.text, &output);
                    }
                    if scroll {
                        ui.scroll_to_rect(
                            output
                                .galley
                                .pos_from_cursor(cursor)
                                .translate(output.galley_pos.to_vec2()),
                            Some(Align::Center),
                        );
                    }
                    let mut line = 1;
                    let mut first = true;
                    let clip = ui.clip_rect();
                    let painter = ui.painter();
                    let current = output.galley.pos_from_cursor(cursor).center().y;
                    for row in &output.galley.rows {
                        let rect = row.rect().translate(output.galley_pos.to_vec2());
                        if rect.top() > clip.bottom() {
                            break;
                        }
                        if first && rect.bottom() >= clip.top() {
                            let active = row.rect().y_range().contains(current);
                            painter.text(
                                pos2(start.x + gutter - 12., rect.center().y),
                                Align2::RIGHT_CENTER,
                                line.to_string(),
                                FontId::monospace(size - 2.),
                                if active {
                                    accent_color()
                                } else {
                                    secondary_color()
                                },
                            );
                        }
                        first = row.ends_with_newline;
                        if first {
                            line += 1;
                        }
                    }
                    painter.vline(
                        start.x + gutter - 4.,
                        clip.y_range(),
                        Stroke::new(1_f32, border_color()),
                    );
                });
            })
            .name_scrollbars(ui, "Editor");
    }
}

impl App {
    pub(super) fn editor(&mut self, ui: &mut Ui, i: usize) {
        let path = &self.docs[i].path;
        let previous = self.editing.focused_path().map(Path::to_owned);
        if self.editing.primary_path() != Some(path) {
            let old = self.editing.primary.replace(path.clone());
            if self.editing.secondary.as_ref() == Some(path) {
                self.editing.secondary = old;
            }
            self.editing.focus_secondary = false;
        }
        if shortcut(ui, Modifiers::COMMAND, Key::Backslash) {
            if self.editing.secondary.take().is_none() {
                self.editing.secondary = self
                    .docs
                    .iter()
                    .find(|d| d.path != *path)
                    .map(|d| d.path.clone());
                if self.editing.secondary.is_none() {
                    self.status = "Open another file to split the editor.".into();
                }
            }
            self.editing.focus_secondary = false;
        }
        let other = self.editing.secondary.as_ref().and_then(|p| {
            self.docs
                .iter()
                .position(|d| d.path == *p && d.path != *path)
        });
        let area = ui.available_rect_before_wrap();
        let mut panes = [area, area];
        if other.is_some() {
            if self.editing.stacked {
                let y = area.center().y;
                panes[0].max.y = y - 5.;
                panes[1].min.y = y + 5.;
                ui.painter()
                    .hline(area.x_range(), y, Stroke::new(1_f32, border_color()));
            } else {
                let x = area.center().x;
                panes[0].max.x = x - 5.;
                panes[1].min.x = x + 5.;
                ui.painter()
                    .vline(x, area.y_range(), Stroke::new(1_f32, border_color()));
            }
            if let Some(pos) = ui.input(|i| {
                i.pointer
                    .any_pressed()
                    .then(|| i.pointer.interact_pos())
                    .flatten()
            }) && area.contains(pos)
                && ui.ctx().layer_id_at(pos) == Some(ui.layer_id())
            {
                self.editing.focus_secondary = panes[1].contains(pos);
            }
            if let Some((p, _)) = &self.editing.jump {
                self.editing.focus_secondary = self.editing.secondary.as_ref() == Some(p);
            }
        } else {
            self.editing.secondary = None;
            self.editing.focus_secondary = false;
            self.editing.syntax[1] = None;
            self.editing.preview[1] = None;
        }
        if previous.as_deref() != self.editing.focused_path() {
            self.editing.search.matches = None;
            self.editing.search.current = None;
            self.editing.carets.clear();
            self.editing.goto = None;
            if !self.focus_search {
                self.find = None;
            }
        }
        let active = usize::from(self.editing.focus_secondary);
        for (pane, index) in [Some(i), other].into_iter().flatten().enumerate() {
            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt(("editor pane", pane))
                    .max_rect(panes[pane])
                    .layout(Layout::top_down(Align::Min)),
            );
            child.set_clip_rect(ui.clip_rect().intersect(panes[pane]));
            if other.is_some() && pane == active {
                child.painter().hline(
                    panes[pane].x_range(),
                    panes[pane].top(),
                    Stroke::new(2_f32, accent_color()),
                );
            }
            self.editor_pane(&mut child, index, pane, pane == active);
        }
        ui.advance_cursor_after_rect(area);
        self.disk_dialog(ui.ctx());
    }

    fn split_menu(&mut self, ui: &mut Ui, pane: usize) {
        let label = if pane == 0 {
            "Split editor".to_owned()
        } else {
            self.editing
                .secondary
                .as_deref()
                .map(file_name)
                .unwrap_or_default()
        };
        ui.menu_button(label, |ui| {
            if self.docs.len() < 2 {
                ui.weak("Open another file to split the editor.");
                return;
            }
            for (name, stacked) in [("Split right", false), ("Split down", true)] {
                if ui
                    .selectable_label(
                        self.editing.secondary.is_some() && self.editing.stacked == stacked,
                        name,
                    )
                    .clicked()
                {
                    self.editing.stacked = stacked;
                    if self.editing.secondary.is_none() {
                        self.editing.secondary = self
                            .docs
                            .iter()
                            .find(|d| Some(&d.path) != self.editing.primary.as_ref())
                            .map(|d| d.path.clone());
                    }
                    ui.close();
                }
            }
            if ui
                .add_enabled(self.editing.secondary.is_some(), Button::new("Close split"))
                .clicked()
            {
                self.editing.secondary = None;
                self.editing.carets.clear();
                self.editing.focus_secondary = false;
                self.find = None;
                self.editing.goto = None;
                ui.close();
            }
            ui.separator();
            ui.weak("Show in second pane");
            ScrollArea::vertical()
                .max_height(280.)
                .show(ui, |ui| {
                    for doc in &self.docs {
                        if Some(&doc.path) == self.editing.primary.as_ref() {
                            continue;
                        }
                        if ui
                            .selectable_label(
                                Some(&doc.path) == self.editing.secondary.as_ref(),
                                doc.path.display().to_string(),
                            )
                            .clicked()
                        {
                            self.editing.carets.clear();
                            self.editing.secondary = Some(doc.path.clone());
                            self.editing.focus_secondary = true;
                            self.find = None;
                            self.editing.goto = None;
                            self.editing.search.matches = None;
                            ui.close();
                        }
                    }
                })
                .name_scrollbars(ui, "Split files");
        })
        .response
        .on_hover_text(r"Split editor   Ctrl+\");
    }

    fn editor_pane(&mut self, ui: &mut Ui, i: usize, pane: usize, focused: bool) {
        let path = self.docs[i].path.clone();
        let id = text_id(&path);
        let ext = path
            .extension()
            .or_else(|| path.file_name())
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let is_md = matches!(ext.as_str(), "markdown" | "md" | "mdx" | "mdown");
        let mut mode = self.editing.view.get(&path).copied().unwrap_or_default();
        let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_else(|| {
            // egui snapshots the whole buffer per undo point. For large files
            // size history according to the initial file size.
            use eframe::egui::util::undoer::{Settings, Undoer};
            let mut state = TextEditState::default();
            state.set_undoer(Undoer::with_settings(Settings {
                max_undos: (8 * 1024 * 1024 / self.docs[i].text.len().max(1)).clamp(2, 100),
                ..Default::default()
            }));
            state
        });
        let cursor = state.cursor.char_range().unwrap_or_default().primary.index;
        let (line, column) = location(&self.docs[i].text, cursor);
        let editing = focused && ui.memory(|m| m.has_focus(id));
        let mut select_next = editing && shortcut(ui, Modifiers::COMMAND, Key::D);
        let mut select_all = editing && shortcut(ui, Modifiers::COMMAND | Modifiers::SHIFT, Key::L);
        let mut action = if editing { edit_shortcut(ui) } else { None };
        if editing && self.editing.carets.0.is_empty() {
            let text = &self.docs[i].text;
            if ui.input(|i| i.key_pressed(Key::Tab))
                && state.cursor.char_range().is_some_and(|r| !r.is_empty())
            {
                if shortcut(ui, Modifiers::SHIFT, Key::Tab) {
                    action = Some(Edit::Outdent);
                } else if shortcut(ui, Modifiers::NONE, Key::Tab) {
                    action = Some(Edit::Indent);
                }
            }
            if ui.input(|i| {
                i.key_pressed(Key::Enter) || i.events.iter().any(|e| matches!(e, Event::Paste(_)))
            }) {
                let selected = selection(text, &state);
                ui.input_mut(|input| input.events.retain_mut(|event| {
                    match event {
                        Event::Paste(s)=>{
                            if s.contains('\r') {*s=s.replace("\r\n","\n");}
                            if s.contains('\0') || s.len()+text.len()-selected.len()>LIMIT as usize {
                                self.status="Paste exceeds the text file limit or contains a NUL character.".into();
                                return false;
                            }
                        }
                        Event::Key{key:Key::Enter,pressed:true,modifiers,..} if modifiers.is_none() => {
                            let prefix=text[..selected.start].rsplit('\n').next().unwrap_or("");
                            let indent=&prefix[..prefix.len()-prefix.trim_start_matches([' ','\t']).len()];
                            let deeper=prefix.trim_end().ends_with(['{','[','(']) || ext=="py"&&prefix.trim_end().ends_with(':');
                            let extra=if !deeper{""}else if indent.contains('\t'){"\t"}else{"    "};
                            if deeper || !indent.is_empty() {*event=Event::Paste(format!("\n{indent}{extra}"));}
                        }
                        _=>{}
                    }
                    true
                }));
            }
        }
        let mut goto = focused && shortcut(ui, Modifiers::COMMAND, Key::G);
        let replace = focused && shortcut(ui, Modifiers::COMMAND, Key::H);
        let mut find = replace;
        let mut format_document = false;
        let mut pin = false;
        if focused && shortcut(ui, Modifiers::ALT, Key::Z) {
            self.editing.wrap = !self.editing.wrap;
        }
        if focused && is_md && shortcut(ui, Modifiers::COMMAND | Modifiers::SHIFT, Key::V) {
            ui.input_mut(|input| input.events.retain(|e| !matches!(e, Event::Paste(_))));
            mode = if mode == Mode::Preview {
                Mode::Edit
            } else {
                Mode::Preview
            };
        }
        ui.horizontal_wrapped(|ui| {
            if is_md {
                for (view, label) in [
                    (Mode::Edit, "Edit"),
                    (Mode::Split, "Live split"),
                    (Mode::Preview, "Preview"),
                ] {
                    if button(ui, label, mode == view).clicked() {
                        mode = view;
                    }
                }
                ui.separator();
            }
            self.split_menu(ui, pane);
            self.editing.language.menu(ui, editing);
            find |= button(ui, "Find", focused && self.find.is_some())
                .on_hover_text("Ctrl+F   •   Replace   Ctrl+H")
                .clicked();
            goto |= button(ui, &format!("Ln {line}   Col {column}"), false)
                .on_hover_text("Go to line   Ctrl+G")
                .clicked();
            ui.menu_button("Edit tools", |ui| {
                if ui.button("Compare with disk…").clicked() {
                    self.compare_disk(ui.ctx(), path.clone());
                    ui.close();
                }
                if let Some(root) = self.root.clone()
                    && ui.button("Open saved file in new window").clicked()
                {
                    self.open_saved_window(&root, &path);
                    ui.close();
                }
                if ext == "json" && ui.button("Format JSON").clicked() {
                    format_document = true;
                    ui.close();
                }
                ui.separator();
                if ui
                    .add(Button::new("Add next occurrence").shortcut_text("Ctrl+D"))
                    .clicked()
                {
                    select_next = true;
                    ui.close();
                }
                if ui
                    .add(Button::new("Select all occurrences").shortcut_text("Ctrl+Shift+L"))
                    .clicked()
                {
                    select_all = true;
                    ui.close();
                }
                ui.weak("Alt+click to add a cursor   •   Esc to clear");
                ui.separator();
                for &(edit, label, keys) in COMMANDS {
                    if ui.add(Button::new(label).shortcut_text(keys)).clicked() {
                        action = Some(edit);
                        ui.close();
                    }
                }
                ui.separator();
                crate::view::checkbox(ui, &mut self.editing.wrap, "Word wrap   Alt+Z");
                ui.horizontal(|ui| {
                    ui.label("Font size");
                    ui.add(
                        DragValue::new(&mut self.editing.font_delta)
                            .range(-4..=15)
                            .custom_formatter(|v, _| format!("{} px", v + 15.)),
                    )
                    .named("Editor font size");
                });
            });
            if focused
                && self.editing.carets.0.len() > 1
                && ui
                    .small_button(format!("{} cursors  ×", self.editing.carets.0.len()))
                    .clicked()
            {
                self.editing.carets.clear();
            }
            pin = button(ui, "+  Ensemble", false)
                .on_hover_text("Pin the saved file to Ensemble")
                .clicked();
            ui.add(
                Label::new(RichText::new(path.display().to_string()).color(secondary_color()))
                    .truncate(),
            );
        });
        if pin {
            self.open(ui.ctx(), path.clone(), true);
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.editing.goto = None;
        }
        if find {
            self.find.get_or_insert_with(String::new);
            self.focus_search = true;
            if replace {
                self.editing.search.replacing = true;
            }
        }
        if focused && let Some(root) = &self.root {
            let initial_cursor = state.cursor.char_range();
            let target = self
                .editing
                .language
                .show(ui, root, &mut self.docs[i], &mut state, &ext);
            if let Some(target) = target {
                self.editing.go_to(target.path.clone(), target.line);
                if target.path != path {
                    self.open(ui.ctx(), target.path, false);
                }
            }
            if initial_cursor != state.cursor.char_range() {
                self.editing.carets.clear();
                self.editing.search.matches = None;
            }
        }
        let doc = &mut self.docs[i];
        let mut scroll = false;
        let mut focus = false;
        if goto {
            self.editing.goto = Some(line.to_string());
            self.find = None;
            self.focus_search = false;
        }
        if focused && self.find.is_some() && self.focus_search {
            self.editing.goto = None;
            let selected = &doc.text[selection(&doc.text, &state)];
            if !selected.is_empty() && selected.len() < 1024 && !selected.contains('\n') {
                self.find = Some(selected.to_owned());
            }
        }
        if focused && let Some(q) = &mut self.find {
            if mode == Mode::Preview {
                mode = Mode::Split;
            }
            let (jump, close) = self.editing.search.show(
                ui,
                doc,
                q,
                &mut self.find_offset,
                &mut self.focus_search,
                &mut state,
                &mut self.status,
            );
            scroll |= jump;
            if close {
                self.find = None;
                focus = true;
            }
        }
        let mut address_input = None;
        if focused && let Some(q) = &mut self.editing.goto {
            ui.horizontal(|ui| {
                let label = ui.label("Line or line:column");
                let mut output = TextEdit::singleline(q).desired_width(120.).show(ui);
                output.response = output.response.labelled_by(label.id);
                if goto {
                    output.response.request_focus();
                    output
                        .state
                        .cursor
                        .set_char_range(Some(CCursorRange::select_all(&output.galley)));
                    output.state.store(ui.ctx(), output.response.id);
                }
                if ui.button("Go").clicked()
                    || (output.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                {
                    let (line, column) = q.trim().split_once(':').unwrap_or((q.trim(), "1"));
                    address_input = Some((
                        line.parse::<usize>().unwrap_or(0),
                        column.parse::<usize>().unwrap_or(0),
                    ));
                }
            });
        }
        if let Some((target, line)) = &self.editing.jump
            && target == &path
        {
            address_input = Some((*line, 1));
            self.editing.jump = None;
        }
        if let Some((line, column)) = address_input {
            if let Some(offset) = address(&doc.text, line, column) {
                state
                    .cursor
                    .set_char_range(Some(cursor_for(&doc.text, offset..offset)));
                self.editing.goto = None;
                self.status.clear();
                scroll = true;
                focus = true;
            } else {
                self.status = "Enter a valid line and column.".into();
            }
        }
        if format_document {
            match format_json(&doc.text).and_then(|text| commit_change(doc, &mut state, text, 0..0))
            {
                Ok(()) => {
                    self.status = "Formatted JSON. Review the tab before saving.".into();
                    self.find = None;
                    self.editing.search.matches = None;
                    focus = true;
                }
                Err(error) => self.status = error,
            }
        }
        if let Some(edit) = action
            && let Some((new, chosen)) =
                transform(edit, &doc.text, selection(&doc.text, &state), &ext)
        {
            if let Err(msg) = commit_change(doc, &mut state, new, chosen) {
                self.status = msg;
            }
            self.find = None;
            scroll = true;
            focus = true;
        }
        if focused {
            if select_next || select_all {
                let range = self.editing.carets.occurrences(
                    &doc.text,
                    selection(&doc.text, &state),
                    select_all,
                );
                if self.editing.carets.0.len() >= MAX_CARETS {
                    self.status = format!("Cursor limit reached ({MAX_CARETS}).");
                }
                state
                    .cursor
                    .set_char_range(Some(cursor_for(&doc.text, range)));
                self.find = None;
                self.editing.goto = None;
                scroll = true;
                focus = true;
            } else if !editing
                || self.find.is_some()
                || self.editing.goto.is_some()
                || mode == Mode::Preview
                || focus
            {
                self.editing.carets.clear();
            } else if self
                .editing
                .carets
                .input(ui, doc, &mut state, &mut self.status)
            {
                self.editing.search.matches = None;
                scroll = true;
            }
        }
        if focus {
            if mode == Mode::Preview {
                mode = Mode::Edit;
            }
            ui.memory_mut(|m| m.request_focus(id));
        }
        state.store(ui.ctx(), id);
        self.editing.view.insert(path, mode);
        ui.separator();
        let hit = self
            .find
            .as_ref()
            .filter(|_| focused)
            .and_then(|_| self.editing.search.highlight());
        match mode {
            Mode::Edit => self.editing.source(ui, doc, pane, &ext, scroll, hit),
            Mode::Preview => markdown(ui, doc, &mut self.editing.preview[pane]),
            Mode::Split => ui.columns(2, |columns| {
                self.editing
                    .source(&mut columns[0], doc, pane, &ext, scroll, hit);
                markdown(&mut columns[1], doc, &mut self.editing.preview[pane]);
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simultaneous_replacements_are_utf8_safe() {
        let mut carets = Carets::default();
        let text = "ß × ß  ß";
        assert_eq!(carets.occurrences(text, 0..0, true), 0..2);
        let result = carets.replace(text, "東京", None).unwrap();
        assert_eq!(result, "東京 × 東京  東京");
        let deleted = carets.replace(&result, "", Some(Key::Backspace)).unwrap();
        assert_eq!(deleted, "東 × 東  東");
        assert!(!carets.add(0..4));
        let once = carets.replace(&deleted, "", Some(Key::Backspace)).unwrap();
        assert_eq!(once, " ×   ");
    }

    fn render(ctx: &Context, app: &mut App, index: usize, events: Vec<Event>) {
        let input = RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 700.))),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| app.editor(ui, index));
        });
    }

    fn key_event(modifiers: Modifiers, key: Key) -> Event {
        Event::Key {
            key,
            modifiers,
            pressed: true,
            repeat: false,
            physical_key: None,
        }
    }

    #[test]
    fn split_editor_and_markdown_update_independently() {
        let ctx = Context::default();
        let mut app = App::default();
        app.docs
            .push(Document::new("test.md".into(), "# Title".into()).unwrap());
        app.docs
            .push(Document::new("main.rs".into(), "let value = value;".into()).unwrap());
        app.editing.view.insert("test.md".into(), Mode::Split);
        render(
            &ctx,
            &mut app,
            0,
            vec![key_event(Modifiers::COMMAND, Key::Backslash)],
        );
        assert_eq!(app.editing.secondary.as_deref(), Some(Path::new("main.rs")));
        assert_eq!(app.editing.preview[0].as_ref().unwrap().source, "# Title");
        app.editing.focus_secondary = true;
        app.editing.go_to("main.rs".into(), 1);
        render(&ctx, &mut app, 0, vec![]);
        assert_eq!(app.editing.focused_path(), Some(Path::new("main.rs")));
        let mut state = TextEditState::load(&ctx, text_id(Path::new("main.rs"))).unwrap();
        state
            .cursor
            .set_char_range(Some(cursor_for(&app.docs[1].text, 4..9)));
        state.store(&ctx, text_id(Path::new("main.rs")));
        render(
            &ctx,
            &mut app,
            0,
            vec![key_event(Modifiers::COMMAND | Modifiers::SHIFT, Key::L)],
        );
        assert_eq!(app.editing.carets.0.len(), 2);
        render(&ctx, &mut app, 0, vec![Event::Text("count".into())]);
        assert_eq!(app.docs[1].text, "let count = count;");
        assert!(app.docs[1].dirty);
        assert!(!app.docs[0].dirty);
        app.editing.stacked = true;
        render(&ctx, &mut app, 1, vec![]);
        assert_eq!(app.editing.primary_path(), Some(Path::new("main.rs")));
        assert_eq!(app.editing.secondary.as_deref(), Some(Path::new("test.md")));
        assert_eq!(app.editing.preview[1].as_ref().unwrap().source, "# Title");
        render(&ctx, &mut app, 0, vec![]);
        assert!(app.editing.carets.0.is_empty());
    }

    #[test]
    fn unicode_navigation_and_selection() {
        let text = "αβ\n🔧abc\n";
        let offset = address(text, 2, 2).unwrap();
        assert_eq!(&text[offset..], "abc\n");
        assert_eq!(location(text, 4), (2, 2));
        assert_eq!(address(text, 3, 1), Some(text.len()));
        assert_eq!(address(text, 4, 1), None);
        assert_eq!(address(text, 1, 0), None);
        let mut state = TextEditState::default();
        state
            .cursor
            .set_char_range(Some(cursor_for(text, offset..offset + 3)));
        assert_eq!(selection(text, &state), offset..offset + 3);
    }

    #[test]
    fn regex_replace_preserves_unmatched_text_and_uses_captures() {
        let text = "a10 α20 A30 ab4";
        let opts = FindOptions {
            pattern: true,
            word: true,
            case: false,
        };
        let found = Matches::find(opts, r"a(\d+)", text).unwrap();
        assert_eq!(found.ranges.len(), 2);
        let (one, selected) = found.rewrite(text, "#$1", true, Some(1)).unwrap();
        assert_eq!(one, "a10 α20 #30 ab4");
        assert_eq!(&one[selected], "#30");
        let (all, _) = found.rewrite(text, "$1", true, None).unwrap();
        assert_eq!(all, "10 α20 30 ab4");
        assert!(Matches::find(opts, "[", text).is_err());
        let literal = Matches::find(FindOptions::default(), "a10", text).unwrap();
        assert_eq!(
            literal.rewrite(text, "$1", false, None).unwrap().0,
            "$1 α20 A30 ab4"
        );
    }

    #[test]
    fn replace_all_is_one_undo() {
        let mut doc = Document::new("test.rs".into(), "one one".into()).unwrap();
        let mut state = TextEditState::default();
        let found = Matches::find(FindOptions::default(), "one", &doc.text).unwrap();
        let (next, chosen) = found.rewrite(&doc.text, "two", false, None).unwrap();
        commit_change(&mut doc, &mut state, next, chosen).unwrap();
        assert!(doc.dirty);
        let mut undo = state.undoer();
        let original = undo.undo(&(state.cursor.char_range().unwrap(), doc.text));
        assert_eq!(original.unwrap().1, "one one");
    }

    #[test]
    fn blocks_ignore_next_line_at_selection_boundary() {
        let text = "one\n  two\nthree";
        let (commented, range) = transform(Edit::ToggleComment, text, 0..10, "py").unwrap();
        assert_eq!(commented, "# one\n  # two\nthree");
        assert_eq!(
            transform(Edit::ToggleComment, &commented, range, "py")
                .unwrap()
                .0,
            text
        );
        assert_eq!(
            transform(Edit::MoveDown, text, 0..10, "rs").unwrap().0,
            "three\none\n  two"
        );
        assert_eq!(
            transform(Edit::MoveUp, text, 10..15, "rs").unwrap().0,
            "one\nthree\n  two"
        );
        assert_eq!(transform(Edit::Delete, "x\ny", 2..3, "rs").unwrap().0, "x");
        assert_eq!(
            transform(Edit::Duplicate, "x\ny", 2..3, "rs").unwrap().0,
            "x\ny\ny"
        );
    }

    #[test]
    fn syntax_layout_preserves_text_and_unicode_boundaries() {
        let text = "fn main() {\n    let s = \"♥\"; // blue\n}\n";
        let hit = text.find("♥").unwrap();
        let job = highlight(text, "rs", 14., Some(hit..hit + 3));
        assert_eq!(job.text, text);
        assert!(
            job.sections.iter().any(
                |s| s.format.background == accent_color() && &text[s.byte_range.clone()] == "♥"
            )
        );
        assert!(job.sections.iter().any(
            |s| s.format.color == secondary_color() && &text[s.byte_range.clone()] == "// blue"
        ));
    }

    #[test]
    fn format_json_preserves_member_order_duplicates_numbers_strings_and_newline() {
        let source = r#"{"z":1e-300,"a":"a \u1234 \" {}","a":[[], true]}"#;
        let result = format_json(&format!("{source}\n")).unwrap();
        assert_eq!(
            result,
            "{\n  \"z\": 1e-300,\n  \"a\": \"a \\u1234 \\\" {}\",\n  \"a\": [\n    [],\n    true\n  ]\n}\n"
        );
        assert_eq!(format_json(&result).unwrap(), result);
        assert!(format_json("{oops}").is_err());
        assert!(format_json(&format!("{}{}", "[".repeat(130), "]".repeat(130))).is_err());
    }

    #[test]
    fn reload_preserves_unsaved_edits_in_undo_and_updates_the_disk_baseline() {
        let ctx = Context::default();
        let mut editing = Editing::default();
        let path = PathBuf::from("local.txt");
        let mut doc = Document::new(path.clone(), "original".into()).unwrap();
        doc.text = "my changes".into();
        doc.dirty = true;
        let disk = Document::new(path.clone(), "external\r\n".into()).unwrap();
        accept_disk(&ctx, &mut editing, &mut doc, disk).unwrap();
        assert_eq!(doc.baseline(), "external\r\n");
        assert_eq!(doc.text, "external\n");
        assert!(!doc.dirty);
        let state = TextEditState::load(&ctx, text_id(&path)).unwrap();
        let mut undo = state.undoer();
        let snapshot = (state.cursor.char_range().unwrap(), doc.text);
        let before = undo.undo(&snapshot).unwrap().clone();
        assert_eq!(before.1, "my changes");
        assert_eq!(undo.redo(&before).unwrap().1, "external\n");
    }

    #[test]
    fn undo_redo_revise_the_buffer_and_refresh_mdx_without_evaluating_tags() {
        let ctx = Context::default();
        let path = PathBuf::from("example.mdx");
        let mut app = App::default();
        app.docs
            .push(Document::new(path.clone(), "# Alpha\n\n<Chip />".into()).unwrap());
        app.editing.view.insert(path.clone(), Mode::Split);
        render(&ctx, &mut app, 0, vec![]);
        app.editing
            .replace_buffer(&ctx, &mut app.docs[0], "# Bravo\n\n<Chip />".into())
            .unwrap();
        ctx.memory_mut(|m| m.request_focus(text_id(&path)));
        for (key, expected) in [(Key::Z, "# Alpha"), (Key::Y, "# Bravo")] {
            let revision = app.docs[0].revision;
            render(&ctx, &mut app, 0, vec![key_event(Modifiers::COMMAND, key)]);
            assert!(app.docs[0].revision > revision);
            let preview = app.editing.preview[0].as_ref().unwrap();
            assert!(preview.source.starts_with(expected));
            assert!(preview.blocks.iter().any(|b| b.text.contains("<Chip />")));
        }
    }

    #[test]
    fn markdown_preview_renders_native_blocks() {
        let md = Markdown::parse("# Hello\n\n- [x] **done**\n\n```rs\nfn main() {}\n```\n");
        assert_eq!(md.blocks[0].text, "Hello");
        assert!(md.blocks[0].sections[0].format.font_id.size > 20.);
        assert!(md.blocks.iter().any(|b| b.text.contains("[x] done")));
        assert!(md.blocks.iter().any(|b| b.text.contains("fn main() {}")));
    }
}
