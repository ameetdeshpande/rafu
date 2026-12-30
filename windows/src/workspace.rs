use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    process::Command,
};

pub const LIMIT: u64 = 4 * 1024 * 1024;

pub fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub fn local(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    let mut path = root.to_owned();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(invalid("Choose a file inside the workspace."));
        };
        path.push(name);
        let meta = path.symlink_metadata()?;
        if meta.is_symlink() || (!meta.is_file() && !meta.is_dir()) {
            return Err(invalid("Links and special files are excluded."));
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 || name.to_string_lossy().contains(':') {
                return Err(invalid(
                    "Reparse points and alternate streams are excluded.",
                ));
            }
        }
    }
    Ok(path)
}

pub fn files(root: &Path, dir: &Path) -> io::Result<Vec<(PathBuf, bool)>> {
    let mut entries = vec![];
    for entry in fs::read_dir(local(root, dir)?)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if entry.file_name() != ".git" && (kind.is_dir() || kind.is_file()) {
            entries.push((dir.join(entry.file_name()), kind.is_dir()));
        }
    }
    entries.sort_by_cached_key(|(path, folder)| (!folder, path.to_string_lossy().to_lowercase()));
    Ok(entries)
}

fn bytes(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("Expected a regular file."));
    }
    let mut data = Vec::new();
    file.take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(invalid("File exceeds the size limit."));
    }
    Ok(data)
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf16Le,
    Utf16Be,
}

impl Encoding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
        }
    }

    fn encode(self, text: &str) -> Vec<u8> {
        match self {
            Self::Utf8 => text.as_bytes().to_vec(),
            Self::Utf16Le => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            Self::Utf16Be => text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        }
    }
}

