//! Workspace find and reviewed replacement. The scanner never writes to disk.
//! Approved edits use normal editor buffers, encoding and save conflict checks.
use super::{
    App,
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
    include_links: bool,
    pending: Option<mpsc::Receiver<Result<Outcome, String>>>,
    review: Option<Review>,
    linked: Vec<(PathBuf, Rows)>,
    snapshot: Option<Snapshot>,
    error: String,
}

enum Outcome {
    Found(Rows, Option<Review>, Vec<(PathBuf, Rows)>),
    Verified(Review),
}

// Keep a separate channel for each search, including repeated searches with
// identical text. Dropping the receiver also discards any late worker result.
struct Snapshot {
    revisions: Vec<(PathBuf, u64)>,
    roots: Vec<PathBuf>,
    watches: Vec<Watch>,
}

impl Snapshot {
    fn new(root: &Path, roots: Vec<PathBuf>, docs: &[Document]) -> Result<Self, String> {
        let watches = std::iter::once(root)
            .chain(roots.iter().map(PathBuf::as_path))
            .map(Watch::new)
            .collect::<Result<_, _>>()?;
        Ok(Self {
            revisions: Self::revisions(docs)
                .map(|(p, r)| (p.to_owned(), r))
                .collect(),
            roots,
            watches,
        })
    }

    fn revisions(docs: &[Document]) -> impl Iterator<Item = (&Path, u64)> {
        docs.iter()
            .filter(|d| d.dirty || d.saving || d.revision != 0)
            .map(|d| (d.path.as_path(), d.revision))
    }

    fn stale(&self, docs: &[Document], links: &[PathBuf]) -> bool {
        self.roots != links
            || docs.iter().any(|d| d.saving)
            || Self::revisions(docs).ne(self.revisions.iter().map(|(p, r)| (p.as_path(), *r)))
            || self.watches.iter().any(Watch::changed)
    }
}

#[cfg(windows)]
struct Watch(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Watch {
    fn new(root: &Path) -> Result<Self, String> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            Storage::FileSystem::{
                FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
                FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
                FindFirstChangeNotificationW,
            },
        };
        let path: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
        // Arm *before* the scan. Even an edit to a file with no previous
        // matches can change the count. The first signal expires the query.
        let handle = unsafe {
            FindFirstChangeNotificationW(
                path.as_ptr(),
                1,
                FILE_NOTIFY_CHANGE_DIR_NAME
                    | FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_LAST_WRITE
                    | FILE_NOTIFY_CHANGE_SIZE,
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            Err(format!(
                "Cannot watch the workspace for changes. {}",
                std::io::Error::last_os_error()
            ))
        } else {
            Ok(Self(handle))
        }
    }

    fn changed(&self) -> bool {
        use windows_sys::Win32::{
            Foundation::WAIT_TIMEOUT, System::Threading::WaitForSingleObject,
        };
        // Non-blocking. A failed handle check also expires the results.
        unsafe { WaitForSingleObject(self.0, 0) != WAIT_TIMEOUT }
    }
}

#[cfg(windows)]
impl Drop for Watch {
    fn drop(&mut self) {
        // Only this instance owns the notification handle.
        unsafe {
            windows_sys::Win32::Storage::FileSystem::FindCloseChangeNotification(self.0);
        }
    }
}

// Non-Windows development builds use metadata checks on matched paths.
#[cfg(not(windows))]
struct Watch {
    root: PathBuf,
    paths: Vec<(PathBuf, Option<(std::time::SystemTime, u64)>)>,
    next: std::cell::Cell<std::time::Instant>,
}

#[cfg(not(windows))]
impl Watch {
    fn new(root: &Path) -> Result<Self, String> {
        Ok(Self {
            root: root.to_owned(),
            paths: vec![(PathBuf::new(), Self::stamp(root))],
            next: std::cell::Cell::new(std::time::Instant::now()),
        })
    }

    fn stamp(path: &Path) -> Option<(std::time::SystemTime, u64)> {
        let meta = path.symlink_metadata().ok()?;
        Some((meta.modified().ok()?, meta.len()))
    }

