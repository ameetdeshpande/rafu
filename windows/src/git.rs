//! Workspace source control. Each explicit request owns short-lived Git
//! processes. All path arguments are literal, including names like ":(glob)*".
use crate::view::{
    accent_color, background_color, border_color, button, info_color, primary, secondary_color,
    success_color, text_color, tile_color,
};
use eframe::egui::*;
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub(crate) mod draft;

type Result<T> = std::result::Result<T, String>;
const LIMIT: usize = 8 * 1024 * 1024;

const GIT_MISSING: &str = "Git was not found outside this workspace. Install Git for Windows and select Refresh. If you changed PATH, restart Rafu.";
const OUTSIDE_REPO: &str =
    "This folder is outside a Git repository. Open a repository or initialize this folder.";
const FOLDER_MISSING: &str =
    "The workspace folder is unavailable. Reconnect the drive or open the folder again.";

// On Windows a bare executable can resolve beside the app or in the working
// directory. Search only absolute PATH entries and standard install locations.
// Recheck on Refresh so an installation can be found without restarting Rafu.
fn find_tool(
    folder: &Path,
    tool: &str,
    dirs: impl IntoIterator<Item = PathBuf>,
) -> Result<PathBuf> {
    let workspace = folder.canonicalize().map_err(|_| FOLDER_MISSING)?;
    if !workspace.is_dir() {
        return Err(FOLDER_MISSING.into());
    }
    let filename = format!("{tool}{}", std::env::consts::EXE_SUFFIX);
    for dir in dirs {
        if !dir.is_absolute() {
            continue;
        }
        let candidate = dir.join(&filename);
        if let Ok(target) = candidate.canonicalize()
            && target.is_file()
            && crate::agents::outside(&target, &workspace)
        {
            return Ok(target);
        }
    }
    Err(if tool == "gh" {
        "Install GitHub CLI outside this workspace and run gh auth login in a terminal."
    } else {
        GIT_MISSING
    }
    .into())
}

fn tool_path(folder: &Path, tool: &str) -> Result<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs = std::env::split_paths(&path);
    #[cfg(windows)]
    let dirs = dirs.chain(
        ["ProgramW6432", "ProgramFiles", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(|key| {
                let mut base = PathBuf::from(std::env::var_os(key)?);
                if key == "LOCALAPPDATA" {
                    base.push("Programs");
                }
                Some(base.join(if tool == "gh" {
                    "GitHub CLI"
                } else {
                    "Git/cmd"
                }))
            }),
    );
    find_tool(folder, tool, dirs)
}

struct Repo {
    dir: PathBuf,
    cancel: Arc<AtomicBool>,
}

impl Repo {
    fn git(&self, args: &[&str]) -> Result<String> {
        self.invoke(args, None)
    }

    fn invoke(&self, args: &[&str], stdin: Option<&[u8]>) -> Result<String> {
        let mut git = Command::new(tool_path(&self.dir, "git")?);
        git.args([
            "--no-pager",
            "--no-optional-locks",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "color.ui=false",
        ]);
        self.command(git, args, stdin)
    }

    fn github(&self, args: &[&str]) -> Result<String> {
        let mut gh = Command::new(tool_path(&self.dir, "gh")?);
        gh.env("GH_HOST", "github.com")
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env_remove("GH_REPO");
        self.command(gh, args, None)
    }

    fn account(&self) -> Result<String> {
        let answer = self.github(&["api", "--hostname", "github.com", "user", "--jq", ".login"])?;
        let login = answer.trim();
        if !valid_account(login) {
            return Err("Check your GitHub CLI login with gh auth status.".into());
        }
        Ok(login.to_owned())
    }

