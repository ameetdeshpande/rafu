//! Explorer actions are local and explicit. Mutations publish via create-new
//! or an operating-system rename that fails if its destination already exists.
use crate::{
    App, Content, Mode, Terminal,
    view::{Accessible, button, file_name, primary, secondary_color},
    workspace::{self, invalid},
};
use eframe::egui::*;
use std::{
    fs::{self, File},
    io,
    path::{Component, Path, PathBuf},
    sync::mpsc,
    thread,
    time::SystemTime,
};

#[derive(Clone, Copy, PartialEq)]
enum Action {
    File,
    Folder,
    Rename,
    Move,
    Duplicate,
    Paste,
    Recycle,
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::File => "New file",
            Self::Folder => "New folder",
            Self::Rename => "Rename",
            Self::Move => "Move",
            Self::Duplicate => "Duplicate",
            Self::Paste => "Paste",
            Self::Recycle => "Move to Recycle Bin",
        }
    }

    fn moves(self) -> bool {
        matches!(self, Self::Rename | Self::Move | Self::Recycle)
    }

    fn creates(self) -> bool {
        matches!(self, Self::File | Self::Folder)
    }
}

fn valid_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !name.is_empty()
        && name.encode_utf16().count() <= 255
        && !name.ends_with([' ', '.'])
        && !name.eq_ignore_ascii_case(".git")
        && !name.contains(['/', '\\', ':', '"', '<', '>', '*', '?', '|'])
        && !name.chars().any(char::is_control)
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["LPT", "COM"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

fn check_relative(path: &Path) -> io::Result<()> {
    if path.as_os_str().is_empty()
        || !path.components().all(
            |part| matches!(part, Component::Normal(name) if name.to_str().is_some_and(valid_name)),
        )
    {
        return Err(invalid(
            "Use a local workspace path without reserved names or parent traversal.",
        ));
    }
    Ok(())
}

fn destination(parent: &Path, name: &str, action: Action) -> io::Result<PathBuf> {
    if action == Action::Move {
        if !name.split(['/', '\\']).all(valid_name) {
            return Err(invalid(
                "Enter a relative destination including the file or folder name.",
            ));
        }
        let path: PathBuf = name.split(['/', '\\']).collect();
        check_relative(&path)?;
        Ok(path)
    } else if valid_name(name) {
        let path = parent.join(name);
        check_relative(&path)?;
        Ok(path)
    } else {
        Err(invalid(
            "Choose an unused name without separators or reserved characters.",
        ))
    }
}

fn within(path: &Path, ancestor: &Path) -> bool {
    let mut parts = path.components();
    ancestor.components().all(|a| {
        parts.next().is_some_and(|p| {
            p.as_os_str().to_string_lossy().to_lowercase()
                == a.as_os_str().to_string_lossy().to_lowercase()
        })
    })
}

fn display_absolute(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Some(share) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{share}")
    } else {
        raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
    }
}

fn local(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if !matches!(root.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return Err(invalid("Choose a local drive for workspace actions."));
        }
    }
    if !relative.as_os_str().is_empty() {
        check_relative(relative)?;
    }
    let path = workspace::local(root, relative)?;
    if path.canonicalize()? != path {
        return Err(invalid(
            "The path changed or is an alias. Refresh Explorer first.",
        ));
    }
    Ok(path)
}

#[derive(Clone, PartialEq, Debug)]
struct Stamp {
    directory: bool,
    modified: SystemTime,
    length: u64,
    identity: (u64, u64),
}

fn stamp(path: &Path) -> io::Result<Stamp> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() && !meta.is_file() {
        return Err(invalid("Links and special files cannot be changed here."));
    }
    #[cfg(unix)]
    let (identity, links) = {
        use std::os::unix::fs::MetadataExt;
        ((meta.dev(), meta.ino()), meta.nlink())
    };
    #[cfg(windows)]
    let (identity, links) = {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle,
        };
        let handle = fs::OpenOptions::new()
            .read(true)
            .access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // The file handle remains open throughout the synchronous metadata call.
        if unsafe { GetFileInformationByHandle(handle.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(invalid("Reparse points cannot be changed here."));
        }
        (
            (
                u64::from(info.dwVolumeSerialNumber),
                u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow),
            ),
            u64::from(info.nNumberOfLinks),
        )
    };
    if meta.is_file() && links != 1 {
        return Err(invalid("Files with multiple hard links are protected."));
    }
    Ok(Stamp {
        directory: meta.is_dir(),
        modified: meta.modified()?,
        length: meta.len(),
        identity,
    })
}

