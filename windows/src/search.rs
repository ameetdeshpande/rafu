//! Workspace find and reviewed replacement. The scanner never writes to disk.
//! Approved edits use normal editor buffers, encoding and save conflict checks.
use super::{
    App, Event,
    view::*,
    workspace::{Document, LIMIT},
};
use eframe::egui::*;
use ignore::overrides::OverrideBuilder;
use regex::{Regex, RegexBuilder};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

const MAX_FILES: usize = 24;
const MAX_MATCHES: usize = 2_000;
const MAX_BYTES: usize = 8 * 1024 * 1024;
type Rows = Vec<(PathBuf, String)>;

#[derive(Default, Clone, PartialEq)]
struct Options {
    case: bool,
    word: bool,
    regex: bool,
    globs: String,
}

impl Options {
    fn pattern(&self, query: &str) -> Result<Regex, String> {
        let mut source = if self.regex {
            query.to_owned()
        } else {
            regex::escape(query)
        };
        if self.word {
            source = format!(r"\b(?:{source})\b");
        }
        RegexBuilder::new(&source)
            .case_insensitive(!self.case)
            .multi_line(true)
            .size_limit(2 * 1024 * 1024)
            .build()
            .map_err(|e| e.to_string())
    }
}

#[derive(Default)]
pub(super) struct Search {
    options: Options,
    replacement: String,
    replacing: bool,
    filter: bool,
    pending: Option<mpsc::Receiver<Result<Option<Review>, String>>>,
    review: Option<Review>,
    error: String,
}

struct Review {
    files: Vec<Change>,
    skipped: usize,
    count: usize,
    size: usize,
}

enum Source {
    Buffer(String),
    File(Document),
}

impl Source {
    fn text(&self) -> &str {
        match self {
            Source::Buffer(text) => text,
            Source::File(doc) => &doc.text,
        }
    }
}

struct Change {
    path: PathBuf,
    source: Source,
    updated: String,
    selected: bool,
    changes: Vec<(usize, String, String)>,
}

fn snippet(s: &str) -> String {
    let mut short = s.chars().take(120).collect::<String>().replace('\n', "↵");
    if short.len() < s.len() {
        short.push('…');
    }
    short
}

impl Review {
    fn add(
        &mut self,
        path: PathBuf,
        source: Source,
        regex: &Regex,
        replacement: &str,
        expand: bool,
    ) -> Result<(), String> {
        let text = source.text();
        let mut changes = vec![];
        let mut updated = String::new();
        let mut prev = 0;
        let mut line = 1;
        for caps in regex.captures_iter(text) {
            if self.count + changes.len() >= MAX_MATCHES {
                return Err("More than 2,000 matches. Narrow the search or filter files.".into());
            }
            let m = caps.get(0).unwrap();
            let gap = &text[prev..m.start()];
            line += gap.bytes().filter(|&b| b == b'\n').count();
            updated.push_str(gap);
            let start = updated.len();
            if expand {
                if replacement.matches('$').count().saturating_mul(m.len()) > MAX_BYTES {
                    return Err("Capture expansion is too large.".into());
                }
                caps.expand(replacement, &mut updated);
            } else {
                updated.push_str(replacement);
            }
            if updated.len() > LIMIT as usize {
                return Err(format!("{} would exceed 4 MiB.", path.display()));
            }
            if m.as_str() != &updated[start..] {
                changes.push((line, snippet(m.as_str()), snippet(&updated[start..])));
            }
            prev = m.end();
            line += m.as_str().bytes().filter(|&b| b == b'\n').count();
        }
        if changes.is_empty() {
            return Ok(());
        }
        updated.push_str(&text[prev..]);
        if updated.len() > LIMIT as usize || updated.contains(['\0', '\r']) {
            return Err(format!("Invalid replacement in {}.", path.display()));
        }
        self.size += text.len().max(updated.len());
        if self.size > MAX_BYTES || self.files.len() >= MAX_FILES {
            return Err(
                "Review is limited to 24 files and 8 MiB. Narrow the search or filter files."
                    .into(),
            );
        }
        self.count += changes.len();
        self.files.push(Change {
            path,
            source,
            updated,
            selected: true,
            changes,
        });
        Ok(())
    }

