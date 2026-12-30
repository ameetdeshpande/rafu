//! A terminal belongs to one card. Only its shell choice goes into board JSON.
use crate::view::{accent_color, background_color, text_color};
use eframe::egui::*;
use portable_pty::{CommandBuilder, PtySize};
#[cfg(windows)]
mod windows;
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::Path,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum Shell {
    #[default]
    Command,
    #[cfg(windows)]
    PowerShell,
}

impl Shell {
    pub fn label(self) -> &'static str {
        match self {
            Self::Command => {
                if cfg!(windows) {
                    "Command Prompt"
                } else {
                    "Shell"
                }
            }
            #[cfg(windows)]
            Self::PowerShell => "PowerShell",
        }
    }

    fn command(self, root: &Path) -> CommandBuilder {
        #[cfg(windows)]
        let mut cmd = {
            let system = std::path::PathBuf::from(
                std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
            )
            .join("System32");
            match self {
                Self::Command => {
                    let mut cmd = CommandBuilder::new(system.join("cmd.exe"));
                    cmd.arg("/D");
                    cmd
                }
                Self::PowerShell => {
                    let mut cmd =
                        CommandBuilder::new(system.join("WindowsPowerShell/v1.0/powershell.exe"));
                    cmd.args(["-NoLogo", "-NoProfile"]);
                    cmd
                }
            }
        };
        #[cfg(not(windows))]
        let mut cmd = CommandBuilder::new("/bin/sh");
        // cmd.exe rejects the extended-length prefix that canonicalize adds.
        #[cfg(windows)]
        let root = root
            .to_str()
            .and_then(|p| p.strip_prefix(r"\\?\"))
            .filter(|s| s.as_bytes().get(1) == Some(&b':'))
            .map(Path::new)
            .unwrap_or(root);
        cmd.cwd(root);
        cmd.env("TERM", "xterm-256color");
        cmd
    }
}

enum Input {
    Data(Vec<u8>),
    Resize(PtySize),
}

#[derive(Default)]
struct Replies(Vec<u8>);
impl vt100::Callbacks for Replies {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        _: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        code: char,
    ) {
        if code == 'n' && params == [&[6u16][..]] {
            let (row, col) = screen.cursor_position();
            self.0
                .extend(format!("\x1b[{};{}R", row + 1, col + 1).as_bytes());
        }
    }
}
type Display = Arc<Mutex<vt100::Parser<Replies>>>;

pub struct Terminal {
    display: Display,
    send: mpsc::SyncSender<Input>,
    done: mpsc::Receiver<String>,
    pub end: Option<String>,
    pub name: String,
    dimensions: (u16, u16),
    focus: bool,
    scroll: f32,
    overflow: bool,
}