#[cfg(windows)]
fn move_new(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    let (from, to) = (wide(source), wide(destination));
    // Flags zero forbids replacement. Both UTF-16 buffers live until return.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn move_new(source: &Path, destination: &Path) -> io::Result<()> {
    use std::{
        ffi::{CString, c_char},
        os::unix::ffi::OsStrExt,
    };
    unsafe extern "C" {
        fn renameat2(
            from_dir: i32,
            from: *const c_char,
            to_dir: i32,
            to: *const c_char,
            flags: u32,
        ) -> i32;
    }
    const AT_FDCWD: i32 = -100;
    const RENAME_NOREPLACE: u32 = 1;
    let from = CString::new(source.as_os_str().as_bytes())?;
    let to = CString::new(destination.as_os_str().as_bytes())?;
    // The two strings are NUL-terminated and remain live for the call.
    if unsafe {
        renameat2(
            AT_FDCWD,
            from.as_ptr(),
            AT_FDCWD,
            to.as_ptr(),
            RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn move_new(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::other(
        "Atomic no-replace moves are unavailable on this platform.",
    ))
}

#[derive(Clone)]
struct Item {
    path: PathBuf,
    stamp: Stamp,
}

impl Item {
    fn read(root: &Path, path: &Path) -> io::Result<Self> {
        check_relative(path)?;
        Ok(Self {
            path: path.to_owned(),
            stamp: stamp(&local(root, path)?)?,
        })
    }

    fn verify(&self, root: &Path) -> io::Result<PathBuf> {
        let path = local(root, &self.path)?;
        if stamp(&path)? != self.stamp {
            return Err(invalid(
                "The source changed on disk. Refresh and try again.",
            ));
        }
        Ok(path)
    }
}

// Preflight the full tree before any write. Do not silently omit .git,
// junctions, hidden links or unreadable children when copying a folder.
fn enumerate(root: &Path, source: &Item) -> io::Result<Vec<Item>> {
    let mut items = vec![source.clone()];
    let mut next = 0;
    while next < items.len() {
        if items[next].stamp.directory {
            let path = items[next].path.clone();
            for entry in fs::read_dir(items[next].verify(root)?)? {
                if items.len() >= 20_000 {
                    return Err(invalid(
                        "This folder exceeds 20,000 entries. Use File Explorer instead.",
                    ));
                }
                items.push(Item::read(root, &path.join(entry?.file_name()))?);
            }
        }
        next += 1;
    }
    Ok(items)
}

// All Shell objects stay on the operation's STA worker. A failed or cancelled
// recycle is never retried as an ordinary deletion.
#[cfg(windows)]
mod recycle {
    use super::{Item, display_absolute, invalid};
    use std::{
        io,
        path::{Path, PathBuf},
    };
    use windows::{
        Win32::{
            Foundation::E_ABORT,
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            UI::Shell::{
                FOF_NO_CONNECTED_ELEMENTS, FOF_NOERRORUI, FOF_NORECURSEREPARSE,
                FOF_WANTNUKEWARNING, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation,
                IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
                IShellItem, SHCreateItemFromParsingName, TSF_DELETE_RECYCLE_IF_POSSIBLE,
            },
        },
        core::{HRESULT, HSTRING, PCWSTR, Result, implement},
    };

    #[implement(IFileOperationProgressSink)]
    struct OnlyRecycle {
        root: PathBuf,
        item: Item,
    }

    impl IFileOperationProgressSink_Impl for OnlyRecycle {
        fn PreDeleteItem(&self, flags: u32, _: Option<&IShellItem>) -> Result<()> {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0
                || self.item.verify(&self.root).is_err()
            {
                return Err(E_ABORT.into());
            }
            Ok(())
        }
        fn PostDeleteItem(
            &self,
            _: u32,
            _: Option<&IShellItem>,
            result: HRESULT,
            _: Option<&IShellItem>,
        ) -> Result<()> {
            result.ok()
        }
        fn PreRenameItem(&self, _: u32, _: Option<&IShellItem>, _: &PCWSTR) -> Result<()> {
            Err(E_ABORT.into())
        }
        fn PostRenameItem(
            &self,
            _: u32,
            _: Option<&IShellItem>,
            _: &PCWSTR,
            result: HRESULT,
            _: Option<&IShellItem>,
        ) -> Result<()> {
            result.ok()
        }
        fn PreMoveItem(
            &self,
            _: u32,
            _: Option<&IShellItem>,
            _: Option<&IShellItem>,
            _: &PCWSTR,
        ) -> Result<()> {
            Err(E_ABORT.into())
        }
        fn PostMoveItem(
            &self,
            _: u32,
            _: Option<&IShellItem>,
            _: Option<&IShellItem>,
            _: &PCWSTR,
            result: HRESULT,
            _: Option<&IShellItem>,
        ) -> Result<()> {
            result.ok()
        }
        fn PreCopyItem(
            &self,
            _: u32,
            _: Option<&IShellItem>,
            _: Option<&IShellItem>,
            _: &PCWSTR,
        ) -> Result<()> {
            Err(E_ABORT.into())
        }
        fn PostCopyItem(
            &self,
            _: u32,
            _: Option<&IShellItem>,
            _: Option<&IShellItem>,
            _: &PCWSTR,
            result: HRESULT,
            _: Option<&IShellItem>,
        ) -> Result<()> {
            result.ok()
        }
        fn PreNewItem(&self, _: u32, _: Option<&IShellItem>, _: &PCWSTR) -> Result<()> {
            Err(E_ABORT.into())
        }
        fn PostNewItem(
            &self,
            _: u32,
            _: Option<&IShellItem>,
            _: &PCWSTR,
            _: &PCWSTR,
            _: u32,
            result: HRESULT,
            _: Option<&IShellItem>,
        ) -> Result<()> {
            result.ok()
        }
        fn StartOperations(&self) -> Result<()> {
            Ok(())
        }
        fn FinishOperations(&self, result: HRESULT) -> Result<()> {
            result.ok()
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> Result<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> Result<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> Result<()> {
            Ok(())
        }
    }

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // Created only after successful initialization on this thread.
            unsafe { CoUninitialize() };
        }
    }

    fn perform(root: &Path, item: &Item, path: &str) -> Result<()> {
        // The path is an absolute, verified local drive path. Windows keeps
        // its normal warning UI. The per-item sink vetoes permanent deletion.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let _sta = Apartment;
            let operation: IFileOperation =
                CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            operation.SetOperationFlags(
                FOFX_RECYCLEONDELETE
                    | FOF_WANTNUKEWARNING
                    | FOF_NO_CONNECTED_ELEMENTS
                    | FOF_NORECURSEREPARSE
                    | FOFX_EARLYFAILURE
                    | FOF_NOERRORUI,
            )?;
            let file: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
            let sink: IFileOperationProgressSink = OnlyRecycle {
                root: root.to_owned(),
                item: item.clone(),
            }
            .into();
            operation.DeleteItem(&file, &sink)?;
            operation.PerformOperations()?;
            if operation.GetAnyOperationsAborted()?.as_bool() {
                return Err(E_ABORT.into());
            }
        }
        Ok(())
    }

    pub(super) fn run(root: &Path, item: &Item) -> io::Result<()> {
        let original = item.verify(root)?;
        let path = display_absolute(&original);
        if path.encode_utf16().count() >= 260 || Path::new(&path).canonicalize()? != original {
            return Err(invalid(
                "Windows cannot safely recycle this path. Use File Explorer.",
            ));
        }
        perform(root, item, &path).map_err(|_| {
            invalid("Recycle cancelled or unavailable. Check the file in File Explorer.")
        })?;
        if original.try_exists()? {
            return Err(invalid("The file is still present. Refresh File Explorer."));
        }
        Ok(())
    }

    #[test]
    fn permanent_delete_is_vetoed_without_invoking_the_shell() {
        let dir = super::tests::Fixture::new("veto");
        let guard = OnlyRecycle {
            root: dir.0.clone(),
            item: Item::read(&dir.0, Path::new("notes/a.txt")).unwrap(),
        };
        assert!(guard.PreDeleteItem(0, None).is_err());
        assert!(
            guard
                .PreDeleteItem(TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32, None)
                .is_ok()
        );
        std::fs::write(dir.0.join("notes/a.txt"), b"changed externally").unwrap();
        assert!(
            guard
                .PreDeleteItem(TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32, None)
                .is_err()
        );
    }
}

