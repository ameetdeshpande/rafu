//! Resolve known installation layouts. Treat an npm .cmd as a directory
//! hint only. Never parse, invoke or forward arguments to a shell shim.
use super::*;
#[path = "cursor.rs"]
mod cursor;

impl Tool {
    pub(super) fn package(self) -> Option<&'static str> {
        Some(match self {
            Self::Codex => "@openai/codex",
            Self::Claude => "@anthropic-ai/claude-code",
            Self::Cline => "cline",
            Self::Gemini => "@google/gemini-cli",
            Self::OpenCode => "opencode-ai",
            _ => return None,
        })
    }

    pub(super) fn unsupported(self) -> bool {
        self == Self::Cursor
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Architecture {
    X64,
    Arm64,
}

impl Architecture {
    fn from_machine(machine: u16) -> Option<Self> {
        match machine {
            0x8664 => Some(Self::X64),
            0xaa64 => Some(Self::Arm64),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::X64 => "x64",
            Self::Arm64 => "arm64",
        }
    }
}

fn architectures() -> &'static [Architecture] {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, IsWow64Process2};
        let mut native = 0;
        let mut process = 0;
        // SAFETY: pseudo handle for this process and two writable u16 outputs.
        if unsafe { IsWow64Process2(GetCurrentProcess(), &mut process, &mut native) } != 0 {
            match Architecture::from_machine(native) {
                Some(Architecture::Arm64) if cfg!(target_arch = "x86_64") => {
                    // Running x64 Rafu here proves that x64 emulation is active.
                    return &[Architecture::Arm64, Architecture::X64];
                }
                Some(Architecture::Arm64) => return &[Architecture::Arm64],
                Some(Architecture::X64) => return &[Architecture::X64],
                None => return &[],
            }
        }
    }
    match env::consts::ARCH {
        "x86_64" => &[Architecture::X64],
        "aarch64" => &[Architecture::Arm64],
        _ => &[],
    }
}

/// Check the PE format and machine, without executing the file. This rejects
/// npm placeholder scripts with .exe extensions. It does not verify a publisher.
fn pe_arch(path: &Path) -> io::Result<Option<Architecture>> {
    let mut file = fs::File::open(path)?;
    let mut dos = [0; 64];
    file.read_exact(&mut dos)?;
    let offset = u32::from_le_bytes(dos[60..].try_into().unwrap());
    if &dos[..2] != b"MZ" || !(64..=1024 * 1024).contains(&offset) {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(offset.into()))?;
    let mut pe = [0; 26];
    file.read_exact(&mut pe)?;
    let flags = u16::from_le_bytes([pe[22], pe[23]]);
    if &pe[..4] != b"PE\0\0" || flags & 0x2002 != 2 || pe[24..] != [0x0b, 0x02] {
        return Ok(None);
    }
    Ok(Architecture::from_machine(u16::from_le_bytes([
        pe[4], pe[5],
    ])))
}

fn verify_location(path: &Path, root: &Path) -> Result<(), String> {
    if !local_path(path) {
        return Err("Use an absolute local drive path. Network paths are unsupported.".into());
    }
    if !path.is_file() {
        return Err("File missing or inaccessible. Refresh or clear the saved path.".into());
    }
    if !outside(path, root) {
        return Err("Choose an installation outside the current workspace.".into());
    }
    if !trusted_file(path, root) {
        return Err("The file resolves to a network path or into the workspace.".into());
    }
    Ok(())
}

/// 'arches' is None only on the non-Windows development host.
fn native(path: &Path, root: &Path, arches: Option<&[Architecture]>) -> Result<Executable, String> {
    verify_location(path, root)?;
    let arch = if let Some(arches) = arches {
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        {
            return Err("Choose a Windows .exe file.".into());
        }
        let arch = pe_arch(path)
            .ok()
            .flatten()
            .ok_or("This is not a native 64-bit Windows executable.")?;
        if !arches.contains(&arch) {
            return Err(format!(
                "This {} binary is incompatible with this Windows host.",
                arch.name()
            ));
        }
        Some(arch.name())
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if !fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0) {
                return Err("The selected file lacks execute permission.".into());
            }
        }
        None
    };
    Ok(Executable {
        program: path.to_owned(),
        entry: None,
        arch,
    })
}

// npm may keep platform packages nested or hoist them to the global prefix.
fn candidates(tool: Tool, package: &Path, modules: &Path, arch: Architecture) -> Vec<PathBuf> {
    let cpu = arch.name();
    let mut programs = Vec::new();
    let mut add = |base: &Path| match tool {
        Tool::Codex => {
            let triple = match arch {
                Architecture::Arm64 => "aarch64-pc-windows-msvc",
                Architecture::X64 => "x86_64-pc-windows-msvc",
            };
            let vendor = base.join("vendor").join(triple);
            programs.push(vendor.join("bin/codex.exe"));
            programs.push(vendor.join("codex/codex.exe"));
        }
        Tool::Claude => programs.push(base.join("claude.exe")),
        Tool::Cline => programs.push(base.join("bin/cline.exe")),
        Tool::OpenCode => programs.push(base.join("bin/opencode.exe")),
        _ => {}
    };
    let optional = match tool {
        Tool::Codex => format!("@openai/codex-win32-{cpu}"),
        Tool::Claude => format!("@anthropic-ai/claude-code-win32-{cpu}"),
        Tool::Cline => format!("@cline/cli-windows-{cpu}"),
        Tool::OpenCode => format!("opencode-windows-{cpu}"),
        _ => return programs,
    };
    add(&package.join("node_modules").join(&optional));
    add(&modules.join(optional));
    if tool == Tool::Codex {
        add(package);
    }
    if tool == Tool::Claude {
        programs.push(package.join("bin/claude.exe"));
    }
    programs
}

