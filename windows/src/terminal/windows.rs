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
use windows_sys::Win32::System::{Console::*, Threading::*};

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
    pub fn spawn(&self, cmd: CommandBuilder) -> io::Result<Child> {
        let mut line = Vec::new();
        for arg in cmd.get_argv() {
            if !line.is_empty() {
                line.push(32);
            }
            quote(arg, &mut line);
        }
        // Wine 10 leaves cmd's standard handles attached to the caller's pipes.
        // Reopen the pseudo console devices only for its built-in Command Prompt.
        // Never interpolate workspace paths, CLI arguments, or user input here.
        if std::env::var_os("WINECONFIGDIR").is_some()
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
        let folder = wide(
            cmd.get_cwd()
                .ok_or_else(|| io::Error::other("Missing working folder"))?,
        );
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
                    EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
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
            drop(OwnedHandle::from_raw_handle(child.hThread));
            Ok(Child(OwnedHandle::from_raw_handle(child.hProcess)))
        }
    }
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
pub struct Child(OwnedHandle);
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
    pub fn stop(&self) {
        // SAFETY: only terminate this session's own child on explicit close.
        unsafe {
            TerminateProcess(self.0.as_raw_handle(), 1);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
