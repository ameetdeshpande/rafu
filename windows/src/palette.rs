use super::*;
use crate::view::{Accessible, accent_color, button, primary, secondary_color};

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Files,
    Commands,
    CreateFile,
    CreateDir,
    Terminal,
    Note,
    Board,
    Terminals,
    Git,
    Profiles,
    History,
    Agents,
    Search,
    Save,
    Sidebar,
    Folder,
    NewBoard,
    Fit,
    Draw,
    Diagram,
    Generated,
    Web,
}
use Action::*;
const COMMANDS: &[(Action, &str, &str)] = &[
    (Terminal, "New terminal", "Ctrl+T"),
    (Note, "New note", "Ctrl+N"),
    (CreateFile, "New file", ""),
    (CreateDir, "New folder", ""),
    (Files, "Quick open", "Ctrl+P"),
    (Search, "Search in files", "Ctrl+2"),
    (Board, "Show Ensemble", "Ctrl+0"),
    (NewBoard, "Create Ensemble", ""),
    (Draw, "New whiteboard", ""),
    (Diagram, "New diagram", ""),
    (Generated, "New generated view", ""),
    (Web, "New web link", ""),
    (Fit, "Fit all cards", ""),
    (Terminals, "Show terminal groups", "Ctrl+4"),
    (Git, "Source control", "Ctrl+3"),
    (Agents, "Launch agents", "Ctrl+5"),
    (Profiles, "Saved agent lineups", "Ctrl+6"),
    (History, "Agent history", "Ctrl+7"),
    (Save, "Save", "Ctrl+S"),
    (Sidebar, "Toggle sidebar", "Ctrl+B"),
    (Folder, "Open folder", "Ctrl+O"),
];
#[derive(Default)]
pub struct Palette {
    pub mode: Option<Action>,
    query: String,
    focus: bool,
    selected: usize,
    pub paths: Vec<PathBuf>,
    pub loading: bool,
    error: String,
}
fn rank(haystack: &str, needle: &str) -> Option<usize> {
    let mut chars = haystack.chars().enumerate();
    let mut distance = 0;
    for c in needle.chars() {
        distance += chars.find(|(_, ch)| *ch == c)?.0;
    }
    Some(distance)
}