fn npm(
    tool: Tool,
    prefix: &Path,
    root: &Path,
    dirs: &[PathBuf],
    arches: Option<&[Architecture]>,
) -> Result<Executable, String> {
    let name = tool
        .package()
        .ok_or("This CLI needs a native installation.")?;
    let modules = prefix.join("node_modules");
    let package = modules.join(name);
    let manifest = package.join("package.json");
    verify_location(&manifest, root)
        .map_err(|e| format!("Cannot verify {name}/package.json. {e}"))?;
    let data = crate::workspace::read(&manifest, 256 * 1024)
        .map_err(|_| "Cannot read the npm package manifest.")?;
    let json: Value = serde_json::from_str(&data).map_err(|_| "Invalid npm package manifest.")?;
    if json["name"].as_str() != Some(name) {
        return Err(format!(
            "Expected npm package {name}. Check the installation."
        ));
    }
    if let Some(arches) = arches {
        for &arch in arches {
            for path in candidates(tool, &package, &modules, arch) {
                if let Ok(binary) = native(&path, root, Some(&[arch])) {
                    return Ok(binary);
                }
            }
        }
    }
    // An installed package can only select between known, fixed filenames.
    // Never use arbitrary 'bin' strings as paths or command-line arguments.
    let bin = json["bin"][tool.exe()]
        .as_str()
        .or_else(|| json["bin"].as_str())
        .unwrap_or("");
    let bin = bin.strip_prefix("./").unwrap_or(bin);
    if !matches!(
        (tool, bin),
        (Tool::Gemini, "bundle/gemini.js" | "dist/index.js")
            | (Tool::Codex, "bin/codex.js")
            | (Tool::Claude, "cli.js")
    ) {
        return Err(format!(
            "No compatible native executable or supported Node entry in {name}. Reinstall for this architecture."
        ));
    }
    let script = package.join(bin);
    verify_location(&script, root).map_err(|e| format!("Cannot verify {name}/{bin}. {e}"))?;
    let node = if arches.is_some() { "node.exe" } else { "node" };
    let mut exe = dirs
        .iter()
        .find_map(|dir| native(&dir.join(node), root, arches).ok())
        .ok_or("Install a compatible Node.js outside the workspace and add it to PATH.")?;
    exe.entry = Some(script);
    Ok(exe)
}

pub(super) fn find_executable(
    tool: Tool,
    settings: &Settings,
    dirs: &[PathBuf],
    root: &Path,
    user: Option<&Path>,
) -> Result<Executable, String> {
    locate(
        tool,
        settings,
        dirs,
        root,
        user,
        cfg!(windows).then(architectures),
    )
}

fn locate(
    tool: Tool,
    settings: &Settings,
    dirs: &[PathBuf],
    root: &Path,
    user: Option<&Path>,
    arches: Option<&[Architecture]>,
) -> Result<Executable, String> {
    let custom = settings.binaries.get(&tool).map(PathBuf::as_path);
    if tool == Tool::CursorCli {
        let arches = arches.ok_or("Cursor CLI discovery requires Windows.")?;
        let local = env::var_os("LOCALAPPDATA").map(PathBuf::from);
        return cursor::locate(custom, dirs, root, local.as_deref(), arches);
    }
    // Check the installed Grok location even in a process with stale PATH.
    // Never put this extra directory on another provider's search path.
    if tool == Tool::Grok
        && custom.is_none()
        && let Some(home) = user
        && arches.is_some()
    {
        let installed = home.join(".grok").join("bin").join("grok.exe");
        if local_path(&installed) && installed.is_file() {
            return native(&installed, root, arches);
        }
    }
    resolve(tool, custom, dirs, root, arches)
}

