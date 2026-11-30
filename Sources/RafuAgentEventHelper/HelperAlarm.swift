import Darwin

/// The helper's `SIGALRM` handlers. Each handler only calls `write(2)` and
/// `_exit(2)`, which are safe in a signal handler.
enum HelperAlarm {
    /// The alarm ends the process with no output.
    static func installSilent() {
        signal(SIGALRM) { _ in _exit(0) }
    }

    /// The alarm prints `{}` and a newline, then ends the process. The
    /// Antigravity message note mode uses it until it printed its own object.
    static func installPrintingEmptyObject() {
        signal(SIGALRM) { _ in
            var bytes: (UInt8, UInt8, UInt8) = (0x7B, 0x7D, 0x0A)
            _ = withUnsafeBytes(of: &bytes) { write(STDOUT_FILENO, $0.baseAddress, 3) }
            _exit(0)
        }
    }

    /// Writes `output` to standard output exactly once, with the alarm held
    /// back during the write, and then makes a later alarm silent. So the
    /// alarm can never add a second object after `output`, and never cut
    /// `output` short.
    static func printOnce(_ output: [UInt8]) {
        var blocked = sigset_t()
        sigemptyset(&blocked)
        sigaddset(&blocked, SIGALRM)
        var previous = sigset_t()
        sigprocmask(SIG_BLOCK, &blocked, &previous)
        output.withUnsafeBytes { buffer in
            var offset = 0
            while offset < buffer.count {
                let written = write(
                    STDOUT_FILENO, buffer.baseAddress! + offset, buffer.count - offset)
                if written <= 0 { break }
                offset += written
            }
        }
        installSilent()
        sigprocmask(SIG_SETMASK, &previous, nil)
    }
}