    fn command(&self, mut command: Command, args: &[&str], stdin: Option<&[u8]>) -> Result<String> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        let github = Path::new(command.get_program())
            .file_stem()
            .is_some_and(|s| s.eq_ignore_ascii_case(std::ffi::OsStr::new("gh")));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        for name in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_COMMON_DIR",
        ] {
            command.env_remove(name);
        }
        let mut child = command
            .current_dir(&self.dir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_MERGE_AUTOEDIT", "no")
            .env("GIT_EDITOR", "true")
            .env("LC_ALL", "C")
            .args(args)
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                if github {
                    "Install GitHub CLI and run gh auth login in a terminal.".into()
                } else if !self.dir.is_dir() {
                    FOLDER_MISSING.into()
                } else if e.kind() == std::io::ErrorKind::NotFound {
                    GIT_MISSING.into()
                } else {
                    format!("Cannot start Git. Check execute permissions and refresh. {e}")
                }
            })?;
        let mut stdout = child.stdout.take().unwrap();
        let mut stderr = child.stderr.take().unwrap();
        let output = thread::spawn(move || capture(&mut stdout, LIMIT));
        let errors = thread::spawn(move || capture(&mut stderr, 65536));
        let writer = stdin.map(|data| {
            let mut pipe = child.stdin.take().unwrap();
            let bytes = data.to_vec();
            thread::spawn(move || pipe.write_all(&bytes))
        });
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status;
            }
            if self.cancel.load(Ordering::Relaxed) || started.elapsed() > Duration::from_secs(120) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Git stopped. Refresh to check the current repository state.".into());
            }
            thread::sleep(Duration::from_millis(20));
        };
        let output = output.join().map_err(|_| "Git output worker stopped")??;
        let errors = errors.join().map_err(|_| "Git error worker stopped")??;
        // git diff --no-index signals "different" with exit status 1.
        if !status.success() && !(args.contains(&"--no-index") && status.code() == Some(1)) {
            if github {
                return Err(if args.first() == Some(&"api") {
                    "Could not read your GitHub account. Check gh auth status and connectivity."
                        .into()
                } else {
                    "GitHub publishing failed. Check the repository and origin before retrying."
                        .into()
                });
            }
            let message = String::from_utf8_lossy(&errors);
            // LC_ALL=C above makes this Git diagnostic independent of the UI locale.
            // A malformed .git file or directory must not enable Initialize.
            if args.first() == Some(&"rev-parse")
                && message
                    .lines()
                    .any(|line| line.starts_with("fatal: not a git repository ("))
                && !self.dir.join(".git").try_exists().unwrap_or(true)
            {
                return Err(OUTSIDE_REPO.into());
            }
            let safe = message
                .lines()
                .find(|s| !s.contains("://") && !s.contains('@') && !s.trim().is_empty());
            return Err(safe
                .unwrap_or("Git failed. Check access, credentials and branch state.")
                .chars()
                .take(240)
                .collect());
        }
        if let Some(writer) = writer {
            writer
                .join()
                .map_err(|_| "Git input worker stopped")?
                .map_err(|e| e.to_string())?;
        }
        String::from_utf8(output).map_err(|_| {
            "Git returned non-UTF-8 data. Open the file in a compatible editor.".into()
        })
    }

    fn initialize(&self) -> Result<()> {
        if self.dir.join(".git").try_exists().unwrap_or(true)
            || !matches!(self.git(&["rev-parse", "--git-dir"]), Err(e) if e == OUTSIDE_REPO)
        {
            return Err(
                "Could not verify a new repository location. Refresh and check Git.".into(),
            );
        }
        self.git(&["init"])?;
        Ok(())
    }

    fn status(&self) -> Result<Status> {
        let output = self.git(&[
            "status",
            "--porcelain=v2",
            "--branch",
            "--no-renames",
            "-uall",
            "-z",
        ])?;
        let mut status = parse_status(&output)?;
        let metadata = self.git(&["rev-parse", "--absolute-git-dir"])?;
        let dir = Path::new(metadata.trim_end_matches(['\r', '\n']));
        status.merging = dir.join("MERGE_HEAD").is_file();
        status.rebasing = dir.join("rebase-merge").is_dir() || dir.join("rebase-apply").is_dir();
        Ok(status)
    }

    fn patch(&self, change: &Change) -> Result<String> {
        let mut args = vec!["diff", "--no-ext-diff", "--no-textconv", "--no-renames"];
        if change.staged {
            args.push("--cached");
        }
        if change.code == '?' {
            args.extend(["--no-index", "--", "/dev/null"]);
        } else {
            args.push("--");
        }
        args.push(&change.path);
        self.git(&args)
    }

    fn preview(&self, source: &Source) -> Result<Preview> {
        let raw = match source {
            Source::File(change) => self.patch(change)?,
            Source::Commit(id) => self.git(&[
                "show",
                "--no-ext-diff",
                "--no-textconv",
                "--format=medium",
                "--stat",
                "--patch",
                id,
                "--",
            ])?,
            Source::Stash(id) => self.git(&[
                "stash",
                "show",
                "-p",
                "--no-ext-diff",
                "--no-textconv",
                "-u",
                id,
            ])?,
            Source::Graph(limit) => self.git(&[
                "log",
                "--graph",
                "--all",
                "--decorate=short",
                "--date-order",
                "--format=%h%d %s · %an, %as",
                &format!("--max-count={limit}"),
                "--",
            ])?,
            Source::FileHistory(path) => self.git(&[
                "log",
                "--follow",
                "--max-count=50",
                "--patch",
                "--no-ext-diff",
                "--no-textconv",
                "--",
                path,
            ])?,
            Source::Blame(path) => self.git(&["blame", "--date=short", "--", path])?,
            Source::Compare(branch) => self.git(&[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "HEAD",
                &format!("refs/heads/{branch}"),
                "--",
            ])?,
        };
        Preview::parse(raw)
    }

    fn stashes(&self) -> Result<Vec<Revision>> {
        revisions(&self.git(&["stash", "list", "-z", "--format=%H%x00%as%x00%an%x00%s"])?)
    }

    fn draft_patch(&self, expected: &Status) -> Result<String> {
        let current = self.status()?;
        if current.staged.is_empty()
            || current.staged != expected.staged
            || current.oid != expected.oid
        {
            return Err("Review the staged files again before drafting.".into());
        }
        let patch = self.git(&[
            "diff",
            "--cached",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--",
        ])?;
        if patch.len() > draft::MAX_PATCH {
            return Err("Staged diff exceeds 64 KiB. Select fewer files or hunks to draft.".into());
        }
        Ok(patch)
    }

    fn worktrees(&self) -> Result<Vec<Worktree>> {
        let root = self.git(&["rev-parse", "--show-toplevel"])?;
        let output = self.git(&["worktree", "list", "--porcelain", "-z"])?;
        parse_worktrees(&output, root.trim_end_matches(['\r', '\n']))
    }

    fn check_branch(&self, branch: &str) -> Result<()> {
        if branch.starts_with('-') || branch.contains("@{") || branch.trim().is_empty() {
            return Err("Choose a valid branch name.".into());
        }
        self.git(&["check-ref-format", "--branch", branch])?;
        Ok(())
    }

    fn load(&self, page: Page, limit: usize) -> Result<Snapshot> {
        let status = self.status()?;
        let mut data = Snapshot {
            status,
            ..Default::default()
        };
        match page {
            Page::Changes => {}
            Page::History if !data.status.unborn() => {
                data.revisions = revisions(&self.git(&[
                    "log",
                    "-z",
                    "--date-order",
                    "--format=%H%x00%as%x00%an%x00%s",
                    &format!("--max-count={limit}"),
                    "--",
                ])?)?
            }
            Page::History => {}
            Page::Stash => data.revisions = self.stashes()?,
            Page::Branches => {
                data.branches = self
                    .git(&[
                        "for-each-ref",
                        "--sort=-committerdate",
                        "--format=%(refname:strip=2)",
                        "refs/heads",
                    ])?
                    .lines()
                    .map(str::to_owned)
                    .collect();
                data.remotes = self.git(&["remote"])?.lines().map(str::to_owned).collect();
            }
            Page::Worktrees => data.worktrees = self.worktrees()?,
        }
        Ok(data)
    }

    fn execute(&self, action: &Action, expected: &Status) -> Result<()> {
        let current = self.status()?;
        if current.oid != expected.oid
            || current.branch != expected.branch
            || current.upstream != expected.upstream
            || current.merging != expected.merging
            || current.rebasing != expected.rebasing
        {
            return Err("The branch changed. Review the refreshed state.".into());
        }
        if matches!(
            action,
            Action::Switch(_)
                | Action::Create(_)
                | Action::Merge(_)
                | Action::Pull(_)
                | Action::Pop(..)
                | Action::Apply(_)
        ) && (!current.changes.is_empty() || current.merging || current.rebasing)
        {
            return Err("Commit or stash local changes first.".into());
        }
        match action {
            Action::StageAll | Action::UnstageAll => {
                if current.changes != expected.changes
                    || current.staged != expected.staged
                    || current.changes.iter().any(|change| change.code == '!')
                {
                    return Err("Review updated files and resolve conflicts first.".into());
                }
                if matches!(action, Action::StageAll) {
                    self.git(&["add", "-A", "--", "."])?;
                } else if current.unborn() {
                    self.git(&["rm", "-r", "--cached", "--", "."])?;
                } else {
                    self.git(&["restore", "--staged", "--", "."])?;
                }
            }
            Action::Toggle(change) => {
                if !current.changes.contains(change) {
                    return Err("The file status changed. Refresh and try again.".into());
                }
                if change.staged {
                    if current.unborn() {
                        self.git(&["rm", "--cached", "--", &change.path])?;
                    } else {
                        self.git(&["restore", "--staged", "--", &change.path])?;
                    }
                } else {
                    self.git(&["add", "--", &change.path])?;
                }
            }
            Action::Hunk(change, index, patch) => {
                // A working file can change while still marked M. Applying the
                // previous bytes to the index would resurrect stale text.
                if change.code != 'M'
                    || !current.changes.contains(change)
                    || self
                        .preview(&Source::File(change.clone()))?
                        .hunk(*index)
                        .as_ref()
                        != Some(patch)
                {
                    return Err(
                        "The diff changed. Select the file and review the hunk again.".into(),
                    );
                }
                let mut args = vec!["apply", "--cached", "--whitespace=nowarn"];
                if change.staged {
                    args.push("--reverse");
                }
                args.push("-");
                self.invoke(&args, Some(patch.as_bytes()))?;
            }
            Action::Commit(message) => {
                if current.staged != expected.staged
                    || current.staged.is_empty() && !current.merging
                    || current.rebasing
                {
                    return Err("The index changed. Review staged files before committing.".into());
                }
                self.invoke(&["commit", "-F", "-"], Some(message.as_bytes()))?;
            }
            Action::Create(branch) => {
                self.check_branch(branch)?;
                self.git(&["switch", "-c", branch])?;
            }
            Action::Switch(branch) => {
                self.git(&["switch", "--no-guess", "--", branch])?;
            }
            Action::Merge(branch) => {
                self.git(&[
                    "merge",
                    "--no-edit",
                    "--no-autostash",
                    "--",
                    &format!("refs/heads/{branch}"),
                ])?;
            }
            Action::Fetch(remote) => {
                self.git(&["fetch", "--", remote])?;
            }
            Action::FetchAll => {
                self.git(&["fetch", "--all"])?;
            }
            Action::Pull(style) => {
                self.git(match style {
                    PullStyle::FastForward => {
                        &["pull", "--ff-only", "--no-rebase", "--no-autostash"]
                    }
                    PullStyle::Merge => {
                        &["pull", "--ff", "--no-rebase", "--no-autostash", "--no-edit"]
                    }
                    PullStyle::Rebase => &["pull", "--rebase", "--no-autostash"],
                })?;
            }
            Action::ContinueRebase => {
                if !current.rebasing
                    || current.staged != expected.staged
                    || current.changes.iter().any(|c| !c.staged)
                {
                    return Err(
                        "Resolve and stage all changes before continuing the rebase.".into(),
                    );
                }
                self.git(&["rebase", "--continue"])?;
            }
            Action::Push(remote) => {
                let reference = format!("refs/heads/{}", current.branch);
                self.git(&[
                    "push",
                    "--set-upstream",
                    "--",
                    remote,
                    &format!("{reference}:{reference}"),
                ])?;
            }
            Action::Publish(publication) => {
                if current.unborn()
                    || current.branch == "(detached)"
                    || self.git(&["remote"])?.lines().any(|s| s == "origin")
                    || self.account()? != publication.account
                {
                    return Err(
                        "The GitHub account, branch or remote changed. Review publishing again."
                            .into(),
                    );
                }
                let destination = publication.destination();
                self.github(&publication.args(&destination))?;
            }
            Action::Stash(message, include) => {
                let mut args = vec!["stash", "push"];
                if *include {
                    args.push("--include-untracked");
                }
                if !message.is_empty() {
                    args.extend(["-m", message]);
                }
                self.git(&args)?;
            }
            Action::Apply(id) => {
                self.git(&["stash", "apply", id])?;
            }
            Action::AddWorktree(path, branch, existing) => {
                self.check_branch(branch)?;
                let dir = Path::new(path);
                if !dir.is_absolute() || dir.try_exists().unwrap_or(true) {
                    return Err("Choose an absolute path for a new folder.".into());
                }
                if *existing {
                    self.git(&[
                        "show-ref",
                        "--verify",
                        "--quiet",
                        &format!("refs/heads/{branch}"),
                    ])?;
                    self.git(&["worktree", "add", "--", path, branch])?;
                } else {
                    self.git(&["worktree", "add", "-b", branch, "--", path, "HEAD"])?;
                }
            }
            Action::RemoveWorktree(tree) => {
                if !tree.removable() || !self.worktrees()?.contains(tree) {
                    return Err("The worktree changed. Review the refreshed list.".into());
                }
                if !self
                    .git(&[
                        "-C",
                        &tree.path,
                        "status",
                        "--porcelain",
                        "--ignored",
                        "-uall",
                    ])?
                    .is_empty()
                {
                    return Err(
                        "Save or move all changes, including ignored files, before removal.".into(),
                    );
                }
                self.git(&["worktree", "remove", "--", &tree.path])?;
            }
            Action::Drop(index, id) | Action::Pop(index, id) => {
                if self.stashes()?.get(*index).map(|s| &s.id) != Some(id) {
                    return Err("The stash list changed. Select the entry again.".into());
                }
                let operation = if matches!(action, Action::Pop(..)) {
                    "pop"
                } else {
                    "drop"
                };
                self.git(&["stash", operation, &format!("stash@{{{index}}}")])?;
            }
        }
        Ok(())
    }
}

