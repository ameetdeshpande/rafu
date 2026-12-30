//! Offline session metadata. No file bodies, queries, credentials, commands
//! or running services are part of a saved session. A restore reopens files
//! from disk through the same validation path as an explicit Open.
use crate::{App, Document, Mode, Rows, view, workspace};
use eframe::egui::{self, Context, Id, Ui, ViewportBuilder};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    path::{Component, Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

const MAX_TABS: usize = 8;
const MAX_FOLDERS: usize = 40;
const MAX_RECENT: usize = 20;
const MAX_PINNED: usize = 12;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Layout {
    tabs: Vec<PathBuf>,
    active: Option<PathBuf>,
    terminal: Option<(String, usize)>,
    expanded: Vec<PathBuf>,
    side_hidden: bool,
    side_width: f32,
    mode: String,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            tabs: vec![],
            active: None,
            terminal: None,
            expanded: vec![],
            side_hidden: false,
            side_width: 250.,
            mode: String::new(),
        }
    }
}

fn local_root(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return false;
        }
    }
    path.is_absolute() && path.to_str().is_some_and(|s| s.len() <= 32768)
}

fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .to_str()
            .is_some_and(|s| s.len() <= 4096 && !s.contains(':'))
        && path
            .components()
            .all(|p| matches!(p, Component::Normal(s) if !s.eq_ignore_ascii_case(".git")))
}

struct Restored {
    docs: Vec<Document>,
    folders: Vec<(PathBuf, Rows)>,
    active: Option<PathBuf>,
    terminal: Option<(String, usize)>,
}

impl Layout {
    fn restore(self, root: &Path) -> Restored {
        let mut docs = Vec::<Document>::new();
        for path in self.tabs.into_iter().take(MAX_TABS) {
            if safe_relative(&path)
                && !docs.iter().any(|d| d.path == path)
                && let Ok(doc) = Document::load(root, path)
            {
                docs.push(doc);
            }
        }
        let mut folders = vec![];
        for dir in self.expanded.into_iter().take(MAX_FOLDERS) {
            if safe_relative(&dir)
                && let Ok(rows) = workspace::files(root, &dir)
            {
                folders.push((dir, rows));
            }
        }
        Restored {
            docs,
            folders,
            active: self.active,
            terminal: self.terminal,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Geometry {
    size: Option<[f32; 2]>,
    maximized: bool,
}

#[derive(Clone)]
struct Recent {
    root: PathBuf,
    pinned: bool,
    layout: Layout,
}

enum Change {
    Open(PathBuf),
    Save(PathBuf, Layout),
    Pin(PathBuf, bool),
    Forget(PathBuf),
    Clear,
    Resume(bool),
    Window(Geometry),
    Refresh,
}

fn setup(db: &Connection) -> rusqlite::Result<()> {
    db.busy_timeout(Duration::from_secs(1))?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS workspaces(
            root TEXT PRIMARY KEY, touched INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0,
            layout TEXT NOT NULL DEFAULT '{}');
         CREATE TABLE IF NOT EXISTS settings(name TEXT PRIMARY KEY, value TEXT NOT NULL);",
    )
}

fn read_recent(db: &Connection) -> rusqlite::Result<Vec<Recent>> {
    let mut statement = db.prepare(
        "SELECT root, pinned, CASE WHEN length(layout) < 262144 THEN layout ELSE '{}' END
         FROM workspaces WHERE length(root) <= 32768 ORDER BY touched DESC LIMIT ?1",
    )?;
    let rows = statement.query_map([MAX_RECENT + MAX_PINNED], |row| {
        let layout = row.get::<_, String>(2)?;
        Ok(Recent {
            root: PathBuf::from(row.get::<_, String>(0)?),
            pinned: row.get(1)?,
            layout: serde_json::from_str(&layout).unwrap_or_default(),
        })
    })?;
    Ok(rows
        .filter_map(Result::ok)
        .filter(|item| local_root(&item.root))
        .collect())
}

fn setting(db: &Connection, name: &str) -> rusqlite::Result<Option<String>> {
    db.query_row(
        "SELECT value FROM settings WHERE name=?1 AND length(value)<1024",
        [name],
        |row| row.get(0),
    )
    .optional()
}

fn save_change(db: &mut Connection, change: Change) -> rusqlite::Result<()> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    match change {
        Change::Open(root) => {
            tx.execute(
                "INSERT INTO workspaces(root,touched)
                VALUES (?1, (SELECT COALESCE(MAX(touched),0)+1 FROM workspaces))
                ON CONFLICT(root) DO UPDATE SET touched=excluded.touched",
                [root.to_str()],
            )?;
        }
        Change::Save(root, layout) => {
            if let Ok(text) = serde_json::to_string(&layout) {
                tx.execute(
                    "UPDATE workspaces SET layout=?1 WHERE root=?2",
                    params![text, root.to_str()],
                )?;
            }
        }
        Change::Pin(root, pinned) => {
            tx.execute(
                "UPDATE workspaces SET pinned=?1 WHERE root=?2 AND
                 (?1=0 OR (SELECT COUNT(*) FROM workspaces WHERE pinned=1) < ?3)",
                params![pinned, root.to_str(), MAX_PINNED],
            )?;
        }
        Change::Forget(root) => {
            tx.execute("DELETE FROM workspaces WHERE root=?1", [root.to_str()])?;
        }
        Change::Clear => {
            tx.execute("DELETE FROM workspaces WHERE pinned=0", [])?;
        }
        Change::Resume(on) => {
            tx.execute(
                "INSERT OR REPLACE INTO settings VALUES ('resume', ?1)",
                [on.to_string()],
            )?;
        }
        Change::Window(window) => {
            if let Ok(text) = serde_json::to_string(&window) {
                tx.execute(
                    "INSERT OR REPLACE INTO settings VALUES ('window', ?1)",
                    [text],
                )?;
            }
        }
        Change::Refresh => {}
    }
    tx.execute(
        "DELETE FROM workspaces WHERE pinned=0 AND root NOT IN
        (SELECT root FROM workspaces WHERE pinned=0 ORDER BY touched DESC LIMIT ?1)",
        [MAX_RECENT],
    )?;
    tx.commit()
}

enum Update {
    Recent(Vec<Recent>),
    Failed,
}

// A single writer preserves the final tab order when several changes arrive
// during shutdown. SQLite coordinates separate Rafu windows.
struct Writer {
    tx: Option<mpsc::Sender<(Change, Context)>>,
    rx: mpsc::Receiver<Update>,
    join: Option<thread::JoinHandle<()>>,
}
impl Drop for Writer {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(worker) = self.join.take() {
            let _ = worker.join();
        }
    }
}