    fn validate(&self, docs: &[Document]) -> Result<(), String> {
        for file in self.files.iter().filter(|f| f.selected) {
            let stale = match docs.iter().find(|d| d.path == file.path) {
                Some(doc) => doc.saving || doc.text != file.source.text(),
                None => matches!(file.source, Source::Buffer(_)),
            };
            if stale {
                return Err(format!(
                    "{} changed, closed or is saving. Preview again.",
                    file.path.display()
                ));
            }
        }
        Ok(())
    }
}

fn scan(
    root: &Path,
    options: &Options,
    query: &str,
    replacement: Option<&str>,
    mut buffers: HashMap<PathBuf, String>,
    cancel: &AtomicBool,
) -> Result<(Rows, Option<Review>), String> {
    let regex = options.pattern(query)?;
    let mut walker = ignore::WalkBuilder::new(root);
    walker.max_filesize(Some(LIMIT));
    if !options.globs.trim().is_empty() {
        let mut filter = OverrideBuilder::new(root);
        for glob in options
            .globs
            .split(',')
            .map(str::trim)
            .filter(|g| !g.is_empty())
        {
            filter.add(glob).map_err(|e| e.to_string())?;
        }
        walker.overrides(filter.build().map_err(|e| e.to_string())?);
    }
    let mut review = replacement.map(|_| Review {
        files: vec![],
        skipped: 0,
        count: 0,
        size: 0,
    });
    let mut rows = vec![];
    for entry in walker.build() {
        if cancel.load(Ordering::Relaxed) {
            return Ok((vec![], None));
        }
        let Ok(entry) = entry else {
            if let Some(r) = &mut review {
                r.skipped += 1;
            }
            continue;
        };
        if !entry.file_type().is_some_and(|f| f.is_file()) {
            continue;
        }
        let Ok(path) = entry.path().strip_prefix(root) else {
            continue;
        };
        if path.components().any(|c| c.as_os_str() == ".git") {
            continue;
        }
        let source = if let Some(text) = buffers.remove(path) {
            Source::Buffer(text)
        } else {
            let Ok(doc) = Document::load(root, path.to_owned()) else {
                if let Some(r) = &mut review {
                    r.skipped += 1;
                }
                continue;
            };
            Source::File(doc)
        };
        let text = source.text();
        let Some(hit) = regex.find(text) else {
            continue;
        };
        let line = 1 + text[..hit.start()].bytes().filter(|&b| b == b'\n').count();
        if rows.len() < 200 {
            let snippet = snippet(text[hit.start()..].split('\n').next().unwrap_or_default());
            rows.push((path.to_owned(), format!("Line {line}   {snippet}")));
        }
        if let (Some(r), Some(replace)) = (&mut review, replacement) {
            r.add(path.to_owned(), source, &regex, replace, options.regex)?;
        } else if rows.len() >= 200 {
            break;
        }
    }
    Ok((rows, review))
}

impl App {
    pub(super) fn search(&mut self, ctx: &Context) {
        self.run_search(ctx, false);
    }

