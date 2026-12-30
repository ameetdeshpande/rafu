//! User-initiated agent terminals, local profile settings and read-only transcripts.
//! The CLI owns authentication. Grok sign-in checks read only the signed-in
//! boolean. No command or transcript is saved in the workspace.
mod discovery;
mod grok;
mod setup;
mod usage;
use discovery::find_executable;

use crate::folders::local_path;
use crate::view::{
    Accessible, AccessibleScroll, accent_color, button, info_color, primary, secondary_color,
    success_color, tile_color,
};
use eframe::egui::{self, ComboBox, Label, RichText, ScrollArea, TextEdit, Ui};
use portable_pty::CommandBuilder;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::mpsc,
    time::SystemTime,
};

const MAX_PROFILES: usize = 16;
const MAX_TERMINALS: usize = 10;
const MAX_SETTINGS: u64 = 128 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum Tool {
    #[default]
    Codex,
    Claude,
    OpenCode,
    Cline,
    Kimi,
    Gemini,
    // Retain the old identifier for saved roles and executable overrides.
    // The user must reselect the current CLI before launching a legacy role.
    Cursor,
    CursorCli,
    Grok,
    Antigravity,
}

impl Tool {
    const ALL: [Self; 9] = [
        Self::Codex,
        Self::Claude,
        Self::OpenCode,
        Self::Cline,
        Self::Kimi,
        Self::Gemini,
        Self::Grok,
        Self::CursorCli,
        Self::Antigravity,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
            Self::OpenCode => "OpenCode",
            Self::Cline => "Cline",
            Self::Kimi => "Kimi",
            Self::Gemini => "Gemini CLI",
            Self::Cursor => "Cursor (legacy)",
            Self::CursorCli => "Cursor CLI",
            Self::Grok => "Grok Build",
            Self::Antigravity => "Antigravity",
        }
    }

    fn exe(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::OpenCode => "opencode",
            Self::Cline => "cline",
            Self::Kimi => "kimi",
            Self::Gemini => "gemini",
            Self::Cursor | Self::CursorCli => "cursor-agent",
            Self::Grok => "grok",
            Self::Antigravity => "agy",
        }
    }

    fn model_option(self) -> bool {
        !matches!(self, Self::Kimi | Self::Cursor)
    }

    fn config(self) -> Option<&'static str> {
        match self {
            Self::Codex => Some("CODEX_HOME"),
            Self::Claude => Some("CLAUDE_CONFIG_DIR"),
            _ => None,
        }
    }

    fn default_folder(self) -> Option<PathBuf> {
        if self == Self::Antigravity {
            return Some(home()?.join(".gemini/antigravity-cli"));
        }
        let name = self.config()?;
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| Some(home()?.join(format!(".{}", self.exe()))))
    }

    fn efforts(self) -> &'static [&'static str] {
        match self {
            Self::Claude | Self::Antigravity => &["low", "medium", "high", "xhigh", "max"],
            Self::Codex => &["low", "medium", "high"],
            _ => &[],
        }
    }

    fn modes(self) -> &'static [&'static str] {
        match self {
            Self::Claude => &["default", "plan", "acceptEdits"],
            Self::Codex => &["read-only", "workspace-write"],
            _ => &[],
        }
    }
}

/// Inert workspace data. Never store arguments, credentials, account folders,
/// client-specific actions or a resume ID with an agent card.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Identity {
    tool: Tool,
    pub role: String,
    pub profile: String,
    // Absent on older or standalone cards. An empty string explicitly
    // requests the CLI's own default, even if Rafu's default later changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    role_model: Option<String>,
}

impl Identity {
    pub fn agent(&self) -> &'static str {
        self.tool.title()
    }

    pub fn model_label(&self) -> &str {
        match self.role_model.as_deref() {
            Some("") => "CLI default",
            Some(model) => model,
            None => "",
        }
    }

    pub fn label(&self) -> String {
        [
            self.role.trim(),
            self.agent(),
            self.model_label(),
            self.profile.trim(),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
    }

    pub fn fresh(&self, root: &Path) -> Result<Launch, String> {
        let (settings, _) = Settings::load()?;
        self.restart(&settings, root)
    }

    fn restart(&self, settings: &Settings, root: &Path) -> Result<Launch, String> {
        if self.role.contains(char::is_control) || self.role.chars().count() > 40 {
            return Err("Choose a valid role name in Agents.".into());
        }
        let mut choice = settings.choice(self.tool);
        choice.profile = self.profile.clone();
        if let Some(model) = &self.role_model {
            if !self.tool.model_option() || model.trim() != model {
                return Err("Check the saved role’s model ID in Ensembles.".into());
            }
            // The ordinary launch path revalidates this ID and creates the
            // argument vector from scratch. No command is read from the board.
            choice.model = model.clone();
        }
        let mut launch = launcher(settings, &choice, root, Action::Start)?;
        launch.identity.role_model = self.role_model.clone();
        launch.set_role(&self.role);
        Ok(launch)
    }
}

#[derive(Clone)]
pub(super) struct Launch {
    pub identity: Identity,
    pub interactive: bool,
    pub resume: bool,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub name: String,
    tool: Tool,
    profile: Option<PathBuf>,
    path: std::ffi::OsString,
}

impl Launch {
    // Base job ownership on the launch type, never the display name, a
    // user-supplied argument, or a process discovered by image name.
    pub(super) fn owns_tree(&self) -> bool {
        self.interactive
            && (self.tool != Tool::OpenCode
                || self.args.last().is_some_and(|a| a == "--standalone"))
    }

    fn private_opencode(&mut self) {
        debug_assert!(self.tool == Tool::OpenCode && self.interactive);
        self.args.push("--standalone".into());
        self.name.push_str(" · private");
    }

    pub(super) fn set_role(&mut self, role: &str) {
        self.identity.role = role.trim().to_owned();
        self.name = self.identity.label();
    }

    /// Preserve the OS environment needed to locate the user's CLI account.
    /// API keys, shell initializers and Rafu session variables stay out.
    pub fn configure(&self, cmd: &mut CommandBuilder) {
        cmd.env_clear();
        for key in [
            "SystemRoot",
            "WINDIR",
            "USERPROFILE",
            "USERNAME",
            "USERDOMAIN",
            "APPDATA",
            "LOCALAPPDATA",
            "HOMEDRIVE",
            "HOMEPATH",
            "TEMP",
            "TMP",
            "PROGRAMDATA",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ComSpec",
            "PATHEXT",
            "HOME",
            "LANG",
            "LC_ALL",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
        ] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
        cmd.env("PATH", &self.path);
        if self.tool == Tool::CursorCli {
            cmd.env("CURSOR_INVOKED_AS", "cursor-agent");
        }
        cmd.env("TERM", "xterm-256color");
        if let (Some(key), Some(config)) = (self.tool.config(), &self.profile) {
            cmd.env(key, config);
        }
    }
}

#[derive(Default, Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(default)]
struct Choice {
    tool: Tool,
    profile: String,
    model: String,
    effort: String,
    mode: String,
}

impl Choice {
    fn label(&self) -> String {
        if self.profile.is_empty() {
            self.tool.title().to_owned()
        } else {
            format!("{} · {}", self.tool.title(), self.profile)
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Profile {
    tool: Tool,
    name: String,
    folder: PathBuf,
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Role {
    title: String,
    choice: Choice,
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Team {
    name: String,
    roles: Vec<Role>,
}

impl Team {
    // Each saved role has its own choices, including an explicitly empty model
    // for the CLI default. Reapplying the current agent defaults would lose it.
    fn launches(&self, settings: &Settings, root: &Path) -> Result<Vec<Launch>, String> {
        self.roles
            .iter()
            .enumerate()
            .map(|(index, role)| {
                let mut launch =
                    launcher(settings, &role.choice, root, Action::Start).map_err(|error| {
                        format!(
                            "Terminal {} · {} · {error}",
                            index + 1,
                            role.choice.tool.title()
                        )
                    })?;
                if role.choice.tool.model_option() {
                    launch.identity.role_model = Some(role.choice.model.trim().to_owned());
                }
                launch.set_role(&role.title);
                Ok(launch)
            })
            .collect()
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    first_agent: Tool,
    profiles: Vec<Profile>,
    models: BTreeMap<Tool, String>,
    efforts: BTreeMap<Tool, String>,
    modes: BTreeMap<Tool, String>,
    binaries: BTreeMap<Tool, PathBuf>,
    teams: Vec<Team>,
}

fn home() -> Option<PathBuf> {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn settings_path() -> Option<PathBuf> {
    let storage = if cfg!(windows) {
        env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        home()
    }?;
    storage
        .is_absolute()
        .then(|| storage.join("Rafu").join("agents.json"))
}

fn path_key(path: &Path) -> String {
    let value = path.to_string_lossy();
    if cfg!(windows) {
        value
            .trim_start_matches(r"\\?\")
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    } else {
        value.into_owned()
    }
}

pub(super) fn outside(path: &Path, root: &Path) -> bool {
    // Both sides can use an 8.3 alias, a junction or a verbatim path.
    // Reject both lexical and resolved descendants. A resolution error is
    // never evidence that a provider or its account is outside the project.
    if !local_path(path)
        || !local_path(root)
        || Path::new(&path_key(path)).starts_with(path_key(root))
    {
        return false;
    }
    let (Ok(actual), Ok(workspace)) = (path.canonicalize(), root.canonicalize()) else {
        return false;
    };
    local_path(&actual)
        && local_path(&workspace)
        && !Path::new(&path_key(&actual)).starts_with(path_key(&workspace))
}

fn validate_profile(profile: &Profile, root: &Path) -> Result<(), String> {
    if profile.name.trim().is_empty()
        || profile.name.chars().count() > 40
        || profile.name.contains(char::is_control)
        || profile.tool.config().is_none()
    {
        return Err("Use a profile name with 1 to 40 characters.".into());
    }
    let path = &profile.folder;
    if !local_path(path) || !path.is_dir() {
        return Err("Choose an existing account configuration folder.".into());
    }
    let canonical = path
        .canonicalize()
        .map_err(|_| "Cannot access the profile folder.")?;
    if canonical.parent().is_none() || !outside(&canonical, root) {
        return Err("Use a separate configuration folder outside the workspace.".into());
    }
    if let Some(user) = home() {
        for reserved in [user.clone(), user.join(".codex"), user.join(".claude")] {
            if reserved
                .canonicalize()
                .is_ok_and(|p| path_key(&p) == path_key(&canonical))
            {
                return Err(
                    "Choose a dedicated profile folder. The default account is already available."
                        .into(),
                );
            }
        }
    }
    Ok(())
}

impl Settings {
    fn load() -> Result<(Self, Option<String>), String> {
        let path = settings_path().ok_or("Cannot locate the user settings folder.")?;
        let text = match crate::workspace::read(&path, MAX_SETTINGS) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Self::default(), None)),
            Err(e) => return Err(e.to_string()),
        };
        let settings: Self =
            serde_json::from_str(&text).map_err(|_| "Cannot read the saved agent settings.")?;
        if settings.profiles.len() > MAX_PROFILES
            || settings.teams.iter().any(|t| t.roles.len() > MAX_TERMINALS)
        {
            return Err("Agent settings exceed the supported limits.".into());
        }
        Ok((settings, Some(text)))
    }

    fn save(&self, previous: Option<&str>) -> Result<String, String> {
        let path = settings_path().ok_or("Cannot locate the user settings folder.")?;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        if text.len() as u64 > MAX_SETTINGS {
            return Err("Agent settings exceed 128 KiB.".into());
        }
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        crate::workspace::replace(&path, previous, &text).map_err(|e| e.to_string())?;
        Ok(text)
    }

    fn choice(&self, tool: Tool) -> Choice {
        Choice {
            tool,
            model: self.models.get(&tool).cloned().unwrap_or_default(),
            effort: self.efforts.get(&tool).cloned().unwrap_or_default(),
            mode: self.modes.get(&tool).cloned().unwrap_or_default(),
            profile: String::new(),
        }
    }

    fn folder(&self, choice: &Choice, root: &Path) -> Result<Option<PathBuf>, String> {
        if choice.profile.is_empty() {
            return Ok(None);
        }
        let profile = self
            .profiles
            .iter()
            .find(|p| p.tool == choice.tool && p.name == choice.profile)
            .ok_or_else(|| {
                format!(
                    "Profile {} is unavailable. Select another account.",
                    choice.profile
                )
            })?;
        validate_profile(profile, root)?;
        Ok(Some(profile.folder.clone()))
    }
}

#[derive(Clone, Debug)]
struct Executable {
    program: PathBuf,
    entry: Option<PathBuf>,
    arch: Option<&'static str>,
}

fn install_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![];
    if let Some(path) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path));
    }
    if let Some(user) = home() {
        dirs.extend([
            user.join(".local/bin"),
            user.join(".cargo/bin"),
            user.join(".opencode/bin"),
        ]);
    }
    if cfg!(windows) {
        if let Some(roaming) = env::var_os("APPDATA") {
            dirs.push(PathBuf::from(roaming).join("npm"));
        }
        if let Some(prefix) = env::var_os("NPM_CONFIG_PREFIX") {
            dirs.push(PathBuf::from(prefix));
        }
        if let Some(programs) = env::var_os("ProgramFiles") {
            dirs.push(PathBuf::from(programs).join("nodejs"));
        }
        if let Some(local) = env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Microsoft/WinGet/Links"));
        }
    }
    let mut seen = HashSet::new();
    dirs.into_iter()
        .filter(|dir| local_path(dir) && seen.insert(path_key(dir)))
        .filter(|dir| {
            dir.canonicalize()
                .is_ok_and(|p| local_path(&p) && outside(&p, root))
        })
        .collect()
}

