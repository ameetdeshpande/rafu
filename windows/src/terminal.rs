//! Terminal state is transient. Cards save the shell and optional agent identity.
use crate::view::{accent_color, background_color, text_color};
use eframe::egui::*;
use portable_pty::{CommandBuilder, PtySize};
#[cfg(windows)]
mod windows;
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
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

#[cfg(windows)]
type CloseHandle = Arc<std::sync::OnceLock<std::sync::Weak<windows::Child>>>;
#[cfg(windows)]
impl Drop for Terminal {
    fn drop(&mut self) {
        // A blocked pipe write must not prevent explicit close. Keep a weak
        // handle, never a process name or an ID that Windows might recycle.
        if let Some(child) = self.process.get().and_then(std::sync::Weak::upgrade) {
            child.terminate();
        }
    }
}
pub struct Terminal {
    #[cfg(windows)]
    process: CloseHandle,
    pub endpoint: Option<crate::links::Endpoint>,
    display: Display,
    repaint_pending: Arc<AtomicBool>,
    send: mpsc::SyncSender<Input>,
    done: mpsc::Receiver<String>,
    pub end: Option<String>,
    pub name: String,
    dimensions: (u16, u16),
    focus: bool,
    scroll: f32,
    overflow: bool,
}

// Coalesce output until the UI polls this terminal. A nonzero delay asks
// egui for a single frame, allowing time for the next ConPTY read. Keyboard
// input and process exit still cause immediate repaint.
fn request_output_frame(ctx: &Context, pending: &AtomicBool) {
    if !pending.swap(true, Ordering::Relaxed) {
        ctx.request_repaint_after(Duration::from_secs_f32(1. / 30.));
    }
}

fn run(
    command: CommandBuilder,
    owned_tree: bool,
    ctx: &Context,
    display: Display,
    repaint_pending: Arc<AtomicBool>,
    messages: mpsc::Receiver<Input>,
    #[cfg(windows)] process: CloseHandle,
) -> Result<String, String> {
    #[cfg(not(windows))]
    let _ = owned_tree;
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
    #[cfg(windows)]
    let (finished, drained) = mpsc::channel();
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
            request_output_frame(&draw, &repaint_pending);
        }
        #[cfg(windows)]
        let _ = finished.send(());
    });
    #[cfg(windows)]
    let child = Arc::new(
        master
            .spawn(command, owned_tree)
            .map_err(|e| e.to_string())?,
    );
    #[cfg(windows)]
    let _ = process.set(Arc::downgrade(&child));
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
                #[cfg(windows)]
                {
                    // ConPTY can still have the final frame in its pipe when the
                    // child exits. Keep stdin open until the console has closed,
                    // then let the reader finish before reporting completion.
                    drop(master);
                    drop(writer);
                    let _ = drained.recv_timeout(Duration::from_millis(500));
                }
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

// A pseudo console can reject a resize (Wine 10), or acknowledge it a
// frame late. Keep the active cursor inside the visible part of that grid.
fn grid_origin(screen: &vt100::Screen, rows: u16, cols: u16) -> (u16, u16) {
    let (height, width) = screen.size();
    let (y, x) = screen.cursor_position();
    let start = |cursor: u16, total: u16, visible: u16| {
        cursor
            .saturating_add(1)
            .saturating_sub(visible)
            .min(total.saturating_sub(visible))
    };
    if screen.scrollback() > 0 {
        (height.saturating_sub(rows), 0)
    } else {
        (start(y, height, rows), start(x, width, cols))
    }
}

