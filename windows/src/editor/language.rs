use super::{Document, TextEditState, byte_at, commit_change, lsp, shortcut};
use crate::view::AccessibleScroll;
use crate::{view::Accessible, workspace};
use eframe::egui::*;
use regex::Regex;
use serde_json::Value;
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Symbols,
    Definition,
    References,
    Hover,
    Completion,
    Diagnostics,
    Settings,
}

#[derive(Clone)]
pub(super) struct Target {
    pub path: PathBuf,
    pub line: usize,
    pub label: String,
}

static DECL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"\b(?:fn|def|func|function|class|interface|struct|trait|enum|mod|type|record|protocol|extension|let|var|const|static|namespace|impl|object|package|sub|module)\s+(?:\([^)]*\)\s+)?(?:mut\s+)?([\pL_][\w$]*)|^\s*#{1,6}\s+(.+)$"
).unwrap()
});

fn symbol(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    if ["//", "/*", "--"]
        .iter()
        .any(|marker| trimmed.starts_with(marker))
    {
        return None;
    }
    let caps = DECL.captures(line)?;
    caps.get(1).or_else(|| caps.get(2)).map(|m| m.as_str())
}

fn targets(text: &str, path: &Path, action: Action, word: &str) -> Vec<Target> {
    let references = if action == Action::References {
        Regex::new(&format!(r"\b{}\b", regex::escape(word))).ok()
    } else {
        None
    };
    text.lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let name = if let Some(references) = &references {
                if !references.is_match(line) {
                    return None;
                }
                line.trim()
            } else {
                let name = symbol(line)?;
                if action == Action::Definition && name != word {
                    return None;
                }
                name
            };
            Some(Target {
                path: path.to_owned(),
                line: i + 1,
                label: name.chars().take(140).collect(),
            })
        })
        .take(500)
        .collect()
}

struct Scan {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Vec<Target>>,
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Scan {
    fn start(ctx: Context, root: PathBuf, skip: PathBuf, action: Action, word: String) -> Self {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        std::thread::spawn(move || {
            let mut rows = vec![];
            let mut total = 0;
            for entry in ignore::WalkBuilder::new(&root)
                .max_filesize(Some(512 * 1024))
                .build()
                .flatten()
            {
                if flag.load(Ordering::Relaxed) {
                    return;
                }
                if rows.len() >= 200 || total > 32 * 1024 * 1024 {
                    break;
                }
                if !entry.file_type().is_some_and(|t| t.is_file()) {
                    continue;
                }
                let Ok(path) = entry.path().strip_prefix(&root) else {
                    continue;
                };
                if path == skip {
                    continue;
                }
                if let Ok(text) =
                    workspace::local(&root, path).and_then(|p| workspace::read(&p, 512 * 1024))
                {
                    total += text.len();
                    rows.extend(
                        targets(&text, path, action, &word)
                            .into_iter()
                            .take(200 - rows.len()),
                    );
                }
            }
            let _ = tx.send(rows);
            ctx.request_repaint();
        });
        Self { rx, cancel }
    }
}

struct Suggestion {
    label: String,
    text: String,
    range: Range<usize>,
}

fn identifier(text: &str, pos: usize) -> Range<usize> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text[..pos].trim_end_matches(word).len()
        ..text.len() - text[pos..].trim_start_matches(word).len()
}

fn suggestions(result: &Value, text: &str, pos: usize) -> Vec<Suggestion> {
    result
        .as_array()
        .or_else(|| result["items"].as_array())
        .into_iter()
        .flatten()
        .take(100)
        .filter_map(|item| {
            if item["insertTextFormat"] == 2
                || item["additionalTextEdits"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty())
            {
                return None;
            }
            let label = item["label"].as_str()?;
            let (insert, range) = if let Some(value) = item["textEdit"]["newText"].as_str() {
                let edit = &item["textEdit"];
                let r = if edit["range"].is_object() {
                    &edit["range"]
                } else {
                    &edit["replace"]
                };
                (
                    value,
                    lsp::offset(text, &r["start"])?..lsp::offset(text, &r["end"])?,
                )
            } else {
                (
                    item["insertText"].as_str().unwrap_or(label),
                    identifier(text, pos).start..pos,
                )
            };
            if !range.contains(&pos) && range.end != pos
                || range.start > range.end
                || insert.len() > 8192
            {
                return None;
            }
            Some(Suggestion {
                label: label.chars().take(160).collect(),
                text: insert.into(),
                range,
            })
        })
        .collect()
}

