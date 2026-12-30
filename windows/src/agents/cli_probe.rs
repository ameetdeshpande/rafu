//! Standalone synthetic executable. Compile only for the opt-in Windows test
//! documented in AGENTS-TESTS.md. No network, provider or account access.
use std::{env, fs, process::Command};

fn main() {
    let cwd = env::current_dir().unwrap();
    assert!(
        !cwd.to_string_lossy().starts_with(r"\\"),
        "Unsafe working folder"
    );
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--probe-child"] {
        fs::File::create_new("probe-child.txt").unwrap();
        return;
    }
    let child = Command::new(env::current_exe().unwrap())
        .arg("--probe-child")
        .status()
        .unwrap();
    assert!(child.success());
    let reply = if args.last().is_some_and(|a| a == "--version") {
        "Synthetic CLI 1.0"
    } else {
        "Synthetic launch"
    };
    let mut marker = fs::File::create_new("probe-parent.txt").unwrap();
    use std::io::Write;
    write!(marker, "{reply}\n{}", args.join("\n")).unwrap();
}