    fn run_search(&mut self, ctx: &Context, preview: bool) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel.clone();
        let query = self.query.clone();
        self.results = Arc::new(vec![]);
        let panel = &mut self.search_panel;
        panel.review = None;
        panel.pending = None;
        panel.error.clear();
        if query.is_empty() {
            panel.error = "Enter text to find.".into();
            return;
        }
        let options = panel.options.clone();
        let replacement = preview.then(|| panel.replacement.clone());
        if replacement.as_ref().is_some_and(|r| r.len() > 4096) {
            panel.error = "Limit the replacement to 4 KiB.".into();
            return;
        }
        let mut size = 0;
        let mut buffers = HashMap::new();
        for doc in self.docs.iter().filter(|d| d.dirty) {
            size += doc.text.len();
            if size > MAX_BYTES {
                panel.error = "Save some edits first. Unsaved files exceed 8 MiB.".into();
                return;
            }
            buffers.insert(doc.path.clone(), doc.text.clone());
        }
        let (tx, rx) = mpsc::channel();
        panel.pending = Some(rx);
        self.status = "Searching…".into();
        self.job(ctx, move || {
            let result = scan(
                &root,
                &options,
                &query,
                replacement.as_deref(),
                buffers,
                &cancel,
            );
            if cancel.load(Ordering::Relaxed) {
                return Ok(Event::Results(String::new(), vec![]));
            }
            match result {
                Ok((rows, review)) => {
                    let _ = tx.send(Ok(review));
                    Ok(Event::Results(query, rows))
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                    Ok(Event::Results(query, vec![]))
                }
            }
        });
    }

    fn apply_review(&mut self, ctx: &Context, review: Review) -> Result<(), String> {
        review.validate(&self.docs)?;
        let mut first = None;
        let mut n = 0;
        for change in review.files.into_iter().filter(|f| f.selected) {
            let i = if let Some(i) = self.docs.iter().position(|d| d.path == change.path) {
                i
            } else if let Source::File(doc) = change.source {
                self.docs.push(doc);
                self.docs.len() - 1
            } else {
                unreachable!("validated before editing")
            };
            self.editing
                .replace_buffer(ctx, &mut self.docs[i], change.updated)?;
            first.get_or_insert((i, change.changes[0].0));
            n += 1;
        }
        if let Some((i, line)) = first {
            self.editing.go_to(self.docs[i].path.clone(), line);
            self.active = Some(i);
            self.expanded_terminal = None;
            self.find = None;
            self.status = format!("{n} edited files. Review and save each tab.");
        }
        Ok(())
    }

    pub(super) fn search_tools(&mut self, ui: &mut Ui) {
        let ctx = &ui.ctx().clone();
        let panel = &mut self.search_panel;
        let before = panel.options.clone();
        let field = ui.add(
            TextEdit::singleline(&mut self.query)
                .hint_text("Find text in files…")
                .margin(8),
        );
        if self.focus_search && self.find.is_none() {
            field.request_focus();
            self.focus_search = false;
        }
        let mut run = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let mut changed = field.changed();
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut panel.options.case, "Aa")
                .on_hover_text("Match case");
            ui.toggle_value(&mut panel.options.word, "Word")
                .on_hover_text("Whole words");
            ui.toggle_value(&mut panel.options.regex, ".*")
                .on_hover_text("Regular expression");
            ui.toggle_value(&mut panel.filter, "Filter");
            ui.toggle_value(&mut panel.replacing, "Replace");
        });
        if panel.filter {
            ui.add(TextEdit::singleline(&mut panel.options.globs).hint_text("*.rs, !tests/**"))
                .on_hover_text("Comma-separated path globs. Prefix exclusions with !");
        } else {
            panel.options.globs.clear();
        }
        changed |= before != panel.options;
        let mut preview = false;
        if panel.replacing {
            changed |= ui
                .add(TextEdit::singleline(&mut panel.replacement).hint_text(
                    if panel.options.regex {
                        "Replace with, e.g. $1"
                    } else {
                        "Replace with"
                    },
                ))
                .changed();
        }
        ui.horizontal_wrapped(|ui| {
            run |= button(ui, "Find", false).clicked();
            if panel.replacing {
                preview = button(ui, "Preview", false).clicked();
            }
            if panel.pending.is_some() {
                ui.spinner();
                if ui.small_button("Stop").clicked() {
                    changed = true;
                    self.status = "Search stopped.".into();
                }
            }
        });
        if changed {
            self.cancel.store(true, Ordering::Relaxed);
            panel.pending = None;
            panel.review = None;
            panel.error.clear();
            self.results = Arc::new(vec![]);
        }
        if let Some(rx) = &panel.pending {
            match rx.try_recv() {
                Ok(out) => {
                    panel.pending = None;
                    match out {
                        Ok(Some(review)) if review.files.is_empty() => {
                            panel.error = "No matching changes.".into()
                        }
                        Ok(review) => panel.review = review,
                        Err(msg) => panel.error = msg,
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    panel.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if !panel.error.is_empty() {
            ui.colored_label(accent_color(), &panel.error);
        }
        let mut apply = false;
        let mut cancel = false;
        if let Some(review) = &mut panel.review {
            Window::new("Review replacements")
                .id(Id::new("replacement-review"))
                .default_width(640.)
                .show(ctx, |ui| {
                    ui.strong(format!(
                        "{} changes in {} files",
                        review.count,
                        review.files.len()
                    ));
                    ui.label(
                        "Selected files open as unsaved edits. Review each tab before saving.",
                    );
                    if review.skipped > 0 {
                        ui.weak(format!(
                            "Skipped {} unreadable or unsupported files.",
                            review.skipped
                        ));
                    }
                    ScrollArea::vertical().max_height(350.).show(ui, |ui| {
                        for change in &mut review.files {
                            ui.checkbox(
                                &mut change.selected,
                                format!("{}   ({})", change.path.display(), change.changes.len()),
                            );
                            if change.selected {
                                for (line, before, after) in &change.changes {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.weak(format!("{line}"));
                                        ui.colored_label(accent_color(), format!("− {before}"));
                                        ui.colored_label(success_color(), format!("+ {after}"));
                                    });
                                }
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        apply = ui
                            .add_enabled(
                                review.files.iter().any(|f| f.selected),
                                Button::new("Apply to unsaved tabs"),
                            )
                            .clicked();
                        cancel = ui.button("Cancel").clicked();
                    });
                });
        }
        if cancel {
            panel.review = None;
        }
        if apply {
            let review = panel.review.take().unwrap();
            if let Err(msg) = self.apply_review(ctx, review) {
                self.search_panel.error = msg;
            }
        }
        if preview {
            self.run_search(ctx, true);
        } else if run {
            self.search(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn preview_filters_files_and_applies_only_to_unsaved_tabs() {
        let root = std::env::temp_dir().join(format!("rafu-review-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("main.rs");
        fs::write(&path, "// hi\r\nlet value2 = value3;\r\n").unwrap();
        fs::write(root.join("readme.md"), "value2").unwrap();
        let options = Options {
            regex: true,
            globs: "*.rs".into(),
            ..Default::default()
        };
        let (rows, review) = scan(
            &root,
            &options,
            r"value(\d)",
            Some("id_$1"),
            HashMap::new(),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].1.starts_with("Line 2 "));
        let review = review.unwrap();
        assert_eq!(review.count, 2);
        let mut app = App::default();
        app.apply_review(&Context::default(), review).unwrap();
        assert_eq!(app.docs.len(), 1);
        assert!(app.docs[0].dirty);
        assert_eq!(app.docs[0].encoded(), "// hi\r\nlet id_2 = id_3;\r\n");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "// hi\r\nlet value2 = value3;\r\n"
        );
        fs::remove_file(path).unwrap();
        fs::remove_file(root.join("readme.md")).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn changed_buffers_abort_before_any_replacements() {
        let mut review = Review {
            files: vec![],
            skipped: 0,
            count: 0,
            size: 0,
        };
        let regex = Options {
            word: true,
            ..Default::default()
        }
        .pattern("name")
        .unwrap();
        let mut app = App::default();
        for name in ["a.txt", "b.txt"] {
            let text = "Name username name";
            let mut doc = Document::new(name.into(), text.into()).unwrap();
            doc.dirty = true;
            app.docs.push(doc);
            review
                .add(
                    name.into(),
                    Source::Buffer(text.into()),
                    &regex,
                    "$1",
                    false,
                )
                .unwrap();
        }
        assert_eq!(review.files[0].updated, "$1 username $1");
        app.docs[1].text.push('!');
        assert!(app.apply_review(&Context::default(), review).is_err());
        assert_eq!(app.docs[0].text, "Name username name");
    }

    #[test]
    fn rejects_unbounded_review_and_bad_regex() {
        assert!(
            Options {
                regex: true,
                ..Default::default()
            }
            .pattern("[")
            .is_err()
        );
        let mut review = Review {
            files: vec![],
            skipped: 0,
            count: 0,
            size: 0,
        };
        let regex = Regex::new("a").unwrap();
        assert!(
            review
                .add(
                    "a.txt".into(),
                    Source::Buffer("a".repeat(MAX_MATCHES + 1)),
                    &regex,
                    "b",
                    false
                )
                .is_err()
        );
        assert!(review.files.is_empty());
    }
}
