//! Keep STARTF_USESTDHANDLES clear. The pseudo console supplies all three handles.
use portable_pty::{CommandBuilder, PtySize};
use std::{
    ffi::OsStr,
    io,
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    ptr::{null, null_mut},
};
use windows_sys::Win32::System::{Console::*, JobObjects::*, Threading::*};

pub struct Console(HPCON);
impl Drop for Console {
    fn drop(&mut self) {
        // SAFETY: this is the sole owner of the successful CreatePseudoConsole handle.
        unsafe { ClosePseudoConsole(self.0) }
    }
}
fn coord(size: PtySize) -> COORD {
    COORD {
        X: size.cols as i16,
        Y: size.rows as i16,
    }
}
fn success(hr: i32) -> io::Result<()> {
    if hr >= 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(hr & 0xffff))
    }
}
impl Console {
    pub fn open(size: PtySize) -> io::Result<(Self, io::PipeReader, io::PipeWriter)> {
        let (input, writer) = io::pipe()?;
        let (reader, output) = io::pipe()?;
        let mut handle = 0;
        // SAFETY: both pipes live through the call. Windows duplicates the console ends.
        success(unsafe {
            CreatePseudoConsole(
                coord(size),
                input.as_raw_handle(),
                output.as_raw_handle(),
                0,
                &mut handle,
            )
        })?;
        Ok((Self(handle), reader, writer))
    }
    pub fn resize(&self, size: PtySize) -> io::Result<()> {
        // SAFETY: handle lives for the duration of this borrow.
        success(unsafe { ResizePseudoConsole(self.0, coord(size)) })
    }
    pub fn spawn(&self, cmd: CommandBuilder, owned_tree: bool) -> io::Result<Child> {
        let mut line = Vec::new();
        for arg in cmd.get_argv() {
            if !line.is_empty() {
                line.push(32);
            }
            quote(arg, &mut line);
        }
        // A console host with redirected standard handles (including some
        // VM launchers) can leave cmd reading the caller's stdin. Bind all
        // three console devices for the fixed system CMD launch only. Never
        // interpolate workspace paths, CLI arguments, or user input here.
        if (std::env::var_os("WINECONFIGDIR").is_some() || redirected_parent())
            && cmd.get_argv().len() == 2
            && cmd.get_argv()[0]
                .to_string_lossy()
                .eq_ignore_ascii_case(r"C:\Windows\System32\cmd.exe")
            && cmd.get_argv()[1] == "/D"
        {
            line=r#""C:\windows\system32\cmd.exe" /D /C C:\windows\system32\cmd.exe /D <CONIN$ >CONOUT$ 2>&1"#.encode_utf16().collect();
        }
        line.push(0);
        let exe = wide(&cmd.get_argv()[0]);
        let folder = local_folder(
            cmd.get_cwd()
                .ok_or_else(|| io::Error::other("Missing working folder"))?,
        )?;
        let job = if owned_tree {
            Some(own_children()?)
        } else {
            None
        };
        let mut env = Vec::new();
        for (k, v) in cmd.iter_full_env_as_str() {
            env.extend(k.encode_utf16());
            env.push(61);
            env.extend(v.encode_utf16());
            env.push(0);
        }
        env.push(0);
        let mut bytes = 0;
        // SAFETY: initial query uses a null buffer. The aligned allocation lives
        // through CreateProcessW, and the attribute list is deleted on every path.
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes);
            if bytes == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut buf = vec![0usize; bytes.div_ceil(size_of::<usize>())];
            let attrs = buf.as_mut_ptr().cast();
            if InitializeProcThreadAttributeList(attrs, 1, 0, &mut bytes) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut info = STARTUPINFOEXW::default();
            info.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as _;
            info.lpAttributeList = attrs;
            let mut child = PROCESS_INFORMATION::default();
            let ok = UpdateProcThreadAttribute(
                attrs,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as _,
                self.0 as _,
                size_of::<HPCON>(),
                null_mut(),
                null(),
            ) != 0
                && CreateProcessW(
                    exe.as_ptr(),
                    line.as_mut_ptr(),
                    null(),
                    null(),
                    0,
                    EXTENDED_STARTUPINFO_PRESENT
                        | CREATE_UNICODE_ENVIRONMENT
                        | if job.is_some() { CREATE_SUSPENDED } else { 0 },
                    env.as_ptr().cast(),
                    folder.as_ptr(),
                    &info.StartupInfo,
                    &mut child,
                ) != 0;
            let error = io::Error::last_os_error();
            DeleteProcThreadAttributeList(attrs);
            if !ok {
                return Err(error);
            }
            let thread = OwnedHandle::from_raw_handle(child.hThread);
            let process = OwnedHandle::from_raw_handle(child.hProcess);
            if let Some(handle) = &job
                && (AssignProcessToJobObject(handle.as_raw_handle(), child.hProcess) == 0
                    || ResumeThread(thread.as_raw_handle()) == u32::MAX)
            {
                let err = io::Error::last_os_error();
                TerminateProcess(child.hProcess, 1);
                return Err(err);
            }
            Ok(Child(process, job))
        }
    }
}
fn redirected_parent() -> bool {
    use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_DISK, FILE_TYPE_PIPE, GetFileType};
    [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
        .into_iter()
        .any(|id| {
            // SAFETY: query the process standard handle without taking ownership.
            unsafe {
                matches!(
                    GetFileType(GetStdHandle(id)),
                    FILE_TYPE_DISK | FILE_TYPE_PIPE
                )
            }
        })
}
fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}
// Quote one CRT argument including runs of backslashes before quotes and at the end.
fn quote(arg: &OsStr, out: &mut Vec<u16>) {
    if !arg.is_empty()
        && !arg
            .encode_wide()
            .any(|c| matches!(c, 9 | 10 | 13 | 32 | 34))
    {
        out.extend(arg.encode_wide());
        return;
    }
    out.push(34);
    let mut slashes = 0;
    for ch in arg.encode_wide() {
        if ch == 92 {
            slashes += 1;
            continue;
        }
        let count = if ch == 34 { 2 * slashes + 1 } else { slashes };
        out.extend(std::iter::repeat_n(92, count));
        out.push(ch);
        slashes = 0;
    }
    out.extend(std::iter::repeat_n(92, slashes * 2));
    out.push(34);
}
fn local_folder(path: &OsStr) -> io::Result<Vec<u16>> {
    use std::path::{Component, Path, Prefix};
    let original = Path::new(path);
    let invalid = || {
        io::Error::other(
            "Choose a local drive folder under 260 characters. Network drives, UNC and device paths cannot safely start a terminal.",
        )
    };
    let Some(Component::Prefix(p)) = original.components().next() else {
        return Err(invalid());
    };
    let skip = match p.kind() {
        Prefix::Disk(_) => 0,
        Prefix::VerbatimDisk(_) => 4,
        _ => return Err(invalid()),
    };
    let units: Vec<u16> = path.encode_wide().skip(skip).collect();
    if !original.is_absolute() || units.len() >= 260 || units.contains(&0) {
        return Err(invalid());
    }
    if !local_drive(&units) {
        return Err(invalid());
    }
    let normal = <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&units);
    let dir = Path::new(&normal);
    // Removing a verbatim prefix can change trailing-dot/space semantics.
    let resolved = dir.canonicalize()?;
    if !dir.is_dir() || resolved != original.canonicalize()? {
        return Err(invalid());
    }
    // Expand short aliases in the caller's temp directory too. Return
    // the same ordinary drive spelling for both forms of the same folder.
    let Some(Component::Prefix(prefix)) = resolved.components().next() else {
        return Err(invalid());
    };
    let skip = match prefix.kind() {
        Prefix::Disk(_) => 0,
        Prefix::VerbatimDisk(_) => 4,
        _ => return Err(invalid()),
    };
    let mut full: Vec<u16> = resolved.as_os_str().encode_wide().skip(skip).collect();
    if full.len() >= 260 || !local_drive(&full) {
        return Err(invalid());
    }
    full.push(0);
    Ok(full)
}