fn trusted_file(path: &Path, root: &Path) -> bool {
    local_path(path)
        && path.is_file()
        && path
            .canonicalize()
            .is_ok_and(|p| local_path(&p) && outside(&p, root))
}

fn valid_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text.as_bytes()[0].is_ascii_alphanumeric()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

#[derive(Clone, Copy)]
enum Action<'a> {
    Start,
    Version,
    Help,
    Models,
    SignIn,
    Status,
    Resume(&'a str),
}

fn arguments(choice: &Choice, action: Action<'_>) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let tool = choice.tool;
    if tool.unsupported() {
        return Err("This saved role uses an older Cursor setting. Select Cursor CLI or another agent in Ensembles and save the lineup.".into());
    }
    match action {
        Action::Version => return Ok(vec!["--version".into()]),
        Action::Help => return Ok(vec!["--help".into()]),
        Action::SignIn | Action::Status | Action::Models => {
            let verb = match (tool, action) {
                (Tool::Claude | Tool::OpenCode, Action::SignIn) => ["auth", "login"].as_slice(),
                (Tool::Codex | Tool::Kimi | Tool::CursorCli, Action::SignIn) => {
                    ["login"].as_slice()
                }
                (Tool::Cline, Action::SignIn) => ["auth"].as_slice(),
                (Tool::Claude, Action::Status) => ["auth", "status"].as_slice(),
                (Tool::Codex, Action::Status) => ["login", "status"].as_slice(),
                (Tool::OpenCode, Action::Status) => ["auth", "list", "--pure"].as_slice(),
                (Tool::Antigravity | Tool::CursorCli | Tool::Grok, Action::Models) => {
                    ["models"].as_slice()
                }
                (Tool::OpenCode, Action::Models) => ["models", "--pure"].as_slice(),
                (_, Action::Models) => return Err("Use the agent's own model selector.".into()),
                _ => return Err("Use the agent's own sign-in prompt.".into()),
            };
            return Ok(verb.iter().map(|s| s.to_string()).collect());
        }
        Action::Resume(id) => {
            if !valid_id(id) {
                return Err("This session ID cannot be resumed.".into());
            }
            match tool {
                Tool::Codex => args.extend(["resume".into(), id.into()]),
                Tool::Claude => args.extend(["--resume".into(), id.into()]),
                Tool::Antigravity => args.push(format!("--conversation={id}")),
                _ => return Err("Unsupported session type.".into()),
            }
        }
        Action::Start => {
            if tool == Tool::Cline {
                args.push("--tui".into());
            }
        }
    }
    let model = choice.model.trim();
    if !model.is_empty() && tool.model_option() {
        if model.len() > 150
            || model.starts_with('-')
            || !model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-:./_@+".contains(&b))
        {
            return Err("Enter a model ID without spaces or command options.".into());
        }
        if matches!(action, Action::Resume(_)) && tool == Tool::Codex {
            args.extend(["-c".to_owned(), format!("model=\"{model}\"")]);
        } else {
            args.extend(["--model".to_owned(), model.to_owned()]);
        }
    }
    for (value, allowed, flag, key) in [
        (
            &choice.effort,
            tool.efforts(),
            "--effort",
            "model_reasoning_effort",
        ),
        (
            &choice.mode,
            tool.modes(),
            "--permission-mode",
            "sandbox_mode",
        ),
    ] {
        if value.is_empty() {
            continue;
        }
        if !allowed.contains(&value.as_str()) {
            return Err(format!("Unsupported {} option for {}.", flag, tool.title()));
        }
        if tool == Tool::Codex {
            args.extend(["-c".to_owned(), format!("{key}=\"{value}\"")]);
        } else {
            args.extend([flag.to_owned(), value.clone()]);
        }
    }
    Ok(args)
}

/// Meeting text is only ever sent to a native, directly launched provider.
/// Never run a shell or a wrapper process that could outlive cancellation.
pub(super) fn meeting_in_workspace(claude: bool, root: Option<&Path>) -> Result<Launch, String> {
    let (settings, _) = Settings::load()?;
    let tool = if claude { Tool::Claude } else { Tool::Codex };
    let root = match root {
        Some(root) => root.canonicalize(),
        None => env::current_dir(),
    }
    .map_err(|_| "Cannot verify executable location.")?;
    let launch = launcher(
        &settings,
        &Choice {
            tool,
            ..Default::default()
        },
        &root,
        Action::Start,
    )?;
    private_launch(launch)
}

fn private_launch(mut launch: Launch) -> Result<Launch, String> {
    if !matches!(launch.tool, Tool::Claude | Tool::Codex) || !launch.args.is_empty() {
        return Err("Select the native executable in Agents for private meeting requests.".into());
    }
    launch.interactive = false;
    Ok(launch)
}

fn launcher(
    settings: &Settings,
    choice: &Choice,
    root: &Path,
    action: Action<'_>,
) -> Result<Launch, String> {
    let dirs = install_dirs(root);
    let installed = find_executable(choice.tool, settings, &dirs, root, home().as_deref())?;
    let mut launch = prepare(settings, choice, root, action, installed, &dirs)?;
    if launch.profile.is_none()
        && let Some(key) = choice.tool.config()
        && let Some(folder) = env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    {
        if !local_path(&folder)
            || !folder
                .canonicalize()
                .is_ok_and(|p| local_path(&p) && outside(&p, root))
        {
            return Err(format!(
                "Set {key} to an existing local account folder outside the workspace."
            ));
        }
        launch.profile = Some(folder);
    }
    Ok(launch)
}

fn prepare(
    settings: &Settings,
    choice: &Choice,
    root: &Path,
    action: Action<'_>,
    installed: Executable,
    dirs: &[PathBuf],
) -> Result<Launch, String> {
    let profile = settings.folder(choice, root)?;
    let mut args = arguments(choice, action)?;
    if let Some(script) = installed.entry {
        args.insert(
            0,
            script
                .into_os_string()
                .into_string()
                .map_err(|_| "Invalid Node entry path.")?,
        );
    }
    let path = env::join_paths(
        installed
            .program
            .parent()
            .into_iter()
            .chain(dirs.iter().map(PathBuf::as_path)),
    )
    .map_err(|_| "Cannot prepare the agent search path.")?;
    Ok(Launch {
        identity: Identity {
            tool: choice.tool,
            profile: choice.profile.clone(),
            ..Default::default()
        },
        interactive: matches!(action, Action::Start | Action::Resume(_)),
        resume: matches!(action, Action::Resume(_)),
        program: installed.program,
        args,
        name: choice.label(),
        tool: choice.tool,
        profile,
        path,
    })
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Profiles,
    Ensembles,
    History,
    Usage,
}

#[derive(Default)]
pub(super) struct Agents {
    initialized: bool,
    page: Page,
    settings: Settings,
    baseline: Option<String>,
    detected: BTreeMap<Tool, Result<Executable, String>>,
    choice: Choice,
    binary: String,
    profile_name: String,
    profile_dir: String,
    new_profile: bool,
    team: Team,
    notice: String,
    history: History,
    check: setup::Check,
    grok: grok::Account,
}

impl Agents {
    pub fn profiles(&mut self) {
        self.page = Page::Profiles;
    }
    pub fn ensembles(&mut self) {
        self.page = Page::Ensembles;
    }
    pub fn history(&mut self) {
        self.page = Page::History;
    }

    fn refresh(&mut self, root: &Path) {
        let dirs = install_dirs(root);
        self.detected = Tool::ALL
            .into_iter()
            .map(|tool| {
                (
                    tool,
                    find_executable(tool, &self.settings, &dirs, root, home().as_deref()),
                )
            })
            .collect();
        self.select(self.choice.tool);
    }

    fn select(&mut self, tool: Tool) {
        self.choice = self.settings.choice(tool);
        self.check = Default::default();
        self.grok = Default::default();
        self.binary = self
            .settings
            .binaries
            .get(&tool)
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        self.new_profile = false;
        self.profile_dir.clear();
        self.profile_name.clear();
    }

    fn reload(&mut self, root: &Path) {
        match Settings::load() {
            Ok((settings, baseline)) => {
                if !self.initialized && Tool::ALL.contains(&settings.first_agent) {
                    self.choice.tool = settings.first_agent;
                }
                self.settings = settings;
                self.baseline = baseline;
                self.notice.clear();
            }
            Err(msg) => self.notice = msg,
        }
        self.refresh(root);
        self.history = History::default();
        self.initialized = true;
    }