fn hover(value: &Value) -> String {
    let contents = &value["contents"];
    let entries = contents
        .as_array()
        .map_or(std::slice::from_ref(contents), Vec::as_slice);
    entries
        .iter()
        .filter_map(|v| v.as_str().or_else(|| v["value"].as_str()))
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(8192)
        .collect()
}

#[derive(Default)]
pub(super) struct Language {
    executable: String,
    arguments: String,
    client: Option<lsp::Client>,
    panel: Option<Action>,
    request: Option<Action>,
    doc: PathBuf,
    filter: String,
    info: String,
    snapshot: String,
    cursor: usize,
    results: Vec<Target>,
    suggestions: Vec<Suggestion>,
    scan: Option<Scan>,
}

impl Language {
    pub fn forget(&mut self, path: &Path) {
        if let Some(client) = &mut self.client {
            client.close(path);
        }
        if self.doc == path {
            self.reset();
        }
    }

    fn reset(&mut self) {
        self.panel = None;
        self.scan = None;
        self.results.clear();
        self.filter.clear();
        self.info.clear();
        self.snapshot.clear();
        self.suggestions.clear();
    }

    pub fn menu(&mut self, ui: &mut Ui, editing: bool) {
        if editing {
            for (mods, key, action) in [
                (Modifiers::SHIFT, Key::F12, Action::References),
                (Modifiers::NONE, Key::F12, Action::Definition),
                (Modifiers::COMMAND, Key::R, Action::Symbols),
                (Modifiers::COMMAND, Key::K, Action::Hover),
                (Modifiers::COMMAND, Key::Space, Action::Completion),
                (Modifiers::NONE, Key::F8, Action::Diagnostics),
            ] {
                if shortcut(ui, mods, key) {
                    self.request = Some(action);
                }
            }
        }
        let n = self.client.as_ref().map_or(0, |c| c.diagnostics.len());
        ui.menu_button(
            if n == 0 {
                "Navigate".into()
            } else {
                format!("Navigate  •  {n}")
            },
            |ui| {
                for (action, label, keys) in [
                    (Action::Symbols, "File symbols", "Ctrl+R"),
                    (Action::Definition, "Go to definition", "F12"),
                    (Action::References, "Find references", "Shift+F12"),
                    (Action::Hover, "Hover information", "Ctrl+K"),
                    (Action::Completion, "Complete code", "Ctrl+Space"),
                    (Action::Diagnostics, "Diagnostics", "F8"),
                    (Action::Settings, "Language server", ""),
                ] {
                    if ui.add(Button::new(label).shortcut_text(keys)).clicked() {
                        self.request = Some(action);
                        ui.close();
                    }
                }
            },
        );
    }

    fn settings(&mut self, ui: &mut Ui, root: &Path, language: &str) {
        if let Some(status) = self.client.as_ref().map(lsp::Client::status) {
            ui.horizontal_wrapped(|ui| {
                ui.label(status);
                if ui.button("Stop server").clicked() {
                    self.client = None;
                    self.info.clear();
                }
            });
        } else {
            ui.label(format!("Start a trusted local server for {language} over stdio. It can read the workspace and run code with your permissions."));
            ui.add(
                TextEdit::singleline(&mut self.executable)
                    .desired_width(480.)
                    .hint_text("Absolute path to executable"),
            )
            .named("Language server executable");
            ui.add(
                TextEdit::multiline(&mut self.arguments)
                    .desired_rows(1)
                    .desired_width(480.)
                    .hint_text("Arguments, one per line"),
            )
            .named("Language server arguments");
            if ui.button("Start server").clicked() {
                match lsp::Client::start(
                    ui.ctx(),
                    root,
                    language,
                    &self.executable,
                    &self.arguments,
                ) {
                    Ok(c) => {
                        self.client = Some(c);
                        self.info.clear();
                    }
                    Err(e) => self.info = e,
                }
            }
        }
    }