fn run(
    command: CommandBuilder,
    ctx: &Context,
    display: Display,
    messages: mpsc::Receiver<Input>,
) -> Result<String, String> {
    let size = PtySize {
        rows: 24,
        cols: 80,
        ..Default::default()
    };
    #[cfg(windows)]
    let (master, mut reader, mut writer) =
        windows::Console::open(size).map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    let pair = portable_pty::native_pty_system()
        .openpty(size)
        .map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    let mut writer = pair.master.take_writer().map_err(|e| e.to_string())?;
    let (reply_tx, reply_rx) = mpsc::sync_channel(8);
    let draw = ctx.clone();
    let output = display.clone();
    thread::spawn(move || {
        let mut buf = [0; 8192];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut parser = output.lock().unwrap();
            parser.process(&buf[..n]);
            if !parser.callbacks().0.is_empty() {
                let _ = reply_tx.try_send(std::mem::take(&mut parser.callbacks_mut().0));
            }
            drop(parser);
            draw.request_repaint();
        }
    });
    #[cfg(windows)]
    let child = master.spawn(command).map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    let mut child = pair
        .slave
        .spawn_command(command)
        .map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    let master = {
        drop(pair.slave);
        pair.master
    };
    let result = loop {
        if let Ok(reply) = reply_rx.try_recv() {
            let _ = writer.write_all(&reply);
        }
        match messages.recv_timeout(Duration::from_millis(50)) {
            Ok(Input::Data(data)) => {
                if let Err(e) = writer.write_all(&data) {
                    break Err(e.to_string());
                }
            }
            Ok(Input::Resize(size)) => {
                if master.resize(size).is_ok() {
                    display
                        .lock()
                        .unwrap()
                        .screen_mut()
                        .set_size(size.rows, size.cols);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break Ok("Stopped".into()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                #[cfg(not(windows))]
                let status = status.exit_code();
                return Ok(format!("Shell exited ({status})"));
            }
            Ok(None) => {}
            Err(e) => break Err(e.to_string()),
        }
    };
    #[cfg(not(windows))]
    {
        let _ = child.kill();
        let _ = child.wait();
    }
    #[cfg(windows)]
    child.stop();
    result
}

impl Terminal {
    pub fn start(root: &Path, shell: Shell, ctx: &Context) -> Self {
        Self::spawn(shell.command(root), shell.label().into(), ctx)
    }

    pub fn agent(root: &Path, launch: crate::agents::Launch, ctx: &Context) -> Self {
        let mut command = CommandBuilder::new(&launch.program);
        command.args(&launch.args);
        command.cwd(root);
        launch.configure(&mut command);
        Self::spawn(command, launch.name, ctx)
    }

    fn spawn(command: CommandBuilder, name: String, ctx: &Context) -> Self {
        let display = Arc::new(Mutex::new(vt100::Parser::new_with_callbacks(
            24,
            80,
            1500,
            Replies::default(),
        )));
        let (send, rx) = mpsc::sync_channel(128);
        let (tx, done) = mpsc::channel();
        let (screen, ctx) = (display.clone(), ctx.clone());
        thread::spawn(move || {
            let result =
                run(command, &ctx, screen, rx).unwrap_or_else(|e| format!("Terminal error: {e}"));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        Self {
            display,
            send,
            done,
            end: None,
            name,
            dimensions: (24, 80),
            focus: true,
            scroll: 0.,
            overflow: false,
        }
    }

    pub fn request_focus(&mut self) {
        self.focus = true;
    }
    pub fn poll(&mut self) {
        if self.end.is_none() {
            match self.done.try_recv() {
                Ok(msg) => self.end = Some(msg),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.end = Some("Shell unavailable".into())
                }
                _ => {}
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, id: Id, rect: Rect, clip: Rect, z: f32) -> bool {
        let response = ui.interact(rect.intersect(clip), id, Sense::click());
        if self.focus || response.clicked() {
            response.request_focus();
            self.focus = false;
        }
        let focused = response.has_focus() && ui.is_enabled() && ui.ctx().input(|i| i.focused);
        if focused {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
        }
        let font = FontId::monospace(14. * z);
        let cell = ui.fonts_mut(|f| vec2(f.glyph_width(&font, 'M'), f.row_height(&font)));
        let rows = ((rect.height() / cell.y) as u16).clamp(3, 120);
        let cols = ((rect.width() / cell.x) as u16).clamp(10, 240);
        if self.dimensions != (rows, cols)
            && self
                .send
                .try_send(Input::Resize(PtySize {
                    rows,
                    cols,
                    ..Default::default()
                }))
                .is_ok()
        {
            self.dimensions = (rows, cols);
        }
        let painter = ui.painter_at(rect.intersect(clip));
        painter.rect_filled(rect, 0, background_color());
        let mut parser = self.display.lock().unwrap();
        let screen = parser.screen_mut();
        if response.hovered() {
            self.scroll += ui.input(|i| i.smooth_scroll_delta.y) / cell.y;
            let delta = self.scroll.trunc() as isize;
            self.scroll -= delta as f32;
            if delta != 0 {
                screen.set_scrollback(screen.scrollback().saturating_add_signed(delta));
            }
        }
        if focused && self.end.is_none() {
            let mut data = Vec::new();
            ui.input(|input| {
                for event in &input.events {
                    encode(event, screen, &mut data);
                }
            });
            if !data.is_empty() {
                screen.set_scrollback(0);
                self.overflow =
                    data.len() > 65536 || self.send.try_send(Input::Data(data)).is_err();
            }
        }
        let (height, width) = screen.size();
        for row in 0..rows.min(height) {
            let mut line = String::new();
            let mut last = text_color();
            let mut start = 0;
            for col in 0..cols.min(width) {
                let ch = screen.cell(row, col).unwrap();
                let mut fg = color(ch.fgcolor(), text_color());
                let mut bg = color(ch.bgcolor(), background_color());
                if ch.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                }
                let origin = rect.min + vec2(col as f32, row as f32) * cell;
                if bg != background_color() {
                    painter.rect_filled(Rect::from_min_size(origin, cell), 0, bg);
                }
                if fg != last || ch.is_wide_continuation() {
                    painter.text(
                        rect.min + vec2(start as f32, row as f32) * cell,
                        Align2::LEFT_TOP,
                        line.trim_end(),
                        font.clone(),
                        last,
                    );
                    line.clear();
                    start = col;
                    last = fg;
                }
                if ch.contents().is_empty() {
                    line.push(' ');
                } else {
                    line.push_str(ch.contents());
                }
            }
            if !line.trim_end().is_empty() {
                painter.text(
                    rect.min + vec2(start as f32, row as f32) * cell,
                    Align2::LEFT_TOP,
                    line.trim_end(),
                    font.clone(),
                    last,
                );
            }
        }
        if focused && self.end.is_none() && !screen.hide_cursor() && screen.scrollback() == 0 {
            let (row, col) = screen.cursor_position();
            let pos = rect.min + vec2(col as f32, row as f32) * cell;
            painter.line_segment(
                [pos, pos + vec2(0., cell.y)],
                Stroke::new(2., accent_color()),
            );
        }
        if self.overflow {
            painter.text(
                rect.left_bottom(),
                Align2::LEFT_BOTTOM,
                "Input too large or busy",
                font,
                accent_color(),
            );
        }
        focused
    }

    pub fn text(&self) -> String {
        self.display.lock().unwrap().screen().contents()
    }
}

fn encode(event: &Event, screen: &vt100::Screen, bytes: &mut Vec<u8>) {
    match event {
        Event::Text(s) => bytes.extend(s.as_bytes()),
        Event::Paste(s) => {
            if screen.bracketed_paste() {
                bytes.extend(b"\x1b[200~");
            }
            bytes.extend(s.replace("\r\n", "\n").replace('\n', "\r").as_bytes());
            if screen.bracketed_paste() {
                bytes.extend(b"\x1b[201~");
            }
        }
        Event::Copy => bytes.push(3),
        Event::Cut => bytes.push(24),
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => {
            if modifiers.ctrl
                && !modifiers.alt
                && key.name().len() == 1
                && key.name().as_bytes()[0].is_ascii_alphabetic()
            {
                bytes.push(key.name().as_bytes()[0] & 31);
                return;
            }
            let seq = match key {
                Key::Enter => "\r",
                Key::Tab => "\t",
                Key::Escape => "\x1b",
                Key::Backspace => {
                    if cfg!(windows) {
                        "\x08"
                    } else {
                        "\x7f"
                    }
                }
                Key::Delete => "\x1b[3~",
                Key::Home => "\x1b[H",
                Key::End => "\x1b[F",
                Key::PageUp => "\x1b[5~",
                Key::PageDown => "\x1b[6~",
                Key::ArrowUp => "\x1b[A",
                Key::ArrowDown => "\x1b[B",
                Key::ArrowRight => "\x1b[C",
                Key::ArrowLeft => "\x1b[D",
                _ => return,
            };
            if screen.application_cursor()
                && matches!(
                    key,
                    Key::ArrowUp | Key::ArrowDown | Key::ArrowRight | Key::ArrowLeft
                )
            {
                bytes.extend([27, b'O', seq.as_bytes()[2]]);
            } else {
                bytes.extend(seq.as_bytes());
            }
        }
        _ => {}
    }
}

fn color(c: vt100::Color, default: Color32) -> Color32 {
    match c {
        vt100::Color::Default => default,
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        vt100::Color::Idx(i @ 0..=15) => {
            let palette = [
                0x151922, 0xe06c75, 0x7cc08a, 0xe3a857, 0x82a7f0, 0xc59ae6, 0x74bfcb, 0xe7eaf2,
                0x68738a, 0xff939d, 0x98dc9b, 0xffcd79, 0x9ec5ff, 0xe6b7ff, 0xa3e4eb, 0xffffff,
            ];
            let [_, r, g, b] = u32::to_be_bytes(palette[i as usize]);
            Color32::from_rgb(r, g, b)
        }
        vt100::Color::Idx(i @ 16..=231) => {
            let level = |c: u8| if c == 0 { 0 } else { 55 + c * 40 };
            let n = i - 16;
            Color32::from_rgb(level(n / 36), level(n / 6 % 6), level(n % 6))
        }
        vt100::Color::Idx(i) => Color32::from_gray(8 + (i - 232) * 10),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_cursor_request() {
        let mut parser = vt100::Parser::new_with_callbacks(24, 80, 0, Replies::default());
        parser.process(b"abc\x1b[6n");
        assert_eq!(&parser.callbacks().0, b"\x1b[1;4R");
    }

    #[test]
    fn shell_runs_in_workspace_and_exits() {
        let folder = std::env::temp_dir().join(format!("Rafu shell {}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let ctx = Context::default();
        let shell = Terminal::start(&folder.canonicalize().unwrap(), Shell::Command, &ctx);
        let input = if cfg!(windows) {
            "echo 314159 > result.txt\rexit\r"
        } else {
            "echo 314159 > result.txt\nexit\n"
        };
        shell
            .send
            .send(Input::Data(input.as_bytes().to_vec()))
            .unwrap();
        let result = shell
            .done
            .recv_timeout(Duration::from_secs(25))
            .expect("Timeout waiting for the shell to exit");
        assert!(result.starts_with("Shell exited"), "{result}");
        assert_eq!(
            std::fs::read_to_string(folder.join("result.txt"))
                .unwrap()
                .trim(),
            "314159"
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}
