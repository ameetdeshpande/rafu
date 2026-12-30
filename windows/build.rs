use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=../site/public/apple-touch-icon.png");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // ICO can hold an unmodified PNG. Use the same brand asset as the window.
    let png = include_bytes!("../site/public/apple-touch-icon.png");
    let mut icon = vec![0, 0, 1, 0, 1, 0, png[19], png[23], 0, 0, 1, 0, 32, 0];
    icon.extend_from_slice(&(png.len() as u32).to_le_bytes());
    icon.extend_from_slice(&22u32.to_le_bytes());
    icon.extend_from_slice(png);
    fs::write(dir.join("rafu.ico"), icon).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let numbers = version.replace('.', ",");
    fs::write(
        dir.join("rafu.rc"),
        format!(
            r#"1 ICON "rafu.ico"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "FileDescription", "Rafu for Windows\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "ProductName", "Rafu\0"
   VALUE "ProductVersion", "{version}\0"
   VALUE "OriginalFilename", "Rafu.exe\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"#
        ),
    )
    .unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc";
    let (mut command, file) = if msvc {
        let mut rc = Command::new("rc.exe");
        rc.args(["/nologo", "/forafu.res", "rafu.rc"]);
        (rc, "rafu.res")
    } else {
        let mut rc = if cfg!(windows) {
            Command::new("windres")
        } else {
            Command::new("x86_64-w64-mingw32-windres")
        };
        if let Ok(cc) = env::var("CC_x86_64_pc_windows_gnu") {
            rc.arg(format!("--preprocessor={cc}"))
                .args(["--preprocessor-arg=-E", "--preprocessor-arg=-xc"]);
        }
        rc.args(["-i", "rafu.rc", "-o", "rafu.o", "-O", "coff"]);
        (rc, "rafu.o")
    };
    match command.current_dir(&dir).status() {
        Ok(status) if status.success() => {
            println!("cargo:rustc-link-arg-bins={}", dir.join(file).display())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => println!(
            "cargo:warning=Resource compiler unavailable. Explorer will use the default executable icon."
        ),
        result => panic!("Could not embed Rafu icon: {result:?}"),
    }
}
