//! Folder links are scoped to the workspace that owns the list. Opening one
//! creates a separate window so each project retains its own root and session.
use super::{
    App,
    view::{Accessible, accent_color, secondary_color},
    workspace,
};
use crate::view::AccessibleScroll;
use eframe::egui::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    io,
    path::{Component, Path, PathBuf},
};

const MAX_FOLDERS: usize = 32;
const MAX_METADATA: u64 = 512 * 1024;

#[derive(Serialize, Deserialize)]
struct List {
    root: PathBuf,
    folders: Vec<PathBuf>,
}

#[derive(Default)]
pub(super) struct Folders {
    root: PathBuf,
    profile: PathBuf,
    previous: Option<String>,
    links: Vec<PathBuf>,
    expanded: bool,
    adding: bool,
    entry: String,
    error: String,
    read_only: bool,
}

pub(crate) fn local_path(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::Prefix;
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return false;
        };
        let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
            return false;
        };
        if !local_drive(letter) {
            return false;
        }
    }
    path.is_absolute()
        && path
            .to_str()
            .is_some_and(|s| s.len() <= 32768 && !s.contains('\0'))
        && !path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
}

#[cfg(windows)]
pub(crate) fn local_drive(letter: u8) -> bool {
    if !letter.is_ascii_alphabetic() {
        return false;
    }
    let root = [letter as u16, b':' as u16, 92, 0];
    // SAFETY: a NUL-terminated local drive root stays alive through the query.
    let kind = unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) };
    // Removable, fixed, CD and RAM only. Never fall back to the current
    // directory on an unknown drive or a mapped share.
    supported_volume(kind)
}

#[cfg(any(windows, test))]
fn supported_volume(kind: u32) -> bool {
    matches!(kind, 2 | 3 | 5 | 6)
}

#[test]
fn volume_filter_rejects_missing_unknown_and_mapped_drives() {
    for kind in 0..=7 {
        assert_eq!(supported_volume(kind), [2, 3, 5, 6].contains(&kind));
    }
}

#[cfg(windows)]
#[test]
fn workspace_rejects_network_device_and_ambiguous_roots() {
    for path in [
        r"\\server\share",
        r"\\?\UNC\server\share",
        r"\\.\pipe\example",
        r"C:relative",
        r"\rooted",
        r"C:\dir\..\sibling",
    ] {
        assert!(!local_path(Path::new(path)));
    }
    let dir = std::env::temp_dir();
    assert!(local_path(&dir));
    assert!(local_path(&dir.canonicalize().unwrap()));
}

pub(crate) fn resolve(path: &Path) -> io::Result<PathBuf> {
    if !local_path(path) {
        return Err(workspace::invalid(
            "Choose a local folder using its full path.",
        ));
    }
    let path = path.canonicalize()?;
    if !local_path(&path) || !path.is_dir() {
        return Err(workspace::invalid("Choose an existing local folder."));
    }
    Ok(path)
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
    } else {
        a == b
    }
}

fn display_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).into()
}

fn profile() -> io::Result<PathBuf> {
    let key = if cfg!(windows) {
        "LOCALAPPDATA"
    } else {
        "HOME"
    };
    let path =
        std::env::var_os(key).ok_or_else(|| workspace::invalid("Profile folder unavailable."))?;
    resolve(Path::new(&path))
}

impl Folders {
    #[cfg(test)]
    pub(super) fn with_link(path: PathBuf) -> Self {
        Self {
            links: vec![path],
            ..Self::default()
        }
    }

    pub(super) fn links(&self) -> &[PathBuf] {
        &self.links
    }

    pub(super) fn search_roots(&self) -> Result<Vec<PathBuf>, String> {
        self.links
            .iter()
            .map(|path| match resolve(path) {
                Ok(target) if same_path(path, &target) => Ok(target),
                _ => Err(format!(
                    "Linked folder unavailable or changed. Check {} in Files.",
                    display_path(path)
                )),
            })
            .collect()
    }

    pub(super) fn load(&mut self, root: &Path) {
        *self = Self::default();
        if let Err(e) = profile().and_then(|dir| self.read(root, dir)) {
            self.error = format!("Cannot load linked folders. {e}");
            self.read_only = true;
        }
    }