fn decode(data: Vec<u8>) -> io::Result<(String, Encoding)> {
    let encoding = match data.get(..2) {
        Some([0xff, 0xfe]) => Encoding::Utf16Le,
        Some([0xfe, 0xff]) => Encoding::Utf16Be,
        _ => Encoding::Utf8,
    };
    let unsupported = || invalid("This file is binary or uses an unsupported text encoding.");
    let text = if encoding == Encoding::Utf8 {
        String::from_utf8(data).map_err(|_| unsupported())?
    } else {
        if data.len() % 2 != 0 {
            return Err(unsupported());
        }
        let words = data.chunks_exact(2).map(|pair| {
            if encoding == Encoding::Utf16Le {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        });
        char::decode_utf16(words)
            .collect::<Result<String, _>>()
            .map_err(|_| unsupported())?
    };
    if text.contains('\0') {
        return Err(unsupported());
    }
    Ok((text, encoding))
}

pub fn read(path: &Path, limit: u64) -> io::Result<String> {
    decode(bytes(path, limit)?).map(|(text, _)| text)
}

pub struct Document {
    pub path: PathBuf,
    pub text: String,
    pub dirty: bool,
    pub saving: bool,
    pub revision: u64,
    original: String,
    pub encoding: Encoding,
}

impl Document {
    pub fn load(root: &Path, path: PathBuf) -> io::Result<Self> {
        let (text, encoding) = decode(bytes(&local(root, &path)?, LIMIT)?)?;
        let mut document = Self::new(path, text)?;
        document.encoding = encoding;
        Ok(document)
    }
    pub fn new(path: PathBuf, original: String) -> io::Result<Self> {
        let body = original.strip_prefix('\u{feff}').unwrap_or(&original);
        let text = body.replace("\r\n", "\n");
        if text.contains('\r')
            || (body.contains("\r\n") && text.matches('\n').count() != body.matches("\r\n").count())
        {
            return Err(invalid(
                "Mixed or legacy line endings. Open in a dedicated editor.",
            ));
        }
        Ok(Self {
            path,
            text,
            original,
            encoding: Encoding::Utf8,
            dirty: false,
            saving: false,
            revision: 0,
        })
    }

    pub fn encoded(&self) -> String {
        let mut body = if self.original.contains("\r\n") {
            self.text.replace('\n', "\r\n")
        } else {
            self.text.clone()
        };
        if self.original.starts_with('\u{feff}') {
            body.insert(0, '\u{feff}');
        }
        body
    }

    pub fn baseline(&self) -> String {
        self.original.clone()
    }

    pub fn saved(&mut self, written: String) {
        self.original = written;
        self.dirty = self.encoded() != self.original;
    }
}

// Stage beside the destination. Never truncate the original on a failed write.
pub fn replace(path: &Path, previous: Option<&str>, next: &str) -> io::Result<()> {
    replace_text(path, previous, next, Encoding::Utf8)
}

pub fn replace_text(
    path: &Path,
    previous: Option<&str>,
    next: &str,
    encoding: Encoding,
) -> io::Result<()> {
    let data = encoding.encode(next);
    if data.len() as u64 > LIMIT || next.contains('\0') {
        return Err(invalid("Invalid text or size limit exceeded."));
    }
    let temp = path.with_file_name(format!(
        ".rafu-{}-{:?}.tmp",
        std::process::id(),
        std::thread::current().id()
    ));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    let result = (|| {
        file.write_all(&data)?;
        file.sync_all()?;
        drop(file);
        if let Some(expected) = previous {
            if path.symlink_metadata()?.is_symlink()
                || bytes(path, LIMIT)? != encoding.encode(expected)
            {
                return Err(invalid("File changed on disk. Save cancelled."));
            }
            fs::set_permissions(&temp, path.metadata()?.permissions())?;
            overwrite(&temp, path)
        } else {
            fs::hard_link(&temp, path)
        }
    })();
    let _ = fs::remove_file(&temp);
    result
}

#[cfg(not(windows))]
fn overwrite(temp: &Path, path: &Path) -> io::Result<()> {
    fs::rename(temp, path)
}

#[cfg(windows)]
fn overwrite(temp: &Path, path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (src, dst) = (wide(temp), wide(path));
    // Both paths remain NUL-terminated and alive for the synchronous call.
    let ok = unsafe {
        ReplaceFileW(
            dst.as_ptr(),
            src.as_ptr(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub fn changes(root: &Path) -> io::Result<Vec<(PathBuf, String)>> {
    let mut git = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        git.creation_flags(0x08000000);
    }
    git.current_dir(root);
    let prefix = git.args(["rev-parse", "--show-prefix"]).output()?;
    if !prefix.status.success() {
        return Err(invalid("Open a Git repository to see changes."));
    }
    let prefix = std::str::from_utf8(&prefix.stdout)
        .map_err(|_| invalid("Unsupported repository path."))?
        .trim_end_matches(['\r', '\n']);
    let mut status = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        status.creation_flags(0x08000000);
    }
    let output = status
        .current_dir(root)
        .args([
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "status",
            "--porcelain=v1",
            "--no-renames",
            "-z",
            "-uall",
            "--",
            ".",
        ])
        .output()?;
    if !output.status.success() {
        return Err(invalid("Open a Git repository to see changes."));
    }
    let mut rows = vec![];
    for row in output.stdout.split(|&b| b == 0).filter(|r| r.len() > 3) {
        if let Ok(name) = std::str::from_utf8(&row[3..])
            && let Some(name) = name.strip_prefix(prefix)
        {
            rows.push((
                PathBuf::from(name),
                String::from_utf8_lossy(&row[..2]).trim().to_owned(),
            ));
        }
    }
    Ok(rows)
}

#[cfg(test)]
pub(crate) fn cleanup_fixture(root: &Path) -> io::Result<()> {
    // A Windows Git helper can briefly hold its working directory after
    // stdout closes. Only retry a sharing violation in this test fixture.
    for attempt in 0..6 {
        match fs::remove_dir_all(&root) {
            Ok(()) => return Ok(()),
            Err(e) if cfg!(windows) && e.raw_os_error() == Some(32) && attempt < 5 => {
                std::thread::sleep(std::time::Duration::from_millis(40 << attempt))
            }
            Err(e) => return Err(e),
        }
    }

    unreachable!()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf16_round_trip() {
        let body = "\u{feff}[.ShellClassInfo]\r\nInfoTip=🦀";
        for enc in [Encoding::Utf16Le, Encoding::Utf16Be] {
            let (text, encoding) = decode(enc.encode(body)).unwrap();
            let mut d = Document::new("desktop.ini".into(), text).unwrap();
            d.encoding = encoding;
            assert_eq!(d.encoding.encode(&d.encoded()), enc.encode(body));
        }
        assert!(decode(vec![255, 254, 0]).is_err());
    }

    #[test]
    fn windows_encoding() {
        let mut d = Document::new("file".into(), "\u{feff}one\r\ntwo".into()).unwrap();
        assert_eq!(d.text, "one\ntwo");
        d.text.push_str("\nthree");
        assert_eq!(d.encoded(), "\u{feff}one\r\ntwo\r\nthree");
        assert!(Document::new("a".into(), "a\r\nb\nc".into()).is_err());
    }
    #[test]
    fn file_safety() {
        let root = std::env::temp_dir().join(format!("rafu-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("with spaces.txt");
        assert!(local(&root, Path::new("../outside")).is_err());
        replace(&path, None, "a").unwrap();
        assert!(replace(&path, None, "b").is_err());
        replace(&path, Some("a"), "c").unwrap();
        assert!(replace(&path, Some("a"), "d").is_err());
        assert_eq!(read(&path, LIMIT).unwrap(), "c");
        assert!(read(&path, 0).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn git_status_preserves_spaces_and_subfolder_paths() {
        let root = std::env::temp_dir().join(format!(
            "rafu-git-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("with spaces.txt"), "text").unwrap();
        assert!(
            Command::new("git")
                .arg("init")
                .arg("-q")
                .arg(&root)
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(
            changes(&root).unwrap(),
            vec![("with spaces.txt".into(), "??".into())]
        );
        let sub = root.join("nested");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("test.md"), "test").unwrap();
        assert_eq!(
            changes(&sub).unwrap(),
            vec![("test.md".into(), "??".into())]
        );
        cleanup_fixture(&root).unwrap();
    }
}
