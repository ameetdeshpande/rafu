//! Give only this interactive Grok process a Rafu MCP definition. A profile
//! contains no credential, project text, model, permission or trust override.
use super::*;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub(super) struct Profile(PathBuf);

fn definition(exe: &str) -> String {
    // Use ACP stdio format. Grok spawns the child with the current environment.
    // Inline agent definitions do not expand TOML placeholders. Never replace
    // the inherited session capability with a literal or put it in this file.
    let data = json!({
        "name":"rafu-ensemble",
        "description":"Interactive Grok Build with Rafu Ensemble messaging",
        "mcpServers":[{"rafu":{
            "command":exe,"args":["--ensemble-mcp"],"env":[]
        }}]
    });
    // JSON is also a YAML mapping. It safely quotes executable paths.
    format!("---\n{data}\n---\n")
}

impl Profile {
    pub(super) fn prepare(exe: &str, cmd: &mut portable_pty::CommandBuilder) -> io::Result<Self> {
        let root = Path::new(cmd.get_cwd().ok_or(io::ErrorKind::InvalidInput)?);
        let directory = std::env::temp_dir();
        if !crate::agents::outside(&directory, root) {
            return Err(io::Error::other(
                "Grok MCP needs a local temporary folder outside the workspace.",
            ));
        }
        let id = getrandom::u64().map_err(|_| io::Error::other("No secure random source"))?;
        let path = directory.join(format!("rafu-grok-{id:016x}.md"));
        let mut opts = fs::OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&path)?;
        let profile = Self(path);
        file.write_all(definition(exe).as_bytes())?;
        drop(file);
        // A shared agent leader would have a different process environment.
        // The 2.0.31 unified background service rejects --agent on real
        // interactive starts, even when --version accepts it. Use Grok's
        // process-local fallback. Existing explicit agent settings win.
        cmd.arg("--no-leader");
        cmd.env("GROK_AGENT", &profile.0);
        Ok(profile)
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portable_pty::CommandBuilder;
    #[test]
    fn terminal_profiles_are_distinct_ephemeral_and_secret_free() {
        let exe = r#"C:\Rafu Ω\Rafu.exe"#;
        let make = || {
            let mut cmd = CommandBuilder::new("grok");
            cmd.cwd(std::env::current_dir().unwrap());
            cmd.args(["--model", "gpt-6.2-sol"]);
            cmd.env("RAFU_MCP_SESSION", "secret-test-only");
            let profile = Profile::prepare(exe, &mut cmd).unwrap();
            assert_eq!(cmd.get_argv()[2], "gpt-6.2-sol");
            assert_eq!(cmd.get_argv()[3], "--no-leader");
            assert_eq!(cmd.get_argv().len(), 4);
            assert_eq!(cmd.get_env("GROK_AGENT"), Some(profile.0.as_os_str()));
            profile
        };
        let first = make();
        let second = make();
        let path = first.0.clone();
        assert_ne!(path, second.0);
        let data = fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(data.lines().nth(1).unwrap()).unwrap();
        let server = &value["mcpServers"][0]["rafu"];
        assert_eq!(server["command"], exe);
        assert_eq!(server["env"], json!([]));
        assert!(!data.contains("RAFU_MCP_SESSION"));
        assert!(!data.contains("secret-test-only"));
        assert!(!data.contains("permission"));
        drop(first);
        assert!(!path.exists());
        assert!(second.0.is_file());
    }
}