fn capture(reader: &mut impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    reader
        .take((limit + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err("Git output exceeds the display limit. Narrow the selection.".into());
    }
    Ok(bytes)
}

#[derive(Clone, Debug, PartialEq)]
struct Change {
    path: String,
    code: char,
    staged: bool,
}

#[derive(Clone, Default)]
struct Status {
    merging: bool,
    rebasing: bool,
    branch: String,
    oid: String,
    upstream: String,
    divergence: String,
    changes: Vec<Change>,
    staged: Vec<(String, String)>,
}
impl Status {
    fn unborn(&self) -> bool {
        self.oid == "(initial)"
    }
}

fn parse_status(output: &str) -> Result<Status> {
    let mut status = Status::default();
    for entry in output.split_terminator('\0') {
        if let Some(header) = entry.strip_prefix("# ") {
            match header.split_once(' ') {
                Some(("branch.head", branch)) => status.branch = branch.into(),
                Some(("branch.oid", oid)) => status.oid = oid.into(),
                Some(("branch.upstream", upstream)) => status.upstream = upstream.into(),
                Some(("branch.ab", counts)) => status.divergence = counts.into(),
                _ => {}
            }
        } else if let Some(path) = entry.strip_prefix("? ") {
            status.changes.push(Change {
                path: path.into(),
                code: '?',
                staged: false,
            });
        } else if entry.starts_with("u ") {
            let path = entry
                .splitn(11, ' ')
                .nth(10)
                .ok_or("Invalid conflict record")?;
            status.changes.push(Change {
                path: path.into(),
                code: '!',
                staged: false,
            });
        } else if entry.starts_with("1 ") {
            let parts: Vec<_> = entry.splitn(9, ' ').collect();
            if parts.len() != 9 || parts[1].len() != 2 {
                return Err("Invalid Git status".into());
            }
            for (i, code) in parts[1].chars().enumerate() {
                if code == '.' {
                    continue;
                }
                let path = parts[8].to_owned();
                if i == 0 {
                    status
                        .staged
                        .push((path.clone(), format!("{code} {} {}", parts[4], parts[7])));
                }
                status.changes.push(Change {
                    path,
                    code,
                    staged: i == 0,
                });
            }
        } else {
            return Err("Unsupported Git status entry".into());
        }
    }
    status.changes.sort_by_key(|c| !c.staged);
    Ok(status)
}

// A stale or incomplete record must never be used to remove a folder.
#[derive(Clone, Default, PartialEq)]
struct Worktree {
    path: String,
    branch: String,
    oid: String,
    main: bool,
    current: bool,
    locked: bool,
    prunable: bool,
}

impl Worktree {
    fn removable(&self) -> bool {
        !self.main
            && !self.current
            && !self.locked
            && !self.prunable
            && !self.branch.is_empty()
            && !self.oid.is_empty()
            && Path::new(&self.path).is_absolute()
    }
}

fn parse_worktrees(output: &str, root: &str) -> Result<Vec<Worktree>> {
    let mut trees = vec![];
    for record in output.split("\0\0").filter(|s| !s.is_empty()) {
        let mut lines = record.split('\0');
        let path = lines
            .next()
            .and_then(|s| s.strip_prefix("worktree "))
            .ok_or("Invalid Git worktree record")?;
        let mut tree = Worktree {
            path: path.into(),
            current: Path::new(path) == Path::new(root),
            main: trees.is_empty(),
            ..Default::default()
        };
        for line in lines {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "branch" => tree.branch = value.trim_start_matches("refs/heads/").to_owned(),
                "HEAD" => tree.oid = value.to_owned(),
                "prunable" => tree.prunable = true,
                "locked" => tree.locked = true,
                _ => {}
            }
        }
        trees.push(tree);
    }
    if !trees.iter().any(|tree| tree.current) {
        return Err("Cannot identify the current worktree.".into());
    }
    Ok(trees)
}

fn commit_warning(path: &str) -> Option<&'static str> {
    let lower = path.to_lowercase();
    let mut parts = lower.split('/');
    let file = parts.next_back()?;
    let extension = file
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .unwrap_or_default();
    if matches!(
        file,
        ".env" | "id_rsa" | "id_dsa" | "id_ed25519" | "id_ecdsa" | "credentials.json"
    ) || file.starts_with(".env.")
        && !matches!(file, ".env.example" | ".env.sample" | ".env.template")
        || matches!(extension, "pem" | "key" | "p12" | "pfx" | "keystore")
    {
        Some("May contain secrets")
    } else if parts
        .clone()
        .any(|dir| matches!(dir, "node_modules" | ".venv" | "venv" | "vendor" | "pods"))
    {
        Some("Vendored dependency")
    } else if parts.any(|dir| {
        matches!(
            dir,
            "dist" | "build" | ".build" | "target" | "out" | "__pycache__"
        )
    }) || matches!(extension, "pyc" | "o" | "class")
    {
        Some("Build output")
    } else if matches!(file, ".ds_store" | "thumbs.db" | "desktop.ini") {
        Some("System file")
    } else {
        None
    }
}

#[derive(Clone)]
struct Revision {
    id: String,
    date: String,
    author: String,
    title: String,
}

fn revisions(output: &str) -> Result<Vec<Revision>> {
    let mut fields = output.split_terminator('\0');
    let mut entries = vec![];
    while let Some(id) = fields.next() {
        if id.len() < 8 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid Git object ID".into());
        }
        let mut field = || {
            fields
                .next()
                .map(str::to_owned)
                .ok_or("Incomplete Git revision")
        };
        entries.push(Revision {
            id: id.to_owned(),
            date: field()?,
            author: field()?,
            title: field()?,
        });
    }
    Ok(entries)
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Changes,
    History,
    Branches,
    Stash,
    Worktrees,
}

#[derive(Default)]
struct Snapshot {
    prefix: PathBuf,
    status: Status,
    revisions: Vec<Revision>,
    branches: Vec<String>,
    remotes: Vec<String>,
    worktrees: Vec<Worktree>,
}

#[derive(Clone, PartialEq)]
enum Source {
    File(Change),
    Commit(String),
    Blame(String),
    Graph(usize),
    FileHistory(String),
    Compare(String),
    Stash(String),
}

fn valid_account(account: &str) -> bool {
    !account.is_empty()
        && account.len() <= 100
        && account.as_bytes()[0].is_ascii_alphanumeric()
        && account
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !matches!(name, "." | "..")
        && !name.starts_with('-')
        && !name.ends_with(".git")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

struct Publication {
    account: String,
    name: String,
    public: bool,
}

impl Publication {
    fn destination(&self) -> String {
        format!("{}/{}", self.account, self.name)
    }
    fn args<'a>(&self, destination: &'a str) -> [&'a str; 9] {
        [
            "repo",
            "create",
            destination,
            "--source",
            ".",
            if self.public { "--public" } else { "--private" },
            "--remote",
            "origin",
            "--push",
        ]
    }
}

#[derive(Clone, Copy)]
enum PullStyle {
    FastForward,
    Merge,
    Rebase,
}

enum Action {
    StageAll,
    UnstageAll,
    AddWorktree(String, String, bool),
    RemoveWorktree(Worktree),
    Pop(usize, String),
    Publish(Publication),
    Toggle(Change),
    Hunk(Change, usize, String),
    Commit(String),
    Create(String),
    Switch(String),
    Merge(String),
    Fetch(String),
    FetchAll,
    Pull(PullStyle),
    ContinueRebase,
    Push(String),
    Stash(String, bool),
    Apply(String),
    Drop(usize, String),
}

impl Action {
    fn description(&self, branch: &str) -> String {
        match self {
            Self::Toggle(change) if change.code == '!' => format!(
                "Mark {} resolved using the current file contents",
                change.path
            ),
            Self::Toggle(change) | Self::Hunk(change, ..) => {
                if change.staged {
                    "Unstage changes".into()
                } else {
                    "Stage changes".into()
                }
            }
            Self::StageAll => {
                "Stage changes and untracked files across the entire repository".into()
            }
            Self::UnstageAll => {
                "Unstage every file across the entire repository, including partial selections"
                    .into()
            }
            Self::AddWorktree(path, name, existing) => format!(
                "Check out {} branch {name} in a new worktree at {path}",
                if *existing { "existing" } else { "a new" }
            ),
            Self::RemoveWorktree(tree) => format!(
                "Delete the worktree folder {} from disk and keep branch {}",
                tree.path, tree.branch
            ),
            Self::Pop(i, _) => format!("Apply stash {i} and remove the stash if successful"),
            Self::Publish(publication) => format!(
                "Create the {} repository github.com/{}, add origin, and upload the full committed history of branch {branch}",
                if publication.public {
                    "PUBLIC"
                } else {
                    "private"
                },
                publication.destination()
            ),
            Self::Commit(_) => format!("Commit all staged files on {branch}"),
            Self::Create(name) => format!("Create and switch to {name}"),
            Self::Switch(name) => format!("Switch to {name}"),
            Self::Merge(name) => {
                format!("Merge {name} into {branch}. A conflict may require manual resolution")
            }
            Self::Fetch(remote) => format!("Fetch from {remote}"),
            Self::FetchAll => "Fetch from all configured remotes".into(),
            Self::Pull(PullStyle::FastForward) => {
                format!("Fast-forward {branch} from its upstream")
            }
            Self::Pull(PullStyle::Merge) => format!(
                "Pull from upstream and merge into {branch}. This can create a merge commit or require conflict resolution"
            ),
            Self::Pull(PullStyle::Rebase) => format!(
                "Pull and rebase {branch} onto its upstream. This rewrites local commits and can require conflict resolution"
            ),
            Self::ContinueRebase => "Continue the rebase with the staged resolution".into(),

            Self::Push(remote) => {
                format!("Push {branch} to {remote}/{branch} and set it as upstream")
            }
            Self::Stash(_, true) => "Stash tracked and untracked files".into(),
            Self::Stash(_, false) => "Stash tracked changes".into(),
            Self::Apply(id) => format!("Apply stash {} and keep the stash", &id[..8]),
            Self::Drop(i, _) => format!("Permanently delete stash {i}"),
        }
    }
}

// Keep the patch bytes intact, including CRLF and Git's no-newline marker.
// Rows point into the original string. The two sides share one scroll area.
#[derive(Default)]
struct Row {
    left: Option<(usize, u32)>,
    right: Option<(usize, u32)>,
    header: Option<usize>,
}

struct Preview {
    raw: String,
    lines: Vec<usize>,
    rows: Vec<Row>,
    hunks: Vec<usize>,
}