impl Writer {
    fn new(mut db: Connection) -> Self {
        let (tx, changes) = mpsc::channel::<(Change, Context)>();
        let (updates, rx) = mpsc::channel();
        let join = thread::spawn(move || {
            for (change, ctx) in changes {
                let refresh = !matches!(
                    change,
                    Change::Save(..) | Change::Window(_) | Change::Resume(_)
                );
                let result = if matches!(change, Change::Refresh) {
                    Ok(())
                } else {
                    save_change(&mut db, change)
                };
                let update = if result.is_err() {
                    Update::Failed
                } else if refresh {
                    read_recent(&db)
                        .map(Update::Recent)
                        .unwrap_or(Update::Failed)
                } else {
                    continue;
                };
                if updates.send(update).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            tx: Some(tx),
            rx,
            join: Some(join),
        }
    }
}

#[derive(Default)]
pub(super) struct Session {
    writer: Option<Writer>,
    recent: Vec<Recent>,
    resume: bool,
    window: Geometry,
    layout: Layout,
    restore: Option<mpsc::Receiver<Restored>>,
    last_check: Option<Instant>,
    error: bool,
}

impl Session {
    pub(super) fn load() -> Self {
        let open = || -> Option<Self> {
            let dir = PathBuf::from(std::env::var_os(if cfg!(windows) {
                "LOCALAPPDATA"
            } else {
                "HOME"
            })?)
            .join("Rafu");
            if !local_root(&dir) {
                return None;
            }
            std::fs::create_dir_all(&dir).ok()?;
            let db = Connection::open(dir.join("sessions.sqlite")).ok()?;
            Self::from_db(db).ok()
        };
        open().unwrap_or_else(|| Self {
            error: true,
            ..Default::default()
        })
    }

    fn from_db(db: Connection) -> rusqlite::Result<Self> {
        setup(&db)?;
        Ok(Self {
            recent: read_recent(&db)?,
            resume: setting(&db, "resume")?.as_deref() == Some("true"),
            window: setting(&db, "window")?
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default(),
            writer: Some(Writer::new(db)),
            ..Default::default()
        })
    }

    pub(super) fn startup_root(&self) -> Option<PathBuf> {
        if !self.resume {
            return None;
        }
        self.recent
            .first()
            .filter(|item| crate::folders::local_path(&item.root) && item.root.is_dir())
            .map(|item| item.root.clone())
    }

    pub(super) fn viewport(&self, mut builder: ViewportBuilder) -> ViewportBuilder {
        if let Some([w, h]) = self.window.size
            && w.is_finite()
            && h.is_finite()
        {
            builder = builder.with_inner_size([w.clamp(860., 3840.), h.clamp(560., 2160.)]);
        }
        builder.with_maximized(self.window.maximized)
    }

    pub(super) fn side_width(&self) -> f32 {
        self.layout.side_width.clamp(232., 420.)
    }

    fn send(&self, change: Change, ctx: &Context) {
        if let Some(tx) = self.writer.as_ref().and_then(|writer| writer.tx.as_ref()) {
            let _ = tx.send((change, ctx.clone()));
        }
    }
}

impl App {
    pub(super) fn restore_session(&mut self, ctx: &Context) {
        let Some(root) = self.root.clone().filter(|p| local_root(p)) else {
            return;
        };
        if self.session.writer.is_none() {
            return;
        }
        self.session.send(Change::Open(root.clone()), ctx);
        let Some(item) = self.session.recent.iter().find(|item| item.root == root) else {
            return;
        };
        let layout = item.layout.clone();
        self.side_hidden = layout.side_hidden;
        self.mode = match layout.mode.as_str() {
            "search" => Mode::Search,
            "changes" => Mode::Changes,
            _ => Mode::Files,
        };
        self.session.layout = layout.clone();
        if layout.terminal.is_none() && layout.tabs.is_empty() && layout.expanded.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.session.restore = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(layout.restore(&root));
            ctx.request_repaint();
        });
    }

