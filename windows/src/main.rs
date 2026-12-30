#![cfg_attr(windows, windows_subsystem = "windows")]

mod agents;
mod appearance;
mod card_source;
mod explorer;
mod folders;
mod links;
mod media;
mod meetings;
mod palette;
mod playing;
mod search;
mod session;
mod sheets;
mod visual;
use palette::Action;
mod board;
mod git;
mod groups;
mod terminal;
use terminal::{Shell, Terminal};
mod canvas;
mod editor;
mod view;
mod workspace;
use board::{Board, Content};
use eframe::egui::*;
use std::{
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    io,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool, mpsc},
};
use workspace::{Document, LIMIT};

fn main() -> eframe::Result {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--ensemble-mcp")) {
        links::stdio();
        return Ok(());
    }
    // Keep the existing portable rustls provider for the GNU and MSVC builds.
    // It lacks hybrid post-quantum key exchange. See the Windows coverage notes.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    let open_file = first.as_deref() == Some(std::ffi::OsStr::new("--open-file"));
    let root = if open_file { args.next() } else { first }.map(PathBuf::from);
    let file = open_file.then(|| args.next().map(PathBuf::from)).flatten();
    let session = session::Session::load();
    // Invalid arguments must never target the previously opened workspace.
    let root = if open_file {
        root
    } else {
        root.or_else(|| session.startup_root())
    };
    let icon =
        eframe::icon_data::from_png_bytes(include_bytes!("../../site/public/apple-touch-icon.png"))
            .unwrap();
    let options = eframe::NativeOptions {
        viewport: session
            .viewport(ViewportBuilder::default().with_inner_size([1250., 820.]))
            .with_title(concat!("Rafu  ", env!("CARGO_PKG_VERSION")))
            .with_min_inner_size([860., 560.])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "Rafu",
        options,
        Box::new(move |cc| {
            let appearance = appearance::Appearance::load();
            view::theme(&cc.egui_ctx);
            let mut app = App {
                session,
                appearance,
                ..App::default()
            };
            if let Some(root) = root {
                app.open_workspace(&cc.egui_ctx, root);
                if let Some(file) = file {
                    app.open_requested_file(&cc.egui_ctx, file);
                }
            }
            Ok(Box::new(app))
        }),
    )
}

#[derive(Default, PartialEq, Clone, Copy)]
enum Mode {
    #[default]
    Files,
    Search,
    Changes,
}

type Rows = Vec<(PathBuf, bool)>;
enum Event {
    Folder(PathBuf, Rows),
    Paths(Vec<PathBuf>),
    Picture(PathBuf, bool, io::Result<ColorImage>),
    Open(Document),
    Pin(PathBuf, String),
    Previews(Vec<(PathBuf, String)>),
    Git(Vec<(PathBuf, String)>),
    Saved(PathBuf, io::Result<String>),
    BoardSaved(io::Result<String>),
}

#[derive(Default, PartialEq, Clone, Copy)]
enum Page {
    #[default]
    Workbench,
    Meetings,
    Git,
    Agents,
    Terminals,
}
#[derive(Default)]
struct App {
    root: Option<PathBuf>,
    board: Board,
    store: PathBuf,
    previous: Option<String>,
    board_dirty: bool,
    saving_board: bool,
    board_error: bool,
    viewport: Vec2,
    link: Option<usize>,
    selected: Option<usize>,
    shell: Shell,
    expanded_terminal: Option<usize>,
    board_generation: u64,
    rename: Option<(String, bool)>,
    prepare_links: bool,
    resume: Option<agents::Launch>,
    claude_wake: bool,
    docs: Vec<Document>,
    active: Option<usize>,
    mode: Mode,
    palette: palette::Palette,
    session: session::Session,
    appearance: appearance::Appearance,
    search_panel: search::Search,
    media: media::Media,
    source: Option<card_source::CardSource>,
    folders: folders::Folders,
    explorer: explorer::Explorer,
    playing: playing::NowPlaying,
    page: Page,
    meetings: meetings::Meetings,
    git_panel: git::Git,
    providers: Option<git::draft::Session>,
    agents: agents::Agents,
    side_hidden: bool,
    tree: HashMap<PathBuf, Arc<Rows>>,
    expanded: HashSet<PathBuf>,
    changes: Arc<Vec<(PathBuf, String)>>,
    query: String,
    results: Arc<Vec<(PathBuf, String)>>,
    cancel: Arc<AtomicBool>,
    find: Option<String>,
    find_offset: usize,
    editing: editor::Editing,
    focus_search: bool,
    tasks: Vec<mpsc::Receiver<io::Result<Event>>>,
    status: String,
    confirm: Option<Close>,
    exit: bool,
}