fn visible_output(screen: &vt100::Screen, top: u16, left: u16, rows: u16, cols: u16) -> String {
    let mut lines = screen
        .rows(left, cols.min(screen.size().1 - left))
        .skip(top.into())
        .take(rows.into())
        .collect::<Vec<_>>();
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

impl Terminal {
    pub fn start(root: &Path, shell: Shell, ctx: &Context) -> Self {
        Self::spawn(shell.command(root), shell.label().into(), ctx, false)
    }

    pub fn agent(
        root: &Path,
        launch: crate::agents::Launch,
        ctx: &Context,
        hub: Option<(&crate::links::Hub, bool)>,
    ) -> Result<Self, String> {
        let mut command = CommandBuilder::new(&launch.program);
        command.args(&launch.args);
        command.cwd(root);
        launch.configure(&mut command);
        let endpoint = if let Some((hub, wake)) = hub {
            crate::links::Endpoint::prepare(hub, &launch, &mut command, ctx, wake)?
        } else {
            None
        };
        // OpenCode can start a shared server. Scope termination to its frontend.
        let owned = launch.owns_tree();
        let mut terminal = Self::spawn(command, launch.name, ctx, owned);
        terminal.endpoint = endpoint;
        Ok(terminal)
    }

    fn spawn(command: CommandBuilder, name: String, ctx: &Context, owned_tree: bool) -> Self {
        let display = Arc::new(Mutex::new(vt100::Parser::new_with_callbacks(
            24,
            80,
            1500,
            Replies::default(),
        )));
        let (send, rx) = mpsc::sync_channel(128);
        let (tx, done) = mpsc::channel();
        let (screen, ctx) = (display.clone(), ctx.clone());
        let repaint_pending = Arc::new(AtomicBool::new(false));
        let dirty = repaint_pending.clone();
        #[cfg(windows)]
        let process = CloseHandle::default();
        #[cfg(windows)]
        let handle = process.clone();
        thread::spawn(move || {
            let result = run(
                command,
                owned_tree,
                &ctx,
                screen,
                dirty,
                rx,
                #[cfg(windows)]
                handle,
            )
            .unwrap_or_else(|e| format!("Terminal error: {e}"));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        Self {
            #[cfg(windows)]
            process,
            endpoint: None,
            display,
            repaint_pending,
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
        self.repaint_pending.store(false, Ordering::Relaxed);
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

    #[cfg(test)]
    pub(crate) fn wait_for_exit(&self) -> String {
        self.done
            .recv_timeout(Duration::from_secs(25))
            .expect("Terminal fixture timed out")
    }
    pub fn peer(&self) -> Option<u64> {
        self.endpoint.as_ref()?.id()
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        id: Id,
        rect: Rect,
        clip: Rect,
        z: f32,
        selected: bool,
    ) -> bool {
        let response = ui.interact(rect.intersect(clip), id, Sense::click());
        response.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Other,
                ui.is_enabled(),
                format!("Terminal · {}", self.name),
            )
        });
        // A hidden pane may still have a pending focus request. Only
        // the selected pane may claim it or forward this frame's keys.
        let clicked = response.clicked_by(PointerButton::Primary);
        if (self.focus && selected) || clicked {
            response.request_focus();
        }
        self.focus = false;
        let focused = response.has_focus() && ui.is_enabled() && (selected || clicked);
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
        if focused && selected && self.end.is_none() {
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
        let (top, left) = grid_origin(screen, rows, cols);
        // Only build text while an accessibility client is active. Exclude
        // scrollback and the grid area outside a short pane.
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_role(accesskit::Role::Terminal);
            node.set_read_only();
            node.set_value(visible_output(screen, top, left, rows, cols));
        });
        let rows = rows.min(height - top);
        let cols = cols.min(width - left);
        let foreground = text_color();
        let background = background_color();
        let mut line = String::with_capacity(cols as usize);
        // A different scissor for each band keeps egui from coalescing the
        // entire terminal into one very large streaming draw. Skip bands
        // hidden by zoom/pan. Leave room for glyphs extending past a row.
        const BAND: u16 = 8;
        for first in (0..rows).step_by(BAND as usize) {
            let end = (first + BAND).min(rows);
            let band = rect
                .with_min_y(rect.top() + first as f32 * cell.y - 1.)
                .with_max_y(rect.top() + end as f32 * cell.y + 1.);
            let batch = painter.with_clip_rect(band);
            if !batch.clip_rect().is_positive() {
                continue;
            }
            // Reserve a single layer behind the glyphs for the entire band.
            // Each run of equal background uses one quad, with no seams.
            let underlay = batch.add(Shape::Noop);
            let mut fills = Mesh::default();
            for row in first..end {
                line.clear();
                let mut fg = foreground;
                let mut bg = background;
                let mut text_start = 0;
                let mut fill_start = 0;
                let pos = |col: u16| rect.min + vec2(col as f32, row as f32) * cell;
                let paint_text = |start, text: &str, color| {
                    let text = text.trim_end();
                    if !text.is_empty() {
                        batch.text(pos(start), Align2::LEFT_TOP, text, font.clone(), color);
                    }
                };
                for col in 0..cols {
                    let ch = screen.cell(row + top, col + left).unwrap();
                    let mut next_fg = color(ch.fgcolor(), foreground);
                    let mut next_bg = color(ch.bgcolor(), background);
                    if ch.inverse() {
                        std::mem::swap(&mut next_fg, &mut next_bg);
                    }
                    if next_bg != bg {
                        if bg != background {
                            fills.add_colored_rect(
                                Rect::from_min_max(pos(fill_start), pos(col) + vec2(0., cell.y)),
                                bg,
                            );
                        }
                        fill_start = col;
                        bg = next_bg;
                    }
                    if next_fg != fg || ch.is_wide_continuation() {
                        paint_text(text_start, &line, fg);
                        line.clear();
                        text_start = col;
                        fg = next_fg;
                    }
                    if ch.contents().is_empty() {
                        line.push(' ');
                    } else {
                        line.push_str(ch.contents());
                    }
                }
                if bg != background {
                    fills.add_colored_rect(
                        Rect::from_min_max(pos(fill_start), pos(cols) + vec2(0., cell.y)),
                        bg,
                    );
                }
                paint_text(text_start, &line, fg);
            }
            if !fills.is_empty() {
                batch.set(underlay, fills);
            }
        }
        if focused && self.end.is_none() && !screen.hide_cursor() && screen.scrollback() == 0 {
            let (row, col) = screen.cursor_position();
            let pos = rect.min
                + vec2(
                    col.saturating_sub(left) as f32,
                    row.saturating_sub(top) as f32,
                ) * cell;
            painter.line_segment(
                [pos, pos + vec2(0., cell.y)],
                Stroke::new(2_f32, accent_color()),
            );
        }
        if focused {
            painter.rect_stroke(
                rect,
                2,
                Stroke::new(1_f32, accent_color()),
                StrokeKind::Inside,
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
                Key::Tab if modifiers.shift => "\x1b[Z",
                Key::Insert => "\x1b[2~",
                Key::F1 => "\x1bOP",
                Key::F2 => "\x1bOQ",
                Key::F3 => "\x1bOR",
                Key::F4 => "\x1bOS",
                Key::F5 => "\x1b[15~",
                Key::F6 => "\x1b[17~",
                Key::F7 => "\x1b[18~",
                Key::F8 => "\x1b[19~",
                Key::F9 => "\x1b[20~",
                Key::F10 => "\x1b[21~",
                Key::F11 => "\x1b[23~",
                Key::F12 => "\x1b[24~",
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
            if (modifiers.shift || modifiers.alt || modifiers.ctrl)
                && matches!(
                    key,
                    Key::ArrowUp
                        | Key::ArrowDown
                        | Key::ArrowLeft
                        | Key::ArrowRight
                        | Key::Home
                        | Key::End
                )
            {
                let mask =
                    1 + modifiers.shift as u8 + 2 * modifiers.alt as u8 + 4 * modifiers.ctrl as u8;
                bytes.extend([27, b'[', b'1', b';', b'0' + mask, seq.as_bytes()[2]]);
            } else if screen.application_cursor()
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
mod render_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessible_output_only_contains_the_visible_terminal_region() {
        let mut parser = vt100::Parser::new(6, 32, 100);
        parser.process("hidden\r\n01origin hidden\r\n02ready>".as_bytes());
        assert_eq!(
            visible_output(parser.screen(), 1, 2, 5, 6),
            "origin\nready>"
        );
        assert_eq!(visible_output(parser.screen(), 2, 2, 1, 200), "ready>");
    }

    #[test]
    fn small_split_keeps_prompt_in_view_if_console_cannot_resize() {
        let mut parser = vt100::Parser::new(24, 80, 1500);
        for n in 1..=5000 {
            parser.process(format!("{n}\r\n").as_bytes());
        }
        parser.process(b"ready>");
        let screen = parser.screen();
        let (top, left) = grid_origin(screen, 17, 50);
        assert_eq!((top, left), (7, 0));
        assert_eq!(screen.cell(top + 16, 0).unwrap().contents(), "r");
        assert_eq!(grid_origin(screen, 24, 80), (0, 0));
        parser.process(&[b'x'; 70]);
        assert_eq!(grid_origin(parser.screen(), 17, 50), (7, 27));
    }
    #[test]
    fn special_keys_paste_ansi_resize_and_bounded_history() {
        let mut parser = vt100::Parser::new(3, 80, 1500);
        parser.process(b"\x1b[?2004h\x1b[?1h\x1b[31mred");
        assert_eq!(
            parser.screen().cell(0, 0).unwrap().fgcolor(),
            vt100::Color::Idx(1)
        );
        let mut bytes = vec![];
        encode(
            &Event::Paste("alpha\r\nbeta".into()),
            parser.screen(),
            &mut bytes,
        );
        for (key, modifiers) in [
            (Key::ArrowUp, Modifiers::NONE),
            (Key::ArrowLeft, Modifiers::CTRL),
            (Key::F12, Modifiers::NONE),
            (Key::Tab, Modifiers::SHIFT),
        ] {
            encode(
                &Event::Key {
                    key,
                    modifiers,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                },
                parser.screen(),
                &mut bytes,
            );
        }
        assert_eq!(
            bytes,
            b"\x1b[200~alpha\rbeta\x1b[201~\x1bOA\x1b[1;5D\x1b[24~\x1b[Z"
        );
        parser.screen_mut().set_size(8, 100);
        for _ in 0..5000 {
            parser.process(b"row\r\n");
        }
        parser.screen_mut().set_scrollback(usize::MAX);
        assert_eq!(parser.screen().scrollback(), 1500);
        assert_eq!(parser.screen().size(), (8, 100));
    }
    #[test]
    fn answers_cursor_request() {
        let mut parser = vt100::Parser::new_with_callbacks(24, 80, 0, Replies::default());
        parser.process(b"abc\x1b[6n");
        assert_eq!(&parser.callbacks().0, b"\x1b[1;4R");
    }

    #[test]
    fn shell_runs_in_workspace_and_exits() {
        let folder = std::env::temp_dir().join(format!("Rafu Ω shell {}", std::process::id()));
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