impl Preview {
    fn parse(raw: String) -> Result<Self> {
        let mut preview = Self {
            raw,
            lines: vec![],
            rows: vec![],
            hunks: vec![],
        };
        let mut offset = 0;
        let mut old = 0u32;
        let mut new = 0u32;
        let mut in_hunk = false;
        let mut deletions = std::collections::VecDeque::new();
        for (idx, line) in preview.raw.split_inclusive('\n').enumerate() {
            if idx >= 100_000 {
                return Err("Diff exceeds 100,000 lines. Select a smaller file.".into());
            }
            preview.lines.push(offset);
            offset += line.len();
            if line.starts_with("@@ ") {
                let mut nums = line.split_ascii_whitespace().skip(1).map(|field| {
                    field
                        .get(1..)
                        .and_then(|part| part.split(',').next()?.parse::<u32>().ok())
                        .unwrap_or(0)
                });
                old = nums.next().unwrap_or(0);
                new = nums.next().unwrap_or(0);
                preview.hunks.push(idx);
                in_hunk = true;
            } else if in_hunk && line.starts_with('-') {
                deletions.push_back(preview.rows.len());
                preview.rows.push(Row {
                    left: Some((idx, old)),
                    ..Default::default()
                });
                old = old.saturating_add(1);
                continue;
            } else if in_hunk && line.starts_with('+') {
                let right = Some((idx, new));
                if let Some(row) = deletions.pop_front() {
                    preview.rows[row].right = right;
                } else {
                    preview.rows.push(Row {
                        right,
                        ..Default::default()
                    });
                }
                new = new.saturating_add(1);
                continue;
            } else if in_hunk && line.starts_with(' ') {
                deletions.clear();
                preview.rows.push(Row {
                    left: Some((idx, old)),
                    right: Some((idx, new)),
                    header: None,
                });
                old = old.saturating_add(1);
                new = new.saturating_add(1);
                continue;
            } else if line.starts_with("diff --git ") {
                in_hunk = false;
            }
            deletions.clear();
            preview.rows.push(Row {
                header: Some(idx),
                ..Default::default()
            });
        }
        preview.lines.push(offset);
        Ok(preview)
    }

    fn line(&self, i: usize) -> &str {
        self.raw[self.lines[i]..self.lines[i + 1]].trim_end_matches(['\r', '\n'])
    }

    fn hunk(&self, index: usize) -> Option<String> {
        let start = *self.hunks.get(index)?;
        let end = self
            .hunks
            .get(index + 1)
            .map_or(self.raw.len(), |i| self.lines[*i]);
        let mut out = self.raw[..self.lines[self.hunks[0]]].to_owned();
        out.push_str(&self.raw[self.lines[start]..end]);
        Some(out)
    }
}