    fn storage(&self, folders: &[PathBuf], create: bool) -> io::Result<PathBuf> {
        let mut key = DefaultHasher::new();
        self.root.hash(&mut key);
        let mut dir = self.profile.clone();
        for component in ["Rafu", "WorkspaceFolders"] {
            dir.push(component);
            if create
                && std::iter::once(&self.root)
                    .chain(folders)
                    .any(|p| dir.ancestors().any(|d| same_path(d, p)))
            {
                return Err(workspace::invalid(
                    "The profile data folder must be outside the linked projects.",
                ));
            }
            if create {
                match fs::create_dir(&dir) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e),
                }
            }
            match dir.symlink_metadata() {
                Ok(_) => {
                    let relative = dir.strip_prefix(&self.profile).unwrap();
                    workspace::local(&self.profile, relative)?;
                    if !dir.is_dir() {
                        return Err(workspace::invalid(
                            "The workspace metadata folder is unavailable.",
                        ));
                    }
                }
                Err(e) if !create && e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        Ok(dir.join(format!("{:016x}.json", key.finish())))
    }

    fn read(&mut self, root: &Path, profile: PathBuf) -> io::Result<()> {
        self.root = resolve(root)?;
        self.profile = profile;
        let file = self.storage(&[], false)?;
        match file.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
            Ok(_) => {}
        }
        let file = workspace::local(&self.profile, file.strip_prefix(&self.profile).unwrap())?;
        let contents = workspace::read(&file, MAX_METADATA)?;
        let list: List = serde_json::from_str(&contents)?;
        if list.root != self.root
            || list.folders.len() > MAX_FOLDERS
            || list.folders.iter().enumerate().any(|(i, p)| {
                !local_path(p)
                    || same_path(p, root)
                    || list.folders[..i].iter().any(|q| same_path(q, p))
            })
        {
            return Err(workspace::invalid(
                "Invalid folder list for this workspace.",
            ));
        }
        // Missing or offline folders remain removable without touching them.
        self.expanded = !list.folders.is_empty();
        self.links = list.folders;
        self.previous = Some(contents);
        Ok(())
    }

    fn save(&mut self, folders: Vec<PathBuf>) -> io::Result<()> {
        if self.read_only {
            return Err(workspace::invalid("Linked folders are read-only."));
        }
        let content = serde_json::to_string(&List {
            root: self.root.clone(),
            folders: folders.clone(),
        })?;
        if content.len() as u64 > MAX_METADATA || folders.len() > MAX_FOLDERS {
            return Err(workspace::invalid("The workspace folder list is full."));
        }
        let file = self.storage(&folders, true)?;
        workspace::replace(&file, self.previous.as_deref(), &content)?;
        self.previous = Some(content);
        self.links = folders;
        self.error.clear();
        Ok(())
    }

    fn add(&mut self, path: &Path) -> io::Result<()> {
        let path = resolve(path)?;
        if same_path(&self.root, &path) || self.links.iter().any(|p| same_path(p, &path)) {
            return Err(workspace::invalid(
                "This folder is already in the workspace.",
            ));
        }
        let mut folders = self.links.clone();
        folders.push(path);
        self.save(folders)?;
        self.expanded = true;
        Ok(())
    }

    fn remove(&mut self, index: usize) -> io::Result<()> {
        let mut folders = self.links.clone();
        folders.remove(index);
        self.save(folders)
    }

    fn link_dialog(&mut self, ctx: &Context) {
        let mut open = true;
        let mut accept = false;
        let mut cancel = false;
        Window::new("Add workspace folder")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(440.);
                ui.label("Each linked folder opens in a separate Rafu window.");
                let field = ui
                    .add(
                        TextEdit::singleline(&mut self.entry)
                            .hint_text("Full folder path")
                            .desired_width(f32::INFINITY),
                    )
                    .named("Full folder path");
                accept = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.horizontal(|ui| {
                    #[cfg(windows)]
                    if ui.button("Browse…").clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        self.entry = display_path(&path);
                    }
                    accept |= ui
                        .add_enabled(!self.entry.trim().is_empty(), Button::new("Add folder"))
                        .clicked();
                    cancel = ui.button("Cancel").clicked();
                });
                if !self.error.is_empty() {
                    ui.colored_label(accent_color(), &self.error);
                }
            });
        if accept {
            let path = PathBuf::from(self.entry.trim().trim_matches('"'));
            match self.add(&path) {
                Ok(()) => open = false,
                Err(e) => self.error = e.to_string(),
            }
        }
        self.adding = open && !cancel;
    }
}