    fn request(&mut self, ui: &Ui, action: Action, root: &Path, doc: &Document, pos: usize) {
        self.reset();
        self.panel = Some(action);
        if action == Action::Settings {
            return;
        }
        if action == Action::Symbols {
            self.results = targets(&doc.text, &doc.path, action, "");
            self.snapshot.clone_from(&doc.text);
            return;
        }
        if let Some(client) = &mut self.client {
            if action != Action::Diagnostics {
                match client.request(action, pos) {
                    Ok(()) => {
                        self.cursor = pos;
                        self.snapshot.clone_from(&doc.text);
                        self.info = "Waiting for server…".into();
                    }
                    Err(e) => self.info = e,
                }
            }
        } else if matches!(action, Action::Definition | Action::References) {
            let word = &doc.text[identifier(&doc.text, pos)];
            if word.is_empty() || word.len() > 512 {
                self.info = "Place the cursor on a symbol.".into();
                return;
            }
            self.results = targets(&doc.text, &doc.path, action, word);
            self.scan = Some(Scan::start(
                ui.ctx().clone(),
                root.to_owned(),
                doc.path.clone(),
                action,
                word.into(),
            ));
            self.info = format!("Text matches for ‘{word}’ • up to 200 workspace results");
        } else {
            self.panel = Some(Action::Settings);
            self.info = "Start a server to use this command.".into();
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        doc: &mut Document,
        state: &mut TextEditState,
        ext: &str,
    ) -> Option<Target> {
        if self.doc != doc.path {
            self.reset();
            self.doc.clone_from(&doc.path);
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.reset();
        }
        let language = lsp::language(ext);
        let action = self.request.take();
        let cursor = state.cursor.char_range().unwrap_or_default().primary.index;
        if let Some(client) = &mut self.client {
            match client
                .sync(ui.ctx(), doc, language, action.is_some())
                .and_then(|_| client.poll(ui.ctx()))
            {
                Ok(Some((kind, value)))
                    if self.panel == Some(kind) && self.snapshot == doc.text =>
                {
                    self.info.clear();
                    match kind {
                        Action::Definition | Action::References => {
                            self.results = lsp::targets(root, &value);
                            if kind == Action::Definition && self.results.len() == 1 {
                                self.panel = None;
                                return self.results.pop();
                            }
                        }
                        Action::Hover => {
                            self.info = hover(&value);
                            if self.info.is_empty() {
                                self.info = "No hover information.".into();
                            }
                        }
                        Action::Completion => {
                            self.suggestions = suggestions(&value, &doc.text, self.cursor)
                        }
                        _ => {}
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    self.client = None;
                    self.panel = Some(Action::Settings);
                    self.info = format!("Server stopped. {e}");
                }
            }
        }
        if let Some(a) = action {
            self.request(ui, a, root, doc, byte_at(&doc.text, cursor));
        }
        let panel = self.panel?;
        if panel == Action::Symbols && self.snapshot != doc.text {
            self.results = targets(&doc.text, &doc.path, panel, "");
            self.snapshot.clone_from(&doc.text);
        }
        if matches!(panel, Action::Completion | Action::Hover)
            && !self.snapshot.is_empty()
            && (self.snapshot != doc.text || self.cursor != byte_at(&doc.text, cursor))
        {
            self.reset();
            return None;
        }
        if let Some(scan) = &self.scan
            && let Ok(rows) = scan.rx.try_recv()
        {
            self.results.extend(rows);
            self.scan = None;
        }
        let mut close = false;
        let mut enter = false;
        let mut target = None;
        ui.horizontal_wrapped(|ui| {
            ui.strong(match panel {
                Action::Settings => "Language server",
                Action::Symbols => "Symbols",
                Action::Definition => "Definition",
                Action::References => "References",
                Action::Diagnostics => "Diagnostics",
                Action::Completion => "Suggestions",
                Action::Hover => "Hover",
            });
            if matches!(
                panel,
                Action::Symbols | Action::Definition | Action::References | Action::Diagnostics
            ) {
                let field = ui
                    .add(
                        TextEdit::singleline(&mut self.filter)
                            .hint_text("Filter results")
                            .desired_width(155.),
                    )
                    .named("Filter results");
                if action.is_some() {
                    field.request_focus();
                }
                enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            }
            if self.scan.is_some() {
                ui.spinner();
            }
            close = ui.small_button("×").clicked();
        });
        ScrollArea::vertical()
            .id_salt("language")
            .max_height(180.)
            .show(ui, |ui| {
                if panel == Action::Settings {
                    self.settings(ui, root, language);
                }
                if !self.info.is_empty() {
                    ui.label(&self.info);
                }
                if panel == Action::Completion {
                    for item in &self.suggestions {
                        if ui.selectable_label(false, &item.label).clicked() {
                            let mut text = doc.text.clone();
                            text.replace_range(item.range.clone(), &item.text);
                            let end = item.range.start + item.text.len();
                            if let Err(e) = commit_change(doc, state, text, end..end) {
                                self.info = e;
                            } else {
                                close = true;
                                ui.memory_mut(|m| m.request_focus(super::text_id(&doc.path)));
                            }
                        }
                    }
                    if self.suggestions.is_empty() && self.info.is_empty() {
                        ui.weak("No suggestions.");
                    }
                } else if !matches!(panel, Action::Settings | Action::Hover) {
                    let rows = if panel == Action::Diagnostics {
                        self.client
                            .as_ref()
                            .map_or(&[][..], |c| c.diagnostics.as_slice())
                    } else {
                        self.results.as_slice()
                    };
                    let filter = self.filter.to_lowercase();
                    let mut found = false;
                    for row in rows {
                        let label =
                            format!("{}  •  {}:{}", row.label, row.path.display(), row.line);
                        if !filter.is_empty() && !label.to_lowercase().contains(&filter) {
                            continue;
                        }
                        if ui.selectable_label(false, label).clicked() || (enter && !found) {
                            target = Some(row.clone());
                            close = true;
                        }
                        found = true;
                    }
                    if !found && self.scan.is_none() && self.info != "Waiting for server…" {
                        ui.weak("No matches.");
                    }
                }
            })
            .name_scrollbars(ui, "Language results");
        if close {
            self.reset();
        }
        target
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn source_symbols_and_whole_word_references() {
        let text = "// fn hidden()\npub fn add() {\n    let added = add();\n}";
        let path = Path::new("main.rs");
        let symbols = targets(text, path, Action::Symbols, "");
        assert_eq!(symbols.len(), 2);
        assert_eq!(symbols[0].label, "add");
        let refs = targets(text, path, Action::References, "add");
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].line, 2);
        assert_eq!(symbol("func (v Vector) Move() {"), Some("Move"));
        assert_eq!(symbol("## Chapter name"), Some("Chapter name"));
    }

    #[test]
    fn completion_uses_safe_edit_ranges() {
        let text = "😀 foo";
        let items = json!([{"label":"foobaz","textEdit":{"newText":"foobaz","range":{
            "start":{"line":0,"character":3},"end":{"line":0,"character":6}
        }}},{"label":"snippet","insertTextFormat":2}]);
        let entries = suggestions(&items, text, text.len());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].range, 5..8);
        assert_eq!(entries[0].text, "foobaz");
    }
}