pub fn create(root: &Path, name: &str, folder: bool) -> io::Result<PathBuf> {
    let name = name.trim();
    let path = PathBuf::from(name);
    let invalid =
        || workspace::invalid("Enter a relative path with a new name inside an existing folder.");
    if name.is_empty()
        || name.split(['/', '\\']).any(|part| {
            part.is_empty()
                || part.ends_with([' ', '.'])
                || part.eq_ignore_ascii_case(".git")
                || part.contains([':', '*', '?', '"', '<', '>', '|'])
                || part.chars().any(char::is_control)
                || matches!(
                    part.split('.')
                        .next()
                        .unwrap()
                        .to_ascii_uppercase()
                        .as_str(),
                    "NUL"
                        | "CON"
                        | "AUX"
                        | "PRN"
                        | "CONIN$"
                        | "CONOUT$"
                        | "COM1"
                        | "COM2"
                        | "COM3"
                        | "COM4"
                        | "COM5"
                        | "COM6"
                        | "COM7"
                        | "COM8"
                        | "COM9"
                        | "LPT1"
                        | "LPT2"
                        | "LPT3"
                        | "LPT4"
                        | "LPT5"
                        | "LPT6"
                        | "LPT7"
                        | "LPT8"
                        | "LPT9"
                )
        })
    {
        return Err(invalid());
    }
    let parent = workspace::local(root, path.parent().ok_or_else(invalid)?)?;
    let target = parent.join(path.file_name().ok_or_else(invalid)?);
    if folder {
        std::fs::create_dir(target)?;
    } else {
        std::fs::File::create_new(target)?;
    }
    Ok(path)
}
impl App {
    pub fn action(&mut self, ctx: &Context, action: Action) {
        self.palette.mode = None;
        match action {
            Files | Commands | CreateFile | CreateDir => {
                self.palette = Palette {
                    mode: Some(action),
                    focus: true,
                    loading: self.palette.loading,
                    paths: std::mem::take(&mut self.palette.paths),
                    ..Default::default()
                };
                if action == Files
                    && !self.palette.loading
                    && let Some(root) = self.root.clone()
                {
                    self.palette.loading = true;
                    self.job(ctx, move || {
                        let paths = ignore::WalkBuilder::new(&root)
                            .build()
                            .flatten()
                            .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
                            .filter_map(|e| e.path().strip_prefix(&root).ok().map(Path::to_owned))
                            .take(25000)
                            .collect();
                        Ok(Event::Paths(paths))
                    });
                }
            }
            Terminal => self.new_terminal(ctx),
            Note => self.add(Content::Note(String::new()), String::new()),
            Board | Fit => {
                self.page = Page::Workbench;
                self.active = None;
                self.expanded_terminal = None;
                if action == Fit {
                    self.board.fit(self.viewport);
                    self.board_dirty = true;
                }
            }
            NewBoard => self.create_board(),
            Diagram | Generated | Web => {
                let n = self.board.cards.len();
                let c = match action {
                    Diagram => Content::Diagram(visual::DIAGRAM.into()),
                    Generated => Content::Generated(visual::GENERATED.into()),
                    _ => Content::Web(String::new()),
                };
                self.add(c, String::new());
                if n < self.board.cards.len() {
                    self.edit_card(n);
                }
            }
            Draw => self.add(Content::Drawing(Vec::new()), String::new()),
            Terminals => self.page = Page::Terminals,
            Git => {
                self.page = Page::Git;
                self.git_panel.refresh(ctx);
            }
            Profiles | History | Agents => {
                self.page = Page::Agents;
                match action {
                    Profiles => self.agents.ensembles(),
                    History => self.agents.history(),
                    _ => self.agents.profiles(),
                }
            }
            Search => {
                self.page = Page::Workbench;
                self.side_hidden = false;
                self.focus_search = true;
                self.mode = Mode::Search;
                self.find = None;
            }
            Sidebar => self.side_hidden = !self.side_hidden,
            Save => self.save(ctx),
            Folder => self.choose(ctx),
        }
    }
    pub fn palette_ui(&mut self, ctx: &Context) {
        let Some(mode) = self.palette.mode else {
            return;
        };
        let p = &mut self.palette;
        let create_mode = matches!(mode, CreateFile | CreateDir);
        let mut choose = None;
        let mut submit = false;
        let mut close = false;
        let output = Modal::new("palette".into()).show(ctx, |ui| {
            ui.set_width(515.);
            ui.heading(match mode {
                Files => "Quick open",
                CreateFile => "New file",
                CreateDir => "New folder",
                _ => "Commands",
            });
            let input = ui
                .add(
                    TextEdit::singleline(&mut p.query)
                        .desired_width(f32::INFINITY)
                        .margin(10)
                        .hint_text(if create_mode {
                            "Relative path, for example src/components"
                        } else {
                            "Type to filter…"
                        }),
                )
                .named(if create_mode {
                    "Relative path"
                } else {
                    "Filter results"
                });
            if p.focus {
                input.request_focus();
                p.focus = false;
            }
            if input.changed() {
                p.selected = 0;
                p.error.clear();
            }
            submit = ui.input(|i| i.key_pressed(Key::Enter));
            if create_mode {
                if !p.error.is_empty() {
                    ui.colored_label(accent_color(), &p.error);
                }
                ui.horizontal(|ui| {
                    submit |= primary(ui, "Create").clicked();
                    close = button(ui, "Cancel", false).clicked();
                });
                return;
            }
            let needle = p.query.to_lowercase();
            let n = if mode == Files {
                p.paths.len()
            } else {
                COMMANDS.len()
            };
            let mut entries: Vec<_> = (0..n)
                .filter_map(|i| {
                    if needle.is_empty() {
                        return Some((0, i));
                    }
                    let title = if mode == Files {
                        p.paths[i].to_string_lossy().to_lowercase()
                    } else {
                        COMMANDS[i].1.to_lowercase()
                    };
                    rank(&title, &needle).map(|score| (score, i))
                })
                .collect();
            entries.sort_unstable();
            if entries.is_empty() {
                ui.colored_label(
                    secondary_color(),
                    if p.loading {
                        "Reading files…"
                    } else {
                        "No results"
                    },
                );
                return;
            }
            if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                p.selected += 1;
            }
            if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                p.selected = p.selected.saturating_sub(1);
            }
            p.selected = p.selected.min(entries.len() - 1);
            for (index, (_, i)) in entries
                .iter()
                .enumerate()
                .skip(p.selected.saturating_sub(6))
                .take(9)
            {
                let title = if mode == Files {
                    p.paths[*i].display().to_string()
                } else {
                    format!("{}    {}", COMMANDS[*i].1, COMMANDS[*i].2)
                };
                if ui
                    .add_sized(
                        [510., 29.],
                        Button::new(title).selected(index == p.selected).truncate(),
                    )
                    .clicked()
                    || (submit && index == p.selected)
                {
                    choose = Some(*i);
                }
            }
        });
        if output.should_close() || close {
            p.mode = None;
        } else if let Some(i) = choose {
            p.mode = None;
            if mode == Files {
                let path = p.paths[i].clone();
                self.open(ctx, path, false);
            } else {
                self.action(ctx, COMMANDS[i].0);
            }
        } else if create_mode && submit {
            match create(self.root.as_ref().unwrap(), &p.query, mode == CreateDir) {
                Err(e) => {
                    p.error = e.to_string();
                    p.focus = true;
                }
                Ok(path) => {
                    p.mode = None;
                    self.page = Page::Workbench;
                    self.side_hidden = false;
                    self.mode = Mode::Files;
                    for dir in path.ancestors().skip(1) {
                        self.expanded.insert(dir.to_owned());
                        self.load_folder(ctx, dir.to_owned());
                    }
                    if mode == CreateFile {
                        self.open(ctx, path, false);
                    }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn create_stays_inside_and_never_replaces() {
        let temp = std::env::temp_dir().join(format!("rafu-create-{}", std::process::id()));
        std::fs::create_dir(&temp).unwrap();
        create(&temp, "folder", true).unwrap();
        create(&temp, "folder/keep.txt", false).unwrap();
        for s in [
            "../other",
            "folder/keep.txt",
            "./thing",
            "NUL.txt",
            "bad:name",
            ".git/config",
            "folder/../x",
        ] {
            assert!(create(&temp, s, false).is_err(), "{s}");
        }
        std::fs::remove_dir_all(temp).unwrap();
    }
}
