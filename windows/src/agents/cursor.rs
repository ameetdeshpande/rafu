//! Windows Cursor CLI ships its own Node runtime. Treat the paired launchers
//! as markers only. Neither script is read or executed and PATH never supplies
//! a separate Node runtime, an "agent" alias or the Cursor editor.
use super::*;

const MARKER: &str = "cursor-agent.cmd";
const COMPANION: &str = "cursor-agent.ps1";

// Published names such as 2026.12.29-c9d2c23 sort in calendar order. Exclude
// update staging directories, partial downloads and unrecognized layouts.
fn release(name: &str) -> bool {
    let Some((date, revision)) = name.split_once('-') else {
        return false;
    };
    if revision.len() != 7 || !revision.bytes().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    let bytes = date.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'.'
        || bytes[7] != b'.'
        || !bytes
            .iter()
            .enumerate()
            .all(|(i, b)| matches!(i, 4 | 7) || b.is_ascii_digit())
    {
        return false;
    }
    let year = date[..4].parse::<u16>().unwrap();
    let month = date[5..7].parse::<u8>().unwrap();
    let day = date[8..].parse::<u8>().unwrap();
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    year > 0 && (1..=days).contains(&day)
}

// Do not follow a substituted marker, version directory, entry or runtime.
// The installation itself may be a local Scoop "current" junction, subject
// to the same canonical workspace checks as all other installations.
fn ordinary(path: &Path, dir: bool) -> bool {
    let Ok(metadata) = path.symlink_metadata() else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return false;
        }
    }
    if dir {
        metadata.is_dir()
    } else {
        metadata.is_file()
    }
}

fn marked(folder: &Path, root: &Path) -> bool {
    [MARKER, COMPANION].iter().all(|name| {
        let path = folder.join(name);
        ordinary(&path, false) && verify_location(&path, root).is_ok()
    })
}

fn bundled(folder: &Path, root: &Path, arches: &[Architecture]) -> Result<Executable, String> {
    let node = folder.join("node.exe");
    let entry = folder.join("index.js");
    if !ordinary(&node, false) || !ordinary(&entry, false) {
        return Err(
            "Missing bundled Cursor CLI node.exe or index.js. Repair the installation.".into(),
        );
    }
    verify_location(&entry, root)?;
    let mut exe = native(&node, root, Some(arches))?;
    exe.entry = Some(entry);
    Ok(exe)
}

fn installation(folder: &Path, root: &Path, arches: &[Architecture]) -> Result<Executable, String> {
    if !outside(folder, root) || !folder.is_dir() {
        return Err("Select a local Cursor CLI installation outside the workspace.".into());
    }
    if folder
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|s| s.eq_ignore_ascii_case("versions"))
        && !folder
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(release)
    {
        return Err("Select an installed Cursor CLI release.".into());
    }
    let paired = marked(folder, root);
    let versions = folder.join("versions");
    let mut failure = None;
    if ordinary(&versions, true) && outside(&versions, root) {
        let entries = fs::read_dir(&versions).map_err(|_| "Cannot read Cursor CLI versions.")?;
        let mut releases = Vec::new();
        for (i, entry) in entries.enumerate() {
            if i >= 512 {
                return Err("Too many Cursor CLI versions. Select a specific release.".into());
            }
            let Ok(entry) = entry else { continue };
            if entry.file_name().to_str().is_some_and(release) && ordinary(&entry.path(), true) {
                releases.push(entry.path());
            }
        }
        releases.sort_unstable();
        for folder in releases.iter().rev() {
            if paired || marked(folder, root) {
                match bundled(folder, root, arches) {
                    Ok(exe) => return Ok(exe),
                    Err(error) => failure = Some(error),
                }
            }
        }
    }
    if paired {
        bundled(folder, root, arches).map_err(|error| failure.unwrap_or(error))
    } else {
        Err(failure.unwrap_or_else(|| {
            "Select the Cursor CLI package containing cursor-agent.cmd and cursor-agent.ps1.".into()
        }))
    }
}