    fn save(&mut self, settings: Settings) -> bool {
        match settings.save(self.baseline.as_deref()) {
            Ok(text) => {
                self.baseline = Some(text);
                self.settings = settings;
                self.notice = "Settings saved locally.".into();
                true
            }
            Err(error) => {
                self.notice = format!("Save failed. {error} Refresh to load the latest settings.");
                false
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, root: &Path) -> Vec<Launch> {
        if !self.initialized {
            self.reload(root);
        }
        // egui lays out a horizontal row before it knows the height of the
        // last control. Give buttons, pickers and edits the same line box.
        ui.spacing_mut().interact_size.y = CONTROL_HEIGHT;
        ui.spacing_mut().button_padding.y = 5.;
        ui.spacing_mut().item_spacing.y = 7.;
        ui.horizontal_wrapped(|ui| {
            for (page, label) in [
                (Page::Profiles, "Agents"),
                (Page::Ensembles, "Ensembles"),
                (Page::History, "History"),
                (Page::Usage, "Usage"),
            ] {
                if button(ui, label, self.page == page).clicked() {
                    self.page = page;
                    self.notice.clear();
                }
            }
            if ui
                .button("Refresh")
                .on_hover_text("Reload profile settings and check installed programs")
                .clicked()
            {
                self.reload(root);
            }
        });
        ui.separator();
        if !self.notice.is_empty() {
            ui.colored_label(accent_color(), &self.notice);
        }
        let mut launches = Vec::new();
        ScrollArea::vertical()
            .id_salt("agents page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(8.);
                match self.page {
                    Page::Profiles => self.catalog(ui, root, &mut launches),
                    Page::Ensembles => self.ensemble(ui, root, &mut launches),
                    Page::History | Page::Usage => self.history.show(
                        ui,
                        root,
                        &self.settings,
                        self.page == Page::Usage,
                        &mut launches,
                    ),
                }
            })
            .name_scrollbars(ui, "Agents");
        launches
    }

    fn launch(&mut self, root: &Path, action: Action<'_>, launches: &mut Vec<Launch>) {
        match launcher(&self.settings, &self.choice, root, action) {
            Ok(launch) => {
                if self.choice.tool == Tool::Grok && launch.interactive {
                    self.grok = Default::default();
                }
                self.notice.clear();
                launches.push(launch);
            }
            Err(msg) => self.notice = msg,
        }
    }

    fn catalog(&mut self, ui: &mut Ui, root: &Path, launches: &mut Vec<Launch>) {
        ui.heading("Start an agent terminal");
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            for tool in Tool::ALL {
                let label = if self.detected.get(&tool).is_some_and(Result::is_ok) {
                    format!("•  {}", tool.title())
                } else {
                    tool.title().into()
                };
                if button(ui, &label, self.choice.tool == tool).clicked()
                    && self.choice.tool != tool
                {
                    self.select(tool);
                    self.notice.clear();
                }
            }
        });
        ui.add_space(10.);
        let tool = self.choice.tool;
        let available = self.detected.get(&tool).is_some_and(Result::is_ok);
        egui::Frame::new()
            .fill(tile_color())
            .corner_radius(8)
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tool.title()).strong().size(18.));
                    ui.colored_label(
                        if available {
                            success_color()
                        } else {
                            secondary_color()
                        },
                        if available {
                            "CLI detected"
                        } else {
                            "Terminal unavailable"
                        },
                    );
                    if tool == self.settings.first_agent {
                        ui.small("Shown first");
                    } else if ui.button("Show first")
                        .on_hover_text("Select this agent when you next open Agents. No terminal will start.")
                        .clicked() {
                        let mut settings = self.settings.clone();
                        settings.first_agent = tool;
                        self.save(settings);
                    }
                });
                if let Some(Ok(exe)) = self.detected.get(&tool) {
                    if let Some(arch) = exe.arch {
                        let kind = if exe.entry.is_some() { "Node.js" } else { "Native" };
                        ui.label(format!("{kind} · {arch}"));
                    }
                    ui.add(
                        Label::new(
                            RichText::new(exe.program.display().to_string())
                                .color(secondary_color()),
                        )
                        .wrap(),
                    );
                    if let Some(script) = &exe.entry {
                        ui.small(script.display().to_string());
                    }
                } else {
                    if let Some(Err(reason)) = self.detected.get(&tool) {
                        ui.label(reason.as_str());
                    }
                    setup::guidance(ui, tool, self.settings.binaries.contains_key(&tool));
                }
                if matches!(tool, Tool::Codex | Tool::Claude) {
                    let native = matches!(self.detected.get(&tool), Some(Ok(exe)) if exe.entry.is_none());
                    if native {
                        ui.label("Meetings ready · Native executable for the default account");
                    } else {
                        ui.label("Meetings unavailable · Install a native executable for private text.");
                    }
                } else {
                    ui.small("Meeting questions require native Codex or Claude Code.");
                }
                ui.add_space(8.);
                if tool.config().is_some() {
                    ui.horizontal_wrapped(|ui| {
                        field_label(ui, "Account");
                        profile_picker(ui, &self.settings, &mut self.choice, "Account");
                        if button(ui, "+ Profile", false).clicked() {
                            self.new_profile = true;
                        }
                        if !self.choice.profile.is_empty()
                            && ui
                                .button("Forget profile")
                                .on_hover_text("Remove the local name and keep the account folder")
                                .clicked()
                        {
                            let mut settings = self.settings.clone();
                            settings
                                .profiles
                                .retain(|p| p.tool != tool || p.name != self.choice.profile);
                            if self.save(settings) {
                                self.choice.profile.clear();
                                self.history = History::default();
                            }
                        }
                    });
                    if self.new_profile {
                        self.add_profile(ui, root);
                    }
                }
                if matches!(tool, Tool::Codex | Tool::Claude | Tool::Antigravity) {
                    self.check
                        .show(ui, &self.settings, &mut self.choice, root, &mut self.notice);
                }
                if tool.model_option() {
                    launch_options(ui, &mut self.choice);
                    ui.horizontal_wrapped(|ui| {
                        field_label(ui, "Model");
                        field(ui, "Model", &mut self.choice.model, "CLI default", 150, PICKER_WIDTH);
                        if ui.button("Save default").clicked() {
                            match arguments(&self.choice, Action::Start) {
                                Ok(_) => {
                                    let mut settings = self.settings.clone();
                                    settings
                                        .models
                                        .insert(tool, self.choice.model.trim().to_owned());
                                    settings.efforts.insert(tool, self.choice.effort.clone());
                                    settings.modes.insert(tool, self.choice.mode.clone());
                                    self.save(settings);
                                }
                                Err(msg) => self.notice = msg,
                            }
                        }
                    });
                }
                if tool == Tool::Grok {
                    ui.small("Enter a model ID without signing in, or leave Model blank for the CLI default. Grok checks availability when you use the model.");
                }
                ui.add_space(5.);
                ui.add_enabled_ui(available, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if primary(ui, "Start terminal").clicked() {
                            self.launch(root, Action::Start, launches);
                        }
                        if tool==Tool::OpenCode && button(ui, "Start private session",false)
                            .on_hover_text("Requires OpenCode with --standalone support. Closing this terminal also stops its private server.")
                            .clicked(){
                            match launcher(&self.settings,&self.choice,root,Action::Start){
                                Ok(mut launch)=>{launch.private_opencode();launches.push(launch);}
                                Err(msg)=>self.notice=msg,
                            }
                        }
                        if button(ui, "Check version", false)
                            .on_hover_text("Run --version in a visible terminal")
                            .clicked()
                        {
                            self.launch(root, Action::Version, launches);
                        }
                        if matches!(tool, Tool::Grok | Tool::CursorCli) && button(ui, "CLI help", false)
                            .on_hover_text("Show installed command options with --help")
                            .clicked() {
                            self.launch(root, Action::Help, launches);
                        }
                        for (label,action) in [("Sign in",Action::SignIn),("Check sign-in",Action::Status),("List models",Action::Models)]{
                            if arguments(&self.choice,action).is_ok() && button(ui,label,false)
                                .on_hover_text("Run this CLI action in a terminal. The CLI may contact its provider.").clicked(){
                                self.launch(root,action,launches);
                            }
                        }
                    });
                });
                if tool == Tool::OpenCode {
                    ui.label("OpenCode can share a background service between clients. Rafu stops only the normal client. Use Start private session to close its server with the terminal. Fresh agent starts a normal client.");
                }
                if tool == Tool::Grok && let Some(Ok(exe)) = self.detected.get(&tool) {
                    self.grok.show(ui, &self.settings, &exe.program, root);
                } else if available {
                    ui.small("Sign in using the CLI in its visible terminal.");
                }
                if matches!(
                    tool,
                    Tool::Codex | Tool::Claude | Tool::Antigravity | Tool::OpenCode
                ) {
                    ui.horizontal_wrapped(|ui| {
                        for (page, label) in [
                            (Page::Usage, "View usage"),
                            (Page::History, "Browse history"),
                        ] {
                            if tool == Tool::OpenCode && page == Page::History {
                                continue;
                            }
                            if ui.small_button(label).clicked() {
                                self.history = History {
                                    choice: Choice {
                                        tool,
                                        profile: self.choice.profile.clone(),
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                };
                                self.page = page;
                                self.notice.clear();
                            }
                        }
                    });
                }
                ui.add_space(6.);
                if button(ui, "Add to Ensemble", false).clicked() {
                    if self.team.roles.len() >= MAX_TERMINALS {
                        self.notice = "Use up to ten terminals per Ensemble.".into();
                    } else {
                        self.team.roles.push(Role {
                            title: String::new(),
                            choice: self.choice.clone(),
                        });
                        self.page = Page::Ensembles;
                    }
                }
            });
        ui.add_space(10.);
        ui.collapsing("Executable location", |ui| {
            ui.label(
                "Choose the full path to a trusted executable. Clear the path and apply for automatic discovery.",
            );
            if tool == Tool::CursorCli {
                ui.small("Select cursor-agent.cmd in a trusted Cursor CLI installation. Rafu runs its bundled node.exe and index.js directly.");
            } else if tool.package().is_some() {
                ui.small(format!("You can also select {}.cmd from a global npm installation. Rafu uses the package directly and never runs the script.", tool.exe()));
            }
            ui.horizontal_wrapped(|ui| {
                field(ui, "Executable location", &mut self.binary, "Automatic", 32767, 315.);
                #[cfg(windows)]
                if ui.button("Browse").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("CLI", if tool == Tool::CursorCli { &["cmd"][..] } else if tool.package().is_some() { &["exe","cmd"][..] } else { &["exe"][..] })
                        .pick_file()
                {
                    self.binary = path.display().to_string();
                }
                if ui.button("Apply").clicked() {
                    let mut settings = self.settings.clone();
                    if self.binary.trim().is_empty() {
                        settings.binaries.remove(&tool);
                    } else {
                        settings.binaries.insert(tool, self.binary.trim().into());
                        if let Err(reason) = find_executable(tool, &settings, &install_dirs(root), root, home().as_deref()) {
                            self.notice = reason;
                            return;
                        }
                    }
                    if self.save(settings) {
                        self.refresh(root);
                    }
                }
            });
        });
    }

    fn add_profile(&mut self, ui: &mut Ui, root: &Path) {
        field(
            ui,
            "Account name",
            &mut self.profile_name,
            "Account name",
            40,
            310.,
        );
        ui.horizontal_wrapped(|ui| {
            field(
                ui,
                "Configuration folder",
                &mut self.profile_dir,
                "Existing configuration folder",
                32767,
                310.,
            );
            #[cfg(windows)]
            if ui.button("Browse").clicked()
                && let Some(folder) = rfd::FileDialog::new().pick_folder()
            {
                self.profile_dir = folder.display().to_string();
            }
        });
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Save profile", false).clicked() {
                let profile = Profile {
                    tool: self.choice.tool,
                    name: self.profile_name.trim().to_owned(),
                    folder: self.profile_dir.trim().into(),
                };
                if self.settings.profiles.len() >= MAX_PROFILES {
                    self.notice = "You can save up to 16 profiles.".into();
                } else if let Err(error) = validate_profile(&profile, root) {
                    self.notice = error;
                } else if self.settings.profiles.iter().any(|p| {
                    p.tool == profile.tool
                        && (p.name.eq_ignore_ascii_case(&profile.name)
                            || path_key(&p.folder) == path_key(&profile.folder))
                }) {
                    self.notice =
                        "This agent already has a profile with that name or folder.".into();
                } else {
                    let mut settings = self.settings.clone();
                    settings.profiles.push(profile.clone());
                    if self.save(settings) {
                        self.choice.profile = profile.name;
                        self.new_profile = false;
                        self.profile_name.clear();
                        self.profile_dir.clear();
                    }
                }
            }
            if ui.button("Cancel").clicked() {
                self.new_profile = false;
            }
        });
    }

    fn ensemble(&mut self, ui: &mut Ui, root: &Path, launches: &mut Vec<Launch>) {
        ui.heading("Ensembles");
        ui.label("Open independent interactive sessions together in this Ensemble.");
        if self
            .team
            .roles
            .iter()
            .any(|role| role.choice.tool == Tool::Grok)
        {
            ui.small("Name each Grok role to identify its terminal. Enter a model ID or leave Model blank for the CLI default. Find IDs in Agents → Grok Build → List models.");
        }
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            for team in &self.settings.teams {
                if button(ui, &team.name, team.name == self.team.name).clicked() {
                    self.team = team.clone();
                }
            }
            if ui.button("New Ensemble").clicked() {
                self.team = Team::default();
            }
        });
        ui.horizontal_wrapped(|ui| {
            field(
                ui,
                "Ensemble name",
                &mut self.team.name,
                "Ensemble name",
                40,
                210.,
            );
            if ui.button("Save lineup").clicked() {
                let mut settings = self.settings.clone();
                self.team.name = self.team.name.trim().to_owned();
                if self.team.name.is_empty() || self.team.roles.is_empty() {
                    self.notice = "Name the Ensemble and add at least one terminal.".into();
                } else {
                    settings
                        .teams
                        .retain(|t| !t.name.eq_ignore_ascii_case(&self.team.name));
                    settings.teams.push(self.team.clone());
                    self.save(settings);
                }
            }
            if self.settings.teams.iter().any(|t| t.name == self.team.name)
                && ui.button("Forget lineup").clicked()
            {
                let mut settings = self.settings.clone();
                settings.teams.retain(|t| t.name != self.team.name);
                if self.save(settings) {
                    self.team = Team::default();
                }
            }
        });
        ui.separator();
        let mut remove = None;
        for (i, role) in self.team.roles.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                if role_controls(ui, i + 1, &self.settings, role) {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.team.roles.remove(i);
        }
        let unsupported = self
            .team
            .roles
            .iter()
            .any(|role| role.choice.tool.unsupported());
        if unsupported {
            ui.label("A saved role uses an older Cursor setting. Select Cursor CLI or another agent for that role before starting this lineup.");
        }
        ui.add_space(10.);
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(self.team.roles.len() < MAX_TERMINALS, |ui| {
                if button(ui, "+ Terminal", false).clicked() {
                    self.team.roles.push(Role {
                        title: String::new(),
                        choice: self.choice.clone(),
                    });
                }
            });
            if !self.team.roles.is_empty()
                && ui
                    .add_enabled_ui(!unsupported, |ui| {
                        primary(ui, &format!("Start all ({})", self.team.roles.len())).clicked()
                    })
                    .inner
            {
                match self.team.launches(&self.settings, root) {
                    Err(msg) => self.notice = msg,
                    Ok(list) => {
                        self.notice.clear();
                        *launches = list;
                    }
                }
            }
        });
    }
}