    fn current_layout(&self, ctx: &Context) -> Layout {
        let active = self
            .active
            .and_then(|i| self.docs.get(i))
            .map(|doc| doc.path.clone());
        let mut tabs: Vec<_> = self
            .docs
            .iter()
            .filter(|d| safe_relative(&d.path))
            .take(MAX_TABS)
            .map(|d| d.path.clone())
            .collect();
        if let Some(path) = &active
            && safe_relative(path)
            && !tabs.contains(path)
        {
            if tabs.len() >= MAX_TABS {
                tabs.pop();
            }
            tabs.push(path.clone());
        }
        let mut expanded: Vec<_> = self
            .expanded
            .iter()
            .filter(|dir| safe_relative(dir))
            .cloned()
            .collect();
        expanded.sort();
        expanded.truncate(MAX_FOLDERS);
        Layout {
            tabs,
            active,
            terminal: self.expanded_terminal.map(|i| (self.board.name.clone(), i)),
            expanded,
            side_hidden: self.side_hidden,
            side_width: egui::containers::panel::PanelState::load(ctx, Id::new("side"))
                .map_or(self.session.side_width(), |s| s.size().x.clamp(232., 420.)),
            mode: match self.mode {
                Mode::Files => "files",
                Mode::Search => "search",
                Mode::Changes => "changes",
            }
            .into(),
        }
    }