struct Request {
    action: Action,
    source: Item,
    target: PathBuf,
}

impl Request {
    fn run(&self, root: &Path) -> io::Result<()> {
        let source = self.source.verify(root)?;
        check_relative(&self.target)?;
        if self.action == Action::Recycle {
            if self.source.path != self.target {
                return Err(invalid("The selected file changed."));
            }
            enumerate(root, &self.source)?;
            #[cfg(windows)]
            return recycle::run(root, &self.source);
            #[cfg(not(windows))]
            return Err(invalid("Recycle Bin is only available on Windows."));
        }
        let parent = self
            .target
            .parent()
            .ok_or_else(|| invalid("Missing destination folder."))?;
        let destination = local(root, parent)?.join(self.target.file_name().unwrap());
        if destination.try_exists()? {
            return Err(invalid(
                "That name is already in use. Choose a different destination.",
            ));
        }
        if self.action.creates() {
            if self.source.path != parent || !self.source.stamp.directory {
                return Err(invalid("The destination folder has changed."));
            }
            if self.action == Action::File {
                File::create_new(destination)?;
            } else {
                fs::create_dir(destination)?;
            }
            return Ok(());
        }
        if within(&self.target, &self.source.path) {
            return Err(invalid("Choose a destination outside the source folder."));
        }
        let items = enumerate(root, &self.source)?;
        if self.action.moves() {
            self.source.verify(root)?;
            local(root, parent)?;
            return move_new(&source, &destination);
        }
        // A failed or interrupted copy must never look like a complete file.
        // Create an exclusive staging folder on the destination volume, then
        // atomically publish the verified payload without replacing anything.
        static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let staging = parent.join(format!(".rafu-copy-{}-{serial}", std::process::id()));
        let temp = local(root, parent)?.join(staging.file_name().unwrap());
        fs::create_dir(&temp)?;
        let identity = stamp(&temp)?.identity;
        let payload = staging.join("payload");
        let copy = (|| -> io::Result<()> {
            for item in &items {
                let input = item.verify(root)?;
                let relative = item.path.strip_prefix(&self.source.path).unwrap();
                let output = if relative.as_os_str().is_empty() {
                    payload.clone()
                } else {
                    payload.join(relative)
                };
                let path = local(root, output.parent().unwrap())?.join(output.file_name().unwrap());
                if item.stamp.directory {
                    fs::create_dir(path)?;
                } else {
                    let mut reader = File::open(&input)?;
                    let mut writer = File::create_new(&path)?;
                    let copied = io::copy(&mut reader, &mut writer)?;
                    writer.sync_all()?;
                    if copied != item.stamp.length || item.verify(root).is_err() {
                        return Err(invalid(
                            "Source changed during copying. Refresh and try again.",
                        ));
                    }
                }
            }
            self.source.verify(root)?;
            local(root, parent)?;
            move_new(&local(root, &payload)?, &destination)
        })();
        if local(root, &staging)
            .and_then(|p| stamp(&p))
            .is_ok_and(|s| s.identity == identity)
        {
            let _ = fs::remove_dir_all(&temp);
        }
        copy
    }
}