const CONTROL_HEIGHT: f32 = 32.;
const PICKER_WIDTH: f32 = 158.;

fn field_label(ui: &mut Ui, name: &str) {
    ui.add_sized(
        [68., CONTROL_HEIGHT],
        Label::new(name).halign(egui::Align::Min),
    );
}

fn field(ui: &mut Ui, name: &str, text: &mut String, hint: &str, limit: usize, width: f32) {
    let response = ui.add(
        TextEdit::singleline(text)
            .min_size(egui::vec2(width, CONTROL_HEIGHT))
            .desired_width(width - 14.)
            .margin(egui::Margin::symmetric(7, 3))
            .vertical_align(egui::Align::Center)
            .char_limit(limit)
            .hint_text(hint),
    );
    response.named(name);
}

fn picker(ui: &mut Ui, label: &str, selected: String, options: impl FnOnce(&mut Ui)) {
    // A ComboBox width alone is only a minimum. Constrain the child so a
    // long profile name cannot displace the columns to its right.
    ui.allocate_ui_with_layout(
        egui::vec2(PICKER_WIDTH, CONTROL_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            let response = ComboBox::from_id_salt(label)
                .width(PICKER_WIDTH)
                .truncate()
                .selected_text(&selected)
                .show_ui(ui, options)
                .response;
            response
                .ctx
                .accesskit_node_builder(response.id, |node| node.set_value(selected.as_str()));
            response.named(label).on_hover_text(selected);
        },
    );
}

fn option_picker(ui: &mut Ui, label: &str, value: &mut String, options: &[&str]) {
    let selected = if value.is_empty() {
        "CLI default".to_owned()
    } else {
        value.clone()
    };
    picker(ui, label, selected, |ui| {
        ui.selectable_value(value, String::new(), "CLI default");
        for &option in options {
            ui.selectable_value(value, option.to_owned(), option);
        }
    });
}

fn launch_options(ui: &mut Ui, choice: &mut Choice) {
    for (label, value, choices) in [
        ("Effort", &mut choice.effort, choice.tool.efforts()),
        ("Mode", &mut choice.mode, choice.tool.modes()),
    ] {
        if !choices.is_empty() {
            ui.horizontal(|ui| {
                field_label(ui, label);
                option_picker(ui, label, value, choices);
            });
        }
    }
}

fn tool_picker(ui: &mut Ui, settings: &Settings, choice: &mut Choice, name: &str) {
    picker(ui, name, choice.tool.title().into(), |ui| {
        for tool in Tool::ALL {
            if ui
                .selectable_label(tool == choice.tool, tool.title())
                .clicked()
                && choice.tool != tool
            {
                *choice = settings.choice(tool);
            }
        }
    });
}

fn profile_picker(ui: &mut Ui, settings: &Settings, choice: &mut Choice, label: &str) {
    let selected = if choice.profile.is_empty() {
        "Default".to_owned()
    } else {
        choice.profile.clone()
    };
    picker(ui, label, selected, |ui| {
        ui.selectable_value(&mut choice.profile, String::new(), "Default");
        for p in settings.profiles.iter().filter(|p| p.tool == choice.tool) {
            ui.selectable_value(&mut choice.profile, p.name.clone(), &p.name);
        }
    });
}

fn role_controls(ui: &mut Ui, number: usize, settings: &Settings, role: &mut Role) -> bool {
    let mut remove = false;
    egui::Frame::new()
        .fill(tile_color())
        .inner_margin(10)
        .corner_radius(8)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Keep a logical group together on wrap. Fixed width cells align
            // equivalent controls across roles with different provider options.
            ui.horizontal_wrapped(|ui| {
                let mut cell = |caption: &str, draw: &mut dyn FnMut(&mut Ui, &str)| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(PICKER_WIDTH, CONTROL_HEIGHT + 24.),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(PICKER_WIDTH);
                            ui.small(caption);
                            draw(ui, &format!("Terminal {number} {caption}"));
                        },
                    );
                };
                cell("Role", &mut |ui, name| {
                    field(ui, name, &mut role.title, "Role name", 40, PICKER_WIDTH)
                });
                cell("Agent", &mut |ui, name| {
                    tool_picker(ui, settings, &mut role.choice, name)
                });
                if role.choice.tool.model_option() {
                    cell("Model", &mut |ui, name| {
                        field(
                            ui,
                            name,
                            &mut role.choice.model,
                            "CLI default",
                            150,
                            PICKER_WIDTH,
                        )
                    });
                }
                for (label, value, choices) in [
                    (
                        "Effort",
                        &mut role.choice.effort,
                        role.choice.tool.efforts(),
                    ),
                    ("Mode", &mut role.choice.mode, role.choice.tool.modes()),
                ] {
                    if !choices.is_empty() {
                        cell(label, &mut |ui, name| {
                            option_picker(ui, name, value, choices)
                        });
                    }
                }
                if role.choice.tool.config().is_some() {
                    cell("Account", &mut |ui, name| {
                        profile_picker(ui, settings, &mut role.choice, name)
                    });
                }
                ui.allocate_ui_with_layout(
                    egui::vec2(90., CONTROL_HEIGHT + 24.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.small(format!("Terminal {number}"));
                        let action = ui
                            .button("Remove")
                            .named(&format!("Remove terminal {number}"));
                        remove = action.clicked();
                    },
                );
            });
        });
    remove
}

const SAMPLE: u64 = 128 * 1024;
const MAX_SCAN: u64 = 64 * 1024 * 1024;
const MAX_DETAIL: u64 = 8 * 1024 * 1024;

#[derive(Default)]
struct Transcript {
    id: String,
    cwd: String,
    name: String,
    time: String,
    model: String,
    turns: Vec<(bool, String)>,
    tokens: Option<u64>,
    limits: Vec<Quota>,
    partial: bool,
    usage_partial: bool,
}

struct Quota {
    minutes: u64,
    used: f64,
    reset: Option<u64>,
    recorded: String,
}