    pub(super) fn track_session(&mut self, ctx: &Context) {
        if let Some(writer) = &self.session.writer {
            for update in writer.rx.try_iter() {
                match update {
                    Update::Recent(rows) => self.session.recent = rows,
                    Update::Failed => self.session.error = true,
                }
            }
        }
        if std::mem::take(&mut self.session.error) {
            self.status = "Local workspace history is unavailable.".into();
        }
        if self.session.writer.is_none() {
            return;
        }
        if let Some(rx) = &self.session.restore {
            match rx.try_recv() {
                Ok(state) => {
                    self.session.restore = None;
                    // A user may have already opened a file while this loaded.
                    // Never replace a live editor or steal its focus.
                    let untouched = self.docs.is_empty()
                        && self.active.is_none()
                        && self.expanded_terminal.is_none()
                        && !self.board_dirty;
                    for doc in state.docs {
                        if self.docs.len() >= MAX_TABS {
                            break;
                        }
                        if !self.docs.iter().any(|open| open.path == doc.path) {
                            self.docs.push(doc);
                        }
                    }
                    if untouched && let Some(active) = state.active {
                        self.active = self.docs.iter().position(|d| d.path == active);
                    }
                    if untouched
                        && self.active.is_none()
                        && let Some((name, i)) = state.terminal
                        && name == self.board.name
                        && self
                            .board
                            .cards
                            .get(i)
                            .is_some_and(|c| matches!(c.content, crate::Content::Terminal(_)))
                    {
                        self.expanded_terminal = Some(i);
                    }
                    for (dir, rows) in state.folders {
                        self.expanded.insert(dir.clone());
                        self.tree.entry(dir).or_insert_with(|| Arc::new(rows));
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => self.session.restore = None,
            }
        }
        let close = self.exit || ctx.input(|i| i.viewport().close_requested());
        if !close && let Some(last) = self.session.last_check {
            let wait = Duration::from_millis(700).saturating_sub(last.elapsed());
            if !wait.is_zero() {
                ctx.request_repaint_after(wait);
                return;
            }
        }
        self.session.last_check = Some(Instant::now());
        let mut geometry = self.session.window;
        ctx.input(|i| {
            let viewport = i.viewport();
            if viewport.minimized == Some(true) || viewport.fullscreen == Some(true) {
                return;
            }
            if let Some(maximized) = viewport.maximized {
                geometry.maximized = maximized;
            }
            if !geometry.maximized
                && let Some(rect) = viewport.inner_rect
                && rect.width() >= 860.
                && rect.height() >= 560.
            {
                geometry.size = Some([rect.width().round(), rect.height().round()]);
            }
        });
        if geometry != self.session.window {
            self.session.window = geometry;
            self.session.send(Change::Window(geometry), ctx);
        }
        if let Some(root) = self.root.as_deref().filter(|root| local_root(root)) {
            let layout = self.current_layout(ctx);
            if layout != self.session.layout {
                self.session.layout = layout.clone();
                self.session
                    .send(Change::Save(root.to_owned(), layout), ctx);
            }
        }
    }

    pub(super) fn recent_menu(&mut self, ui: &mut Ui) {
        if self.session.writer.is_none() {
            return;
        }
        let menu = ui.menu_button("Recent", |ui| {
            ui.set_width(390.);
            self.recent_list(ui, true);
        });
        if menu.response.clicked() {
            self.session.send(Change::Refresh, ui.ctx());
        }
    }

    pub(super) fn recent_home(&mut self, ui: &mut Ui) {
        if self.session.recent.is_empty() {
            return;
        }
        ui.add_space(14.);
        ui.allocate_ui_with_layout(
            egui::vec2(420., ui.available_height().max(0.)),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                self.recent_list(ui, false);
            },
        );
    }

    fn recent_list(&mut self, ui: &mut Ui, menu: bool) {
        let mut open = None;
        let mut change = None;
        if ui
            .checkbox(&mut self.session.resume, "Reopen last workspace at startup")
            .changed()
        {
            self.session
                .send(Change::Resume(self.session.resume), ui.ctx());
        }
        if self.session.recent.is_empty() {
            ui.colored_label(view::secondary_color(), "No recent workspaces");
            return;
        }
        let can_pin = self.session.recent.iter().filter(|r| r.pinned).count() < MAX_PINNED;
        egui::ScrollArea::vertical()
            .id_salt("recent-roots")
            .max_height(if menu {
                325.
            } else {
                ui.available_height().min(235.).max(45.)
            })
            .show(ui, |ui| {
                for pinned in [true, false] {
                    let mut rows = self
                        .session
                        .recent
                        .iter()
                        .filter(|item| item.pinned == pinned)
                        .peekable();
                    if rows.peek().is_none() {
                        continue;
                    }
                    ui.separator();
                    ui.colored_label(
                        view::secondary_color(),
                        if pinned {
                            "Pinned"
                        } else {
                            "Recent workspaces"
                        },
                    );
                    for item in rows {
                        let path = item.root.to_string_lossy();
                        let visible = path.strip_prefix(r"\\?\").unwrap_or(&path);
                        ui.horizontal(|ui| {
                            let title = format!("{}    {}", view::file_name(&item.root), visible);
                            if ui
                                .add_sized(
                                    [ui.available_width() - 108., 23.],
                                    egui::Button::selectable(
                                        self.root.as_ref() == Some(&item.root),
                                        title,
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(visible)
                                .clicked()
                            {
                                open = Some(item.root.clone());
                                if menu {
                                    ui.close();
                                }
                            }
                            if ui
                                .add_enabled(
                                    pinned || can_pin,
                                    egui::Button::new(if pinned { "Unpin" } else { "Pin" }).small(),
                                )
                                .clicked()
                            {
                                change = Some(Change::Pin(item.root.clone(), !pinned));
                            }
                            if ui
                                .small_button("×")
                                .on_hover_text("Forget this workspace and its saved tabs")
                                .clicked()
                            {
                                change = Some(Change::Forget(item.root.clone()));
                            }
                        });
                    }
                }
            });
        if menu
            && ui
                .small_button("Clear unpinned history")
                .on_hover_text("Forget unpinned workspace paths and their saved tabs")
                .clicked()
        {
            change = Some(Change::Clear);
        }
        if let Some(change) = change {
            self.session.send(change, ui.ctx());
        }
        if let Some(root) = open {
            if !crate::folders::local_path(&root) || !root.is_dir() {
                self.status = "Workspace folder is unavailable.".into();
            } else if self.root.as_ref() != Some(&root) {
                self.open_workspace(ui.ctx(), root);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(index: usize) -> PathBuf {
        std::env::temp_dir().join(format!("rafu-root-{index}"))
    }

    #[test]
    fn pinned_workspaces_survive_history_limits_and_clear() {
        let mut db = Connection::open_in_memory().unwrap();
        setup(&db).unwrap();
        save_change(&mut db, Change::Open(root(0))).unwrap();
        save_change(&mut db, Change::Pin(root(0), true)).unwrap();
        for i in 1..=MAX_RECENT + 4 {
            save_change(&mut db, Change::Open(root(i))).unwrap();
        }
        let list = read_recent(&db).unwrap();
        assert_eq!(list.len(), MAX_RECENT + 1);
        assert_eq!(list[0].root, root(MAX_RECENT + 4));
        assert!(list.last().unwrap().pinned);
        save_change(&mut db, Change::Clear).unwrap();
        assert_eq!(read_recent(&db).unwrap().len(), 1);
        save_change(&mut db, Change::Forget(root(0))).unwrap();
        save_change(&mut db, Change::Save(root(0), Layout::default())).unwrap();
        assert!(read_recent(&db).unwrap().is_empty());
    }

    #[test]
    fn layout_restores_only_safe_tabs_from_disk() {
        let dir = std::env::temp_dir().join(format!("rafu-restore-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = PathBuf::from("readme.md");
        std::fs::write(dir.join(&path), "freshly edited").unwrap();
        let layout = Layout {
            tabs: vec![
                path.clone(),
                path.clone(),
                dir.join(&path),
                "missing".into(),
                "../outside".into(),
            ],
            active: Some(path.clone()),
            side_hidden: true,
            ..Layout::default()
        };
        let mut db = Connection::open_in_memory().unwrap();
        setup(&db).unwrap();
        save_change(&mut db, Change::Open(dir.clone())).unwrap();
        save_change(&mut db, Change::Save(dir.clone(), layout)).unwrap();
        let session = Session::from_db(db).unwrap();
        assert!(session.startup_root().is_none());
        let layout = &session.recent[0].layout;
        assert!(layout.side_hidden);
        let restored = layout.clone().restore(&dir);
        assert_eq!(restored.docs.len(), 1);
        assert_eq!(restored.docs[0].text, "freshly edited");
        assert_eq!(restored.active, Some(path));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn session_metadata_excludes_buffers_and_rejects_nonlocal_tabs() {
        let mut app = App::default();
        let path = PathBuf::from("src.txt");
        let mut doc = Document::new(path.clone(), "original-content".into()).unwrap();
        doc.text = "private-content".into();
        app.docs.push(doc);
        app.active = Some(0);
        let layout = app.current_layout(&Context::default());
        assert_eq!(layout.active, Some(path));
        assert!(!serde_json::to_string(&layout).unwrap().contains("content"));
        for path in [
            "../outside",
            ".git/HEAD",
            "C:/abc",
            "foo:stream",
            "./foo",
            "",
        ] {
            assert!(!safe_relative(Path::new(path)));
        }
    }
}