fn suggest_copy(path: &Path, directory: bool) -> String {
    if !directory && let (Some(stem), Some(ext)) = (path.file_stem(), path.extension()) {
        return format!(
            "{} - Copy.{}",
            stem.to_string_lossy(),
            ext.to_string_lossy()
        );
    }
    format!("{} - Copy", file_name(path))
}

struct Prompt {
    action: Action,
    item: Item,
    parent: PathBuf,
    name: String,
    error: String,
    focus: bool,
}

#[derive(Default)]
pub(super) struct Explorer {
    prompt: Option<Prompt>,
    clipboard: Option<Item>,
    task: Option<mpsc::Receiver<(Request, io::Result<()>)>>,
}

impl Explorer {
    pub(super) fn visible(&self) -> bool {
        self.task.is_some() || self.prompt.is_some()
    }
}

#[cfg(windows)]
fn reveal(path: &Path) -> io::Result<()> {
    let shell = std::env::var_os("WINDIR").ok_or_else(|| invalid("Windows folder unavailable."))?;
    std::process::Command::new(PathBuf::from(shell).join("explorer.exe"))
        .arg("/select,")
        .arg(display_absolute(path))
        .spawn()?;
    Ok(())
}

fn checked_file(root: &Path, path: &Path) -> io::Result<()> {
    check_relative(path)?;
    if !local(root, path)?.is_file() {
        return Err(invalid("Select an existing file inside this folder."));
    }
    Ok(())
}