fn rate_limits(value: &Value, time: &str) -> Vec<Quota> {
    ["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let window = &value[key];
            let used = window["used_percent"].as_f64()?;
            let minutes = window["window_minutes"].as_u64()?;
            if !(0.0..=100.0).contains(&used) || minutes == 0 {
                return None;
            }
            Some(Quota {
                minutes,
                used,
                reset: window["resets_at"].as_u64(),
                recorded: time.into(),
            })
        })
        .collect()
}

fn show_quota(ui: &mut Ui, limits: &[Quota]) {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    for limit in limits {
        let window = match limit.minutes {
            m if m % 1440 == 0 => format!("{}d", m / 1440),
            m if m % 60 == 0 => format!("{}h", m / 60),
            m => format!("{m}min"),
        };
        let reset = match limit.reset {
            Some(t) if t <= now => " · window ended".into(),
            Some(t) => format!(
                " · resets in {}h {}m",
                (t - now) / 3600,
                (t - now) % 3600 / 60
            ),
            None => String::new(),
        };
        ui.add(
            egui::ProgressBar::new((limit.used / 100.) as f32)
                .fill(if limit.used >= 85. {
                    accent_color()
                } else {
                    info_color()
                })
                .desired_width(320.)
                .text(format!("{window} · {:.1}% used{reset}", limit.used)),
        );
    }
    ui.small(format!(
        "Account quota recorded {} by the CLI.",
        limits[0].recorded
    ));
}

fn string(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

fn message(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.trim().to_owned();
    }
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| {
            matches!(
                v["type"].as_str(),
                Some("input_text" | "output_text" | "text")
            )
        })
        .filter_map(|v| v["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn injected(text: &str) -> bool {
    [
        "<environment_context>",
        "<user_instructions>",
        "# AGENTS.md instructions",
        "<system-reminder>",
        "<permissions instructions>",
        "<skill>",
    ]
    .iter()
    .any(|tag| text.trim_start().starts_with(tag))
}

fn parse_history(tool: Tool, bytes: &[u8]) -> Option<Transcript> {
    let mut transcript = Transcript::default();
    let mut fallback = Vec::new();
    let mut counted = usage::ClaudeCounts::default();
    for line in bytes.split(|b| *b == b'\n') {
        let Ok(entry) = serde_json::from_slice::<Value>(line) else {
            transcript.usage_partial |= !line.iter().all(u8::is_ascii_whitespace);
            continue;
        };
        let Some(kind) = entry["type"].as_str() else {
            continue;
        };
        if entry["isSidechain"] == true || entry["isMeta"] == true {
            continue;
        }
        if let Some(timestamp) = entry["timestamp"].as_str() {
            transcript.time = timestamp.chars().take(48).collect();
        }
        if tool == Tool::Codex {
            let payload = &entry["payload"];
            match kind {
                "session_meta" => {
                    if payload["source"].get("subagent").is_some() {
                        return None;
                    }
                    transcript.id = string(payload, "id");
                    transcript.cwd = string(payload, "cwd");
                }
                "turn_context" => {
                    if transcript.cwd.is_empty() {
                        transcript.cwd = string(payload, "cwd");
                    }
                    transcript.model = string(payload, "model");
                }
                "response_item" if payload["type"] == "message" => {
                    let user = payload["role"] == "user";
                    if !user && payload["role"] != "assistant" {
                        continue;
                    }
                    let text = message(&payload["content"]);
                    if !text.is_empty() && !(user && injected(&text)) {
                        transcript.turns.push((user, text));
                    }
                }
                "event_msg" => {
                    let event = payload["type"].as_str().unwrap_or_default();
                    if event == "token_count" {
                        let limits = rate_limits(&payload["rate_limits"], &transcript.time);
                        if !limits.is_empty() {
                            transcript.limits = limits;
                        }
                        if let Some(total) =
                            payload["info"]["total_token_usage"]["total_tokens"].as_u64()
                        {
                            transcript.tokens = Some(total);
                        }
                    } else if matches!(event, "user_message" | "agent_message") {
                        let text = string(payload, "message");
                        if !text.is_empty() && !injected(&text) {
                            fallback.push((event == "user_message", text));
                        }
                    }
                }
                _ => {}
            }
        } else if tool == Tool::Claude {
            if transcript.cwd.is_empty() {
                transcript.cwd = string(&entry, "cwd");
            }
            if transcript.id.is_empty() {
                transcript.id = string(&entry, "sessionId");
            }
            match kind {
                "custom-title" => transcript.name = string(&entry, "customTitle"),
                "ai-title" if transcript.name.is_empty() => {
                    transcript.name = string(&entry, "aiTitle")
                }
                "user" | "assistant" => {
                    let msg = &entry["message"];
                    let text = message(&msg["content"]);
                    if !text.is_empty() && !injected(&text) {
                        transcript.turns.push((kind == "user", text));
                    }
                    if kind == "assistant" {
                        if let Some(model) = msg["model"].as_str() {
                            transcript.model = model.into();
                        }
                        counted.record(msg);
                    }
                }
                _ => {}
            }
        }
    }
    if tool == Tool::Claude {
        counted.finish(&mut transcript);
    }
    if transcript.turns.is_empty() {
        transcript.turns = fallback;
    }
    if !valid_id(&transcript.id) || transcript.cwd.is_empty() {
        return None;
    }
    transcript.time = usage::timestamp(&transcript.time);
    for limit in &mut transcript.limits {
        limit.recorded = usage::timestamp(&limit.recorded);
    }
    if transcript.name.is_empty() {
        transcript.name = transcript
            .turns
            .iter()
            .find(|(user, _)| *user)
            .map(|(_, text)| text.clone())
            .unwrap_or_else(|| transcript.id.clone());
    }
    transcript.name = transcript
        .name
        .chars()
        .take(140)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    Some(transcript)
}

fn read_sample(path: &Path, limit: u64) -> Option<(Vec<u8>, bool)> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.is_symlink() {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut bytes = Vec::with_capacity(meta.len().min(limit) as usize);
    if meta.len() > limit {
        let half = limit / 2;
        (&mut file).take(half).read_to_end(&mut bytes).ok()?;
        bytes.push(b'\n');
        file.seek(SeekFrom::End(-(half as i64))).ok()?;
        file.take(half).read_to_end(&mut bytes).ok()?;
    } else {
        file.take(limit).read_to_end(&mut bytes).ok()?;
    }
    Some((bytes, meta.len() > limit))
}

fn session_file(path: &Path, tool: Tool, root: &Path, limit: u64) -> Option<Transcript> {
    let (bytes, partial) = read_sample(path, limit)?;
    let mut transcript = parse_history(tool, &bytes)?;
    if path_key(Path::new(&transcript.cwd)) != path_key(root) {
        return None;
    }
    transcript.partial = partial;
    Some(transcript)
}

struct Session {
    path: PathBuf,
    transcript: Transcript,
}

#[derive(Default)]
struct Index {
    results: Vec<Session>,
    limited: bool,
    error: Option<&'static str>,
}

// Match file URLs in the vendor index without following network shares.
fn file_uri(path: &Path) -> Option<String> {
    use std::fmt::Write;
    let mut name = path.to_str()?.to_owned();
    if cfg!(windows) {
        name = name.trim_start_matches(r"\\?\").replace('\\', "/");
        if !name.as_bytes().get(1).is_some_and(|c| *c == b':') {
            return None;
        }
        name.insert(0, '/');
    }
    if !name.starts_with('/') || name.starts_with("//") {
        return None;
    }
    let mut uri = "file://".to_owned();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"/:-_.".contains(&byte) {
            uri.push(byte as char);
        } else {
            write!(&mut uri, "%{byte:02X}").ok()?;
        }
    }
    Some(uri)
}

fn uri_path(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    let path = path.strip_prefix("localhost").unwrap_or(path);
    if !path.starts_with('/') || path.contains(['?', '#']) {
        return None;
    }
    let mut bytes = path.bytes();
    let mut decoded = Vec::new();
    while let Some(c) = bytes.next() {
        decoded.push(if c == b'%' {
            let mut nibble = || (bytes.next()? as char).to_digit(16).map(|d| d as u8);
            (nibble()? << 4) | nibble()?
        } else {
            c
        });
    }
    let path = String::from_utf8(decoded).ok()?;
    if path.starts_with("//") || path.contains('\0') {
        return None;
    }
    let path = if cfg!(windows) { &path[1..] } else { &path };
    Path::new(path).is_absolute().then(|| path.into())
}

fn antigravity_turns(data: &mut Transcript, bytes: &[u8]) {
    for line in bytes.split(|b| *b == b'\n') {
        let Ok(step) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let text = step["content"].as_str().unwrap_or_default().trim();
        match step["type"].as_str() {
            Some("USER_INPUT") => {
                let text = if let Some((_, content)) = text.split_once("<USER_REQUEST>") {
                    let Some((typed, _)) = content.split_once("</USER_REQUEST>") else {
                        continue;
                    };
                    typed.trim()
                } else if text.starts_with("<ADDITIONAL_METADATA>")
                    || text.starts_with("<USER_SETTINGS_CHANGE>")
                {
                    continue;
                } else {
                    text
                };
                if !text.is_empty() {
                    data.turns.push((true, text.into()));
                }
            }
            Some("PLANNER_RESPONSE") => {
                if !text.is_empty() {
                    data.turns.push((false, text.into()));
                }
                if let Some(model) = step["model"].as_str() {
                    data.model = model.chars().take(150).collect();
                }
                if let Some(tokens) = step["total_tokens"].as_u64().or_else(|| {
                    Some(
                        step["input_tokens"]
                            .as_u64()?
                            .saturating_add(step["output_tokens"].as_u64()?),
                    )
                }) {
                    data.tokens = Some(data.tokens.unwrap_or_default().saturating_add(tokens));
                }
            }
            _ => {}
        }
    }
}

// immutable=1 keeps SQLite from creating shared-memory files in a live CLI account.
fn scan_antigravity(folder: &Path, root: &Path, detail: Option<&str>) -> Result<Index, ()> {
    use rusqlite::{Connection, OpenFlags};
    let db = folder.join("conversation_summaries.db");
    if !db.symlink_metadata().is_ok_and(|m| m.is_file()) || !trusted_file(&db, root) {
        return Err(());
    }
    let connection = Connection::open_with_flags(
        format!("{}?immutable=1", file_uri(&db).ok_or(())?),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|_| ())?;
    let mut query=connection.prepare(
        "SELECT substr(conversation_id,1,129), substr(coalesce(nullif(title,''),preview,''),1,140),
                substr(last_modified_time,1,48), substr(workspace_uris,1,8192)
         FROM conversation_summaries
         WHERE nesting_depth=0 AND parent_conversation_id='' AND step_count>0
         AND app_data_dir='antigravity-cli' AND (?1 IS NULL OR conversation_id=?1)
         ORDER BY last_modified_time DESC LIMIT 2001").map_err(|_|())?;
    let mut rows = query.query([detail]).map_err(|_| ())?;
    let mut index = Index::default();
    let mut count = 0;
    let base = folder.canonicalize().map_err(|_| ())?;
    while let Some(row) = rows.next().map_err(|_| ())? {
        count += 1;
        if count > 2000 || index.results.len() >= 200 {
            index.limited = true;
            break;
        }
        let Ok(id) = row.get::<_, String>(0) else {
            continue;
        };
        if !valid_id(&id) {
            continue;
        }
        let Ok(uris) = row.get::<_, String>(3) else {
            continue;
        };
        let Ok(uris) = serde_json::from_str::<Vec<String>>(&uris) else {
            continue;
        };
        let Some(cwd) = uris.iter().find_map(|s| uri_path(s)) else {
            continue;
        };
        if path_key(&cwd) != path_key(root) {
            continue;
        }
        let path = folder
            .join("brain")
            .join(&id)
            .join(".system_generated/logs/transcript_full.jsonl");
        if !path.canonicalize().is_ok_and(|p| p.starts_with(&base)) {
            continue;
        }
        let Some((bytes, partial)) =
            read_sample(&path, if detail.is_some() { MAX_DETAIL } else { SAMPLE })
        else {
            continue;
        };
        let mut transcript = Transcript {
            name: row
                .get::<_, String>(1)
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.clone()),
            time: usage::timestamp(&row.get::<_, String>(2).unwrap_or_default()),
            id,
            cwd: cwd.display().to_string(),
            partial,
            ..Default::default()
        };
        antigravity_turns(&mut transcript, &bytes);
        if detail.is_none() {
            transcript.turns = Vec::new();
        }
        index.results.push(Session { path, transcript });
    }
    usage::sort(&mut index.results);
    Ok(index)
}

// Codex updates names by appending records. Read only the recent tail and
// retain names solely for sessions already matched to this workspace.
fn codex_names(folder: &Path, index: &mut Index) {
    let Some(parent) = folder.parent() else {
        return;
    };
    let file = parent.join("session_index.jsonl");
    if !file.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return;
    }
    let Ok(mut file) = fs::File::open(file) else {
        return;
    };
    let Ok(meta) = file.metadata() else {
        return;
    };
    let limit = 1024 * 1024;
    if file
        .seek(SeekFrom::Start(meta.len().saturating_sub(limit)))
        .is_err()
    {
        return;
    }
    let mut bytes = Vec::new();
    if file.take(limit).read_to_end(&mut bytes).is_err() {
        return;
    }
    let mut rows: BTreeMap<_, _> = index
        .results
        .iter_mut()
        .map(|s| (s.transcript.id.as_str(), &mut s.transcript.name))
        .collect();
    for line in bytes.split(|b| *b == b'\n') {
        let Ok(data) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if let (Some(id), Some(name)) = (data["id"].as_str(), data["thread_name"].as_str())
            && let Some(title) = rows.get_mut(id)
            && !name.trim().is_empty()
        {
            **title = name.trim().chars().take(140).collect();
        }
    }
}

