//! Standalone synthetic executable. Compile only for the opt-in Windows test
//! documented in AGENTS-TESTS.md. Loopback fixtures only. No provider or account access.
use std::{env, fs, process::Command};

fn main() {
    let cwd = env::current_dir().unwrap();
    assert!(
        !cwd.to_string_lossy().starts_with(r"\\"),
        "Unsafe working folder"
    );
    let args: Vec<_> = env::args().skip(1).collect();
    if args
        .first()
        .is_some_and(|s| std::path::Path::new(s).ends_with("index.js"))
    {
        assert_eq!(env::var("CURSOR_INVOKED_AS").as_deref(), Ok("cursor-agent"));
        assert!(env::var_os("CURSOR_API_KEY").is_none());
    }
    if args == ["whoami", "--format", "json"] {
        let exe = env::current_exe().unwrap();
        assert_eq!(
            cwd.canonicalize().unwrap(),
            exe.parent().unwrap().canonicalize().unwrap()
        );
        assert_eq!(exe.file_stem().unwrap(), "grok");
        println!(r#"{{"isAuthenticated":false,"email":"fixture"}}"#);
        return;
    }
    #[cfg(windows)]
    if let Some(port) = args.first().and_then(|s| s.strip_prefix("--fixture-port=")) {
        return ownership_probe(
            port.parse().unwrap(),
            args.get(1).is_some_and(|s| s == "--service"),
        );
    }
    if args == ["--probe-child"] {
        fs::File::create_new("probe-child.txt").unwrap();
        return;
    }
    // Reproduce a CLI spawning CMD without an explicit cwd. No path or
    // argument from the project is interpolated into the fixed command.
    #[cfg(windows)]
    if matches!(
        env::current_exe().unwrap().file_stem().unwrap().to_str(),
        Some("cline" | "kimi")
    ) {
        let cmd = std::path::PathBuf::from(env::var_os("SystemRoot").unwrap())
            .join("System32")
            .join("cmd.exe");
        let status = Command::new(cmd)
            .args(["/D", "/C", "echo", "nested>probe-cmd.txt"])
            .status()
            .unwrap();
        assert!(status.success());
    }
    let child = Command::new(env::current_exe().unwrap())
        .arg("--probe-child")
        .status()
        .unwrap();
    assert!(child.success());
    let reply = if args.last().is_some_and(|a| a == "--version") {
        "Synthetic CLI 1.0"
    } else if args == ["--help"] {
        "Synthetic help"
    } else {
        "Synthetic launch"
    };
    let mut marker = fs::File::create_new("probe-parent.txt").unwrap();
    use std::io::Write;
    write!(marker, "{reply}\n{}", args.join("\n")).unwrap();
}

// Hold two sockets open so the test can distinguish a detached helper
// from the frontend. Never look up or terminate another process by name.
#[cfg(windows)]
fn ownership_probe(port: u16, service: bool) {
    use std::{
        io::{Read, Write},
        net::TcpStream,
        os::windows::process::CommandExt,
        process::Stdio,
        time::Duration,
    };
    let mut socket =
        TcpStream::connect(std::net::SocketAddr::from(([127, 0, 0, 1], port))).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(45)))
        .unwrap();
    socket.write_all(if service { b"S" } else { b"C" }).unwrap();
    let mut child = if !service {
        Some(
            Command::new(env::current_exe().unwrap())
                .args([format!("--fixture-port={port}"), "--service".into()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(0x00000008) // DETACHED_PROCESS, still in any owning job
                .spawn()
                .unwrap(),
        )
    } else {
        None
    };
    let mut data = [0];
    while socket.read_exact(&mut data).is_ok() {
        if data != [1] || socket.write_all(&data).is_err() {
            break;
        }
    }
    if let Some(child) = child.as_mut() {
        let _ = child.wait();
    }
}