impl App {
    pub(super) fn open_requested_file(&mut self, ctx: &Context, path: PathBuf) {
        if let Some(root) = &self.root {
            match checked_file(root, &path) {
                Ok(()) => self.open(ctx, path, false),
                Err(error) => self.status = error.to_string(),
            }
        }
    }

    pub(super) fn open_saved_window(&mut self, root: &Path, path: &Path) {
        let launch = checked_file(root, path).and_then(|()| {
            std::process::Command::new(std::env::current_exe()?)
                .arg("--open-file")
                .arg(root)
                .arg(path)
                .spawn()
        });
        if let Err(error) = launch {
            self.status = error.to_string();
        }
    }

    fn explorer_terminal(&mut self, ctx: &Context, dir: PathBuf) {
        if !dir.is_dir() {
            self.status = "Folder no longer exists.".into();
            return;
        }
        let index = self.board.cards.len();
        self.add(Content::Terminal(self.shell), String::new());
        if self.board.cards.len() > index {
            self.board.cards[index].terminal = Some(Terminal::start(&dir, self.shell, ctx));
            self.status = format!("Terminal opened in {}", display_absolute(&dir));
        }
    }

    pub(super) fn explorer_menu(&mut self, response: &Response, path: &Path, directory: bool) {
        response.context_menu(|ui| {
            let Some(root) = self.root.clone() else {
                return;
            };
            let parent = path.parent().unwrap_or(Path::new(""));
            let folder = if directory { path } else { parent };
            let clicked = |ui: &mut Ui, label: &str| {
                if ui.button(label).clicked() {
                    ui.close();
                    true
                } else {
                    false
                }
            };
            let mut action = None;
            if directory {
                if clicked(ui, "New file…") {
                    action = Some(Action::File);
                }
                if clicked(ui, "New folder…") {
                    action = Some(Action::Folder);
                }
            } else {
                if clicked(ui, "Open") {
                    self.open(ui.ctx(), path.into(), false);
                }
                if clicked(ui, "Open saved file in new window") {
                    self.open_saved_window(&root, path);
                }
                if clicked(ui, "Add to Ensemble") {
                    self.open(ui.ctx(), path.into(), true);
                }
            }
            if clicked(ui, "Open in terminal") {
                match local(&root, folder) {
                    Ok(dir) => self.explorer_terminal(ui.ctx(), dir),
                    Err(e) => self.status = e.to_string(),
                }
            }
            #[cfg(windows)]
            if clicked(ui, "Show in File Explorer")
                && let Err(e) = local(&root, path).and_then(|p| reveal(&p))
            {
                self.status = e.to_string();
            }
            ui.separator();
            if clicked(ui, "Copy relative path") {
                ui.ctx().copy_text(path.display().to_string());
            }
            if clicked(ui, "Copy full path") && check_relative(path).is_ok() {
                ui.ctx().copy_text(display_absolute(&root.join(path)));
            }
            ui.separator();
            if clicked(ui, "Copy in workspace") {
                match Item::read(&root, path) {
                    Ok(item) => {
                        self.explorer.clipboard = Some(item);
                        self.status = "Right-click another folder and choose Paste here.".into();
                    }
                    Err(e) => self.status = e.to_string(),
                }
            }
            if self.explorer.clipboard.is_some() && clicked(ui, "Paste here…") {
                action = Some(Action::Paste);
            }
            for (kind, label) in [
                (Action::Duplicate, "Duplicate…"),
                (Action::Rename, "Rename…"),
                (Action::Move, "Move to…"),
                #[cfg(windows)]
                (Action::Recycle, "Move to Recycle Bin…"),
            ] {
                if clicked(ui, label) {
                    action = Some(kind);
                }
            }
            let Some(action) = action else { return };
            let item = if action == Action::Paste {
                let Some(item) = self.explorer.clipboard.clone() else {
                    return;
                };
                item
            } else {
                match Item::read(&root, path) {
                    Ok(item) if item.stamp.directory == directory => item,
                    Ok(_) => {
                        self.status = "File type changed. Refresh Explorer.".into();
                        return;
                    }
                    Err(e) => {
                        self.status = e.to_string();
                        return;
                    }
                }
            };
            let target_dir = if action.creates() || action == Action::Paste {
                folder
            } else {
                parent
            };
            let name = match action {
                Action::File | Action::Folder => String::new(),
                Action::Move => path.display().to_string(),
                Action::Duplicate => suggest_copy(path, directory),
                Action::Paste if item.path.parent() == Some(target_dir) => {
                    suggest_copy(&item.path, item.stamp.directory)
                }
                _ => file_name(&item.path),
            };
            self.explorer.prompt = Some(Prompt {
                action,
                item,
                parent: target_dir.to_owned(),
                name,
                error: String::new(),
                focus: true,
            });
        });
    }