fn scan(folder: &Path, tool: Tool, root: &Path) -> Index {
    if tool == Tool::Antigravity {
        return scan_antigravity(folder,root,None).unwrap_or_else(|_|Index{
            error:Some("Cannot read Antigravity's local conversation index. Check the CLI installation and database format."),
            ..Default::default()
        });
    }
    let mut index = Index::default();
    let mut paths = Vec::new();
    let limit = 20_000;
    let mut walk = ignore::WalkBuilder::new(folder);
    walk.standard_filters(false)
        .max_depth(Some(if tool == Tool::Codex { 4 } else { 2 }))
        .follow_links(false);
    for (n, entry) in walk.build().take(limit + 1).enumerate() {
        if n == limit {
            index.limited = true;
            break;
        }
        let Ok(entry) = entry else {
            continue;
        };
        let path = entry.path();
        if !entry.file_type().is_some_and(|kind| kind.is_file())
            || path.extension().is_none_or(|s| s != "jsonl")
        {
            continue;
        }
        if tool == Tool::Codex
            && !path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("rollout-"))
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        paths.push((
            meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            meta.len(),
            path.to_owned(),
        ));
    }
    paths.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    let mut budget = MAX_SCAN;
    // First match workspace and session from a small sample. Spend a separate
    // bounded read budget only on matching Claude logs, one file at a time.
    let mut usage_budget = MAX_SCAN;
    let mut ids = HashSet::new();
    for (_, bytes, path) in paths {
        if index.results.len() >= 200 || bytes.min(SAMPLE) > budget {
            index.limited = true;
            break;
        }
        budget -= bytes.min(SAMPLE);
        if let Some(mut transcript) = session_file(&path, tool, root, SAMPLE)
            && ids.insert(transcript.id.clone())
        {
            if tool == Tool::Claude && transcript.partial {
                let limit = MAX_DETAIL.min(usage_budget);
                if limit > SAMPLE {
                    usage_budget -= bytes.min(limit);
                    if let Some(full) = session_file(&path, tool, root, limit)
                        && full.id == transcript.id
                    {
                        transcript = full;
                    }
                }
            }
            transcript.turns = Vec::new();
            index.results.push(Session { path, transcript });
        }
    }
    if tool == Tool::Codex && !index.results.is_empty() {
        codex_names(folder, &mut index);
    }
    usage::sort(&mut index.results);
    index
}

enum HistoryData {
    List(Index),
    Detail(Option<Transcript>),
}

#[derive(Default)]
struct History {
    choice: Choice,
    index: Option<Index>,
    detail: Option<Transcript>,
    detail_page: usize,
    task: Option<mpsc::Receiver<HistoryData>>,
    filter: String,
    message: String,
    source: Option<PathBuf>,
    opencode: usage::OpenCode,
}