pub(super) fn locate(
    custom: Option<&Path>,
    dirs: &[PathBuf],
    root: &Path,
    local: Option<&Path>,
    arches: &[Architecture],
) -> Result<Executable, String> {
    if let Some(path) = custom {
        if !path
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case(MARKER))
        {
            return Err("Choose cursor-agent.cmd from the Cursor CLI installation.".into());
        }
        verify_location(path, root)?;
        if !ordinary(path, false) {
            return Err("Choose the original cursor-agent.cmd file.".into());
        }
        return installation(path.parent().unwrap(), root, arches);
    }
    if let Some(local) = local.filter(|p| local_path(p)) {
        let folder = local.join("cursor-agent");
        if folder.is_dir() {
            return installation(&folder, root, arches);
        }
    }
    let mut found: Option<Executable> = None;
    let mut error = None;
    for folder in dirs {
        if !local_path(folder) || !ordinary(&folder.join(MARKER), false) {
            continue;
        }
        match installation(folder, root, arches) {
            Ok(exe) => {
                if let Some(previous) = &found
                    && previous.program.canonicalize().ok() != exe.program.canonicalize().ok()
                {
                    return Err(
                        "Multiple Cursor CLI installations. Select cursor-agent.cmd explicitly."
                            .into(),
                    );
                }
                found = Some(exe);
            }
            Err(reason) => error = Some(reason),
        }
    }
    found.ok_or_else(|| {
        error.unwrap_or_else(|| {
            "Cursor CLI package not found. Select cursor-agent.cmd in its installation folder."
                .into()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::pe;
    use super::*;
    use crate::agents::tests::Fixture;
    use Architecture::{Arm64, X64};

    fn markers(folder: &Path) {
        fs::create_dir_all(folder).unwrap();
        for marker in [MARKER, COMPANION] {
            fs::write(folder.join(marker), "do not run").unwrap();
        }
    }

    fn package(folder: &Path, arch: Architecture) {
        pe(&folder.join("node.exe"), arch);
        fs::write(folder.join("index.js"), "synthetic entry").unwrap();
    }

    #[test]
    fn chooses_latest_complete_compatible_release_without_path() {
        let temp = Fixture::new("cursor-versions");
        let root = temp.dir("Project Ω 工作");
        let local = temp.dir("Local AppData");
        let base = local.join("cursor-agent");
        markers(&base);
        let versions = base.join("versions");
        let previous = versions.join("2026.12.23-045d656");
        let current = versions.join("2026.12.29-c9d2c23");
        package(&previous, X64);
        package(&current, Arm64);
        for bad in [
            "2026.12.30-012abcd.tmp",
            "2026.12.31-123456g",
            "2027.02.29-abcdef0",
            "2027.12.00-abcdef0",
            "2027.13.01-abcdef0",
            "staging",
        ] {
            let path = versions.join(bad);
            assert!(!release(bad));
            markers(&path);
            package(&path, Arm64);
            assert!(locate(Some(&path.join(MARKER)), &[], &root, None, &[Arm64]).is_err());
        }
        pe(&versions.join("2026.12.31-0000000/node.exe"), Arm64);
        let find = |arches: &[Architecture]| locate(None, &[], &root, Some(&local), arches);
        let native = find(&[Arm64, X64]).unwrap();
        assert_eq!(native.program, current.join("node.exe"));
        assert_eq!(native.entry.unwrap(), current.join("index.js"));
        assert_eq!(native.arch, Some("arm64"));
        assert_eq!(find(&[X64]).unwrap().program, previous.join("node.exe"));
        fs::remove_file(current.join("index.js")).unwrap();
        assert!(find(&[Arm64]).is_err());
        assert_eq!(
            find(&[Arm64, X64]).unwrap().program,
            previous.join("node.exe")
        );
        fs::remove_file(base.join(COMPANION)).unwrap();
        assert!(find(&[X64]).is_err());
        markers(&previous);
        assert_eq!(find(&[X64]).unwrap().program, previous.join("node.exe"));
    }

    #[test]
    fn aliases_shims_and_path_collisions_never_supply_a_runtime() {
        let temp = Fixture::new("cursor-manual");
        let root = temp.dir("workspace");
        markers(&root);
        package(&root, X64);
        let shim = temp.dir("shims");
        for alias in ["agent.exe", "cursor-agent.exe", "cursor.exe", "node.exe"] {
            pe(&shim.join(alias), X64);
        }
        fs::write(shim.join(MARKER), "do not run").unwrap();
        let bundle = temp.dir("dist-package");
        markers(&bundle);
        let mut dirs = vec![root.clone(), shim.clone(), bundle.clone()];
        let find =
            |dirs: &[PathBuf], custom: Option<&Path>| locate(custom, dirs, &root, None, &[X64]);
        fs::write(bundle.join("index.js"), "fixture").unwrap();
        assert!(find(&dirs, None).is_err());
        fs::write(bundle.join("node.exe"), "invalid").unwrap();
        assert!(find(&dirs, None).is_err());
        package(&bundle, X64);
        let exe = find(&dirs, None).unwrap();
        assert_eq!(exe.program, bundle.join("node.exe"));
        assert_eq!(exe.entry.unwrap(), bundle.join("index.js"));
        for invalid in [
            shim.join("cursor-agent.exe"),
            shim.join("agent.exe"),
            shim.join(MARKER),
            root.join(MARKER),
            PathBuf::from(MARKER),
            PathBuf::from(r"\\host\share\cursor-agent.cmd"),
        ] {
            assert!(find(&dirs, Some(&invalid)).is_err());
        }
        let second = temp.dir("other");
        markers(&second);
        package(&second, X64);
        dirs.push(second);
        assert!(find(&dirs, None).unwrap_err().contains("Multiple"));
        let manual = bundle.join(MARKER);
        assert_eq!(
            find(&dirs, Some(&manual)).unwrap().program,
            bundle.join("node.exe")
        );
        fs::remove_file(&manual).unwrap();
        assert!(find(&dirs, Some(&manual)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn substituted_files_and_version_links_are_rejected() {
        use std::os::unix::fs::symlink;
        let temp = Fixture::new("cursor-links");
        let root = temp.dir("project");
        package(&root, X64);
        let outside = temp.dir("other");
        package(&outside, X64);
        let base = temp.dir("dist-package");
        markers(&base);
        let find = || locate(Some(&base.join(MARKER)), &[], &root, None, &[X64]);
        symlink(&outside, base.join("versions")).unwrap();
        assert!(find().is_err());
        pe(&base.join("node.exe"), X64);
        let script = base.join("index.js");
        for target in [&root, &outside] {
            symlink(target.join("index.js"), &script).unwrap();
            assert!(find().is_err());
            fs::remove_file(&script).unwrap();
        }
    }
}