    fn protect_open_paths(&self, request: &Request) -> io::Result<()> {
        let source = &request.source;
        if self.saving_board || !self.tasks.is_empty() {
            return Err(invalid(
                "Wait for pending file operations to finish and try again.",
            ));
        }
        let affects = |p: &Path| {
            within(p, &request.target) || request.action.moves() && within(p, &source.path)
        };
        if self.docs.iter().any(|doc| affects(&doc.path))
            || self.media.viewer.as_ref().is_some_and(|(p, _)| affects(p))
        {
            return Err(invalid("Close the affected file tabs and previews first."));
        }
        if self.board_error
            || self.board.all_cards().any(|card| match &card.content {
                Content::File(path) | Content::Image(path) => affects(path),
                _ => false,
            })
        {
            return Err(invalid(
                "A saved Ensemble may reference this path. Resolve that reference first.",
            ));
        }
        if request.action.moves()
            && source.stamp.directory
            && self.board.all_cards().any(|card| {
                card.terminal
                    .as_ref()
                    .is_some_and(|terminal| terminal.end.is_none())
            })
        {
            return Err(invalid("Close running terminals before moving a folder."));
        }
        Ok(())
    }

    fn begin_explorer(&mut self, ctx: &Context, prompt: &Prompt) -> io::Result<()> {
        let root = self
            .root
            .clone()
            .ok_or_else(|| invalid("Open a workspace first."))?;
        let request = Request {
            target: if prompt.action == Action::Recycle {
                prompt.item.path.clone()
            } else {
                destination(&prompt.parent, &prompt.name, prompt.action)?
            },
            action: prompt.action,
            source: prompt.item.clone(),
        };
        self.protect_open_paths(&request)?;
        let (tx, rx) = mpsc::channel();
        self.explorer.task = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = request.run(&root);
            let _ = tx.send((request, result));
            ctx.request_repaint();
        });
        Ok(())
    }

    fn refresh_explorer(&mut self, ctx: &Context, request: &Request) {
        let old = &request.source.path;
        let source_parent = old.parent().unwrap_or(Path::new(""));
        let target_parent = request.target.parent().unwrap_or(Path::new(""));
        if request.action.moves() {
            self.expanded.retain(|p| !within(p, old));
            self.tree.retain(|p, _| !within(p, old));
            self.explorer.clipboard = None;
            self.load_folder(ctx, source_parent.into());
        }
        if !request.action.moves() || source_parent != target_parent {
            self.load_folder(ctx, target_parent.into());
        }
        if !target_parent.as_os_str().is_empty() {
            self.expanded.insert(target_parent.into());
        }
        self.palette.paths.clear();
        self.invalidate_search("Files changed. Run Find again.");
        self.changes = Default::default();
        if self.mode == Mode::Changes {
            self.git(ctx);
        }
    }

    pub(super) fn explorer_ui(&mut self, ctx: &Context) {
        if let Some(rx) = &self.explorer.task {
            match rx.try_recv() {
                Ok((request, result)) => {
                    self.explorer.task = None;
                    self.refresh_explorer(ctx, &request);
                    match result {
                        Ok(()) => {
                            self.status = format!(
                                "{} · {}",
                                request.action.label(),
                                request.target.display()
                            );
                            self.explorer.prompt = None;
                            if request.action == Action::File {
                                self.open(ctx, request.target, false);
                            }
                        }
                        Err(e) => {
                            if let Some(prompt) = &mut self.explorer.prompt {
                                prompt.error = e.to_string();
                                prompt.focus = true;
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.explorer.task = None;
                    self.explorer.prompt = None;
                    self.status = "File operation interrupted. Refresh Explorer.".into();
                }
            }
        }
        let Some(mut prompt) = self.explorer.prompt.take() else {
            return;
        };
        let mut submit = false;
        let mut cancel = false;
        Modal::new("explorer-action".into()).show(ctx, |ui| {
            ui.set_width(430.);
            ui.heading(prompt.action.label());
            ui.colored_label(secondary_color(), prompt.item.path.display().to_string());
            let busy = self.explorer.task.is_some();
            let mut accept_name = false;
            if prompt.action == Action::Recycle {
                ui.label("You can restore this item from the Windows Recycle Bin. Cancel if Windows asks to delete permanently.");
            } else {
            ui.label(if prompt.action == Action::Move {
                "Destination path from the workspace root, including the name"
            } else {
                "Name"
            });

            let response = ui.add_enabled(
                !busy,
                TextEdit::singleline(&mut prompt.name).desired_width(f32::INFINITY),
            ).named(if prompt.action == Action::Move {"Destination path"} else {"Name"});
            if std::mem::take(&mut prompt.focus) {
                response.request_focus();
            }
            if let Ok(target) = destination(&prompt.parent, &prompt.name, prompt.action) {
                ui.colored_label(secondary_color(), format!("To    {}", target.display()));
            }
                accept_name = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            }
            if !prompt.error.is_empty() {
                ui.colored_label(ui.visuals().error_fg_color, &prompt.error);
            }
            if busy {
                ui.spinner();
                ui.label("Checking workspace and applying changes…");
            } else {
                ui.horizontal(|ui| {
                    cancel = button(ui, "Cancel", false).clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape));
                    submit = primary(ui, prompt.action.label()).clicked()
                        || accept_name;
                });
            }
        });
        if cancel {
            return;
        }
        if submit && let Err(e) = self.begin_explorer(ctx, &prompt) {
            prompt.error = e.to_string();
            prompt.focus = true;
        }
        self.explorer.prompt = Some(prompt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) struct Fixture(pub(super) PathBuf);
    impl Fixture {
        pub(super) fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("rafu-explorer-{}-{name}", std::process::id()));
            fs::create_dir(&dir).unwrap();
            let root = dir.canonicalize().unwrap();
            fs::create_dir(root.join("notes")).unwrap();
            fs::write(root.join("notes/a.txt"), b"content").unwrap();
            Self(root)
        }

        fn request(&self, action: Action, source: &str, target: &str) -> Request {
            Request {
                action,
                source: Item::read(&self.0, Path::new(source)).unwrap(),
                target: target.into(),
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn detached_file_rejects_traversal_and_recycle_preflight_rejects_changed_targets() {
        let dir = Fixture::new("safe-window");
        assert!(checked_file(&dir.0, Path::new("notes/a.txt")).is_ok());
        for path in [
            "../notes/a.txt",
            "notes/../notes/a.txt",
            "notes",
            ".git/config",
            "",
        ] {
            assert!(checked_file(&dir.0, Path::new(path)).is_err());
        }
        assert!(checked_file(&dir.0, &dir.0.join("notes/a.txt")).is_err());
        let stale = dir.request(Action::Recycle, "notes/a.txt", "notes/a.txt");
        fs::write(dir.0.join("notes/a.txt"), b"changed externally").unwrap();
        assert!(stale.run(&dir.0).is_err());
        assert_eq!(
            fs::read(dir.0.join("notes/a.txt")).unwrap(),
            b"changed externally"
        );
    }

    #[test]
    fn reject_unsafe_or_reserved_destinations() {
        for name in [
            "notes/../file",
            "a//b",
            "/absolute",
            "C:\\root",
            "a:stream",
            ".git/HEAD",
            "notes/con.txt",
            "lpt²",
            "file.",
            "name ",
            "a*",
        ] {
            assert!(
                destination(Path::new(""), name, Action::Move).is_err(),
                "{name}"
            );
        }
        assert!(destination(Path::new("notes"), "dir/file", Action::Rename).is_err());
        assert_eq!(
            destination(Path::new("notes"), "new.txt", Action::Rename).unwrap(),
            Path::new("notes/new.txt")
        );
        assert!(within(Path::new("Src/code.rs"), Path::new("src")));
        assert!(!within(Path::new("src2/code.rs"), Path::new("src")));
    }

    #[test]
    fn new_file_duplicate_folder_and_move() {
        let dir = Fixture::new("copy");
        for (action, from, to) in [
            (Action::File, "notes", "notes/b.txt"),
            (Action::Folder, "notes", "notes/more"),
            (Action::Duplicate, "notes/a.txt", "notes/c.txt"),
            (Action::Rename, "notes/c.txt", "notes/new.txt"),
            (Action::Move, "notes/new.txt", "notes/more/new.txt"),
            (Action::Paste, "notes", "other"),
        ] {
            dir.request(action, from, to).run(&dir.0).unwrap();
        }
        assert!(dir.0.join("other/b.txt").is_file());
        assert_eq!(
            fs::read(dir.0.join("other/more/new.txt")).unwrap(),
            b"content"
        );
        assert!(!dir.0.join("notes/c.txt").exists());
        assert!(
            dir.request(Action::Move, "notes", "notes/more/child")
                .run(&dir.0)
                .is_err()
        );
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
    }

    #[test]
    fn reject_overwrites_changes_and_links() {
        let dir = Fixture::new("conflict");
        let existing = dir.0.join("keep.txt");
        fs::write(&existing, "protected").unwrap();
        let original = dir.0.join("notes/a.txt");
        assert!(move_new(&original, &existing).is_err());
        for action in [Action::Rename, Action::Duplicate, Action::Move] {
            assert!(
                dir.request(action, "notes/a.txt", "keep.txt")
                    .run(&dir.0)
                    .is_err()
            );
        }
        let stale = dir.request(Action::Rename, "notes/a.txt", "stale.txt");
        fs::write(&original, "new contents").unwrap();
        assert!(stale.run(&dir.0).is_err());
        assert_eq!(fs::read(&existing).unwrap(), b"protected");
        fs::hard_link(&existing, dir.0.join("notes/linked")).unwrap();
        assert!(Item::read(&dir.0, Path::new("notes/linked")).is_err());
        assert!(
            dir.request(Action::Duplicate, "notes", "copy")
                .run(&dir.0)
                .is_err()
        );
        assert!(!dir.0.join("copy").exists());
    }

    #[cfg(unix)]
    #[test]
    fn no_traversal_through_symlinks() {
        let dir = Fixture::new("links");
        std::os::unix::fs::symlink(&dir.0, dir.0.join("alias")).unwrap();
        assert!(Item::read(&dir.0, Path::new("alias/notes/a.txt")).is_err());
        assert!(
            dir.request(Action::Move, "notes/a.txt", "alias/b.txt")
                .run(&dir.0)
                .is_err()
        );
        assert!(!dir.0.join("b.txt").exists());
    }

    #[test]
    fn protect_open_or_pinned_descendants() {
        let dir = Fixture::new("open");
        let request = dir.request(Action::Move, "notes", "moved");
        let mut app = App::default();
        let path = PathBuf::from("notes/a.txt");
        app.docs
            .push(workspace::Document::new(path.clone(), "content".into()).unwrap());
        assert!(app.protect_open_paths(&request).is_err());
        app.docs.clear();
        assert!(app.protect_open_paths(&request).is_ok());
        app.add(Content::File(path), String::new());
        assert!(app.protect_open_paths(&request).is_err());
    }
}