fn local_drive(path: &[u16]) -> bool {
    // A mapped share can also look like a local drive. Check before
    // resolving the path and again after following directory junctions.
    let root = [path[0], b':' as u16, 92u16, 0];
    // SAFETY: root is a NUL-terminated drive root alive through the call.
    let kind = unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) };
    // DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM and DRIVE_RAMDISK.
    matches!(kind, 2 | 3 | 5 | 6)
}

fn own_children() -> io::Result<OwnedHandle> {
    // SAFETY: the unnamed job is private and non-inheritable. Only the
    // suspended child enters it before its initial thread can start.
    unsafe {
        let raw = CreateJobObjectW(null(), null());
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let handle = OwnedHandle::from_raw_handle(raw);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(handle)
    }
}
pub struct Child(OwnedHandle, Option<OwnedHandle>);
impl Child {
    pub fn try_wait(&self) -> io::Result<Option<u32>> {
        let mut code = 0;
        // SAFETY: self owns the process handle. The query never waits on the UI.
        unsafe {
            match WaitForSingleObject(self.0.as_raw_handle(), 0) {
                258 => Ok(None),
                0 if GetExitCodeProcess(self.0.as_raw_handle(), &mut code) != 0 => Ok(Some(code)),
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
    pub fn terminate(&self) {
        // SAFETY: only terminate this session's own child on explicit close.
        unsafe {
            if let Some(job) = &self.1 {
                TerminateJobObject(job.as_raw_handle(), 1);
            } else {
                TerminateProcess(self.0.as_raw_handle(), 1);
            }
        }
    }
    pub fn stop(&self) {
        self.terminate();
        // SAFETY: only the worker waits for the live child handle.
        unsafe {
            WaitForSingleObject(self.0.as_raw_handle(), 1500);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stopping_owned_console_preserves_independent_client() {
        let size = PtySize {
            rows: 24,
            cols: 80,
            ..Default::default()
        };
        let (console, reader, _input) = Console::open(size).unwrap();
        let (other, other_reader, _other_input) = Console::open(size).unwrap();
        for mut pipe in [reader, other_reader] {
            std::thread::spawn(move || {
                let _ = io::copy(&mut pipe, &mut io::sink());
            });
        }
        let dir = std::env::temp_dir();
        let first = console
            .spawn(crate::Shell::Command.command(&dir), true)
            .unwrap();
        let second = other
            .spawn(crate::Shell::Command.command(&dir), true)
            .unwrap();
        assert!(first.try_wait().unwrap().is_none() && second.try_wait().unwrap().is_none());
        first.stop();
        assert!(first.try_wait().unwrap().is_some());
        assert!(second.try_wait().unwrap().is_none());
        second.stop();
        assert!(second.try_wait().unwrap().is_some());
    }
    #[test]
    fn folders_are_local_and_preserve_unicode() {
        for invalid in [
            r"\\server\share",
            r"\\?\UNC\server\share",
            r"C:relative",
            r"\\.\pipe\test",
        ] {
            assert!(local_folder(OsStr::new(invalid)).is_err());
        }
        let dir = std::env::temp_dir().join(format!("Rafu Ω 工作 {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let plain = local_folder(dir.as_os_str()).unwrap();
        assert_eq!(
            local_folder(dir.canonicalize().unwrap().as_os_str()).unwrap(),
            plain
        );
        assert!(!String::from_utf16(&plain).unwrap().starts_with(r"\\"));
        std::fs::remove_dir(&dir).unwrap();
    }
    #[test]
    fn quote_windows_arguments() {
        let mut out = vec![];
        quote(OsStr::new("/D"), &mut out);
        assert_eq!(String::from_utf16(&out).unwrap(), "/D");
        out.clear();
        quote(OsStr::new("some path\\"), &mut out);
        assert_eq!(String::from_utf16(&out).unwrap(), "\"some path\\\\\"");
    }
}