fn resolve(
    tool: Tool,
    custom: Option<&Path>,
    dirs: &[PathBuf],
    root: &Path,
    arches: Option<&[Architecture]>,
) -> Result<Executable, String> {
    if tool == Tool::CursorCli {
        return Err("Select the bundled Cursor CLI installation.".into());
    }
    if tool.unsupported() {
        return Err("This role uses an older Cursor setting. Select Cursor CLI or another agent in Ensembles.".into());
    }
    let filename = format!(
        "{}{}",
        tool.exe(),
        if arches.is_some() { ".exe" } else { "" }
    );
    if let Some(path) = custom {
        verify_location(path, root)?;
        let file = path.file_name().unwrap_or_default();
        if arches.is_some()
            && tool.package().is_some()
            && file.eq_ignore_ascii_case(std::ffi::OsStr::new(&format!("{}.cmd", tool.exe())))
        {
            return npm(tool, path.parent().unwrap(), root, dirs, arches);
        }
        if !file.eq_ignore_ascii_case(std::ffi::OsStr::new(&filename)) {
            return Err(format!(
                "Select {filename} for {}. Rafu cannot use a different command.",
                tool.title()
            ));
        }
        return native(path, root, arches);
    }
    let mut error = None;
    for path in dirs.iter().map(|dir| dir.join(&filename)) {
        if local_path(&path) && path.is_file() {
            match native(&path, root, arches) {
                Ok(exe) => return Ok(exe),
                Err(e) => error = Some(e),
            }
        }
    }
    if let Some(package) = tool.package() {
        let mut fallback = None;
        for dir in dirs {
            if !local_path(dir) || !dir.join("node_modules").join(package).is_dir() {
                continue;
            }
            match npm(tool, dir, root, dirs, arches) {
                Ok(exe) if exe.entry.is_none() => return Ok(exe),
                Ok(exe) if fallback.is_none() => fallback = Some(exe),
                Ok(_) => {}
                Err(e) => error = Some(e),
            }
        }
        if let Some(exe) = fallback {
            return Ok(exe);
        }
    }
    Err(error.unwrap_or_else(|| {
        format!(
            "No {} installation found outside this workspace.",
            tool.title()
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::super::tests::Fixture;
    use super::*;
    use Architecture::{Arm64, X64};

    // Data-only PE header fixtures. No test starts an installed agent.
    pub(super) fn pe(file: &Path, arch: Architecture) {
        let mut bytes = [0u8; 90];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60] = 64;
        bytes[64..66].copy_from_slice(b"PE");
        let cpu: u16 = if arch == Arm64 { 0xaa64 } else { 0x8664 };
        bytes[68..70].copy_from_slice(&cpu.to_le_bytes());
        bytes[86] = 2;
        bytes[88..].copy_from_slice(&[0x0b, 2]);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, bytes).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
        }
    }

    fn install(dir: &Path, tool: Tool, entry: &str) -> PathBuf {
        let name = tool.package().unwrap();
        let package = dir.join("node_modules").join(name);
        let script = package.join(entry);
        fs::create_dir_all(script.parent().unwrap()).unwrap();
        fs::write(&script, "synthetic entry").unwrap();
        let manifest = serde_json::json!({"name": name, "bin": {(tool.exe()): entry}});
        fs::write(package.join("package.json"), manifest.to_string()).unwrap();
        script
    }

    #[test]
    fn gemini_global_install_refresh_upgrade_and_safe_shim_override() {
        let temp = Fixture::new("gemini");
        let root = temp.dir("Project Ω");
        let prefix = temp.dir("Npm global Ω");
        let node = temp.dir("Node Runtime");
        let dirs = vec![root.clone(), node.clone(), prefix.clone()];
        let find = |path: Option<&Path>| resolve(Tool::Gemini, path, &dirs, &root, Some(&[X64]));
        assert!(find(None).is_err());
        pe(&root.join("node.exe"), X64);
        pe(&root.join("gemini.exe"), X64);
        let shim = prefix.join("gemini.cmd");
        fs::write(&shim, "never execute this shim").unwrap();
        let old = install(&prefix, Tool::Gemini, "dist/index.js");
        assert!(find(Some(&shim)).unwrap_err().contains("Node.js"));
        pe(&node.join("node.exe"), X64);
        assert_eq!(find(None).unwrap().entry.unwrap(), old);
        let current = install(&prefix, Tool::Gemini, "bundle/gemini.js");
        for path in [None, Some(shim.as_path())] {
            let exe = find(path).unwrap();
            assert_eq!(exe.program, node.join("node.exe"));
            assert_eq!(exe.entry.as_ref().unwrap(), &current);
            let settings = Settings::default();
            let choice = settings.choice(Tool::Gemini);
            let version = prepare(
                &settings,
                &choice,
                &root,
                Action::Version,
                exe.clone(),
                &dirs,
            )
            .unwrap();
            assert_eq!(version.args, [current.to_str().unwrap(), "--version"]);
            assert!(!version.interactive);
            let start = prepare(&settings, &choice, &root, Action::Start, exe, &dirs).unwrap();
            assert_eq!(start.args, [current.to_str().unwrap()]);
            assert!(start.interactive);
            assert!(private_launch(start).is_err());
        }
        fs::remove_file(&current).unwrap();
        assert!(find(Some(&shim)).unwrap_err().contains("missing"));
        assert!(find(None).is_err());
        fs::write(root.join("gemini.cmd"), "workspace").unwrap();
        assert!(
            find(Some(&root.join("gemini.cmd")))
                .unwrap_err()
                .contains("workspace")
        );
        assert!(
            find(Some(Path::new("gemini.cmd")))
                .unwrap_err()
                .contains("absolute")
        );
        let manifest = prefix.join("node_modules/@google/gemini-cli/package.json");
        fs::write(
            &manifest,
            r#"{"name":"@google/gemini-cli","bin":{"gemini":"../../../work.js"}}"#,
        )
        .unwrap();
        assert!(find(None).is_err());
        fs::write(
            &manifest,
            r#"{"name":"other","bin":{"gemini":"dist/index.js"}}"#,
        )
        .unwrap();
        assert!(find(None).unwrap_err().contains("Expected npm package"));
    }

    #[test]
    fn codex_refresh_prefers_native_arch_then_emulation_then_terminal_only() {
        let temp = Fixture::new("codex");
        let root = temp.dir("repo");
        let prefix = temp.dir("Global npm");
        let dirs = vec![prefix.clone()];
        let entry = install(&prefix, Tool::Codex, "bin/codex.js");
        pe(&prefix.join("node.exe"), X64);
        let find =
            |arch: &[Architecture]| resolve(Tool::Codex, None, &dirs, &root, Some(arch)).unwrap();
        let fallback = find(&[X64]);
        assert_eq!(fallback.entry.as_deref(), Some(entry.as_path()));
        let settings = Settings::default();
        let choice = settings.choice(Tool::Codex);
        let launch = |exe| prepare(&settings, &choice, &root, Action::Start, exe, &dirs).unwrap();
        assert!(private_launch(launch(fallback)).is_err());
        let x64 = prefix.join("node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe");
        let arm = prefix.join(
            "node_modules/@openai/codex-win32-arm64/vendor/aarch64-pc-windows-msvc/bin/codex.exe",
        );
        pe(&x64, X64);
        pe(&arm, Arm64);
        assert_eq!(find(&[X64]).program, x64);
        let preferred = find(&[Arm64, X64]);
        assert_eq!(preferred.arch, Some("arm64"));
        assert_eq!(private_launch(launch(preferred)).unwrap().program, arm);
        fs::remove_file(&arm).unwrap();
        assert_eq!(find(&[Arm64, X64]).program, x64);
        fs::remove_file(&x64).unwrap();
        assert!(resolve(Tool::Codex, Some(&x64), &dirs, &root, Some(&[X64])).is_err());
        assert!(private_launch(launch(find(&[X64]))).is_err());
    }

    #[test]
    fn claude_placeholder_cline_native_and_cursor_unavailable() {
        let temp = Fixture::new("native");
        let root = temp.dir("project");
        let prefix = temp.dir("npm");
        let dirs = vec![prefix.clone()];
        let locate = |tool, path: Option<&Path>| resolve(tool, path, &dirs, &root, Some(&[X64]));
        let placeholder = install(&prefix, Tool::Claude, "bin/claude.exe");
        assert!(locate(Tool::Claude, None).is_err());
        assert!(
            locate(Tool::Claude, Some(&placeholder))
                .unwrap_err()
                .contains("native")
        );
        pe(&placeholder, Arm64);
        assert!(
            locate(Tool::Claude, Some(&placeholder))
                .unwrap_err()
                .contains("incompatible")
        );
        pe(&placeholder, X64);
        let settings = Settings::default();
        let launch = prepare(
            &settings,
            &settings.choice(Tool::Claude),
            &root,
            Action::Start,
            locate(Tool::Claude, None).unwrap(),
            &dirs,
        )
        .unwrap();
        assert_eq!(private_launch(launch).unwrap().program, placeholder);
        install(&prefix, Tool::Cline, "bin/cline");
        let native =
            prefix.join("node_modules/cline/node_modules/@cline/cli-windows-x64/bin/cline.exe");
        pe(&native, X64);
        assert_eq!(locate(Tool::Cline, None).unwrap().program, native);
        assert_eq!(locate(Tool::Cline, Some(&native)).unwrap().program, native);
        assert!(locate(Tool::Claude, Some(&native)).is_err());
        let cursor = prefix.join("cursor-agent.exe");
        pe(&cursor, X64);
        assert!(locate(Tool::Cursor, None).is_err());
        assert!(locate(Tool::Cursor, Some(&cursor)).is_err());
        for action in [
            Action::Version,
            Action::Start,
            Action::SignIn,
            Action::Models,
        ] {
            assert!(arguments(&settings.choice(Tool::Cursor), action).is_err());
        }
    }

    #[test]
    fn grok_native_install_without_path_and_manual_override_failures() {
        let temp = Fixture::new("grok-install");
        let root = temp.dir("Project Ω 工作");
        let home = temp.dir("User A");
        let installed = home.join(".grok/bin/grok.exe");
        let mut settings = Settings::default();
        let find = |s: &Settings, cpu: &[Architecture]| {
            locate(
                Tool::Grok,
                s,
                std::slice::from_ref(&root),
                &root,
                Some(&home),
                Some(cpu),
            )
        };
        pe(&root.join("grok.exe"), Arm64);
        assert!(find(&settings, &[Arm64]).is_err());
        pe(&installed, Arm64);
        let exe = find(&settings, &[Arm64, X64]).unwrap();
        assert_eq!(exe.program, installed);
        assert_eq!(exe.arch, Some("arm64"));
        assert!(exe.entry.is_none());
        assert!(
            find(&settings, &[X64])
                .unwrap_err()
                .contains("incompatible")
        );
        let override_path = temp.dir("Custom").join("grok.exe");
        settings.binaries.insert(Tool::Grok, override_path.clone());
        assert!(find(&settings, &[Arm64]).unwrap_err().contains("missing"));
        pe(&override_path, X64);
        assert_eq!(
            find(&settings, &[Arm64, X64]).unwrap().program,
            override_path
        );
        for path in [
            root.join("grok.exe"),
            home.join("cursor-agent.exe"),
            home.join("grok.cmd"),
        ] {
            pe(&path, Arm64);
            settings.binaries.insert(Tool::Grok, path);
            assert!(find(&settings, &[Arm64]).is_err());
        }
        settings.binaries.clear();
        fs::write(&installed, "non-native").unwrap();
        assert!(find(&settings, &[Arm64]).unwrap_err().contains("native"));
        fs::remove_file(&installed).unwrap();
        let dirs = [override_path.parent().unwrap().to_owned()];
        assert_eq!(
            locate(
                Tool::Grok,
                &settings,
                &dirs,
                &root,
                Some(&home),
                Some(&[X64])
            )
            .unwrap()
            .program,
            override_path
        );
    }

    #[test]
    fn legacy_cursor_data_cannot_launch_grok_until_the_user_reselects_it() {
        let temp = Fixture::new("grok-legacy");
        let root = temp.dir("Project Ω 工作");
        let bin = temp.dir("Installed");
        let program = bin.join(format!("grok{}", env::consts::EXE_SUFFIX));
        pe(&program, architectures()[0]);
        let mut settings: Settings = serde_json::from_value(serde_json::json!({
            "binaries": {"Cursor":program},
            "teams":[{"name":"Work","roles":[{"title":"Tester","choice":{"tool":"Cursor","model":"old"}}]}]
        })).unwrap();
        assert!(Tool::ALL.contains(&Tool::Grok));
        assert!(!Tool::ALL.contains(&Tool::Cursor));
        let old = &settings.teams[0].roles[0].choice;
        assert!(launcher(&settings, old, &root, Action::Start).is_err());
        let card: Identity =
            serde_json::from_str(r#"{"tool":"Cursor","role":"Tester","profile":""}"#).unwrap();
        assert!(card.restart(&settings, &root).is_err());
        assert!(!settings.binaries.contains_key(&Tool::Grok));
        assert_eq!(settings.first_agent, Tool::Codex);
        settings.first_agent = Tool::Grok;
        settings.teams[0].roles[0].choice = settings.choice(Tool::Grok);
        settings.binaries.insert(Tool::Grok, program.clone());
        let saved: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(saved.first_agent, Tool::Grok);
        let role = &saved.teams[0].roles[0];
        assert_eq!(role.choice.tool, Tool::Grok);
        assert!(role.choice.model.is_empty());
        assert_eq!(saved.binaries[&Tool::Cursor], program);
        assert!(card.restart(&saved, &root).is_err());
        let mut launch = launcher(&saved, &role.choice, &root, Action::Start).unwrap();
        launch.set_role(&role.title);
        let restored: Identity =
            serde_json::from_value(serde_json::to_value(&launch.identity).unwrap()).unwrap();
        let fresh = restored.restart(&saved, &root).unwrap();
        assert_eq!(fresh.program, program);
        assert_eq!(fresh.name, "Tester · Grok Build");
        assert!(fresh.args.is_empty() && fresh.interactive && fresh.owns_tree());
        assert!(private_launch(fresh).is_err());
        for (action, flag) in [(Action::Version, "--version"), (Action::Help, "--help")] {
            let check = launcher(&saved, &role.choice, &root, action).unwrap();
            assert_eq!(check.args, [flag]);
            assert!(!check.interactive);
        }
        assert_eq!(arguments(&role.choice, Action::Models).unwrap(), ["models"]);
        for action in [Action::SignIn, Action::Status, Action::Resume("id")] {
            assert!(arguments(&role.choice, action).is_err());
        }
    }

    #[test]
    fn saved_lineup_preserves_two_grok_models_and_a_claude_builder() {
        let temp = Fixture::new("role-models");
        let root = temp.dir("Project Ω 工作");
        let bin = temp.dir("Programs Ω");
        let mut settings = Settings::default();
        for tool in [Tool::Grok, Tool::Claude] {
            let program = bin.join(format!("{}{}", tool.exe(), env::consts::EXE_SUFFIX));
            #[cfg(windows)]
            pe(&program, architectures()[0]);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::write(
                    &program,
                    r#"#!/bin/sh
printf '%s\n' "$#" "$@" > arguments.txt
"#,
                )
                .unwrap();
                fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
            }
            settings.binaries.insert(tool, program);
        }
        settings.profiles.push(Profile {
            tool: Tool::Claude,
            name: "Office".into(),
            folder: temp.dir("Claude profile"),
        });
        settings.models.insert(Tool::Grok, "gpt-6.2-sol".into());
        let reviewer = settings.choice(Tool::Grok);
        let mut tester = reviewer.clone();
        tester.model.clear();
        let mut builder = settings.choice(Tool::Claude);
        builder.model = "sonnet".into();
        builder.profile = "Office".into();
        settings.teams.push(Team {
            name: "Review".into(),
            roles: [
                ("Reviewer", reviewer),
                ("Tester", tester),
                ("Builder", builder),
            ]
            .into_iter()
            .map(|(title, choice)| Role {
                title: title.into(),
                choice,
            })
            .collect(),
        });
        settings.models.insert(Tool::Grok, "later-default".into());
        let saved: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        let launches = saved.teams[0].launches(&saved, &root).unwrap();
        assert_eq!(launches.len(), 3);
        assert!(launches.iter().all(|launch| launch.interactive));
        assert_eq!(launches[0].name, "Reviewer · Grok Build · gpt-6.2-sol");
        assert_eq!(launches[0].args, ["--model", "gpt-6.2-sol"]);
        assert_eq!(launches[1].name, "Tester · Grok Build · CLI default");
        assert!(launches[1].args.is_empty());
        assert_eq!(launches[2].name, "Builder · Claude Code · sonnet · Office");
        assert_eq!(launches[2].args, ["--model", "sonnet"]);
        assert_eq!(launches[2].program, saved.binaries[&Tool::Claude]);
        assert_eq!(saved.choice(Tool::Grok).model, "later-default");

        // Reopen an actual board, with no terminal processes. Fresh agent
        // keeps the selected models and role names, including the blank one.
        use crate::{
            Shell,
            board::{Board, Content},
        };
        let mut board = Board::empty(root.clone());
        for launch in &launches {
            board
                .add(
                    Content::Terminal(Shell::Command),
                    String::new(),
                    egui::vec2(1150., 720.),
                )
                .unwrap();
            board.cards.last_mut().unwrap().identity = Some(launch.identity.clone());
        }
        let path = root.join("roles.json");
        let data = board.encode().unwrap();
        assert!(!data.contains("--model"));
        fs::write(&path, data).unwrap();
        let (board, _) = Board::load(&path, &root).unwrap();
        assert_eq!(board.cards.len(), launches.len());
        for (card, original) in board.cards.iter().zip(&launches) {
            assert!(card.terminal.is_none());
            assert_eq!(card.terminal_title(Shell::Command), original.name);
            let fresh = card
                .identity
                .as_ref()
                .unwrap()
                .restart(&saved, &root)
                .unwrap();
            assert_eq!(fresh.name, original.name);
            assert_eq!(fresh.identity, original.identity);
            assert_eq!(fresh.args, original.args);
            #[cfg(unix)]
            {
                let expected = match original.identity.role.as_str() {
                    "Reviewer" => "2\n--model\ngpt-6.2-sol\n",
                    "Tester" => "0\n",
                    "Builder" => "2\n--model\nsonnet\n",
                    _ => unreachable!(),
                };
                let terminal =
                    crate::terminal::Terminal::agent(&root, fresh, &egui::Context::default(), None)
                        .unwrap();
                assert_eq!(terminal.name, original.name);
                assert_eq!(terminal.wait_for_exit(), "Shell exited (0)");
                assert_eq!(
                    fs::read_to_string(root.join("arguments.txt")).unwrap(),
                    expected
                );
                fs::remove_file(root.join("arguments.txt")).unwrap();
            }
        }
        let mut invalid = launches[0].identity.clone();
        for id in ["--help", "other --flag", "trailing "] {
            invalid.role_model = Some(id.into());
            assert!(invalid.restart(&saved, &root).is_err());
        }
    }

    #[test]
    fn saved_identity_excludes_arguments_and_resolves_the_current_profile() {
        let temp = Fixture::new("identity");
        let root = temp.dir("repo");
        let mut settings = Settings::default();
        let cli = temp
            .dir("cli")
            .join(format!("codex{}", env::consts::EXE_SUFFIX));
        pe(&cli, architectures()[0]);
        settings.binaries.insert(Tool::Codex, cli);
        settings.profiles.push(Profile {
            tool: Tool::Codex,
            name: "Office".into(),
            folder: temp.dir("Account files"),
        });
        let mut choice = settings.choice(Tool::Codex);
        choice.profile = "Office".into();
        choice.model = "one-use".into();
        let mut launch = launcher(&settings, &choice, &root, Action::Start).unwrap();
        launch.set_role("Builder");
        let data = serde_json::to_value(&launch.identity).unwrap();
        assert_eq!(
            data,
            serde_json::json!({"tool":"Codex","role":"Builder","profile":"Office"})
        );
        let restored: Identity = serde_json::from_value(data).unwrap();
        settings.models.insert(Tool::Codex, "today".into());
        let new = restored.restart(&settings, &root).unwrap();
        assert_eq!(new.name, "Builder · Codex · Office");
        assert_eq!(new.args, ["--model", "today"]);
        settings.profiles.clear();
        assert!(restored.restart(&settings, &root).is_err());
    }

    #[test]
    #[cfg(unix)]
    fn canonical_paths_block_substitution_through_links() {
        let temp = Fixture::new("links");
        let root = temp.dir("project");
        let prefix = temp.dir("npm");
        let dirs = vec![prefix.clone()];
        let entry = install(&prefix, Tool::Gemini, "bundle/gemini.js");
        pe(&prefix.join("node.exe"), X64);
        fs::remove_file(&entry).unwrap();
        let rogue = root.join("entry.js");
        fs::write(&rogue, "fixture").unwrap();
        std::os::unix::fs::symlink(&rogue, &entry).unwrap();
        assert!(resolve(Tool::Gemini, None, &dirs, &root, Some(&[X64])).is_err());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Uses cli_probe.exe or an explicitly selected, isolated Cursor CLI package"]
    fn cursor_terminal_package() {
        use crate::terminal::Terminal;
        let temp = Fixture::new("cursor-terminal");
        let project = temp.dir("Project Ω 工作");
        let supplied = env::var_os("RAFU_TEST_CURSOR_CMD").map(PathBuf::from);
        let real = supplied.is_some();
        let marker = supplied.unwrap_or_else(|| {
            let prefix = temp.dir("Cursor Ω & Test");
            let marker = prefix.join("cursor-agent.cmd");
            fs::write(&marker, "exit /b 1").unwrap();
            fs::write(prefix.join("cursor-agent.ps1"), "throw 'must not run'").unwrap();
            fs::write(prefix.join("index.js"), "fixture").unwrap();
            fs::copy(
                env::var_os("RAFU_CLI_PROBE_EXE").unwrap(),
                prefix.join("node.exe"),
            )
            .unwrap();
            marker
        });
        let mut settings = Settings::default();
        settings.binaries.insert(Tool::CursorCli, marker);
        let choice = settings.choice(Tool::CursorCli);
        let ctx = egui::Context::default();
        let start = |action| {
            let launch = launcher(&settings, &choice, &project, action).unwrap();
            assert_eq!(launch.program.file_name().unwrap(), "node.exe");
            assert_eq!(Path::new(&launch.args[0]).file_name().unwrap(), "index.js");
            let expected = launch.args.join("\n");
            let terminal = Terminal::agent(&project, launch, &ctx, None).unwrap();
            let result = terminal.wait_for_exit();
            if real {
                println!(
                    "Cursor check {result}, display length {}",
                    terminal.text().len()
                );
            }
            assert_eq!(result, "Shell exited (0)");
            if !real {
                let text = fs::read_to_string(project.join("probe-parent.txt")).unwrap();
                assert_eq!(text.split_once('\n').unwrap().1, expected);
                for name in ["probe-parent.txt", "probe-child.txt"] {
                    fs::remove_file(project.join(name)).unwrap();
                }
            }
            terminal.text()
        };
        let version = start(Action::Version);
        let help = start(Action::Help);
        if real {
            assert!(
                !help.is_empty(),
                "Expected the pinned Cursor help in ConPTY"
            );
            assert!(
                version.contains("2026.12.29"),
                "Expected the pinned Cursor version in ConPTY"
            );
        }
        if !real {
            for action in [Action::Start, Action::SignIn, Action::Models] {
                start(action);
            }
        }
    }

    /// Requires a user-built test executable. Never look on PATH for these
    /// tools or run an installed provider, even when discovery fails.
    #[cfg(windows)]
    #[test]
    #[ignore = "Requires a synthetic cli_probe.exe. See AGENTS-TESTS.md"]
    fn windows_synthetic_roster_launch() {
        use crate::terminal::Terminal;
        let probe =
            PathBuf::from(env::var_os("RAFU_CLI_PROBE_EXE").expect("Build cli_probe.exe first"));
        assert!(local_path(&probe) && probe.is_file());
        let ctx = egui::Context::default();
        let settings = Settings::default();
        let cases = Tool::ALL
            .into_iter()
            .filter(|t| *t != Tool::CursorCli)
            .map(|tool| (tool, tool == Tool::Gemini))
            .chain([(Tool::Codex, true), (Tool::Claude, true)]);
        for (tool, node) in cases {
            let temp = Fixture::new("synthetic");
            let prefix = temp.dir("Programs Ω");
            let project = temp.dir("Project Ω 工作");
            let dirs = vec![prefix.clone()];
            let entry = if node {
                let bin = match tool {
                    Tool::Codex => "bin/codex.js",
                    Tool::Claude => "cli.js",
                    Tool::Gemini => "bundle/gemini.js",
                    _ => unreachable!(),
                };
                fs::copy(&probe, prefix.join("node.exe")).unwrap();
                fs::write(prefix.join(format!("{}.cmd", tool.exe())), "exit /b 1").unwrap();
                Some(install(&prefix, tool, bin))
            } else {
                let folder = if tool == Tool::Grok {
                    // No Grok PATH entry, as in a running app just after install.
                    let bin = prefix.join(".grok").join("bin");
                    fs::create_dir_all(&bin).unwrap();
                    bin
                } else {
                    prefix.clone()
                };
                fs::copy(&probe, folder.join(format!("{}.exe", tool.exe()))).unwrap();
                None
            };
            let mut cases = vec![
                (project.clone(), Action::Version, "Synthetic CLI 1.0"),
                (
                    project.canonicalize().unwrap(),
                    Action::Start,
                    "Synthetic launch",
                ),
            ];
            if tool == Tool::Grok {
                cases.push((project.clone(), Action::Help, "Synthetic help"));
                cases.push((project.clone(), Action::Models, "Synthetic launch"));
                let expected = prefix.join(".grok").join("bin").join("grok.exe");
                let mut custom = settings.clone();
                custom.binaries.insert(tool, expected.clone());
                assert_eq!(
                    grok::check(
                        &custom,
                        &project,
                        &expected,
                        std::time::Duration::from_secs(8)
                    ),
                    Some(false)
                );
                println!("Grok Build · synthetic whoami · exit 0, signed out");
            }
            for (root, action, reply) in cases {
                let exe = find_executable(tool, &settings, &dirs, &root, Some(&prefix)).unwrap();
                assert_eq!(exe.entry, entry);
                let mut choice = settings.choice(tool);
                if tool == Tool::Grok {
                    choice.model = "gpt-6.2-sol".into();
                }
                let launch = prepare(&settings, &choice, &root, action, exe, &dirs).unwrap();
                if tool == Tool::Grok && matches!(action, Action::Start) {
                    assert_eq!(launch.args, ["--model", "gpt-6.2-sol"]);
                }
                let expected = format!("{reply}\n{}", launch.args.join("\n"));
                let terminal = Terminal::agent(&root, launch, &ctx, None).unwrap();
                assert_eq!(
                    terminal.wait_for_exit(),
                    "Shell exited (0)",
                    "{}",
                    tool.title()
                );
                if matches!(tool, Tool::Cline | Tool::Kimi) {
                    let nested = project.join("probe-cmd.txt");
                    assert_eq!(fs::read_to_string(&nested).unwrap().trim(), "nested");
                    fs::remove_file(nested).unwrap();
                }
                let marker = project.join("probe-parent.txt");
                assert_eq!(fs::read_to_string(&marker).unwrap(), expected);
                fs::remove_file(marker).unwrap();
                fs::remove_file(project.join("probe-child.txt")).unwrap();
            }
            println!(
                "{} · {} · synthetic version and launch · parent and child markers passed",
                tool.title(),
                if node { "Node" } else { "native" }
            );
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires a synthetic cli_probe.exe. See AGENTS-TESTS.md"]
    fn opencode_close_distinguishes_shared_and_private_helpers() {
        use crate::terminal::Terminal;
        use std::{
            io::{Read, Write},
            net::{TcpListener, TcpStream},
            sync::mpsc,
            time::Duration,
        };
        fn ended(stream: &mut TcpStream) {
            match stream.read(&mut [0u8]) {
                Ok(0) => (),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                    ) =>
                {
                    ()
                }
                other => panic!("Expected the owned process to exit, got {other:?}"),
            }
        }
        let fixture = Fixture::new("owned");
        let prefix = fixture.dir("program");
        let root = fixture.dir("client");
        let probe = PathBuf::from(env::var_os("RAFU_CLI_PROBE_EXE").unwrap());
        assert!(local_path(&probe) && probe.is_file());
        fs::copy(probe, prefix.join("opencode.exe")).unwrap();
        let settings = Settings::default();
        let dirs = vec![prefix];
        let tool = Tool::OpenCode;
        let ctx = egui::Context::default();
        let start = |private| {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let port = listener.local_addr().unwrap().port();
            let exe = find_executable(tool, &settings, &dirs, &root, None).unwrap();
            let mut launch = prepare(
                &settings,
                &settings.choice(tool),
                &root,
                Action::Start,
                exe,
                &dirs,
            )
            .unwrap();
            launch.args.push(format!("--fixture-port={port}"));
            if private {
                launch.private_opencode();
            }
            assert_eq!(launch.owns_tree(), private);
            let terminal = Terminal::agent(&root, launch, &ctx, None).unwrap();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                for socket in listener.incoming().take(2) {
                    if tx.send(socket).is_err() {
                        break;
                    }
                }
            });
            let accept = |tag| {
                let mut socket = rx
                    .recv_timeout(Duration::from_secs(15))
                    .expect("Probe connection")
                    .unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(8)))
                    .unwrap();
                let mut byte = [0];
                socket.read_exact(&mut byte).unwrap();
                assert_eq!(byte, [tag]);
                socket
            };
            (terminal, accept(b'C'), accept(b'S'))
        };
        let (shared, mut frontend, mut service) = start(false);
        let (private, mut other, mut helper) = start(true);
        drop(shared);
        ended(&mut frontend);
        let ping = |socket: &mut TcpStream| {
            socket.write_all(&[1]).unwrap();
            let mut byte = [0];
            socket.read_exact(&mut byte).unwrap();
            assert_eq!(byte, [1]);
        };
        ping(&mut service);
        ping(&mut other);
        drop(private);
        ended(&mut other);
        ended(&mut helper);
        ping(&mut service);
        service.write_all(&[0]).unwrap();
        ended(&mut service);
    }
}