fn changed_span<'a>(s: &'a str, other: &str) -> (&'a str, &'a str, &'a str) {
    let prefix: usize = s
        .chars()
        .zip(other.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    let suffix: usize = s[prefix..]
        .chars()
        .rev()
        .zip(other[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    (
        &s[..prefix],
        &s[prefix..s.len() - suffix],
        &s[s.len() - suffix..],
    )
}

const RED: Color32 = Color32::from_rgb(248, 149, 153);

fn draw_side(
    ui: &Ui,
    rect: Rect,
    preview: &Preview,
    item: Option<(usize, u32)>,
    other: Option<(usize, u32)>,
    added: bool,
) {
    let Some((idx, n)) = item else { return };
    let line = preview.line(idx);
    let changed = !line.starts_with(' ');
    let paint = ui.painter_at(rect);
    let (color, back) = if added {
        (
            success_color(),
            background_color().lerp_to_gamma(success_color(), 0.12),
        )
    } else {
        (RED, background_color().lerp_to_gamma(RED, 0.12))
    };
    if changed {
        paint.rect_filled(rect, 0, back);
    }
    let font = FontId::monospace(12.);
    paint.text(
        rect.left_center() + vec2(45., 0.),
        Align2::RIGHT_CENTER,
        n,
        font.clone(),
        secondary_color(),
    );
    let text = line.chars().take(1000).collect::<String>();
    let (before, mid, after) = if let Some((peer, _)) = other
        && idx != peer
    {
        changed_span(&text, preview.line(peer))
    } else {
        (text.as_str(), "", "")
    };
    let mut job = text::LayoutJob::default();
    for (s, highlight) in [(before, false), (mid, true), (after, false)] {
        if s.is_empty() {
            continue;
        }
        job.append(
            s,
            0.,
            TextFormat {
                font_id: font.clone(),
                color: if changed { color } else { text_color() },
                background: if highlight {
                    color.gamma_multiply(0.16)
                } else {
                    Color32::TRANSPARENT
                },
                ..Default::default()
            },
        );
    }
    let galley = paint.layout_job(job);
    paint.galley(rect.left_top() + vec2(51., 2.), galley, text_color());
}

fn draw_preview(ui: &mut Ui, source: &Source, preview: &Preview, unified: bool) -> Option<Action> {
    let mut action = None;
    let count = if unified {
        preview.lines.len() - 1
    } else {
        preview.rows.len()
    };
    if count == 0 {
        ui.colored_label(secondary_color(), "No text differences.");
        return None;
    }
    let width = ui.available_width();
    let height = 21.;
    ui.spacing_mut().item_spacing.y = 0.;
    ScrollArea::both()
        .id_salt("git-diff")
        .auto_shrink([false, false])
        .show_rows(ui, height, count, |ui, range| {
            let max_chars = range
                .clone()
                .map(|i| {
                    if unified {
                        return preview.line(i).len();
                    }
                    let row = &preview.rows[i];
                    [row.left, row.right]
                        .into_iter()
                        .flatten()
                        .map(|(idx, _)| preview.line(idx).len())
                        .max()
                        .unwrap_or(0)
                })
                .max()
                .unwrap_or(0)
                .min(1000);
            let line_width =
                width.max((max_chars as f32 * 7.6 + 60.) * if unified { 1. } else { 2. });
            for i in range {
                let (rect, _) = ui.allocate_exact_size(vec2(line_width, height), Sense::hover());
                let header = if unified {
                    Some(i)
                } else {
                    preview.rows[i].header
                };
                if let Some(idx) = header {
                    let line = preview.line(idx);
                    let mut x = 6.;
                    if line.starts_with("@@ ") || line.starts_with("diff --git ") {
                        ui.painter().rect_filled(rect, 0, tile_color());
                    }
                    if let Source::File(change) = source
                        && change.code == 'M'
                        && let Ok(hunk) = preview.hunks.binary_search(&idx)
                    {
                        let target = Rect::from_min_size(rect.min, vec2(108., height));
                        let label = if change.staged {
                            "Unstage hunk"
                        } else {
                            "Stage hunk"
                        };
                        if ui
                            .put(
                                target,
                                Button::new(RichText::new(label).size(12.).color(accent_color())),
                            )
                            .clicked()
                            && let Some(patch) = preview.hunk(hunk)
                        {
                            action = Some(Action::Hunk(change.clone(), hunk, patch));
                        }
                        x = 114.;
                    }
                    let color = match line.as_bytes().first() {
                        Some(b'+') => success_color(),
                        Some(b'-') => RED,
                        Some(b'@') => info_color(),
                        _ => text_color(),
                    };
                    ui.painter_at(rect).text(
                        rect.left_center() + vec2(x, 0.),
                        Align2::LEFT_CENTER,
                        line.chars().take(1500).collect::<String>(),
                        FontId::monospace(12.),
                        color,
                    );
                } else {
                    let row = &preview.rows[i];
                    let half = width / 2.;
                    // Keep the column divider fixed while scrolling long lines.
                    let center = ui.clip_rect().left() + half;
                    let left = rect.with_max_x(center);
                    let right = rect.translate(vec2(half, 0.));
                    draw_side(ui, left, preview, row.left, row.right, false);
                    ui.scope(|ui| {
                        ui.set_clip_rect(ui.clip_rect().with_min_x(center));
                        draw_side(ui, right, preview, row.right, row.left, true);
                    });
                    ui.painter().line_segment(
                        [pos2(center, rect.top()), pos2(center, rect.bottom())],
                        Stroke::new(1_f32, border_color()),
                    );
                }
            }
        });
    action
}

enum Job {
    Initialize,
    PrepareDraft,
    ReviewPublish(String, bool),
    Load,
    View(Source),
    Run(Action),
}

struct Reply {
    draft: Option<String>,
    confirmation: Option<Action>,
    snapshot: Option<Snapshot>,
    view: Option<(Source, Preview)>,
    notice: Result<String>,
}

struct Task {
    loading: bool,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Reply>,
}

impl Drop for Task {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Git {
    root: PathBuf,
    page: Page,
    snapshot: Snapshot,
    view: Option<(Source, Preview)>,
    task: Option<Task>,
    confirm: Option<Action>,
    notice: String,
    error: bool,
    unified: bool,
    message: String,
    draft: Option<draft::Session>,
    repository_name: String,
    public: bool,
    stash_message: String,
    include_untracked: bool,
    branch: String,
    tree_path: String,
    existing_branch: bool,
    remote: String,
    filter: String,
    history_limit: usize,
    confirm_init: bool,
    prefix: PathBuf,
}

impl Git {
    pub(super) fn refresh(&mut self, ctx: &Context) {
        if !self.root.as_os_str().is_empty() {
            self.start(ctx, Job::Load);
        }
    }

    fn start(&mut self, ctx: &Context, job: Job) {
        if self.task.is_some() {
            return;
        }
        let expected = if matches!(job, Job::Run(_) | Job::PrepareDraft) {
            self.snapshot.status.clone()
        } else {
            Status::default()
        };
        let (page, limit) = (self.page, self.history_limit);
        let root = self.root.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.task = Some(Task {
            loading: matches!(job, Job::Load | Job::Initialize),
            cancel: cancel.clone(),
            rx,
        });
        self.notice.clear();
        self.error = false;
        thread::spawn(move || {
            let result = (|| -> Result<Reply> {
                let mut repo = Repo { dir: root, cancel };
                if matches!(job, Job::Initialize) {
                    repo.initialize()?;
                }
                let prefix = repo.git(&["rev-parse", "--show-prefix"])?;
                let prefix = PathBuf::from(prefix.trim_end_matches(['\r', '\n']));
                for _ in prefix.components() {
                    repo.dir.pop();
                }
                if let Job::PrepareDraft = job {
                    return Ok(Reply {
                        draft: Some(repo.draft_patch(&expected)?),
                        confirmation: None,
                        snapshot: None,
                        view: None,
                        notice: Ok(String::new()),
                    });
                }
                if let Job::ReviewPublish(name, public) = job {
                    if !valid_name(&name) {
                        return Err("Use a repository name with letters, digits, hyphens, underscores and dots.".into());
                    }
                    let account = repo.account()?;
                    let mut snapshot = repo.load(Page::Branches, limit)?;
                    if snapshot.remotes.iter().any(|s| s == "origin")
                        || snapshot.status.unborn()
                        || snapshot.status.branch == "(detached)"
                    {
                        return Err("Choose a committed branch with no origin remote.".into());
                    }
                    snapshot.prefix = prefix;
                    return Ok(Reply {
                        draft: None,
                        confirmation: Some(Action::Publish(Publication {
                            account,
                            name,
                            public,
                        })),
                        view: None,
                        snapshot: Some(snapshot),
                        notice: Ok(String::new()),
                    });
                }
                if let Job::View(source) = job {
                    let preview = repo.preview(&source)?;
                    return Ok(Reply {
                        draft: None,
                        confirmation: None,
                        view: Some((source, preview)),
                        snapshot: None,
                        notice: Ok(String::new()),
                    });
                }
                let notice = match job {
                    Job::Run(action) => repo.execute(&action, &expected).map(|_| match action {
                        Action::Commit(_) => "Committed staged files".to_owned(),
                        Action::Publish(p) => format!("Published github.com/{}", p.destination()),
                        _ => "Repository updated".to_owned(),
                    }),
                    _ => Ok(String::new()),
                };
                let mut snapshot = repo.load(page, limit)?;
                snapshot.prefix = prefix;
                Ok(Reply {
                    draft: None,
                    confirmation: None,
                    snapshot: Some(snapshot),
                    view: None,
                    notice,
                })
            })();
            let _ = tx.send(result.unwrap_or_else(|e| Reply {
                draft: None,
                confirmation: None,
                snapshot: None,
                view: None,
                notice: Err(e),
            }));
            ctx.request_repaint();
        });
    }

    fn receive(&mut self) {
        let Some(task) = &self.task else {
            return;
        };
        let reply = match task.rx.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => {
                self.notice = "Git worker exited. Refresh to retry.".into();
                self.error = true;
                self.task = None;
                return;
            }
        };
        if task.loading && reply.snapshot.is_none() {
            self.snapshot = Snapshot::default();
            self.view = None;
            self.confirm_init = false;
        }
        self.task = None;
        self.confirm = reply.confirmation;
        if let Some(patch) = reply.draft {
            self.draft = Some(draft::Session::new(patch));
        }
        if let Some(data) = reply.snapshot {
            self.prefix = data.prefix.clone();
            self.snapshot = data;
            self.view = None;
            if !self.snapshot.remotes.contains(&self.remote) {
                self.remote = self.snapshot.remotes.first().cloned().unwrap_or_default();
            }
        }
        if reply.view.is_some() {
            self.view = reply.view;
        }
        self.error = reply.notice.is_err();
        self.notice = reply.notice.unwrap_or_else(|e| e);
        if self.notice == "Committed staged files" {
            self.message.clear();
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, root: &Path) -> Option<PathBuf> {
        if root.as_os_str().is_empty() {
            ui.label("Open a workspace folder to use Git.");
            return None;
        }
        if root != self.root {
            *self = Self {
                root: root.to_owned(),
                history_limit: 100,
                ..Default::default()
            };
            self.start(ui.ctx(), Job::Load);
        }
        self.receive();
        let mut open = None;
        let mut job = None;
        let busy = self.task.is_some();
        ui.horizontal_wrapped(|ui| {
            if self.snapshot.status.branch.is_empty() {
                ui.heading("Source control");
            } else {
                ui.label(
                    RichText::new(&self.snapshot.status.branch)
                        .strong()
                        .color(success_color()),
                );
                ui.colored_label(
                    secondary_color(),
                    format!(
                        "{}  {}",
                        self.snapshot.status.upstream, self.snapshot.status.divergence
                    ),
                );
            }
            if let Some(task) = &self.task {
                ui.spinner();
                if button(ui, "Cancel", false).clicked() {
                    task.cancel.store(true, Ordering::Relaxed);
                }
            } else if button(ui, "Refresh", false).clicked() {
                job = Some(Job::Load);
            }
        });
        if !self.notice.is_empty() {
            ui.colored_label(if self.error { RED } else { success_color() }, &self.notice);
        }
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (page, label) in [
                    (Page::Changes, "Changes"),
                    (Page::History, "History"),
                    (Page::Branches, "Branches"),
                    (Page::Stash, "Stashes"),
                    (Page::Worktrees, "Worktrees"),
                ] {
                    if button(ui, label, page == self.page).clicked() {
                        self.page = page;
                        self.view = None;
                        self.filter.clear();
                        job = Some(Job::Load);
                    }
                }
            });
        });
        ui.separator();
        if self.snapshot.status.branch.is_empty() {
            if !busy && self.notice == OUTSIDE_REPO {
                if primary(ui, "Initialize repository").clicked() {
                    self.confirm_init = true;
                }
                if self.confirm_init {
                    Modal::new("git-init".into()).show(ui.ctx(), |ui| {
                        ui.set_width(380.);
                        ui.heading("Initialize Git here?");
                        ui.label(self.root.display().to_string());
                        ui.label("This creates Git metadata. Your files remain untracked.");
                        ui.horizontal(|ui| {
                            if button(ui, "Cancel", false).clicked()
                                || ui.input(|i| i.key_pressed(Key::Escape))
                            {
                                self.confirm_init = false;
                            }
                            if primary(ui, "Initialize").clicked() {
                                self.confirm_init = false;
                                job = Some(Job::Initialize);
                            }
                        });
                    });
                }
            } else if !busy && self.notice != GIT_MISSING && self.notice != FOLDER_MISSING {
                ui.label("Git could not read the repository. Check git status and folder permissions, then select Refresh.");
            }
            if let Some(job) = job {
                self.start(ui.ctx(), job);
            }
            return None;
        }
        if self.snapshot.status.merging {
            ui.colored_label(
                accent_color(),
                "Merge in progress. Resolve conflicts, stage the files, then commit.",
            );
        } else if self.snapshot.status.rebasing {
            ui.colored_label(
                accent_color(),
                "Rebase in progress. Resolve conflicts, stage the files, then continue.",
            );
        }
        if self.page == Page::Worktrees {
            ui.add_enabled_ui(!busy, |ui| self.worktrees(ui));
        } else {
            let panel_width = (ui.available_width() * 0.32).clamp(194., 320.);
            SidePanel::left("git-list")
                .resizable(true)
                .width_range(180.0..=400.)
                .default_width(panel_width)
                .frame(Frame::new().fill(background_color()).inner_margin(4))
                .show_inside(ui, |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        self.list(ui, &mut job);
                    });
                });
            CentralPanel::default()
                .frame(Frame::new().fill(background_color()).inner_margin(6))
                .show_inside(ui, |ui| {
                    if let Some((source, preview)) = &self.view {
                        ui.horizontal_wrapped(|ui| {
                            if !matches!(source, Source::Blame(_) | Source::Graph(_)) {
                                if button(ui, "Split", !self.unified).clicked() {
                                    self.unified = false;
                                }
                                if button(ui, "Unified", self.unified).clicked() {
                                    self.unified = true;
                                }
                            }
                            if button(ui, "Copy", false).clicked() {
                                ui.ctx().copy_text(preview.raw.clone());
                            }
                            if let Source::File(change) = source {
                                if let Ok(path) = Path::new(&change.path).strip_prefix(&self.prefix)
                                    && change.code != 'D'
                                    && button(ui, "Open", false).clicked()
                                {
                                    open = Some(path.to_owned());
                                }
                                if !busy
                                    && change.code != '?'
                                    && button(ui, "Blame", false).clicked()
                                {
                                    job = Some(Job::View(Source::Blame(change.path.clone())));
                                }
                                if !busy
                                    && change.code != '?'
                                    && button(ui, "File history", false)
                                        .on_hover_text("Show up to 50 revisions, following renames")
                                        .clicked()
                                {
                                    job = Some(Job::View(Source::FileHistory(change.path.clone())));
                                }
                            }
                        });
                        if let Source::File(change) = source {
                            ui.colored_label(secondary_color(), &change.path);
                        }
                        if !self.unified && !matches!(source, Source::Blame(_) | Source::Graph(_)) {
                            ui.columns(2, |cols| {
                                cols[0].colored_label(RED, "Before");
                                cols[1].colored_label(success_color(), "After");
                            });
                        }
                        ui.separator();
                        if let Some(action) = draw_preview(
                            ui,
                            source,
                            preview,
                            self.unified || matches!(source, Source::Blame(_) | Source::Graph(_)),
                        ) && !busy
                        {
                            job = Some(Job::Run(action));
                        }
                    } else if !busy {
                        let message = match self.page {
                            Page::Changes => "Select a file to review the diff.",
                            Page::History => "Select a commit to see its patch.",
                            Page::Stash => "Select a stash to inspect its changes.",
                            _ => "Select a branch to compare it with HEAD.",
                        };
                        ui.vertical_centered(|ui| {
                            ui.add_space(ui.available_height() * 0.35);
                            ui.colored_label(secondary_color(), message);
                        });
                    }
                });
        }
        if let Some(draft) = &mut self.draft
            && draft.show(ui.ctx(), &mut self.message)
        {
            self.draft = None;
        }
        if let Some(action) = self.confirm.as_ref() {
            let description = action.description(&self.snapshot.status.branch);
            Modal::new("git-confirm".into()).show(ui.ctx(), |ui| {
                ui.set_width(390.);
                ui.heading("Confirm Git action");
                ui.label(format!("{description}?"));
                if matches!(&self.confirm, Some(Action::Publish(_))) {
                    ui.colored_label(
                        accent_color(),
                        format!(
                            "Local repository {} at commit {}",
                            self.root
                                .ancestors()
                                .nth(self.prefix.components().count())
                                .unwrap_or(&self.root)
                                .display(),
                            self.snapshot.status.oid
                        ),
                    );
                }
                if let Some(Action::Commit(message)) = &self.confirm {
                    ScrollArea::vertical().max_height(260.).show(ui, |ui| {
                        ui.colored_label(secondary_color(), message);
                        ui.separator();
                        for (path, status) in &self.snapshot.status.staged {
                            if !status.starts_with('D')
                                && let Some(warning) = commit_warning(path)
                            {
                                ui.colored_label(accent_color(), format!("{path} · {warning}"));
                            } else {
                                ui.label(path);
                            }
                        }
                    });
                }
                ui.horizontal(|ui| {
                    if button(ui, "Cancel", false).clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        self.confirm = None;
                    }
                    if primary(ui, "Confirm").clicked()
                        && let Some(action) = self.confirm.take()
                    {
                        job = Some(Job::Run(action));
                    }
                });
            });
        }
        if let Some(job) = job {
            self.start(ui.ctx(), job);
        }
        open
    }

    fn worktrees(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().show(ui, |ui| {
            ui.collapsing("Add a worktree", |ui| {
                ui.add(
                    TextEdit::singleline(&mut self.tree_path)
                        .hint_text("Absolute path to a new folder")
                        .desired_width(f32::INFINITY),
                );
                crate::view::checkbox(
                    ui,
                    &mut self.existing_branch,
                    "Use an existing local branch",
                );
                ui.add(TextEdit::singleline(&mut self.branch).hint_text("Branch name"));
                if primary(ui, "Add worktree").clicked() {
                    self.confirm = Some(Action::AddWorktree(
                        self.tree_path.trim().into(),
                        self.branch.trim().into(),
                        self.existing_branch,
                    ));
                }
            });
            for tree in &self.snapshot.worktrees {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.strong(if tree.branch.is_empty() {
                        "Detached"
                    } else {
                        &tree.branch
                    });
                    if tree.main {
                        ui.colored_label(secondary_color(), "Main");
                    }
                    if tree.current {
                        ui.colored_label(success_color(), "Current");
                    }
                    if tree.locked {
                        ui.colored_label(accent_color(), "Locked");
                    }
                    if tree.prunable {
                        ui.colored_label(accent_color(), "Prunable");
                    }
                });
                ui.label(&tree.path);
                ui.horizontal_wrapped(|ui| {
                    if button(ui, "Copy path", false).clicked() {
                        ui.ctx().copy_text(tree.path.clone());
                    }
                    if !tree.prunable
                        && button(ui, "Open in new window", false).clicked()
                        && let Err(error) = std::env::current_exe()
                            .and_then(|exe| Command::new(exe).arg(&tree.path).spawn())
                    {
                        self.error = true;
                        self.notice = error.to_string();
                    }
                    if tree.removable() && button(ui, "Remove", false).clicked() {
                        self.confirm = Some(Action::RemoveWorktree(tree.clone()));
                    }
                });
            }
        });
    }

    fn list(&mut self, ui: &mut Ui, job: &mut Option<Job>) {
        let data = &self.snapshot;
        let status = &data.status;
        match self.page {
            Page::Changes => {
                let count = status.staged.len();
                ui.add(
                    TextEdit::multiline(&mut self.message)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text("Commit message"),
                );
                ui.add_enabled_ui(
                    (count > 0 || status.merging)
                        && !status.rebasing
                        && !self.message.trim().is_empty()
                        && !status.changes.iter().any(|c| c.code == '!'),
                    |ui| {
                        if primary(ui, &format!("Commit staged ({count})")).clicked() {
                            self.confirm = Some(Action::Commit(self.message.trim().to_owned()));
                        }
                    },
                );
                if status.rebasing && button(ui, "Continue rebase", false).clicked() {
                    self.confirm = Some(Action::ContinueRebase);
                }
                ui.horizontal_wrapped(|ui| {
                    if count > 0 && ui.small_button("Draft with AI…").on_hover_text("Review a local snapshot of the staged diff before sending anything").clicked() {
                        *job = Some(Job::PrepareDraft);
                    }
                    if status.changes.len() > count && ui.small_button("Stage all").clicked() {
                        self.confirm = Some(Action::StageAll);
                    }
                    if count > 0 && ui.small_button("Unstage all").clicked() {
                        self.confirm = Some(Action::UnstageAll);
                    }
                });
                if !data.prefix.as_os_str().is_empty() {
                    ui.colored_label(
                        accent_color(),
                        "Includes changes across the full repository.",
                    );
                }
                if status.changes.is_empty() {
                    ui.colored_label(success_color(), "Working tree clean");
                    return;
                }
            }
            Page::Stash => {
                ui.add(TextEdit::singleline(&mut self.stash_message).hint_text("Stash message"));
                crate::view::checkbox(ui, &mut self.include_untracked, "Include untracked files");
                if button(ui, "Stash changes", false).clicked() {
                    self.confirm = Some(Action::Stash(
                        self.stash_message.clone(),
                        self.include_untracked,
                    ));
                }
                if data.revisions.is_empty() {
                    ui.colored_label(secondary_color(), "No stashes");
                    return;
                }
            }
            Page::Branches => {
                ui.add(TextEdit::singleline(&mut self.branch).hint_text("New branch name"));
                if button(ui, "Create and switch", false).clicked()
                    && !self.branch.trim().is_empty()
                {
                    self.confirm = Some(Action::Create(self.branch.trim().to_owned()));
                }
                ui.separator();
                if !data.remotes.is_empty() {
                    ComboBox::from_id_salt("git-remote")
                        .selected_text(&self.remote)
                        .show_ui(ui, |ui| {
                            for remote in &data.remotes {
                                ui.selectable_value(&mut self.remote, remote.clone(), remote);
                            }
                        });
                    ui.horizontal_wrapped(|ui| {
                        if button(ui, "Fetch", false).clicked() {
                            self.confirm = Some(Action::Fetch(self.remote.clone()));
                        }
                        if data.remotes.len() > 1 && button(ui, "Fetch all", false).clicked() {
                            self.confirm = Some(Action::FetchAll);
                        }
                        if !status.upstream.is_empty() {
                            ui.menu_button("Pull", |ui| {
                                ui.label(format!("From {}", status.upstream));
                                for (label, style) in [
                                    ("Fast-forward only", PullStyle::FastForward),
                                    ("Merge", PullStyle::Merge),
                                    ("Rebase", PullStyle::Rebase),
                                ] {
                                    if ui.button(label).clicked() {
                                        self.confirm = Some(Action::Pull(style));
                                        ui.close();
                                    }
                                }
                            });
                        }
                        if status.branch != "(detached)"
                            && !status.unborn()
                            && button(ui, "Push", false).clicked()
                        {
                            self.confirm = Some(Action::Push(self.remote.clone()));
                        }
                    });
                } else {
                    ui.colored_label(secondary_color(), "No configured remote");
                }
                if !status.unborn()
                    && status.branch != "(detached)"
                    && !data.remotes.iter().any(|name| name == "origin")
                {
                    ui.collapsing("Publish to GitHub", |ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.repository_name)
                                .hint_text("Repository name"),
                        );
                        crate::view::checkbox(ui, &mut self.public, "Public repository");
                        if button(ui, "Review with GitHub CLI", false).clicked() {
                            *job = Some(Job::ReviewPublish(
                                self.repository_name.trim().to_owned(),
                                self.public,
                            ));
                        }
                    });
                }
            }
            Page::History => {
                if data.revisions.is_empty() {
                    ui.colored_label(secondary_color(), "No commits");
                    return;
                }
                if button(
                    ui,
                    "Branch graph",
                    matches!(self.view, Some((Source::Graph(_), _))),
                )
                .clicked()
                {
                    *job = Some(Job::View(Source::Graph(self.history_limit)));
                }
                if data.revisions.len() == self.history_limit
                    && self.history_limit < 5000
                    && button(ui, "Show more commits", false).clicked()
                {
                    self.history_limit = (self.history_limit * 2).min(5000);
                    *job = Some(Job::Load);
                }
            }
            Page::Worktrees => return,
        }
        ui.separator();
        ui.add(
            TextEdit::singleline(&mut self.filter)
                .hint_text("Filter…")
                .desired_width(f32::INFINITY),
        );
        let filter = self.filter.to_lowercase();
        let accepts = |text: &str| filter.is_empty() || text.to_lowercase().contains(&filter);
        let selected = self.view.as_ref().map(|v| &v.0);
        let row = |ui: &mut Ui, name: &str, on: bool| {
            let width = ui.available_width();
            ui.add_sized(
                [width, 23.],
                Button::selectable(
                    on,
                    RichText::new(name).color(if on { accent_color() } else { text_color() }),
                )
                .truncate(),
            )
            .on_hover_text(name)
        };
        let files = ScrollArea::vertical()
            .id_salt("git-files")
            .auto_shrink([false, false]);
        if self.page == Page::Changes {
            // Only construct widgets for visible changes, even when a checkout
            // introduces thousands of untracked files.
            let filtered = if filter.is_empty() {
                None
            } else {
                Some(
                    status
                        .changes
                        .iter()
                        .filter(|c| accepts(&c.path))
                        .collect::<Vec<_>>(),
                )
            };
            let count = filtered.as_ref().map_or(status.changes.len(), Vec::len);
            files.show_rows(ui, 23., count, |ui, range| {
                for index in range {
                    let change = filtered
                        .as_ref()
                        .map_or_else(|| &status.changes[index], |list| list[index]);
                    ui.horizontal(|ui| {
                        if ui
                            .small_button(if change.staged { "−" } else { "+" })
                            .on_hover_text(if change.staged {
                                "Unstage file"
                            } else {
                                "Stage file"
                            })
                            .clicked()
                        {
                            let action = Action::Toggle(change.clone());
                            if change.code == '!' {
                                self.confirm = Some(action);
                            } else {
                                *job = Some(Job::Run(action));
                            }
                        }
                        ui.colored_label(
                            match change.code {
                                '?' | 'A' => success_color(),
                                '!' | 'D' => RED,
                                _ => info_color(),
                            },
                            change.code.to_string(),
                        );
                        if change.staged {
                            ui.small("Staged");
                        }
                        if row(
                            ui,
                            &change.path,
                            matches!(selected, Some(Source::File(c)) if c == change),
                        )
                        .clicked()
                        {
                            *job = Some(Job::View(Source::File(change.clone())));
                        }
                    });
                }
            });
            return;
        }
        files.show(ui, |ui| match self.page {
            Page::Changes => {}
            Page::History | Page::Stash => {
                for (index, rev) in data.revisions.iter().enumerate() {
                    if !accepts(&rev.title) && !accepts(&rev.author) && !accepts(&rev.id) {
                        continue;
                    }
                    let source = if self.page == Page::Stash {
                        Source::Stash(rev.id.clone())
                    } else {
                        Source::Commit(rev.id.clone())
                    };
                    if row(ui, &rev.title, selected == Some(&source)).clicked() {
                        *job = Some(Job::View(source));
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .small_button(&rev.id[..8])
                            .on_hover_text("Copy full ID")
                            .clicked()
                        {
                            ui.ctx().copy_text(rev.id.clone());
                        }
                        ui.add(
                            Label::new(
                                RichText::new(format!("{}   {}", rev.date, rev.author))
                                    .size(11.)
                                    .color(secondary_color()),
                            )
                            .truncate(),
                        );
                    });
                    if self.page == Page::Stash {
                        ui.horizontal(|ui| {
                            if ui.small_button("Apply").clicked() {
                                self.confirm = Some(Action::Apply(rev.id.clone()));
                            }
                            if ui.small_button("Pop").clicked() {
                                self.confirm = Some(Action::Pop(index, rev.id.clone()));
                            }
                            if ui.small_button("Drop").clicked() {
                                self.confirm = Some(Action::Drop(index, rev.id.clone()));
                            }
                        });
                    }
                    ui.separator();
                }
            }
            Page::Branches => {
                for branch in data.branches.iter().filter(|b| accepts(b)) {
                    let source = Source::Compare(branch.clone());
                    if row(ui, branch, selected == Some(&source)).clicked() {
                        *job = Some(Job::View(source));
                    }
                    if *branch == status.branch {
                        ui.colored_label(success_color(), "Current branch");
                    } else {
                        ui.horizontal(|ui| {
                            if ui.small_button("Switch").clicked() {
                                self.confirm = Some(Action::Switch(branch.clone()));
                            }
                            if ui.small_button("Merge").clicked() {
                                self.confirm = Some(Action::Merge(branch.clone()));
                            }
                        });
                    }
                    ui.separator();
                }
            }
            Page::Worktrees => {}
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Fixture(Repo);
    impl Fixture {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "rafu-git-{:016x}-{name}",
                getrandom::u64().unwrap()
            ));
            fs::create_dir(&dir).unwrap();
            let repo = Repo {
                dir,
                cancel: Arc::new(AtomicBool::new(false)),
            };
            repo.initialize().unwrap();
            assert!(repo.initialize().is_err());
            repo.git(&["symbolic-ref", "HEAD", "refs/heads/trunk"])
                .unwrap();
            for (key, value) in [
                ("user.name", "Rafu Test"),
                ("user.email", "test@example.invalid"),
                ("core.autocrlf", "false"),
                ("commit.gpgSign", "false"),
                ("core.hooksPath", "empty-hooks"),
            ] {
                repo.git(&["config", "--local", key, value]).unwrap();
            }
            Self(repo)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = crate::workspace::cleanup_fixture(&self.0.dir);
        }
    }

    #[test]
    fn git_stage_diff_and_safe_commit() {
        let fixture = Fixture::new("stage Ω space");
        let repo = &fixture.0;
        let path = "-[1] café.txt";
        let content = (0..30).map(|n| format!("row {n}\n")).collect::<String>();
        fs::write(repo.dir.join(path), &content).unwrap();
        let status = repo.status().unwrap();
        assert_eq!(status.changes[0].path, path);
        assert!(repo.patch(&status.changes[0]).unwrap().contains("+row 2"));
        repo.execute(&Action::Toggle(status.changes[0].clone()), &status)
            .unwrap();
        let staged = repo.status().unwrap();
        repo.execute(&Action::Toggle(staged.changes[0].clone()), &staged)
            .unwrap();
        assert!(repo.status().unwrap().staged.is_empty());
        repo.execute(&Action::Toggle(status.changes[0].clone()), &status)
            .unwrap();
        repo.execute(&Action::Commit("Initial revision".into()), &staged)
            .unwrap();
        let history = repo.load(Page::History, 50).unwrap();
        assert_eq!(history.revisions[0].title, "Initial revision");
        assert!(
            repo.preview(&Source::Graph(5))
                .unwrap()
                .raw
                .contains("Initial revision")
        );
        assert!(
            repo.preview(&Source::FileHistory(path.into()))
                .unwrap()
                .raw
                .contains("+row 5")
        );
        assert!(
            repo.preview(&Source::Commit(history.revisions[0].id.clone()))
                .unwrap()
                .raw
                .contains("+row 5")
        );
        assert!(
            repo.preview(&Source::Blame(path.into()))
                .unwrap()
                .raw
                .contains("Rafu Test")
        );
        let edited = content
            .replace("row 1\n", "modified 1\n")
            .replace("row 22\n", "modified 22\n");
        fs::write(repo.dir.join(path), &edited).unwrap();
        let modified = repo.status().unwrap();
        let change = &modified.changes[0];
        let preview = repo.preview(&Source::File(change.clone())).unwrap();
        assert_eq!(preview.hunks.len(), 2);
        fs::write(
            repo.dir.join(path),
            edited.replace("modified 1", "newer edit"),
        )
        .unwrap();
        assert!(
            repo.execute(
                &Action::Hunk(change.clone(), 0, preview.hunk(0).unwrap()),
                &modified
            )
            .is_err()
        );
        assert!(repo.status().unwrap().staged.is_empty());
        fs::write(repo.dir.join(path), &edited).unwrap();
        repo.execute(
            &Action::Hunk(change.clone(), 0, preview.hunk(0).unwrap()),
            &modified,
        )
        .unwrap();
        let split = repo.status().unwrap();
        assert_eq!(split.changes.len(), 2);
        assert!(split.changes[0].staged);
        let staged_patch = repo.patch(&split.changes[0]).unwrap();
        assert!(staged_patch.contains("+modified 1"));
        assert!(!staged_patch.contains("+modified 22"));
        assert_eq!(repo.draft_patch(&split).unwrap(), staged_patch);
        repo.execute(
            &Action::Hunk(split.changes[0].clone(), 0, staged_patch),
            &split,
        )
        .unwrap();
        assert!(repo.status().unwrap().staged.is_empty());
        assert!(
            repo.execute(&Action::Commit("Stale".into()), &split)
                .is_err()
        );
        repo.execute(
            &Action::Hunk(change.clone(), 0, preview.hunk(0).unwrap()),
            &repo.status().unwrap(),
        )
        .unwrap();
        let restaged = repo.status().unwrap();
        repo.execute(&Action::Commit("First hunk only".into()), &restaged)
            .unwrap();
        let remaining = repo.status().unwrap();
        assert!(remaining.staged.is_empty());
        assert_eq!(remaining.changes.len(), 1);
        let work = repo.patch(&remaining.changes[0]).unwrap();
        assert!(work.contains("+modified 22") && !work.contains("+modified 1"));
        assert_eq!(
            repo.git(&["show", &format!("HEAD:{path}")]).unwrap(),
            content.replace("row 1\n", "modified 1\n")
        );
    }

    #[test]
    fn git_setup_distinguishes_missing_tool_folder_and_broken_repository() {
        let base =
            std::env::temp_dir().join(format!("rafu-setup-{:016x}", getrandom::u64().unwrap()));
        fs::create_dir(&base).unwrap();
        let folder = base.join("workspace");
        let bin = base.join("git install");
        assert_eq!(find_tool(&folder, "git", []).unwrap_err(), FOLDER_MISSING);
        fs::create_dir(&folder).unwrap();
        let tool = format!("git{}", std::env::consts::EXE_SUFFIX);
        // Never execute these fixtures. Check lookup with and without installation.
        fs::write(folder.join(&tool), b"untrusted").unwrap();
        let dirs = [folder.clone(), bin.clone()];
        assert_eq!(
            find_tool(&folder, "git", dirs.clone()).unwrap_err(),
            GIT_MISSING
        );
        fs::create_dir(&bin).unwrap();
        fs::write(bin.join(&tool), b"fixture").unwrap();
        assert_eq!(
            find_tool(&folder, "git", dirs).unwrap(),
            bin.join(&tool).canonicalize().unwrap()
        );
        let repo = Repo {
            dir: folder,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        assert_eq!(
            repo.git(&["rev-parse", "--show-prefix"]).unwrap_err(),
            OUTSIDE_REPO
        );
        fs::write(repo.dir.join(".git"), "invalid metadata").unwrap();
        let failed = repo.git(&["rev-parse", "--show-prefix"]).unwrap_err();
        assert_ne!(failed, OUTSIDE_REPO);
        assert!(repo.initialize().is_err());
        fs::remove_file(repo.dir.join(".git")).unwrap();
        repo.initialize().unwrap();
        assert!(repo.load(Page::Changes, 5).unwrap().status.unborn());
        crate::workspace::cleanup_fixture(&base).unwrap();
    }

    #[test]
    fn git_conflict_resolution_and_worktree_removal_guards() {
        let fixture = Fixture::new("merge");
        let repo = &fixture.0;
        let file = repo.dir.join("draft.txt");
        let commit = |text: &str| {
            fs::write(&file, text).unwrap();
            repo.git(&["add", "--", "draft.txt"]).unwrap();
            repo.execute(&Action::Commit(text.into()), &repo.status().unwrap())
                .unwrap();
        };
        commit("initial");
        repo.execute(&Action::Create("topic".into()), &repo.status().unwrap())
            .unwrap();
        commit("topic");
        repo.execute(&Action::Switch("trunk".into()), &repo.status().unwrap())
            .unwrap();
        commit("trunk");
        assert!(
            repo.execute(&Action::Merge("topic".into()), &repo.status().unwrap())
                .is_err()
        );
        let conflict = repo.status().unwrap();
        assert!(conflict.merging);
        assert_eq!(conflict.changes[0].code, '!');
        assert!(repo.execute(&Action::StageAll, &conflict).is_err());
        fs::write(&file, "resolved").unwrap();
        repo.execute(&Action::Toggle(conflict.changes[0].clone()), &conflict)
            .unwrap();
        repo.execute(
            &Action::Commit("Resolve merge".into()),
            &repo.status().unwrap(),
        )
        .unwrap();
        let status = repo.status().unwrap();
        assert!(!status.merging && status.changes.is_empty());

        let path = repo.dir.join("review tree");
        repo.execute(
            &Action::AddWorktree(path.display().to_string(), "topic".into(), true),
            &status,
        )
        .unwrap();
        let tree = repo
            .worktrees()
            .unwrap()
            .into_iter()
            .find(|w| w.branch == "topic")
            .unwrap();
        assert!(tree.removable());
        let remove = Action::RemoveWorktree(tree);
        fs::write(path.join("private"), "keep").unwrap();
        assert!(repo.execute(&remove, &repo.status().unwrap()).is_err());
        assert_eq!(fs::read_to_string(path.join("private")).unwrap(), "keep");
        fs::remove_file(path.join("private")).unwrap();
        repo.execute(&remove, &repo.status().unwrap()).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn git_does_not_bypass_required_signing_on_failure() {
        let fixture = Fixture::new("signing");
        let repo = &fixture.0;
        // Explicitly unavailable local signer. No keyring, private key or
        // real signing program is involved.
        for (key, value) in [
            ("gpg.format", "openpgp"),
            ("gpg.openpgp.program", "./.git/no-signer.exe"),
            ("gpg.program", "./.git/no-signer.exe"),
            ("user.signingkey", "fixture"),
            ("commit.gpgSign", "true"),
        ] {
            repo.git(&["config", "--local", key, value]).unwrap();
        }
        fs::write(repo.dir.join("draft.txt"), "local test").unwrap();
        repo.git(&["add", "--", "draft.txt"]).unwrap();
        let staged = repo.status().unwrap();
        assert!(
            repo.execute(&Action::Commit("Requires signature".into()), &staged)
                .is_err()
        );
        let after = repo.status().unwrap();
        assert!(after.unborn());
        assert_eq!(after.staged, staged.staged);
    }

    #[test]
    fn git_stash_and_branch_safety() {
        let fixture = Fixture::new("branches");
        let repo = &fixture.0;
        let file = repo.dir.join("draft.txt");
        fs::write(&file, "v1").unwrap();
        repo.git(&["add", "draft.txt"]).unwrap();
        repo.git(&["commit", "-m", "Start"]).unwrap();
        let trunk = repo.status().unwrap();
        assert!(
            repo.execute(&Action::Create("--orphan".into()), &trunk)
                .is_err()
        );
        repo.execute(&Action::Create("test-branch".into()), &trunk)
            .unwrap();
        let branch = repo.status().unwrap();
        fs::write(&file, "v2").unwrap();
        assert!(
            repo.execute(&Action::Switch("trunk".into()), &branch)
                .is_err()
        );
        repo.execute(&Action::Stash("Save".into(), false), &branch)
            .unwrap();
        let stash = repo.stashes().unwrap().remove(0);
        assert!(
            repo.preview(&Source::Stash(stash.id.clone()))
                .unwrap()
                .raw
                .contains("+v2")
        );
        repo.execute(&Action::Apply(stash.id.clone()), &branch)
            .unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "v2");
        repo.execute(&Action::Stash("Save again".into(), false), &branch)
            .unwrap();
        assert!(
            repo.execute(&Action::Drop(0, stash.id.clone()), &branch)
                .is_err()
        );
        repo.execute(&Action::Drop(1, stash.id), &branch).unwrap();
        repo.execute(&Action::Switch("trunk".into()), &branch)
            .unwrap();
        assert_eq!(repo.status().unwrap().branch, "trunk");
        repo.execute(&Action::Merge("test-branch".into()), &trunk)
            .unwrap();
        assert!(
            repo.load(Page::Worktrees, 1)
                .unwrap()
                .worktrees
                .iter()
                .any(|tree| tree.current
                    && tree.main
                    && tree.branch == "trunk"
                    && !tree.removable())
        );
        assert!(
            repo.load(Page::Branches, 1)
                .unwrap()
                .branches
                .contains(&"test-branch".into())
        );
    }

    #[test]
    fn git_bulk_stage_local_remote_and_pop() {
        let fixture = Fixture::new("local-remote");
        let repo = &fixture.0;
        fs::write(repo.dir.join("one"), "one").unwrap();
        fs::write(repo.dir.join("two"), "two").unwrap();
        let start = repo.status().unwrap();
        repo.execute(&Action::StageAll, &start).unwrap();
        let staged = repo.status().unwrap();
        assert_eq!(staged.staged.len(), 2);
        repo.execute(&Action::UnstageAll, &staged).unwrap();
        assert!(repo.status().unwrap().staged.is_empty());
        repo.execute(&Action::StageAll, &start).unwrap();
        repo.execute(&Action::Commit("Two files".into()), &staged)
            .unwrap();
        repo.git(&["init", "-q", "--bare", ".git/local.git"])
            .unwrap();
        repo.git(&["remote", "add", "fixture", ".git/local.git"])
            .unwrap();
        repo.execute(&Action::Push("fixture".into()), &repo.status().unwrap())
            .unwrap();
        let pushed = repo.status().unwrap();
        assert_eq!(pushed.upstream, "fixture/trunk");
        repo.execute(&Action::Fetch("fixture".into()), &pushed)
            .unwrap();
        repo.execute(&Action::FetchAll, &pushed).unwrap();
        for style in [PullStyle::FastForward, PullStyle::Merge, PullStyle::Rebase] {
            repo.execute(&Action::Pull(style), &pushed).unwrap();
        }
        fs::write(repo.dir.join("one"), "edited").unwrap();
        repo.execute(&Action::Stash("Save edits".into(), false), &pushed)
            .unwrap();
        let stash = repo.stashes().unwrap().remove(0);
        repo.execute(&Action::Pop(0, stash.id), &pushed).unwrap();
        assert!(repo.stashes().unwrap().is_empty());
        assert_eq!(fs::read_to_string(repo.dir.join("one")).unwrap(), "edited");
    }

    #[test]
    fn git_hygiene_and_worktree_records() {
        for path in [
            "prod/.env.local",
            "api/ID_RSA",
            "key.pfx",
            "Pods/a",
            "out/index.html",
            "desktop.ini",
        ] {
            assert!(commit_warning(path).is_some());
        }
        for path in [".env.template", "safe/.env.example", "src/lib.rs"] {
            assert!(commit_warning(path).is_none());
        }
        let output = "worktree /trunk\0HEAD 12\0branch refs/heads/trunk\0\0worktree /with spaces\0HEAD 23\0branch refs/heads/demo\0locked reason\0\0";
        let trees = parse_worktrees(output, "/trunk").unwrap();
        assert!(trees[0].current && trees[0].main);
        assert_eq!(trees[1].path, "/with spaces");
        assert!(trees[1].locked && !trees[1].removable());
        assert!(parse_worktrees(output, "/missing").is_err());
    }

    #[test]
    fn git_patch_boundary_and_intraword_unicode() {
        let raw = "--- a/a\n+++ b/a\n@@ -1 +1 @@\n-a\r\n+b\r\n@@ -6 +6 @@\n-before\n\\ No newline at end of file\n+after\n\\ No newline at end of file\n";
        let preview = Preview::parse(raw.into()).unwrap();
        assert!(preview.hunk(0).unwrap().ends_with("+b\r\n"));
        assert_eq!(preview.hunk(1).unwrap().matches("No newline").count(), 2);
        assert_eq!(changed_span("café abc", "cafe abc"), ("caf", "é", " abc"));
        assert_eq!(changed_span("日本語", "日本語"), ("日本語", "", ""));
        let conflict =
            parse_status("u UU N... 100644 100644 100644 100644 a b c conflicting file\0").unwrap();
        assert_eq!(conflict.changes[0].path, "conflicting file");
    }

    #[test]
    fn git_publication_requires_one_literal_destination() {
        for bad in [
            "",
            "../outside",
            "owner/repo",
            " --push",
            "--public",
            "a b",
            "name.git",
            "..",
            "a\nb",
        ] {
            assert!(!valid_name(bad));
        }
        assert!(valid_name("My.Project-2_rc"));
        assert!(!valid_account("--inject"));
        let publish = Publication {
            account: "me".into(),
            name: "repo".into(),
            public: false,
        };
        let destination = publish.destination();
        assert_eq!(
            publish.args(&destination),
            [
                "repo",
                "create",
                "me/repo",
                "--source",
                ".",
                "--private",
                "--remote",
                "origin",
                "--push"
            ]
        );
        assert!(
            Action::Publish(publish)
                .description("trunk")
                .contains("private repository github.com/me/repo")
        );
    }

    #[test]
    fn git_panel_split_rendering() {
        let ctx = Context::default();
        let path = PathBuf::from("project");
        let mut panel = Git {
            root: path.clone(),
            ..Default::default()
        };
        let change = Change {
            path: "src/file.rs".into(),
            code: 'M',
            staged: false,
        };
        panel.snapshot.status.branch = "trunk".into();
        panel.snapshot.status.changes.push(change.clone());
        panel.view = Some((
            Source::File(change),
            Preview::parse("--- a/file.rs\n+++ b/file.rs\n@@ -1 +1 @@\n-before\n+after\n".into())
                .unwrap(),
        ));
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(750., 520.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(panel.show(ui, &path), None);
                });
            },
        );
        assert!(output.shapes.len() > 20);
    }
}