impl App {
    pub(super) fn folder_tools(&mut self, ui: &mut Ui) {
        let list = &mut self.folders;
        let mut remove = None;
        let mut launch = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding.x = 6.;
            ui.spacing_mut().item_spacing.x = 4.;
            let icon = if list.expanded { "-" } else { ">" };
            if ui
                .small_button(format!("{icon} Folders ({})", list.links.len() + 1))
                .clicked()
            {
                list.expanded = !list.expanded;
            }
            if ui
                .add_enabled(!list.read_only, Button::new("+ Add folder").small())
                .clicked()
            {
                list.adding = true;
                list.entry.clear();
                list.error.clear();
            }
        });
        if list.expanded {
            let root = display_path(&list.root);
            ui.add(
                Label::new(RichText::new(format!("● {root}")).color(secondary_color())).truncate(),
            )
            .on_hover_text(&root);
            if !list.links.is_empty() {
                ScrollArea::vertical()
                    .id_salt("linked-folders")
                    .max_height(145.)
                    .show(ui, |ui| {
                        for (i, path) in list.links.iter().enumerate() {
                            let name = path
                                .file_name()
                                .unwrap_or(path.as_os_str())
                                .to_string_lossy();
                            ui.horizontal(|ui| {
                                if ui
                                    .small_button("×")
                                    .on_hover_text("Remove link and keep the folder on disk")
                                    .clicked()
                                {
                                    remove = Some(i);
                                }
                                if ui
                                    .add(Button::new(name.as_ref()).truncate().frame(false))
                                    .on_hover_text(format!(
                                        "Open in new window\n{}",
                                        display_path(path)
                                    ))
                                    .clicked()
                                {
                                    launch = Some(path.clone());
                                }
                            });
                        }
                    })
                    .name_scrollbars(ui, "Linked folders");
            }
            ui.separator();
        }
        if let Some(index) = remove
            && let Err(e) = list.remove(index)
        {
            list.error = e.to_string();
        }
        if list.adding {
            list.link_dialog(ui.ctx());
        } else if !list.error.is_empty() {
            ui.colored_label(accent_color(), &list.error);
        }
        if let Some(path) = launch {
            match resolve(&path) {
                Ok(target) if same_path(&target, &path) => self.open_workspace(ui.ctx(), target),
                Ok(_) => {
                    list.error =
                        "This link now points elsewhere. Remove and add the folder again.".into()
                }
                Err(e) => list.error = e.to_string(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_links_are_local_and_separate_from_each_project() {
        let dir = std::env::temp_dir().join(format!("rafu-folders-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let root = dir.join("root");
        let linked = dir.join("linked");
        let profile = dir.join("profile");
        for p in [&root, &linked, &profile] {
            fs::create_dir(p).unwrap();
        }
        let mut original = Folders::default();
        original.read(&root, profile.clone()).unwrap();
        assert!(original.add(Path::new("relative")).is_err());
        assert!(original.add(&root).is_err());
        original.add(&linked).unwrap();
        assert!(original.add(&linked).is_err());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        assert_eq!(fs::read_dir(&linked).unwrap().count(), 0);
        let mut other = Folders::default();
        other.read(&linked, profile.clone()).unwrap();
        assert!(other.links.is_empty());
        let mut copy = Folders::default();
        copy.read(&root, profile.clone()).unwrap();
        assert_eq!(copy.links, vec![linked.clone()]);
        copy.remove(0).unwrap();
        assert!(original.remove(0).is_err());
        assert!(linked.is_dir());
        let mut nested = Folders::default();
        nested.read(&root, root.clone()).unwrap();
        assert!(nested.add(&linked).is_err());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        let metadata = copy.storage(&[], false).unwrap();
        fs::remove_file(&metadata).unwrap();
        fs::remove_dir(metadata.parent().unwrap()).unwrap();
        fs::remove_dir(profile.join("Rafu")).unwrap();
        for p in [&root, &linked, &profile, &dir] {
            fs::remove_dir(p).unwrap();
        }
    }
}
