//! Grok 2.0.31 can return exit code 0 while logged out. Only the explicit
//! boolean from whoami is a status signal. Keep all other output off the UI.
use super::*;
use std::{
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const MAX_OUTPUT: u64 = 32 * 1024;
const TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Default)]
pub(super) enum Account {
    #[default]
    Unchecked,
    Checking(mpsc::Receiver<Option<bool>>),
    Checked(Option<bool>),
}

impl Account {
    pub(super) fn show(&mut self, ui: &mut Ui, settings: &Settings, expected: &Path, root: &Path) {
        if let Self::Checking(rx) = self {
            match rx.try_recv() {
                Ok(value) => *self = Self::Checked(value),
                Err(mpsc::TryRecvError::Disconnected) => *self = Self::Checked(None),
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        ui.horizontal_wrapped(|ui| {
            let checking = matches!(self, Self::Checking(_));
            if ui
                .add_enabled(!checking, egui::Button::new("Check sign-in"))
                .on_hover_text("Run grok whoami --format json. The CLI may contact xAI. Rafu shows only your sign-in status.")
                .clicked()
            {
                let (tx, rx) = mpsc::channel();
                let ctx = ui.ctx().clone();
                let root = root.to_owned();
                let settings = settings.clone();
                let expected = expected.to_owned();
                *self = Self::Checking(rx);
                // Keep the timeout independent of whether the panel stays visible.
                if thread::Builder::new().spawn(move || {
                    let result = check(&settings, &root, &expected, TIMEOUT);
                    let _ = tx.send(result);
                    ctx.request_repaint();
                }).is_err() {
                    *self = Self::Checked(None);
                }
            }
            ui.label(match self {
                Self::Unchecked => "Sign-in not checked",
                Self::Checking(_) => "Checking Grok sign-in…",
                Self::Checked(None) => "Sign-in unknown. Refresh and try again.",
                Self::Checked(Some(true)) => "Last check · Signed in",
                Self::Checked(Some(false)) => "Last check · Signed out",
            });
        });
        ui.small("Start terminal to sign in to Grok Build, then check sign-in again.");
    }
}

/// Use the installation directory as the working directory to avoid loading
/// workspace configuration. Revalidate the displayed binary before each check.
pub(super) fn check(
    settings: &Settings,
    root: &Path,
    expected: &Path,
    timeout: Duration,
) -> Option<bool> {
    // Account checks must never inherit per-session model or effort flags.
    let choice = Choice {
        tool: Tool::Grok,
        ..Default::default()
    };
    let launch = launcher(settings, &choice, root, Action::Start).ok()?;
    let folder = launch.program.parent()?;
    if launch.program != expected || !launch.args.is_empty() || !outside(folder, root) {
        return None;
    }
    let mut clean = CommandBuilder::new(&launch.program);
    launch.configure(&mut clean);
    let mut cmd = Command::new(&launch.program);
    cmd.env_clear()
        .envs(clean.iter_full_env_as_str())
        .args(["whoami", "--format", "json"])
        .current_dir(folder)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().ok()?;
    let output = child.stdout.take().expect("piped stdout");
    let start = Instant::now();
    if let Ok(reader) = thread::Builder::new().spawn(move || parse(output)) {
        // A descendant may retain a pipe handle. Never wait for an unfinished reader.
        while start.elapsed() < timeout {
            match child.try_wait() {
                Ok(Some(status)) if !status.success() => return None,
                Ok(Some(_)) if reader.is_finished() => return reader.join().ok()?,
                Err(_) => break,
                _ => thread::sleep(Duration::from_millis(25)),
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

fn parse(output: impl Read) -> Option<bool> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Status {
        is_authenticated: bool,
    }
    let mut data = Vec::new();
    output.take(MAX_OUTPUT + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 > MAX_OUTPUT {
        return None;
    }
    Some(
        serde_json::from_slice::<Status>(&data)
            .ok()?
            .is_authenticated,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn synthetic_whoami_checks_args_directory_exit_code_and_timeout() {
        use super::super::tests::Fixture;
        use std::os::unix::fs::PermissionsExt;

        let temp = Fixture::new("whoami");
        let root = temp.dir("Project Ω");
        let program = temp.dir("Programs Ω").join("grok");
        let mut settings = Settings::default();
        settings.binaries.insert(Tool::Grok, program.clone());
        settings.models.insert(Tool::Grok, "gpt-6.2-sol".into());
        let run = |body: &str, timeout| {
            let fixture = format!(
                r#"#!/bin/sh
[ "$#" = 3 ] && [ "$1" = whoami ] && [ "$2" = --format ] && [ "$3" = json ] || exit 1
[ "$PWD/grok" -ef "$0" ] || exit 1
echo 'private diagnostic' >&2
{body}
"#
            );
            fs::write(&program, fixture).unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
            check(&settings, &root, &program, timeout)
        };
        assert_eq!(
            run(r#"echo '{"isAuthenticated":false}'"#, TIMEOUT),
            Some(false)
        );
        assert_eq!(
            run(r#"echo '{"isAuthenticated":true}'"#, TIMEOUT),
            Some(true)
        );
        assert_eq!(
            run(r#"echo '{"isAuthenticated":true}' && exit 3"#, TIMEOUT),
            None
        );
        assert_eq!(run("exec /bin/sleep 5", Duration::from_millis(100)), None);
    }

    #[test]
    fn whoami_only_accepts_a_boolean_and_discards_account_details() {
        for (raw, expected) in [
            (
                r#"{"isAuthenticated":false,"email":"private"}"#,
                Some(false),
            ),
            (r#"{"isAuthenticated":true,"token":"private"}"#, Some(true)),
            (r#"{"isAuthenticated":"true"}"#, None),
            (r#"{"isAuthenticated":false,"isAuthenticated":true}"#, None),
            (r#"{"account":{"isAuthenticated":true}}"#, None),
            (r#"{"isAuthenticated":true} trailing text"#, None),
            ("Not logged in", None),
            ("", None),
        ] {
            assert_eq!(parse(raw.as_bytes()), expected);
        }
        let huge = format!(
            r#"{{"isAuthenticated":true,"data":"{}"}}"#,
            "x".repeat(MAX_OUTPUT as usize)
        );
        assert_eq!(parse(huge.as_bytes()), None);
    }
}
