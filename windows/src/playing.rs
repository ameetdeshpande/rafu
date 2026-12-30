//! Connects only when the status menu is opened. No persistent player state,
//! audio capture, media files, or network requests.
use crate::view::{accent_color, secondary_color, success_color};
use eframe::egui::{self, Ui};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Track {
    app: String,
    title: String,
    artist: String,
    playing: bool,
    can_play: bool,
    can_previous: bool,
    can_next: bool,
    seconds: u64,
    length: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Read,
    Play,
    Pause,
    Next,
    Previous,
}

type Response = Result<Track, &'static str>;

#[cfg(not(windows))]
fn request(_: Action, _: &str) -> Response {
    Err("Windows media controls are unavailable on this platform.")
}

#[cfg(windows)]
fn request(action: Action, expected_app: &str) -> Response {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    const UNAVAILABLE: &str = "Windows media controls are unavailable.";
    const CONTROL: &str = "This player did not accept the command.";
    let manager = Manager::RequestAsync()
        .and_then(|a| a.get())
        .map_err(|_| UNAVAILABLE)?;
    let session = manager
        .GetCurrentSession()
        .map_err(|_| "No active media session.")?;
    let app = session
        .SourceAppUserModelId()
        .map_err(|_| UNAVAILABLE)?
        .to_string_lossy();
    if action != Action::Read {
        if app != expected_app {
            return Err("The active player changed. Refresh before continuing.");
        }
        let operation = match action {
            Action::Play => session.TryPlayAsync(),
            Action::Pause => session.TryPauseAsync(),
            Action::Previous => session.TrySkipPreviousAsync(),
            Action::Next => session.TrySkipNextAsync(),
            Action::Read => unreachable!(),
        };
        if !operation.and_then(|a| a.get()).map_err(|_| CONTROL)? {
            return Err(CONTROL);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let properties = session
        .TryGetMediaPropertiesAsync()
        .and_then(|a| a.get())
        .map_err(|_| UNAVAILABLE)?;
    let info = session.GetPlaybackInfo().map_err(|_| UNAVAILABLE)?;
    let playing = info.PlaybackStatus().map_err(|_| UNAVAILABLE)? == Status::Playing;
    let controls = info.Controls().map_err(|_| UNAVAILABLE)?;
    let mut track = Track {
        app,
        title: compact(&properties.Title().unwrap_or_default().to_string_lossy()),
        artist: compact(&properties.Artist().unwrap_or_default().to_string_lossy()),
        playing,
        can_play: if playing {
            controls.IsPauseEnabled()
        } else {
            controls.IsPlayEnabled()
        }
        .unwrap_or(false),
        can_previous: controls.IsPreviousEnabled().unwrap_or(false),
        can_next: controls.IsNextEnabled().unwrap_or(false),
        ..Default::default()
    };
    if let Ok(timeline) = session.GetTimelineProperties() {
        let start = timeline.StartTime().unwrap_or_default().Duration;
        let end = timeline.EndTime().unwrap_or_default().Duration;
        let position = timeline.Position().unwrap_or_default().Duration;
        track.length = to_seconds(start, end);
        track.seconds = to_seconds(start, position).min(track.length);
    }
    Ok(track)
}

#[cfg(any(windows, test))]
fn to_seconds(start: i64, end: i64) -> u64 {
    end.saturating_sub(start).max(0) as u64 / 10_000_000
}
fn compact(text: &str) -> String {
    text.chars()
        .take(140)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Default)]
pub(super) struct NowPlaying {
    state: Option<Response>,
    pending: Option<mpsc::Receiver<Response>>,
    fetched: Option<Instant>,
}

impl NowPlaying {
    fn start(&mut self, ui: &Ui, action: Action) {
        if self.pending.is_some() {
            return;
        }
        let expected = self
            .state
            .as_ref()
            .and_then(|s| s.as_ref().ok())
            .map(|t| t.app.clone())
            .unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let _ = tx.send(request(action, &expected));
            ctx.request_repaint();
        });
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let button = ui
            .small_button("Now playing")
            .on_hover_text("Windows media controls");
        egui::Popup::from_toggle_button_response(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(275.);
                ui.vertical(|ui| {
                    if let Some(rx) = &self.pending {
                        match rx.try_recv() {
                            Ok(s) => {
                                self.state = Some(s);
                                self.pending = None;
                                self.fetched = Some(Instant::now());
                            }
                            Err(mpsc::TryRecvError::Disconnected) => {
                                self.state = Some(Err("Could not check the active player."));
                                self.pending = None;
                                self.fetched = Some(Instant::now());
                            }
                            Err(mpsc::TryRecvError::Empty) => {}
                        }
                    }
                    let mut action = None;
                    ui.horizontal(|ui| {
                        ui.strong("Now playing");
                        if self.pending.is_some() {
                            ui.spinner();
                        } else if ui.small_button("Refresh").clicked() {
                            action = Some(Action::Read);
                        }
                    });
                    match &self.state {
                        Some(Ok(track)) => {
                            ui.colored_label(
                                success_color(),
                                if track.title.is_empty() {
                                    "Untitled media"
                                } else {
                                    &track.title
                                },
                            );
                            if !track.artist.is_empty() {
                                ui.label(&track.artist);
                            }
                            ui.colored_label(secondary_color(), compact(&track.app));
                            if track.length > 0 {
                                let clock = |s: u64| format!("{}:{:02}", s / 60, s % 60);
                                ui.add(
                                    egui::ProgressBar::new(
                                        track.seconds as f32 / track.length as f32,
                                    )
                                    .text(format!(
                                        "{} / {}",
                                        clock(track.seconds),
                                        clock(track.length)
                                    )),
                                );
                            }
                            ui.add_enabled_ui(self.pending.is_none(), |ui| {
                                ui.horizontal(|ui| {
                                    if ui
                                        .add_enabled(
                                            track.can_previous,
                                            egui::Button::new("Previous"),
                                        )
                                        .clicked()
                                    {
                                        action = Some(Action::Previous);
                                    }
                                    if ui
                                        .add_enabled(
                                            track.can_play,
                                            egui::Button::new(if track.playing {
                                                "Pause"
                                            } else {
                                                "Play"
                                            }),
                                        )
                                        .clicked()
                                    {
                                        action = Some(if track.playing {
                                            Action::Pause
                                        } else {
                                            Action::Play
                                        });
                                    }
                                    if ui
                                        .add_enabled(track.can_next, egui::Button::new("Next"))
                                        .clicked()
                                    {
                                        action = Some(Action::Next);
                                    }
                                });
                            });
                        }
                        Some(Err(error)) => {
                            ui.colored_label(accent_color(), *error);
                        }
                        None => {}
                    }
                    let refresh = Duration::from_secs(3);
                    if let Some(action) = action {
                        self.start(ui, action);
                    } else if self.fetched.is_none_or(|t| t.elapsed() >= refresh) {
                        self.start(ui, Action::Read);
                    }
                    ui.ctx().request_repaint_after(refresh);
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn media_metadata_is_bounded_and_no_implicit_connections() {
        assert_eq!(compact("  Title \n here  "), "Title here");
        assert_eq!(compact(&"日".repeat(400)).chars().count(), 140);
        assert_eq!(to_seconds(-10_000_000, 20_000_000), 3);
        assert_eq!(to_seconds(200, 100), 0);
        let mut panel = NowPlaying::default();
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| panel.show(ui));
        });
        assert!(panel.state.is_none() && panel.pending.is_none());
    }
}