impl History {
    fn run(&mut self, ui: &Ui, job: impl FnOnce() -> HistoryData + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = ui.ctx().clone();
        self.task = Some(rx);
        self.message.clear();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    fn load(&mut self, ui: &Ui, root: &Path, settings: &Settings) {
        let config = match settings.folder(&self.choice, root) {
            Ok(Some(p)) => p,
            Ok(None) => match self.choice.tool.default_folder() {
                Some(p) => p,
                None => {
                    self.message = "Cannot locate the CLI configuration folder.".into();
                    return;
                }
            },
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let tool = self.choice.tool;
        let folder = match tool {
            Tool::Claude => config.join("projects"),
            Tool::Antigravity => config.clone(),
            _ => config.join("sessions"),
        };
        if !local_path(&folder)
            || !folder.is_dir()
            || !folder.canonicalize().is_ok_and(|p| outside(&p, root))
        {
            self.message = "Select an account with local history outside the workspace.".into();
            return;
        }
        self.index = None;
        self.detail = None;
        self.source = Some(config);
        let root = root.to_owned();
        self.run(ui, move || HistoryData::List(scan(&folder, tool, &root)));
    }

    fn show(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        settings: &Settings,
        usage: bool,
        launches: &mut Vec<Launch>,
    ) {
        if !usage && self.choice.tool == Tool::OpenCode {
            *self = Self::default();
        }
        ui.heading(if usage {
            "Local usage"
        } else {
            "Session history"
        });
        if usage {
            ui.small("Local records only. Codex may include a saved limit snapshot. OpenCode reports recorded costs. Rafu does not request live account limits.");
        } else {
            ui.small("Codex, Claude Code and Antigravity support local conversation imports. Use the other CLIs for their own history.");
        }
        if self.choice.tool != Tool::OpenCode {
            ui.label("Read this folder's conversations from the selected CLI account.");
        }
        let before = self.choice.clone();
        ui.horizontal_wrapped(|ui| {
            for tool in [Tool::Codex, Tool::Claude, Tool::Antigravity, Tool::OpenCode] {
                if tool == Tool::OpenCode && !usage {
                    continue;
                }
                if button(ui, tool.title(), self.choice.tool == tool).clicked() {
                    self.choice = Choice {
                        tool,
                        ..Default::default()
                    };
                }
            }
            if self.choice.tool.config().is_some() {
                profile_picker(ui, settings, &mut self.choice, "Account");
            }
            if self.choice != before {
                *self = Self {
                    choice: self.choice.clone(),
                    ..Default::default()
                };
            }
            if self.choice.tool != Tool::OpenCode
                && ui
                    .add_enabled(self.task.is_none(), egui::Button::new("Load sessions"))
                    .clicked()
            {
                self.load(ui, root, settings);
            }
        });
        if self.choice.tool == Tool::OpenCode {
            self.opencode.show(ui, root);
            return;
        }
        if let Some(task) = &self.task {
            match task.try_recv() {
                Ok(HistoryData::List(index)) => {
                    self.index = Some(index);
                    self.task = None;
                }
                Ok(HistoryData::Detail(mut data)) => {
                    self.detail_page = 0;
                    if let Some(item) = &mut data
                        && let Some(index) = &self.index
                        && let Some(row) = index.results.iter().find(|s| s.transcript.id == item.id)
                    {
                        item.name = row.transcript.name.clone();
                    }
                    if data.is_none() {
                        self.message =
                            "The session changed or is unavailable. Reload sessions.".into();
                    }
                    self.detail = data;
                    self.task = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    return;
                }
                Err(_) => {
                    self.task = None;
                    self.message = "History could not be loaded.".into();
                }
            }
        }
        if !self.message.is_empty() {
            ui.colored_label(accent_color(), &self.message);
        }
        let Some(index) = &self.index else {
            return;
        };
        if let Some(msg) = index.error {
            ui.colored_label(accent_color(), msg);
            return;
        }
        if self.choice.tool == Tool::Antigravity {
            ui.small("Antigravity may take time to write recent sessions to its index.");
        }
        if index.limited {
            ui.colored_label(
                accent_color(),
                "Showing the most recent sessions within the scan limit.",
            );
        }
        if index.results.is_empty() {
            ui.label("No sessions found for this workspace.");
            return;
        }
        if let Some(data) = &self.detail
            && !usage
        {
            let mut back = false;
            ui.collapsing("Resume options", |ui| {
                ui.horizontal_wrapped(|ui| {
                    field_label(ui, "Model");
                    field(
                        ui,
                        "Resume model",
                        &mut self.choice.model,
                        "Session default",
                        150,
                        PICKER_WIDTH,
                    );
                });
                launch_options(ui, &mut self.choice);
            });
            ui.horizontal_wrapped(|ui| {
                back = button(ui, "All sessions", false).clicked();
                if ui
                    .button("Copy handoff")
                    .on_hover_text("Copy the last six visible conversation turns as plain text")
                    .clicked()
                {
                    let mut summary = format!("{}\n\n", data.name);
                    for (user, text) in data.turns.iter().skip(data.turns.len().saturating_sub(6)) {
                        summary.push_str(if *user { "User\n" } else { "Assistant\n" });
                        summary.extend(text.chars().take(4096));
                        summary.push_str("\n\n");
                    }
                    ui.ctx().copy_text(summary);
                }
                if primary(ui, "Resume in terminal…").clicked() {
                    let folder = settings
                        .folder(&self.choice, root)
                        .ok()
                        .and_then(|p| p.or_else(|| self.choice.tool.default_folder()));
                    if folder != self.source {
                        self.message =
                            "The account changed. Reload sessions before resuming.".into();
                    } else {
                        match launcher(settings, &self.choice, root, Action::Resume(&data.id)) {
                            Ok(launch) => launches.push(launch),
                            Err(error) => self.message = error,
                        }
                    }
                }
            });
            ui.heading(&data.name);
            ui.small(format!("{}   {}", data.time, data.model));
            if data.partial {
                ui.colored_label(
                    accent_color(),
                    "Large conversation. Displaying its beginning and end.",
                );
            }
            const PAGE: usize = 30;
            let pages = data.turns.len().div_ceil(PAGE);
            if pages > 1 {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(self.detail_page > 0, egui::Button::new("Previous"))
                        .clicked()
                    {
                        self.detail_page -= 1;
                    }
                    ui.label(format!("Page {} of {pages}", self.detail_page + 1));
                    if ui
                        .add_enabled(self.detail_page + 1 < pages, egui::Button::new("Next"))
                        .clicked()
                    {
                        self.detail_page += 1;
                    }
                    if ui.button("Latest").clicked() {
                        self.detail_page = pages - 1;
                    }
                });
            }
            for (i, (user, text)) in data
                .turns
                .iter()
                .enumerate()
                .skip(PAGE * self.detail_page)
                .take(PAGE)
            {
                ui.push_id(i, |ui| {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.colored_label(
                            if *user { info_color() } else { success_color() },
                            if *user {
                                "You"
                            } else {
                                self.choice.tool.title()
                            },
                        );
                        if ui.small_button("Copy").clicked() {
                            ui.ctx().copy_text(text.clone());
                        }
                    });
                    if text.len() <= 12 * 1024 {
                        ui.add(Label::new(text).wrap().selectable(true));
                    } else {
                        let end = text.floor_char_boundary(12 * 1024);
                        ui.add(Label::new(&text[..end]).wrap().selectable(true));
                        ui.collapsing("Show remaining text", |ui| {
                            ui.add(Label::new(&text[end..]).wrap().selectable(true));
                        });
                    }
                });
            }
            if back {
                self.detail = None;
            }
            return;
        }
        if usage {
            if let Some(snapshot) = index
                .results
                .iter()
                .map(|s| &s.transcript.limits)
                .filter(|s| !s.is_empty())
                .max_by_key(|s| &s[0].recorded)
            {
                show_quota(ui, snapshot);
                ui.add_space(8.);
            }
        }
        field(
            ui,
            "Filter sessions",
            &mut self.filter,
            "Filter by title, UTC date or model",
            512,
            320.,
        );
        let query = self.filter.trim().to_lowercase();
        if usage {
            usage::summary(ui, &index.results, &query);
        }
        let mut clicked = None;
        for session in index.results.iter().filter(|s| usage::matches(s, &query)) {
            let data = &session.transcript;
            ui.separator();
            if usage {
                ui.label(&data.name);
                ui.colored_label(
                    if data.partial || data.usage_partial {
                        accent_color()
                    } else {
                        success_color()
                    },
                    usage::description(data),
                );
            } else if ui
                .add(egui::Button::new(&data.name).wrap().frame(false))
                .clicked()
            {
                clicked = Some((session.path.clone(), data.id.clone()));
            }
            ui.small(format!("{}   {}", data.time, data.model));
        }
        if let Some((path, id)) = clicked {
            let tool = self.choice.tool;
            let root = root.to_owned();
            let config = self.source.clone();
            self.run(ui, move || {
                if tool == Tool::Antigravity {
                    return HistoryData::Detail(config.and_then(|folder| {
                        scan_antigravity(&folder, &root, Some(&id))
                            .ok()?
                            .results
                            .pop()
                            .map(|s| s.transcript)
                    }));
                }
                HistoryData::Detail(
                    session_file(&path, tool, &root, MAX_DETAIL).filter(|s| s.id == id),
                )
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    pub(super) struct Fixture(PathBuf);

    impl Fixture {
        pub(super) fn new(label: &str) -> Self {
            let base = env::temp_dir().join(format!(
                "rafu-agent-{label}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&base).unwrap();
            Self(base)
        }

        pub(super) fn dir(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(&path).unwrap();
            path
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn options(tool: Tool) -> Choice {
        Choice {
            tool,
            ..Default::default()
        }
    }

    #[test]
    fn safe_argument_vectors_for_agent_actions() {
        assert_eq!(
            arguments(&options(Tool::OpenCode), Action::Models).unwrap(),
            ["models", "--pure"]
        );
        assert!(arguments(&options(Tool::Cursor), Action::Status).is_err());
        let cursor = options(Tool::CursorCli);
        assert_eq!(arguments(&cursor, Action::SignIn).unwrap(), ["login"]);
        assert_eq!(arguments(&cursor, Action::Models).unwrap(), ["models"]);
        assert_eq!(arguments(&cursor, Action::Help).unwrap(), ["--help"]);
        assert!(arguments(&cursor, Action::Status).is_err());
        assert_eq!(
            arguments(&options(Tool::Kimi), Action::SignIn).unwrap(),
            ["login"]
        );
        assert_eq!(
            arguments(&options(Tool::Cline), Action::SignIn).unwrap(),
            ["auth"]
        );
        assert!(arguments(&options(Tool::Gemini), Action::Status).is_err());
        let mut codex = options(Tool::Codex);
        assert_eq!(arguments(&codex, Action::SignIn).unwrap(), ["login"]);
        assert_eq!(
            arguments(&codex, Action::Resume("safe-id")).unwrap(),
            ["resume", "safe-id"]
        );
        for id in ["", "--help", "a b", "a&&b", "..", "1/2"] {
            assert!(arguments(&codex, Action::Resume(id)).is_err());
        }
        codex.model = "--option".into();
        assert!(arguments(&codex, Action::Start).is_err());
        let claude = options(Tool::Claude);
        assert_eq!(
            arguments(&claude, Action::Status).unwrap(),
            ["auth", "status"]
        );
        assert_eq!(
            arguments(&claude, Action::Resume("session.2")).unwrap(),
            ["--resume", "session.2"]
        );
        for tool in Tool::ALL {
            let mut c = options(tool);
            c.model = "vendor/model.test-2".into();
            let args = arguments(&c, Action::Start).unwrap();
            match tool {
                Tool::Kimi => assert!(args.is_empty()),
                Tool::Cline => assert_eq!(args, ["--tui", "--model", "vendor/model.test-2"]),
                _ => assert_eq!(args, ["--model", "vendor/model.test-2"]),
            }
        }
    }

    #[test]
    fn isolation_resolves_both_workspace_and_target_and_fails_closed() {
        let temp = Fixture::new("isolation");
        let project = temp.dir("workspace");
        let inside = temp.dir("workspace/nested");
        let other = temp.dir("workspace sibling");
        assert!(!outside(&inside.canonicalize().unwrap(), &project));
        assert!(!outside(&inside, &project.canonicalize().unwrap()));
        assert!(!outside(&other.join("../workspace/nested"), &project));
        assert!(!outside(&other, &temp.0.join("missing")));
        assert!(outside(&other, &project));
    }
    #[test]
    fn profile_cannot_silently_revert_or_cross_workspace() {
        let temp = Fixture::new("profiles");
        let root = temp.dir("project");
        let mut settings = Settings::default();
        let mut choice = options(Tool::Claude);
        choice.profile = "Work".into();
        assert!(settings.folder(&choice, &root).is_err());
        let mut work = Profile {
            tool: choice.tool,
            name: choice.profile.clone(),
            folder: temp.dir("project/inside"),
        };
        assert!(validate_profile(&work, &root).is_err());
        work.folder = temp.dir("account");
        settings.profiles.push(work.clone());
        settings.teams.push(Team {
            name: "Pair".into(),
            roles: vec![Role {
                title: "Review".into(),
                choice: choice.clone(),
            }],
        });
        let settings: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(settings.teams[0].roles[0].choice, choice);
        assert_eq!(
            settings.folder(&choice, &root).unwrap(),
            Some(work.folder.clone())
        );
        choice.tool = Tool::Codex;
        assert!(settings.folder(&choice, &root).is_err());
        fs::remove_dir(work.folder).unwrap();
        choice.tool = Tool::Claude;
        assert!(settings.folder(&choice, &root).is_err());
    }

    #[test]
    fn terminal_receives_only_selected_account_and_clean_environment() {
        let temp = Fixture::new("env");
        let profile = temp.dir("work");
        let launch = Launch {
            identity: Identity::default(),
            interactive: false,
            resume: false,
            program: temp.0.join("cli"),
            name: "Test".into(),
            profile: Some(profile.clone()),
            args: vec![],
            path: Default::default(),
            tool: Tool::Codex,
        };
        let mut cmd = CommandBuilder::new(&launch.program);
        for key in [
            "OPENAI_API_KEY",
            "NODE_OPTIONS",
            "CLAUDE_CONFIG_DIR",
            "RAFU_SESSION",
        ] {
            cmd.env(key, "fixture");
        }
        launch.configure(&mut cmd);
        for key in [
            "OPENAI_API_KEY",
            "NODE_OPTIONS",
            "CLAUDE_CONFIG_DIR",
            "RAFU_SESSION",
        ] {
            assert!(cmd.get_env(key).is_none());
        }
        assert_eq!(cmd.get_env("CODEX_HOME"), Some(profile.as_os_str()));
    }

    #[test]
    fn codex_conversations_filter_metadata_and_use_last_total() {
        let sample=br#"{"type":"session_meta","payload":{"id":"test","cwd":"/project"}}
{"type":"turn_context","payload":{"model":"test-model"}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>ignore"}]}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Do it"}]}}
{"type":"event_msg","payload":{"type":"user_message","message":"Do it"}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Done"}]}}
{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":6}}}}
{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":8}}}}
broken"#;
        let session = parse_history(Tool::Codex, sample).unwrap();
        assert_eq!(
            session.turns,
            [(true, "Do it".to_string()), (false, "Done".to_string())]
        );
        assert_eq!(session.tokens, Some(8));
        assert_eq!(session.name, "Do it");
        assert_eq!(session.model, "test-model");
        assert!(parse_history(Tool::Codex,br#"{"type":"session_meta","payload":{"id":"test","cwd":"/project","source":{"subagent":{}}}}"#).is_none());
    }

    #[test]
    fn claude_conversations_count_messages_once() {
        let sample=br#"{"type":"user","sessionId":"one","cwd":"/project","message":{"content":"Hello"}}
{"type":"user","isSidechain":true,"message":{"content":"Hidden"}}
{"type":"assistant","message":{"id":"a","model":"test","content":[{"type":"text","text":"Hi"}],"usage":{"input_tokens":12,"output_tokens":5,"cache_read_input_tokens":2}}}
{"type":"assistant","message":{"id":"a","content":[{"type":"tool_use","name":"ignore"}],"usage":{"input_tokens":12}}}
{"type":"custom-title","customTitle":"A session"}"#;
        let session = parse_history(Tool::Claude, sample).unwrap();
        assert_eq!(session.tokens, Some(19));
        assert_eq!(session.turns.len(), 2);
        assert_eq!(session.name, "A session");
    }

    #[test]
    fn bounded_history_scan_scopes_by_workspace() {
        let temp = Fixture::new("history");
        let root = temp.dir("workspace");
        let folder = temp.dir("sessions");
        let date = temp.dir("sessions/2026/01/02");
        for (id, cwd) in [("correct", &root), ("other", &folder)] {
            let record = json!({"type":"session_meta","payload":{"id":id,"cwd":cwd}});
            fs::write(date.join(format!("rollout-{id}.jsonl")), record.to_string()).unwrap();
        }
        fs::write(
            temp.0.join("session_index.jsonl"),
            br#"{"id":"correct","thread_name":"Old"}
{"id":"correct","thread_name":"Current"}"#,
        )
        .unwrap();
        let index = scan(&folder, Tool::Codex, &root);
        assert_eq!(index.results.len(), 1);
        assert_eq!(index.results[0].transcript.name, "Current");
        assert_eq!(index.results[0].transcript.id, "correct");
    }

    #[test]
    fn immutable_antigravity_index_excludes_foreign_and_child_sessions() {
        let temp = Fixture::new("agy");
        let root = temp.dir("workspace % spaces");
        let base = temp.dir("agy data #1");
        let log = temp
            .dir("agy data #1/brain/s1/.system_generated/logs")
            .join("transcript_full.jsonl");
        fs::write(&log,br#"{"type":"USER_INPUT","content":"<USER_REQUEST>Hello</USER_REQUEST><ADDITIONAL_METADATA>hidden"}
{"type":"PLANNER_RESPONSE","content":"Hi","input_tokens":5,"output_tokens":2}
{"type":"GENERIC","content":"tool result"}"#).unwrap();
        let uri = file_uri(&root).unwrap();
        assert_eq!(uri_path(&uri).unwrap(), root);
        assert!(uri_path("file://server/path").is_none());
        let path = base.join("conversation_summaries.db");
        {
            let db = rusqlite::Connection::open(&path).unwrap();
            db.execute_batch("CREATE TABLE conversation_summaries (conversation_id, title, preview, last_modified_time, workspace_uris, nesting_depth, parent_conversation_id, step_count, app_data_dir);").unwrap();
            for (uri, depth) in [(&uri, 0), (&uri, 1), (&file_uri(&base).unwrap(), 0)] {
                db.execute("INSERT INTO conversation_summaries VALUES ('s1','Title','','2026-01-01',?1,?2,'',2,'antigravity-cli')",rusqlite::params![json!([uri]).to_string(),depth]).unwrap();
            }
        }
        let index = scan_antigravity(&base, &root, Some("s1")).unwrap();
        assert_eq!(index.results.len(), 1);
        let data = &index.results[0].transcript;
        assert_eq!(
            data.turns,
            [(true, "Hello".to_owned()), (false, "Hi".to_owned())]
        );
        assert_eq!(data.tokens, Some(7));
        assert_eq!(fs::read_dir(&base).unwrap().count(), 2);
        assert_eq!(
            arguments(&options(Tool::Antigravity), Action::Resume("s1")).unwrap(),
            ["--conversation=s1"]
        );
    }

    #[test]
    fn resume_options_enforce_cli_modes_and_efforts() {
        let mut c = options(Tool::Codex);
        c.mode = "read-only".into();
        c.effort = "medium".into();
        c.model = "test-1".into();
        assert_eq!(
            arguments(&c, Action::Resume("s1")).unwrap(),
            [
                "resume",
                "s1",
                "-c",
                "model=\"test-1\"",
                "-c",
                "model_reasoning_effort=\"medium\"",
                "-c",
                "sandbox_mode=\"read-only\""
            ]
        );
        c.mode = "unknown".into();
        assert!(arguments(&c, Action::Start).is_err());
        c.tool = Tool::Claude;
        c.mode = "plan".into();
        c.effort = "max".into();
        assert_eq!(
            arguments(&c, Action::Start).unwrap(),
            [
                "--model",
                "test-1",
                "--effort",
                "max",
                "--permission-mode",
                "plan"
            ]
        );
    }

    #[test]
    fn quota_snapshots_require_valid_usage_windows() {
        let limits = rate_limits(
            &json!({"primary":{"used_percent":42.5,"window_minutes":300},"secondary":{"used_percent":105,"window_minutes":10080}}),
            "now",
        );
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0].used, 42.5);
        assert_eq!(limits[0].minutes, 300);
    }

    #[test]
    fn setup_controls_are_named_and_aligned_at_windows_display_scales() {
        for scale in [1., 1.5, 2.] {
            for width in [420., 860., 1280.] {
                let ctx = egui::Context::default();
                ctx.enable_accesskit();
                crate::view::theme(&ctx);
                let mut app = Agents {
                    initialized: true,
                    ..Default::default()
                };
                app.choice.profile = "W".repeat(40);
                app.team.roles.push(Role {
                    title: "W".repeat(40),
                    choice: app.choice.clone(),
                });
                app.team.roles.push(Role {
                    title: "Reviewer".into(),
                    choice: options(Tool::Antigravity),
                });
                let render = |app: &mut Agents| {
                    let mut input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 1000.),
                        )),
                        ..Default::default()
                    };
                    input
                        .viewports
                        .get_mut(&egui::ViewportId::ROOT)
                        .unwrap()
                        .native_pixels_per_point = Some(scale);
                    ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            assert!(app.show(ui, Path::new("project")).is_empty());
                        });
                    })
                    .platform_output
                    .accesskit_update
                    .unwrap()
                };
                let bounds = |tree: &egui::accesskit::TreeUpdate, name: &str| {
                    let rect = tree
                        .nodes
                        .iter()
                        .find(|(_, node)| node.label() == Some(name))
                        .unwrap_or_else(|| panic!("Missing {name}"))
                        .1
                        .bounds()
                        .unwrap();
                    assert!(
                        rect.x0 >= 0. && rect.x1 <= width as f64,
                        "{name} {rect:?} width {width} scale {scale}"
                    );
                    assert!(
                        (rect.height() - CONTROL_HEIGHT as f64).abs() <= 1.,
                        "{name} {rect:?} scale {scale}"
                    );
                    rect
                };
                let profile = render(&mut app);
                let account = bounds(&profile, "Account");
                for name in ["Effort", "Mode", "Model"] {
                    let rect = bounds(&profile, name);
                    assert!(
                        (rect.x0 - account.x0).abs() <= 1.,
                        "{name} {rect:?} account {account:?}"
                    );
                }
                app.page = Page::Ensembles;
                let ensemble = render(&mut app);
                bounds(&ensemble, "Ensemble name");
                let role = bounds(&ensemble, "Terminal 1 Role");
                for caption in ["Role", "Agent", "Model", "Effort"] {
                    let first = bounds(&ensemble, &format!("Terminal 1 {caption}"));
                    let second = bounds(&ensemble, &format!("Terminal 2 {caption}"));
                    assert!((first.x0 - second.x0).abs() <= 1., "Unaligned {caption}");
                }
                let mut prev = role;
                for name in [
                    "Terminal 1 Agent",
                    "Terminal 1 Model",
                    "Terminal 1 Effort",
                    "Terminal 1 Mode",
                    "Terminal 1 Account",
                    "Remove terminal 1",
                ] {
                    let rect = bounds(&ensemble, name);
                    if rect.y0 < prev.y1 {
                        assert!(
                            rect.x0 >= prev.x1 && (prev.y0 - rect.y0).abs() <= 1.,
                            "{name} {rect:?} after {prev:?}"
                        );
                    } else {
                        assert!(
                            width < 1280. && (rect.x0 - role.x0).abs() <= 1.,
                            "{name} {rect:?} width {width}"
                        );
                    }
                    prev = rect;
                }
            }
        }
    }

    #[test]
    fn grok_panel_exposes_explicit_launch_and_account_actions_without_running_them() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::view::theme(&ctx);
        let mut app = Agents {
            initialized: true,
            ..Default::default()
        };
        app.select(Tool::Grok);
        app.detected.insert(
            Tool::Grok,
            Ok(Executable {
                program: PathBuf::from("fixture/grok.exe"),
                entry: None,
                arch: Some("arm64"),
            }),
        );
        let tree = ctx
            .run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(app.show(ui, Path::new("project")).is_empty());
                });
            })
            .platform_output
            .accesskit_update
            .unwrap();
        assert!(matches!(app.grok, grok::Account::Unchecked));
        for name in [
            "Start terminal",
            "Check version",
            "Model",
            "Save default",
            "List models",
            "CLI help",
            "Check sign-in",
            "Show first",
            "Add to Ensemble",
        ] {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some(name)),
                "Missing {name}"
            );
        }
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, node)| node.label().is_some_and(|s| s.contains("Cursor (legacy)")))
        );
    }

    #[test]
    fn ensemble_model_fields_depend_on_cli_support_not_sign_in() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = Agents {
            initialized: true,
            page: Page::Ensembles,
            ..Default::default()
        };
        app.team.roles = [
            Tool::Grok,
            Tool::Grok,
            Tool::Claude,
            Tool::Kimi,
            Tool::Cursor,
        ]
        .into_iter()
        .map(|tool| Role {
            choice: options(tool),
            ..Default::default()
        })
        .collect();
        app.grok = grok::Account::Checked(Some(false));
        let tree = ctx
            .run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(app.show(ui, Path::new("project")).is_empty());
                });
            })
            .platform_output
            .accesskit_update
            .unwrap();
        for index in 1..=5 {
            let name = format!("Terminal {index} Model");
            let editable = tree
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some(name.as_str()) && !node.is_disabled());
            assert_eq!(editable, index <= 3, "{name}");
        }
    }

    #[test]
    fn grok_actions_take_model_only_on_interactive_starts() {
        let mut choice = options(Tool::Grok);
        assert!(arguments(&choice, Action::Start).unwrap().is_empty());
        choice.model = "gpt-6.2-sol".into();
        assert_eq!(
            arguments(&choice, Action::Start).unwrap(),
            ["--model", "gpt-6.2-sol"]
        );
        for (action, arg) in [
            (Action::Models, "models"),
            (Action::Version, "--version"),
            (Action::Help, "--help"),
        ] {
            assert_eq!(arguments(&choice, action).unwrap(), [arg]);
        }
        for model in [
            "--help",
            "gpt-6.2-sol --flag",
            "id;foobar",
            "a\\b",
            "gpt-6.2\nsol",
        ] {
            choice.model = model.into();
            assert!(arguments(&choice, Action::Start).is_err());
        }
    }

    #[test]
    fn panels_render_without_implicit_launches() {
        let ctx = egui::Context::default();
        let mut app = Agents {
            initialized: true,
            ..Default::default()
        };
        app.team.roles.push(Role::default());
        for page in [Page::Profiles, Page::Ensembles, Page::History, Page::Usage] {
            app.page = page;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(app.show(ui, Path::new("project")).is_empty());
                });
            });
        }
    }
}