enum Close {
    Tab(usize),
    Note(usize),
    Terminal(usize),
    Window,
}

impl Default for Board {
    fn default() -> Self {
        Self::empty(PathBuf::new())
    }
}

fn preview(s: &str) -> String {
    s.lines()
        .take(12)
        .map(|line| line.chars().take(90).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

fn board_path(root: &Path) -> io::Result<PathBuf> {
    let mut key = std::hash::DefaultHasher::new();
    root.hash(&mut key);
    let base = std::env::var_os(if cfg!(windows) {
        "LOCALAPPDATA"
    } else {
        "HOME"
    })
    .ok_or_else(|| workspace::invalid("No profile directory."))?;
    let dir = PathBuf::from(base).join("Rafu").join("Canvas");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(format!("{:016x}.json", key.finish())))
}

impl App {
    fn job(&mut self, ctx: &Context, f: impl FnOnce() -> io::Result<Event> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.tasks.push(rx);
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
    }

    fn process(&mut self, ctx: &Context) {
        let mut events = vec![];
        self.tasks.retain(|task| match task.try_recv() {
            Ok(e) => {
                events.push(e);
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        for result in events {
            let event = match result {
                Ok(e) => e,
                Err(e) => {
                    self.status = e.to_string();
                    continue;
                }
            };
            match event {
                Event::Picture(path, full, data) => self.picture_ready(ctx, path, full, data),
                Event::Paths(paths) => {
                    self.palette.loading = false;
                    self.palette.paths = paths;
                }
                Event::Folder(dir, rows) => {
                    self.tree.insert(dir, Arc::new(rows));
                }
                Event::Open(doc) => {
                    self.page = Page::Workbench;
                    self.expanded_terminal = None;
                    self.active = Some(
                        self.docs
                            .iter()
                            .position(|d| d.path == doc.path)
                            .unwrap_or_else(|| {
                                // Bound the clean working set. Never evict an edited document.
                                if self.docs.len() >= 8
                                    && self.confirm.is_none()
                                    && let Some(i) =
                                        self.docs.iter().position(|d| !d.dirty && !d.saving)
                                {
                                    self.editing.forget(ctx, &self.docs[i].path);
                                    self.docs.remove(i);
                                }
                                self.docs.push(doc);
                                self.docs.len() - 1
                            }),
                    );
                    self.find = None;
                }
                Event::Pin(path, text) => self.add(Content::File(path), text),
                Event::Previews(list) => {
                    for (path, text) in list {
                        for c in self.board.all_cards_mut() {
                            if matches!(&c.content,Content::File(p) if p==&path) {
                                c.preview.clone_from(&text);
                            }
                        }
                    }
                }
                Event::Git(rows) => {
                    self.status = format!("{} changes", rows.len());
                    self.changes = Arc::new(rows);
                }
                Event::Saved(p, result) => {
                    self.invalidate_search("File saved or changed. Run Find again.");
                    if let Some(doc) = self.docs.iter_mut().find(|d| d.path == p) {
                        doc.saving = false;
                        match result {
                            Ok(text) => {
                                doc.saved(text);
                                self.status = "File saved".into();
                                for c in self.board.all_cards_mut() {
                                    if matches!(&c.content,Content::File(path) if path==&p) {
                                        c.preview = preview(&doc.text);
                                    }
                                }
                                if self.mode == Mode::Changes {
                                    self.git(ctx);
                                }
                            }
                            Err(e) => self.status = e.to_string(),
                        }
                    }
                }
                Event::BoardSaved(result) => {
                    self.saving_board = false;
                    match result {
                        Ok(text) => {
                            self.board_dirty = self.board.encode().as_ref().ok() != Some(&text);
                            self.previous = Some(text);
                            self.status = "Ensemble saved locally".into();
                        }
                        Err(e) => self.status = e.to_string(),
                    }
                }
            }
        }
    }

    fn open_workspace(&mut self, ctx: &Context, path: PathBuf) {
        // Validate before any is_dir or canonicalization on a UNC path.
        let path = if path.is_relative() {
            if path.has_root()
                || matches!(
                    path.components().next(),
                    Some(std::path::Component::Prefix(_))
                )
            {
                self.status = "Choose a local folder using its full path.".into();
                return;
            }
            std::path::absolute(&path).unwrap_or(path)
        } else {
            path
        };
        let path = match folders::resolve(&path) {
            Ok(folder) => folder,
            Err(e) => {
                self.status = e.to_string();
                return;
            }
        };
        if self.root.is_some() {
            if let Err(e) = std::env::current_exe()
                .and_then(|exe| std::process::Command::new(exe).arg(path).spawn())
            {
                self.status = e.to_string();
            }
            return;
        }
        let root = path;
        self.root = Some(root.clone());
        self.folders.load(&root);
        self.viewport = vec2(900., 600.);
        self.load_folder(ctx, PathBuf::new());
        let loaded = board_path(&root).and_then(|p| {
            self.store = p;
            Board::load(&self.store, &root)
        });
        match loaded {
            Ok((board, previous)) => {
                self.previous = previous;
                self.board = board;
                let paths = self
                    .board
                    .all_cards()
                    .filter_map(|c| match &c.content {
                        Content::File(p) => Some(p.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                if !paths.is_empty() {
                    self.job(ctx, move || {
                        let previews = paths
                            .into_iter()
                            .map(|path| {
                                let text = workspace::local(&root, &path)
                                    .and_then(|p| workspace::read(&p, LIMIT))
                                    .map(|s| preview(&s))
                                    .unwrap_or_else(|_| "File unavailable".into());
                                (path, text)
                            })
                            .collect();
                        Ok(Event::Previews(previews))
                    });
                }
            }
            Err(e) => {
                self.board_error = true;
                self.status = format!("Ensemble unavailable: {e}");
            }
        }
        self.restore_session(ctx);
    }

    fn choose(&mut self, ctx: &Context) {
        #[cfg(windows)]
        if let Some(p) = rfd::FileDialog::new().pick_folder() {
            self.open_workspace(ctx, p);
        }
        #[cfg(not(windows))]
        {
            let _ = ctx;
            self.status = "Drop a folder here or pass a path at launch.".into();
        }
    }

    fn load_folder(&mut self, ctx: &Context, p: PathBuf) {
        if let Some(root) = self.root.clone() {
            self.job(ctx, move || {
                Ok(Event::Folder(p.clone(), workspace::files(&root, &p)?))
            });
        }
    }

    fn open(&mut self, ctx: &Context, path: PathBuf, pin: bool) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if media::supported(&path) {
            if pin {
                self.add(Content::Image(path), String::new());
            } else {
                self.load_picture(ctx, path, true);
            }
            return;
        }
        if !pin && let Some(i) = self.docs.iter().position(|d| d.path == path) {
            self.expanded_terminal = None;
            self.page = Page::Workbench;
            self.active = Some(i);
            self.find = None;
            return;
        }
        self.job(ctx, move || {
            let doc = Document::load(&root, path.clone())?;
            Ok(if pin {
                Event::Pin(path, preview(&doc.text))
            } else {
                Event::Open(doc)
            })
        });
    }

    fn add(&mut self, content: Content, text: String) {
        if self.board_error {
            self.status = "Cannot edit an unreadable board.".into();
            return;
        }
        if matches!(content, Content::Terminal(_))
            && self
                .board
                .all_cards()
                .filter(|c| matches!(c.content, Content::Terminal(_)))
                .count()
                >= 200
        {
            self.status = "This window has reached the 200 terminal limit.".into();
            return;
        }
        match self.board.add(content, text, self.viewport) {
            Ok(()) => {
                self.page = Page::Workbench;
                self.active = None;
                self.expanded_terminal = None;
                self.selected = Some(self.board.cards.len() - 1);
                self.board_dirty = true;
                self.find = None;
            }
            Err(e) => self.status = e.to_string(),
        }
    }

    fn new_terminal(&mut self, ctx: &Context) {
        if self.root.is_none() {
            self.choose(ctx);
        }
        let Some(root) = self.root.clone() else {
            return;
        };
        let before = self.board.cards.len();
        self.add(Content::Terminal(self.shell), String::new());
        if self.board.cards.len() == before {
            return;
        }
        self.expanded_terminal = (self.board.zoom < 0.45).then_some(before);
        self.status.clear();
        self.board.cards[before].terminal = Some(Terminal::start(&root, self.shell, ctx));
    }

    fn run_agent(&mut self, ctx: &Context, launch: agents::Launch) {
        if launch.resume {
            self.resume = Some(launch);
            return;
        }
        self.new_agent_card(ctx, launch);
    }

    fn new_agent_card(&mut self, ctx: &Context, launch: agents::Launch) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let count = self.board.cards.len();
        self.add(Content::Terminal(self.shell), String::new());
        if self.board.cards.len() > count {
            self.expanded_terminal = (self.board.zoom < 0.45).then_some(count);
            self.start_agent(count, launch, &root, ctx);
        }
    }

    fn link_options(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            crate::view::checkbox(ui, &mut self.prepare_links, "Prepare Claude Code, Codex and Grok Build for Rafu MCP")
                .on_hover_text("Applies to new interactive sessions. Connect peers in Terminals.");
            if self.prepare_links {
                crate::view::checkbox(ui, &mut self.claude_wake, "Wake Claude on receipt")
                    .on_hover_text("Opt in to the local Rafu development channel for new Claude launches. Requires Claude consent. Incoming messages can start billable turns.");
            } else {
                self.claude_wake = false;
            }
        });
        if self.prepare_links {
            ui.small("Grok uses a temporary agent definition. Grok and Codex check the inbox manually. Connect sessions in Terminals after their tools load.");
        }
        if self.claude_wake {
            ui.small("New Claude sessions use a local development channel. Approved messages may start paid turns. Review Claude’s channel and tool prompts yourself.");
        }
    }

    fn start_agent(&mut self, i: usize, launch: agents::Launch, root: &Path, ctx: &Context) {
        if launch.interactive {
            self.board.cards[i].identity = Some(launch.identity.clone());
            self.board_dirty = true;
        }
        let links = self
            .prepare_links
            .then_some((&self.board.links, self.claude_wake));
        match Terminal::agent(root, launch, ctx, links) {
            Ok(t) => self.board.cards[i].terminal = Some(t),
            Err(e) => self.status = e,
        }
    }

    fn fresh_agent(&mut self, i: usize, ctx: &Context) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let c = &self.board.cards[i];
        if c.terminal.as_ref().is_some_and(|t| t.end.is_none()) {
            return;
        }
        if let Some(id) = &c.identity {
            match id.fresh(&root) {
                Ok(launch) => self.start_agent(i, launch, &root, ctx),
                Err(e) => self.status = e,
            }
        }
    }
    fn git(&mut self, ctx: &Context) {
        if let Some(root) = self.root.clone() {
            self.status = "Reading Git status…".into();
            self.job(ctx, move || Ok(Event::Git(workspace::changes(&root)?)));
        }
    }

    fn focused_doc(&self, i: usize) -> usize {
        if self.editing.primary_path() == Some(self.docs[i].path.as_path()) {
            self.editing
                .focused_path()
                .and_then(|p| self.docs.iter().position(|d| d.path == p))
                .unwrap_or(i)
        } else {
            i
        }
    }
    fn save(&mut self, ctx: &Context) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if let Some(i) = self.active {
            let i = self.focused_doc(i);
            let d = &mut self.docs[i];
            if d.saving || !d.dirty {
                return;
            }
            d.saving = true;
            let encoding = d.encoding;
            let (path, old, text) = (d.path.clone(), d.baseline(), d.encoded());
            self.job(ctx, move || {
                let r = workspace::local(&root, &path)
                    .and_then(|p| workspace::replace_text(&p, Some(&old), &text, encoding));
                Ok(Event::Saved(path, r.map(|_| text)))
            });
        } else if self.board_dirty && !self.saving_board && !self.board_error {
            let text = match self.board.encode() {
                Ok(s) => s,
                Err(e) => {
                    self.status = e.to_string();
                    return;
                }
            };
            let (path, old) = (self.store.clone(), self.previous.clone());
            self.saving_board = true;
            self.job(ctx, move || {
                Ok(Event::BoardSaved(
                    workspace::replace(&path, old.as_deref(), &text).map(|_| text),
                ))
            });
        }
    }

    fn close(&mut self, ctx: &Context, i: usize) {
        if self.docs[i].saving {
            self.status = "Wait for the save to finish.".into();
            return;
        }
        if self.docs[i].dirty {
            self.confirm = Some(Close::Tab(i));
            return;
        }
        self.editing.forget(ctx, &self.docs[i].path);
        self.docs.remove(i);
        self.active = self.active.and_then(|a| {
            if a == i {
                None
            } else {
                Some(if a > i { a - 1 } else { a })
            }
        });
        self.find = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirty_file_stays_open_until_confirmed() {
        let mut app = App::default();
        let mut doc = Document::new("sample".into(), "original".into()).unwrap();
        doc.dirty = true;
        app.docs.push(doc);
        app.active = Some(0);
        app.close(&Context::default(), 0);
        assert!(matches!(app.confirm, Some(Close::Tab(0))));
        assert_eq!(app.docs.len(), 1);
        assert_eq!(app.active, Some(0));
    }

    #[test]
    fn restore_board_rejects_invalid_edge_and_wrong_workspace() {
        let root = Path::new("project");
        let path = std::env::temp_dir().join(format!("rafu-board-{}.json", std::process::id()));
        let mut board = Board::empty(root.to_owned());
        board
            .add(
                Content::Note("Review".to_owned()),
                String::new(),
                vec2(800., 600.),
            )
            .unwrap();
        let encoded = board.encode().unwrap();
        workspace::replace(&path, None, &encoded).unwrap();
        let (loaded, _) = Board::load(&path, root).unwrap();
        assert!(matches!(&loaded.cards[0].content,Content::Note(n) if n=="Review"));
        assert!(Board::load(&path, Path::new("another folder")).is_err());
        board.edges.push([0, 1].into());
        workspace::replace(&path, Some(&encoded), &board.encode().unwrap()).unwrap();
        assert!(Board::load(&path, root).is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn layout_renders_both_editor_and_canvas_at_minimum_size() {
        let ctx = Context::default();
        view::theme(&ctx);
        let mut app = App {
            root: Some("repo".into()),
            viewport: vec2(580., 400.),
            ..App::default()
        };
        app.add(Content::Note("Plan".into()), String::new());
        app.add(Content::File("intro.md".into()), "# Introduction".into());
        app.board.edges.push([0, 1].into());
        app.docs
            .push(Document::new("intro.md".into(), "# Introduction".into()).unwrap());
        for active in [None, Some(0)] {
            app.active = active;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(860., 560.))),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                app.top(ctx);
                app.side(ctx);
                CentralPanel::default().show(ctx, |ui| {
                    app.tabs(ui);
                    if let Some(i) = active {
                        app.editor(ui, i);
                    } else {
                        app.canvas(ui);
                    }
                });
            });
            assert!(output.shapes.len() > 20);
            assert!(app.viewport.x > 400. && app.viewport.y > 200.);
        }
    }
}