    fn track(&mut self, rows: &Rows) {
        self.paths.extend(
            rows.iter()
                .map(|(p, _)| (p.clone(), Self::stamp(&self.root.join(p)))),
        );
    }

    fn changed(&self) -> bool {
        let now = std::time::Instant::now();
        if now < self.next.get() {
            return false;
        }
        self.next.set(now + std::time::Duration::from_millis(500));
        self.paths
            .iter()
            .any(|(p, old)| Self::stamp(&self.root.join(p)) != *old)
    }
}

struct Review {
    files: Vec<Change>,
    skipped: usize,
    count: usize,
    size: usize,
}

enum Source {
    Buffer(String, Document),
    File(Document),
}

impl Source {
    fn disk(&self) -> &Document {
        match self {
            Source::Buffer(_, doc) | Source::File(doc) => doc,
        }
    }

    fn same_disk(&self, current: &Document) -> bool {
        let disk = self.disk();
        disk.encoding == current.encoding && disk.baseline() == current.baseline()
    }

    fn text(&self) -> &str {
        match self {
            Source::Buffer(text, _) => text,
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

    fn verify_disk(&self, root: &Path) -> Result<(), String> {
        for file in self.files.iter().filter(|f| f.selected) {
            if !Document::load(root, file.path.clone())
                .is_ok_and(|disk| file.source.same_disk(&disk))
            {
                return Err(format!(
                    "{} changed on disk or is unavailable. Preview again.",
                    file.path.display()
                ));
            }
        }
        Ok(())
    }

    fn validate(&self, docs: &[Document]) -> Result<(), String> {
        for file in self.files.iter().filter(|f| f.selected) {
            let stale = match docs.iter().find(|d| d.path == file.path) {
                Some(doc) => {
                    doc.saving || doc.text != file.source.text() || !file.source.same_disk(doc)
                }
                None => matches!(file.source, Source::Buffer(..)),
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
        let Ok(doc) = Document::load(root, path.to_owned()) else {
            if let Some(r) = &mut review {
                r.skipped += 1;
            }
            continue;
        };
        let source = if let Some(text) = buffers.remove(path) {
            Source::Buffer(text, doc)
        } else {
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

    pub(super) fn invalidate_search(&mut self, reason: &str) {
        let panel = &mut self.search_panel;
        if panel.snapshot.is_none()
            && panel.review.is_none()
            && panel.pending.is_none()
            && self.results.is_empty()
        {
            return;
        }
        self.cancel.store(true, Ordering::Relaxed);
        panel.pending = None;
        panel.snapshot = None;
        panel.review = None;
        panel.linked.clear();
        panel.error = reason.into();
        self.results = Arc::new(vec![]);
        if self.status.starts_with("Searching")
            || self.status.contains(" files found")
            || self.status.starts_with("Checking replacements")
        {
            self.status = reason.into();
        }
    }

    pub(super) fn check_search(&mut self, ctx: &Context) {
        let panel = &mut self.search_panel;
        let Some(snapshot) = panel.snapshot.as_mut() else {
            return;
        };
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        let links = if panel.include_links {
            self.folders.links()
        } else {
            &[]
        };
        if snapshot.stale(&self.docs, links) {
            self.invalidate_search("Files or tabs changed. Run Find or Preview again.");
            return;
        }
        let Some(rx) = &panel.pending else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("Search interrupted. Run Find again.".into())
            }
        };
        panel.pending = None;
        match result {
            Ok(Outcome::Found(rows, review, linked)) => {
                #[cfg(not(windows))]
                {
                    snapshot.watches[0].track(&rows);
                    for (watch, (_, hits)) in snapshot.watches.iter_mut().skip(1).zip(&linked) {
                        watch.track(hits);
                    }
                }
                let total = rows.len() + linked.iter().map(|(_, rows)| rows.len()).sum::<usize>();
                self.status = format!("{total} files found (max 200)");
                self.results = Arc::new(rows);
                panel.linked = linked;
                match review {
                    Some(review) if review.files.is_empty() => {
                        panel.error = "No matching changes.".into()
                    }
                    review => panel.review = review,
                }
            }
            Ok(Outcome::Verified(review)) => {
                if let Err(msg) = self.apply_review(ctx, review) {
                    self.invalidate_search(&msg);
                }
            }
            Err(msg) => self.invalidate_search(&msg),
        }
    }

    fn search_job(
        &mut self,
        ctx: &Context,
        job: impl FnOnce() -> Result<Outcome, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.search_panel.pending = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    fn run_search(&mut self, ctx: &Context, preview: bool) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.invalidate_search("");
        self.cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel.clone();
        let query = self.query.clone();
        let panel = &mut self.search_panel;
        panel.error.clear();
        if query.is_empty() {
            panel.error = "Enter text to find.".into();
            return;
        }
        if self.docs.iter().any(|d| d.saving) {
            panel.error = "Wait for the save to finish.".into();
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
        let roots = if panel.include_links {
            if preview {
                panel.error = "Turn off linked folders to replace in this workspace.".into();
                return;
            }
            match self.folders.search_roots() {
                Ok(roots) => roots,
                Err(msg) => {
                    panel.error = msg;
                    return;
                }
            }
        } else {
            vec![]
        };
        match Snapshot::new(&root, roots.clone(), &self.docs) {
            Ok(snapshot) => panel.snapshot = Some(snapshot),
            Err(msg) => {
                panel.error = msg;
                return;
            }
        }
        self.status = "Searching…".into();
        self.search_job(ctx, move || {
            let (rows, review) = scan(
                &root,
                &options,
                &query,
                replacement.as_deref(),
                buffers,
                &cancel,
            )?;
            let mut remaining = 200 - rows.len();
            let mut linked = vec![];
            for folder in roots {
                if remaining == 0 || cancel.load(Ordering::Relaxed) {
                    break;
                }
                let (mut hits, _) = scan(&folder, &options, &query, None, HashMap::new(), &cancel)?;
                hits.truncate(remaining);
                remaining -= hits.len();
                linked.push((folder, hits));
            }
            Ok(Outcome::Found(rows, review, linked))
        });
    }

    fn verify_review(&mut self, ctx: &Context, review: Review) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.status = "Checking replacements…".into();
        self.search_job(ctx, move || {
            review.verify_disk(&root)?;
            Ok(Outcome::Verified(review))
        });
    }

    fn apply_review(&mut self, ctx: &Context, review: Review) -> Result<(), String> {
        review.validate(&self.docs)?;
        self.invalidate_search("Replacements applied. Run Find again.");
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
        ctx.accesskit_node_builder(field.id, |node| node.set_label("Find text in files"));
        if self.focus_search && self.find.is_none() {
            field.request_focus();
            self.focus_search = false;
        }
        let mut run = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let mut changed = field.changed();
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut panel.options.case, "Aa")
                .named("Match case")
                .on_hover_text("Match case");
            ui.toggle_value(&mut panel.options.word, "Word")
                .named("Whole words")
                .on_hover_text("Whole words");
            ui.toggle_value(&mut panel.options.regex, ".*")
                .named("Regular expression")
                .on_hover_text("Regular expression");
            ui.toggle_value(&mut panel.filter, "Filter");
            changed |= ui.toggle_value(&mut panel.replacing, "Replace").changed();
            if !self.folders.links().is_empty() {
                changed |= ui
                    .checkbox(&mut panel.include_links, "Include linked folders")
                    .changed();
            } else {
                panel.include_links = false;
            }
        });
        if panel.filter {
            ui.add(TextEdit::singleline(&mut panel.options.globs).hint_text("*.rs, !tests/**"))
                .named("Search file filters")
                .on_hover_text("Comma-separated path globs. Prefix exclusions with !");
        } else {
            panel.options.globs.clear();
        }
        changed |= before != panel.options;
        if panel.include_links {
            ui.weak(
                "Linked folders use saved files. Turn this off to replace in the current folder.",
            );
        }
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
                .named("Replace in files")
                .changed();
        }
        ui.horizontal_wrapped(|ui| {
            run |= button(ui, "Find", false).clicked();
            if panel.replacing {
                preview = ui
                    .add_enabled(!panel.include_links, Button::new("Preview"))
                    .clicked();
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
            self.invalidate_search("");
            self.search_panel.error.clear();
        }
        let panel = &mut self.search_panel;
        if panel.linked.iter().any(|(_, hits)| !hits.is_empty()) {
            let mut selected = None;
            ui.collapsing("Linked results · open in new window", |ui| {
                ScrollArea::vertical()
                    .id_salt("linked-results")
                    .max_height(165.)
                    .show(ui, |ui| {
                        for (root, hits) in &panel.linked {
                            if hits.is_empty() {
                                continue;
                            }
                            ui.strong(root.display().to_string());
                            for (path, detail) in hits {
                                if ui
                                    .add(
                                        Button::new(format!("{} · {}", path.display(), detail))
                                            .truncate()
                                            .frame(false),
                                    )
                                    .on_hover_text(detail)
                                    .clicked()
                                {
                                    selected = Some((root.clone(), path.clone()));
                                }
                            }
                        }
                    })
                    .name_scrollbars(ui, "Search results");
            });
            if let Some((root, path)) = selected {
                self.open_saved_window(&root, &path);
                return;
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
                    ScrollArea::vertical()
                        .max_height(350.)
                        .show(ui, |ui| {
                            for change in &mut review.files {
                                crate::view::checkbox(
                                    ui,
                                    &mut change.selected,
                                    format!(
                                        "{}   ({})",
                                        change.path.display(),
                                        change.changes.len()
                                    ),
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
                        })
                        .name_scrollbars(ui, "Replacement preview");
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
            self.verify_review(ctx, review);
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
    struct Fixture(PathBuf);
    impl Fixture {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("rafu Ω {name} {}", std::process::id()));
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("first.md"), b"# Alpha\r\n").unwrap();
            fs::write(
                dir.join("second.txt"),
                "\u{feff}Alpha Ω\r\n"
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<_>>(),
            )
            .unwrap();
            Self(dir.canonicalize().unwrap())
        }
        fn app(&self) -> App {
            let mut app = App {
                root: Some(self.0.clone()),
                query: "Alpha".into(),
                ..Default::default()
            };
            app.search_panel.replacement = "Bravo".into();
            app
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    // Wait for just the worker, then exercise the real UI result handler.
    fn finish(ctx: &Context, app: &mut App) {
        let rx = app.search_panel.pending.take().unwrap();
        let result = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        let (tx, rx) = mpsc::channel();
        tx.send(result).unwrap();
        app.search_panel.pending = Some(rx);
        app.check_search(ctx);
    }

    #[test]
    fn alpha_to_bravo_clears_rows_count_and_preview_and_preserves_utf16_crlf() {
        let folder = Fixture::new("replace");
        let mut app = folder.app();
        let ctx = Context::default();
        app.run_search(&ctx, true);
        finish(&ctx, &mut app);
        assert_eq!(app.results.len(), 2, "{}", app.search_panel.error);
        let review = app.search_panel.review.take().unwrap();
        assert_eq!(review.count, 2);
        app.verify_review(&ctx, review);
        finish(&ctx, &mut app);
        assert_eq!(app.docs.len(), 2, "{}", app.search_panel.error);
        assert!(app.results.is_empty() && app.search_panel.review.is_none());
        assert!(!app.status.contains("files found"));
        for doc in &app.docs {
            assert!(doc.dirty && doc.text.contains("Bravo"));
            assert!(
                Document::load(&folder.0, doc.path.clone())
                    .unwrap()
                    .text
                    .contains("Alpha")
            );
        }
        app.query = "Bravo".into();
        app.search(&ctx);
        finish(&ctx, &mut app);
        assert_eq!(app.results.len(), 2);
        for i in 0..2 {
            app.active = Some(i);
            app.save(&ctx);
            app.check_search(&ctx);
            assert!(app.results.is_empty());
            let event = app
                .tasks
                .pop()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
            let (tx, rx) = mpsc::channel();
            tx.send(event).unwrap();
            app.tasks.push(rx);
            app.process(&ctx);
            assert!(!app.docs[i].dirty, "{}", app.status);
        }
        assert_eq!(fs::read(folder.0.join("first.md")).unwrap(), b"# Bravo\r\n");
        assert_eq!(
            fs::read(folder.0.join("second.txt")).unwrap(),
            "\u{feff}Bravo Ω\r\n"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()
        );
        app.query = "Alpha".into();
        app.search(&ctx);
        finish(&ctx, &mut app);
        assert!(app.results.is_empty());
    }

    #[test]
    fn external_change_aborts_whole_review_even_before_any_watcher_signal() {
        let folder = Fixture::new("external");
        let mut app = folder.app();
        let ctx = Context::default();
        app.run_search(&ctx, true);
        finish(&ctx, &mut app);
        let review = app.search_panel.review.take().unwrap();
        fs::write(folder.0.join("first.md"), "# Omega\r\n").unwrap();
        assert!(review.verify_disk(&folder.0).is_err());
        app.verify_review(&ctx, review);
        finish(&ctx, &mut app);
        assert!(app.results.is_empty() && app.docs.is_empty());
        assert!(app.search_panel.pending.is_none() && app.search_panel.snapshot.is_none());
        assert!(
            Document::load(&folder.0, "second.txt".into())
                .unwrap()
                .text
                .contains("Alpha")
        );
    }

    #[test]
    fn late_same_query_and_superseded_dirty_snapshots_cannot_restore_rows() {
        let folder = Fixture::new("cancel");
        let mut app = folder.app();
        let ctx = Context::default();
        app.docs
            .push(Document::load(&folder.0, "first.md".into()).unwrap());
        app.editing
            .replace_buffer(&ctx, &mut app.docs[0], "Alpha more".into())
            .unwrap();
        app.run_search(&ctx, true);
        let (old, rx) = mpsc::channel();
        app.search_panel.pending = Some(rx);
        app.run_search(&ctx, true);
        assert!(old.send(Ok(Outcome::Found(vec![], None, vec![]))).is_err());
        finish(&ctx, &mut app);
        assert_eq!(app.results.len(), 2);
        app.editing
            .replace_buffer(&ctx, &mut app.docs[0], "Alpha once more".into())
            .unwrap();
        app.check_search(&ctx);
        assert!(app.results.is_empty() && app.search_panel.review.is_none());
        app.search(&ctx);
        app.docs.clear();
        finish(&ctx, &mut app);
        assert!(app.results.is_empty());
    }

    #[test]
    fn linked_find_keeps_identical_filenames_separate_and_never_offers_linked_writes() {
        let primary = Fixture::new("primary");
        let linked = Fixture::new("linked");
        let mut app = primary.app();
        app.folders = crate::folders::Folders::with_link(linked.0.clone());
        app.search_panel.include_links = true;
        let ctx = Context::default();
        app.search(&ctx);
        finish(&ctx, &mut app);
        assert_eq!(app.results.len(), 2);
        assert_eq!(app.search_panel.linked.len(), 1);
        assert_eq!(app.search_panel.linked[0].0, linked.0);
        assert_eq!(app.search_panel.linked[0].1.len(), 2);
        app.run_search(&ctx, true);
        assert!(app.search_panel.pending.is_none());
        assert!(app.search_panel.review.is_none());
        assert!(app.search_panel.error.contains("linked folders"));
        assert!(app.docs.is_empty());
    }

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
                    Source::Buffer(
                        text.into(),
                        Document::new(name.into(), text.into()).unwrap(),
                    ),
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
                    Source::Buffer(
                        "a".repeat(MAX_MATCHES + 1),
                        Document::new("a.txt".into(), String::new()).unwrap()
                    ),
                    &regex,
                    "b",
                    false
                )
                .is_err()
        );
        assert!(review.files.is_empty());
    }
}
