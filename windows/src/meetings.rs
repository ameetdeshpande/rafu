//! App-level meetings outside the project. Agent requests require confirmation.
//! Recording and speech recognition are independent, explicit user actions.
mod audio;
mod questions;
mod speech;

use crate::view::AccessibleScroll;
use crate::view::{
    Accessible, accent_color, button, info_color, primary, secondary_color, success_color,
    tile_color,
};
use eframe::egui::{self, ScrollArea, TextEdit, Ui};
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const RECORD: &str = "meeting.json";
const MAX_ENTRIES: usize = 1000;
type Result<T> = std::result::Result<T, String>;

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Turn {
    ms: u64,
    source: usize,
    text: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Meeting {
    title: String,
    started: u64,
    duration: u64,
    speakers: [String; 2],
    notes: String,
    summary: String,
    actions: String,
    transcript: Vec<Turn>,
    answers: Vec<questions::Answer>,
    pinned: bool,
}

impl Default for Meeting {
    fn default() -> Self {
        Self {
            title: String::new(),
            started: 0,
            duration: 0,
            speakers: ["Me".into(), "System audio".into()],
            notes: String::new(),
            summary: String::new(),
            actions: String::new(),
            transcript: Vec::new(),
            answers: vec![],
            pinned: false,
        }
    }
}

fn clock(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

fn date(seconds: u64) -> String {
    // SQLite already ships with Rafu. Use its OS time zone conversion.
    rusqlite::Connection::open_in_memory()
        .ok()
        .and_then(|conn| {
            conn.query_row(
                "SELECT strftime('%Y-%m-%d %H:%M',?1,'unixepoch','localtime')",
                [seconds],
                |row| row.get::<_, String>(0),
            )
            .ok()
        })
        .unwrap_or_else(|| "Unknown date".into())
}

impl Meeting {
    fn label(&self) -> String {
        if self.title.trim().is_empty() {
            format!("Meeting · {}", date(self.started))
        } else {
            self.title.trim().into()
        }
    }
    fn markdown(&self) -> String {
        use std::fmt::Write;
        let mut out = format!(
            "# {}\n\n{} · {}\n",
            self.label(),
            date(self.started),
            clock(self.duration)
        );
        for (title, body) in [
            ("Summary", &self.summary),
            ("Actions", &self.actions),
            ("Notes", &self.notes),
        ] {
            if !body.trim().is_empty() {
                let _ = writeln!(out, "\n## {title}\n\n{}", body.trim());
            }
        }
        if !self.transcript.is_empty() {
            out.push_str("\n## Transcript\n\n");
            for turn in &self.transcript {
                let _ = writeln!(
                    out,
                    "**{} · {}**  \n{}\n",
                    clock(turn.ms / 1000),
                    self.speakers[turn.source],
                    turn.text
                );
            }
        }
        if !self.answers.is_empty() {
            out.push_str("\n## Questions\n");
            for answer in &self.answers {
                let _ = writeln!(out, "\n### {}\n\n{}\n", answer.question, answer.reply);
            }
        }
        out
    }
}

fn storage() -> Result<PathBuf> {
    let base = env::var_os(if cfg!(windows) {
        "LOCALAPPDATA"
    } else {
        "HOME"
    })
    .map(PathBuf::from)
    .filter(|path| path.is_absolute())
    .ok_or("Cannot find the local application data folder.")?;
    Ok(base.join("Rafu").join("Meetings"))
}

fn regular(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|meta| meta.is_file() && !meta.is_symlink())
}

struct Entry {
    path: PathBuf,
    title: String,
    time: String,
    started: u64,
    pinned: bool,
}

struct Editor {
    folder: PathBuf,
    data: Meeting,
    saved: Option<String>,
    modified: Option<Instant>,
    audio: [bool; 2],
    time: String,
}

impl Editor {
    fn create(base: &Path) -> Result<Self> {
        fs::create_dir_all(base).map_err(|e| e.to_string())?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let folder = base.join(format!("{}-{}", now.as_nanos(), std::process::id()));
        fs::create_dir(&folder).map_err(|e| e.to_string())?;
        let mut edit = Self {
            folder,
            data: Meeting {
                started: now.as_secs(),
                ..Default::default()
            },
            saved: None,
            modified: None,
            audio: [false, false],
            time: date(now.as_secs()),
        };
        edit.save()?;
        Ok(edit)
    }

    fn open(folder: &Path) -> Result<Self> {
        let path = folder.join(RECORD);
        if !regular(&path) {
            return Err("Meeting record unavailable.".into());
        }
        let text =
            crate::workspace::read(&path, crate::workspace::LIMIT).map_err(|e| e.to_string())?;
        let mut data: Meeting = serde_json::from_str(&text).map_err(|_| "Invalid meeting file.")?;
        if data.transcript.iter().any(|turn| turn.source >= 2) {
            return Err("Invalid speaker in transcript.".into());
        }
        let audio = audio::TRACKS.map(|file| regular(&folder.join(file)));
        // Recover the actual length even after interruption, from the last
        // successful periodic WAV header checkpoint.
        for name in audio::TRACKS {
            let path = folder.join(name);
            if regular(&path)
                && let Some(seconds) = audio::length(&path)
            {
                data.duration = data.duration.max(seconds);
            }
        }
        let time = date(data.started);
        Ok(Self {
            folder: folder.to_owned(),
            data,
            saved: Some(text),
            modified: None,
            audio,
            time,
        })
    }

    fn label(&self) -> String {
        if self.data.title.trim().is_empty() {
            format!("Meeting · {}", self.time)
        } else {
            self.data.title.trim().into()
        }
    }

    fn entry(&self) -> Entry {
        Entry {
            path: self.folder.clone(),
            title: self.label(),
            started: self.data.started,
            time: self.time.clone(),
            pinned: self.data.pinned,
        }
    }

    fn save(&mut self) -> Result<()> {
        let text = serde_json::to_string(&self.data).map_err(|e| e.to_string())?;
        crate::workspace::replace(&self.folder.join(RECORD), self.saved.as_deref(), &text)
            .map_err(|e| e.to_string())?;
        self.saved = Some(text);
        self.modified = None;
        Ok(())
    }

    fn changed(&mut self) {
        self.modified = Some(Instant::now());
    }
}

fn entries(base: &Path) -> Result<(Vec<Entry>, bool)> {
    let dirs = match fs::read_dir(base) {
        Ok(dirs) => dirs,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), false)),
        Err(e) => return Err(e.to_string()),
    };
    let mut result = Vec::new();
    let mut skipped = false;
    for dir in dirs.flatten().take(MAX_ENTRIES + 1) {
        if result.len() == MAX_ENTRIES {
            skipped = true;
            break;
        }
        if !dir.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        if let Ok(record) = Editor::open(&dir.path()) {
            result.push(record.entry());
        } else {
            skipped = true;
        }
    }
    sort(&mut result);
    Ok((result, skipped))
}

fn sort(rows: &mut [Entry]) {
    rows.sort_by_key(|item| std::cmp::Reverse((item.pinned, item.started)));
}

#[derive(Default)]
pub(super) struct Meetings {
    list: Option<Vec<Entry>>,
    selected: Option<Editor>,
    search: String,
    transcript_filter: String,
    message: String,
    confirm_record: bool,
    include_system: bool,
    system_only: bool,
    devices: audio::DevicePicker,
    confirm_delete: bool,
    confirm_erase_audio: bool,
    capture: Option<audio::Capture>,
    recognition: Option<speech::Job>,
    save_failed: bool,
    add_source: usize,
    add_text: String,
    page: usize,
    questions: questions::Panel,
}

impl Drop for Meetings {
    fn drop(&mut self) {
        self.stop();
        if let Some(edit) = &mut self.selected
            && edit.modified.is_some()
        {
            let _ = edit.save();
        }
    }
}

impl Meetings {
    pub fn close_warning(&self) -> Option<&'static str> {
        if self.capture.is_some() {
            Some("Closing this window stops the meeting recording and saves the captured audio.")
        } else if self.recognition.is_some() {
            Some("Closing this window cancels the local transcription.")
        } else if self.questions.running() {
            Some(
                "Closing this window stops the meeting agent. Text already sent cannot be recalled.",
            )
        } else if self.save_failed {
            Some(
                "Meeting changes could not be saved. Copy Markdown before closing to avoid losing your edits.",
            )
        } else {
            None
        }
    }

    fn refresh(&mut self) {
        match storage().and_then(|base| entries(&base)) {
            Ok((rows, skipped)) => {
                self.list = Some(rows);
                self.message = if skipped {
                    "Some meetings were unreadable or beyond the list limit.".into()
                } else {
                    String::new()
                };
            }
            Err(error) => {
                self.message = error;
                self.list = Some(vec![]);
            }
        }
    }

    fn update_row(&mut self) {
        if let Some(edit) = &self.selected
            && let Some(rows) = &mut self.list
        {
            rows.retain(|e| e.path != edit.folder);
            rows.push(edit.entry());
            sort(rows);
        }
    }

    fn save(&mut self) -> bool {
        if let Some(edit) = &mut self.selected
            && edit.modified.is_some()
        {
            if let Err(e) = edit.save() {
                self.message =
                    format!("Could not save this meeting. {e} Copy Markdown to keep a backup.");
                self.save_failed = true;
                return false;
            }
            self.save_failed = false;
            self.update_row();
        }
        true
    }

    fn select(&mut self, data: Result<Editor>) {
        match data {
            Ok(record) => {
                self.selected = Some(record);
                self.questions = Default::default();
                self.message.clear();
                self.confirm_delete = false;
                self.confirm_erase_audio = false;
                self.confirm_record = false;
                self.devices = Default::default();
                self.include_system = false;
                self.system_only = false;
                self.page = 0;
                self.transcript_filter.clear();
                self.add_text.clear();
                self.update_row();
            }
            Err(e) => self.message = e,
        }
    }

    fn stop(&mut self) {
        if let Some(capture) = self.capture.take() {
            let result = capture.stop();
            if let Some(item) = &mut self.selected {
                item.audio = audio::TRACKS.map(|name| regular(&item.folder.join(name)));
                item.data.duration = audio::TRACKS
                    .iter()
                    .zip(item.audio)
                    .filter_map(|(name, exists)| {
                        if exists {
                            audio::length(&item.folder.join(name))
                        } else {
                            None
                        }
                    })
                    .max()
                    .unwrap_or_default();
                item.changed();
            }
            self.message = match result {
                Ok(()) => "Recording saved locally.".into(),
                Err(e) => format!("Recording interrupted. {e}"),
            };
            self.save();
        }
    }

    fn tick(&mut self, ui: &mut Ui) {
        self.questions.tick(ui);
        if let Some(capture) = &self.capture {
            if capture.finished() {
                self.stop();
            }
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        if let Some(job) = &mut self.recognition {
            let dictation = job.dictation;
            if let Some(result) = job.poll() {
                self.recognition = None;
                match result {
                    Ok(turns) if dictation && !turns.is_empty() => {
                        if let Some(edit) = &mut self.selected {
                            if !edit.data.notes.is_empty() {
                                edit.data.notes.push('\n');
                            }
                            edit.data.notes.push_str(&turns[0].text);
                            edit.changed();
                            self.message = "Added dictation to your notes.".into();
                        }
                    }
                    Ok(turns) if !turns.is_empty() => {
                        if let Some(edit) = &mut self.selected {
                            edit.data.transcript = turns;
                            edit.changed();
                            self.page = 1;
                            self.message =
                                "Transcribed locally. Check the text for recognition errors."
                                    .into();
                        }
                    }
                    Ok(_) => {
                        self.message = "No speech recognized. Existing text has been kept.".into()
                    }
                    Err(e) => self.message = e,
                }
            }
            ui.ctx().request_repaint_after(Duration::from_millis(350));
        }
        if !self.save_failed
            && let Some(last) = self.selected.as_ref().and_then(|e| e.modified)
        {
            if last.elapsed() >= Duration::from_millis(650) {
                self.save();
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(650));
            }
        }
    }

    pub fn status(&mut self, ui: &mut Ui) {
        self.tick(ui);
        if let Some(recording) = &self.capture {
            ui.colored_label(
                accent_color(),
                format!(
                    "{}  {}",
                    if recording.paused() {
                        "Paused"
                    } else {
                        "Recording"
                    },
                    clock(recording.seconds())
                ),
            );
            if ui.small_button("Stop recording").clicked() {
                self.stop();
            }
        } else if self.recognition.as_ref().is_some_and(|job| job.dictation) {
            ui.colored_label(accent_color(), "Listening for dictation");
            if ui.small_button("Stop listening").clicked() {
                self.recognition = None;
                self.message = "Dictation cancelled.".into();
            }
        } else if self.recognition.is_some() {
            ui.colored_label(secondary_color(), "Transcribing on device");
        } else if self.questions.running() {
            ui.colored_label(secondary_color(), "Waiting for meeting agent");
        }
    }

    pub fn show(&mut self, ui: &mut Ui, workspace: Option<&Path>) {
        self.tick(ui);
        if self.list.is_none() {
            self.refresh();
        }
        ui.horizontal_wrapped(|ui| {
            ui.heading("Meetings");
            if self.selected.is_some() {
                ui.add_enabled_ui(
                    self.capture.is_none()
                        && self.recognition.is_none()
                        && !self.questions.running(),
                    |ui| {
                        if button(ui, "All meetings", false).clicked() && self.save() {
                            self.selected = None;
                        }
                    },
                );
            } else {
                if primary(ui, "+ New meeting").clicked() {
                    self.select(storage().and_then(|base| Editor::create(&base)));
                }
                if ui.button("Refresh").clicked() {
                    self.refresh();
                }
            }
            if self.selected.is_some() {
                if self.selected.as_ref().is_some_and(|e| e.modified.is_some()) {
                    if ui.button("Save").clicked() && self.save() {
                        self.message = "Saved locally.".into();
                    }
                } else {
                    ui.colored_label(success_color(), "Saved locally");
                }
            }
        });
        ui.separator();
        if !self.message.is_empty() {
            ui.colored_label(accent_color(), &self.message);
        }
        ScrollArea::vertical()
            .id_salt(("meetings", self.selected.is_some(), self.page))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.selected.is_none() {
                    self.library(ui);
                } else {
                    self.detail(ui, workspace);
                }
            })
            .name_scrollbars(ui, "Meetings");
    }

    fn library(&mut self, ui: &mut Ui) {
        ui.label("Private notes, audio and transcripts live in your local application data.");
        ui.add_space(8.);
        ui.add(
            TextEdit::singleline(&mut self.search)
                .hint_text("Search titles and dates")
                .desired_width(320.),
        )
        .named("Search meeting titles and dates");
        let query = self.search.trim().to_lowercase();
        let mut open = None;
        let mut matches = 0;
        for row in self.list.iter().flatten() {
            if !query.is_empty()
                && !row.title.to_lowercase().contains(&query)
                && !row.time.contains(&query)
            {
                continue;
            }
            matches += 1;
            ui.add_space(5.);
            ui.push_id(&row.path, |ui| {
                egui::Frame::new()
                    .fill(tile_color())
                    .corner_radius(7)
                    .inner_margin(9)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            if row.pinned {
                                ui.colored_label(accent_color(), "Pinned");
                            }
                            if ui.button(&row.title).clicked() {
                                open = Some(row.path.clone());
                            }
                            ui.colored_label(secondary_color(), &row.time);
                        });
                    });
            });
        }
        if matches == 0 {
            ui.label(if query.is_empty() {
                "Create a meeting for notes or to record with permission."
            } else {
                "No matching meetings."
            });
        }
        if let Some(path) = open {
            self.select(Editor::open(&path));
        }
    }

    fn detail(&mut self, ui: &mut Ui, workspace: Option<&Path>) {
        let edit = self.selected.as_mut().unwrap();
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .add(
                    TextEdit::singleline(&mut edit.data.title)
                        .desired_width(320.)
                        .char_limit(160)
                        .hint_text("Untitled meeting"),
                )
                .named("Meeting title")
                .changed();
            changed |= crate::view::checkbox(ui, &mut edit.data.pinned, "Pin").changed();
            ui.colored_label(secondary_color(), &edit.time);
            if edit.data.duration > 0 {
                ui.label(clock(edit.data.duration));
            }
        });
        if changed {
            edit.changed();
        }
        ui.add_space(6.);
        if let Some(recording) = &self.capture {
            let mut stop = false;
            ui.horizontal_wrapped(|ui| {
                let paused = recording.paused();
                ui.colored_label(
                    accent_color(),
                    format!(
                        "{}  {}",
                        if paused { "Paused" } else { "Recording" },
                        clock(recording.seconds())
                    ),
                );
                if ui.button(if paused { "Resume" } else { "Pause" }).clicked() {
                    recording.toggle();
                }
                stop = primary(ui, "Stop and save").clicked();
                for (i, name) in ["Microphone", "System audio"].iter().enumerate() {
                    if (i == 0 && !self.system_only) || (i == 1 && self.include_system) {
                        ui.add(
                            egui::ProgressBar::new(recording.level(i).sqrt())
                                .desired_width(120.)
                                .fill(success_color())
                                .text(*name),
                        );
                    }
                }
            });
            if stop {
                self.stop();
            }
        } else if self.recognition.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(
                    if self.recognition.as_ref().is_some_and(|job| job.dictation) {
                        "Listening for one phrase…"
                    } else {
                        "Transcribing locally with Windows Speech Recognition"
                    },
                );
                if ui.button("Cancel").clicked() {
                    self.recognition = None;
                    self.message = "Transcription cancelled.".into();
                }
            });
        } else if edit.audio.contains(&true) {
            ui.horizontal_wrapped(|ui| {
                let can_transcribe = edit.data.transcript.is_empty();
                if ui
                    .add_enabled(can_transcribe, egui::Button::new("Transcribe locally"))
                    .on_disabled_hover_text("A transcript already exists.")
                    .clicked()
                {
                    match speech::Job::start(Some(&edit.folder)) {
                        Err(error) => self.message = error,
                        Ok(job) => {
                            self.recognition = Some(job);
                            self.message.clear();
                        }
                    }
                }
                if ui.button("Remove audio").clicked() {
                    self.confirm_erase_audio = true;
                }
            });
            ui.small("Uses the installed Windows speech language. Audio stays on this device.");
            if self.confirm_erase_audio {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        accent_color(),
                        "Permanently remove the audio tracks and keep the text?",
                    );
                    if ui.button("Delete audio").clicked() {
                        match erase_tracks(edit) {
                            Err(e) => self.message = e,
                            Ok(()) => self.message = "Audio removed.".into(),
                        }
                        self.confirm_erase_audio = false;
                    }
                    if ui.button("Keep audio").clicked() {
                        self.confirm_erase_audio = false;
                    }
                });
            }
        } else if self.confirm_record {
            egui::Frame::new().fill(tile_color()).corner_radius(7).inner_margin(12).show(ui,|ui|{
                ui.label("Record only with everyone's permission. Audio is saved locally for up to four hours per recording.");
                ui.horizontal_wrapped(|ui|{
                    crate::view::checkbox(ui,&mut self.include_system,"Include all system audio");
                    if self.include_system{crate::view::checkbox(ui,&mut self.system_only,"Mute microphone");}
                    else{self.system_only=false;}
                });
                if self.include_system {ui.colored_label(accent_color(),"This includes playback from other apps and notifications.");}
                let enabled = [!self.system_only, self.include_system];
                #[cfg(windows)]
                self.devices.show(ui, enabled);
                ui.horizontal_wrapped(|ui|{
                    if primary(ui,"Confirm and record").clicked(){
                        match audio::Capture::start(&edit.folder, enabled, &self.devices){
                            Ok(capture)=>{self.capture=Some(capture);self.message.clear();self.confirm_record=false;self.confirm_delete=false;}
                            Err(e)=>self.message=e,
                        }
                    }
                    if ui.button("Cancel").clicked(){self.confirm_record=false;}
                });
            });
        } else if edit.data.duration == 0
            && edit.data.transcript.is_empty()
            && primary(ui, "Record…").clicked()
        {
            self.questions.cancel_review();
            self.confirm_record = true;
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for (idx, label) in ["Notes", "Transcript", "Summary", "Ask"].iter().enumerate() {
                if button(ui, label, self.page == idx).clicked() {
                    if idx != self.page {
                        self.questions.cancel_review();
                    }
                    self.page = idx;
                }
            }
            if ui.button("Copy Markdown").clicked() {
                ui.ctx()
                    .copy_text(self.selected.as_ref().unwrap().data.markdown());
                self.message = "Meeting copied.".into();
            }
            #[cfg(windows)]
            if ui.button("Export Markdown").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Markdown", &["md"])
                    .set_file_name("Meeting.md")
                    .save_file()
            {
                self.message = match crate::workspace::replace(
                    &path,
                    None,
                    &self.selected.as_ref().unwrap().data.markdown(),
                ) {
                    Ok(()) => "Markdown exported.".into(),
                    Err(e) => format!("Choose a new file for export. {e}"),
                };
            }
        });
        ui.add_space(7.);
        let edit = self.selected.as_mut().unwrap();
        let mut changed = false;
        match self.page {
            3 => {
                self.questions.show(
                    ui,
                    edit,
                    self.capture.is_none() && self.recognition.is_none() && !self.confirm_record,
                    workspace,
                );
            }
            0 => {
                if self.capture.is_none() && self.recognition.is_none() && !self.confirm_record {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Dictate one phrase").clicked() {
                            match speech::Job::start(None) {
                                Ok(job) => {
                                    self.recognition = Some(job);
                                    self.message.clear();
                                }
                                Err(e) => self.message = e,
                            }
                        }
                        ui.small("Uses the default microphone locally. Only the text is saved.");
                    });
                }
                if let Some(recording) = &self.capture
                    && ui.button("Insert timestamp").clicked()
                {
                    edit.data
                        .notes
                        .push_str(&format!("\n[{}] ", clock(recording.seconds())));
                    changed = true;
                }
                changed |= ui
                    .add(
                        TextEdit::multiline(&mut edit.data.notes)
                            .desired_width(f32::INFINITY)
                            .desired_rows(14)
                            .hint_text("Take notes…"),
                    )
                    .named("Meeting notes")
                    .changed();
            }
            1 => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Speaker labels");
                    for (index, speaker) in edit.data.speakers.iter_mut().enumerate() {
                        changed |= ui
                            .add(
                                TextEdit::singleline(speaker)
                                    .char_limit(60)
                                    .desired_width(135.),
                            )
                            .named(&format!("Speaker {} name", index + 1))
                            .changed();
                    }
                });
                ui.add(
                    TextEdit::singleline(&mut self.transcript_filter)
                        .hint_text("Find in transcript"),
                )
                .named("Find in transcript");
                let query = self.transcript_filter.trim().to_lowercase();
                let mut remove = None;
                ui.add_enabled_ui(self.recognition.is_none(), |ui| {
                    for (i, turn) in edit.data.transcript.iter_mut().enumerate() {
                        if !query.is_empty()
                            && !turn.text.to_lowercase().contains(&query)
                            && !edit.data.speakers[turn.source]
                                .to_lowercase()
                                .contains(&query)
                        {
                            continue;
                        }
                        ui.push_id(i, |ui| {
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(info_color(), clock(turn.ms / 1000));
                                for (j, name) in edit.data.speakers.iter().enumerate() {
                                    changed |=
                                        ui.selectable_value(&mut turn.source, j, name).changed();
                                }
                                if ui.small_button("Copy").clicked() {
                                    ui.ctx().copy_text(turn.text.clone());
                                }
                                if ui.small_button("Remove").clicked() {
                                    remove = Some(i);
                                }
                            });
                            changed |= ui
                                .add(
                                    TextEdit::multiline(&mut turn.text)
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(1),
                                )
                                .named(&format!("Transcript line {}", i + 1))
                                .changed();
                        });
                    }
                    if let Some(i) = remove {
                        edit.data.transcript.remove(i);
                        changed = true;
                    }
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Add a line");
                        for (i, label) in edit.data.speakers.iter().enumerate() {
                            ui.selectable_value(&mut self.add_source, i, label);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.add_text)
                                .desired_width(320.)
                                .hint_text("Speech text"),
                        )
                        .named("New transcript line");
                        if ui.button("Add").clicked() && !self.add_text.trim().is_empty() {
                            let ms = self.capture.as_ref().map_or_else(
                                || edit.data.transcript.last().map_or(0, |t| t.ms),
                                |r| r.seconds() * 1000,
                            );
                            edit.data.transcript.push(Turn {
                                ms,
                                source: self.add_source,
                                text: std::mem::take(&mut self.add_text),
                            });
                            changed = true;
                        }
                    });
                });
            }
            _ => {
                ui.label("Summary");
                changed |= ui
                    .add(
                        TextEdit::multiline(&mut edit.data.summary)
                            .desired_width(f32::INFINITY)
                            .desired_rows(6)
                            .hint_text("Key points and decisions"),
                    )
                    .named("Meeting summary")
                    .changed();
                ui.label("Action items");
                changed |= ui
                    .add(
                        TextEdit::multiline(&mut edit.data.actions)
                            .desired_width(f32::INFINITY)
                            .desired_rows(6)
                            .hint_text("Owners and next steps"),
                    )
                    .named("Action items")
                    .changed();
            }
        }
        if changed {
            edit.changed();
        }
        ui.add_space(8.);
        if self.capture.is_none() && self.recognition.is_none() && !self.questions.running() {
            let mut delete = false;
            ui.horizontal_wrapped(|ui| {
                if self.confirm_delete {
                    ui.colored_label(
                        accent_color(),
                        "Permanently remove this meeting, text and audio?",
                    );
                    delete = ui.button("Delete permanently").clicked();
                    if ui.button("Cancel").clicked() {
                        self.confirm_delete = false;
                    }
                } else if ui.small_button("Delete meeting…").clicked() {
                    self.confirm_delete = true;
                }
            });
            if delete {
                match erase(edit) {
                    Ok(()) => {
                        self.selected = None;
                        self.refresh();
                    }
                    Err(e) => self.message = e,
                }
            }
        }
    }
}

fn erase_tracks(edit: &mut Editor) -> Result<()> {
    for (i, name) in audio::TRACKS.iter().enumerate() {
        let path = edit.folder.join(name);
        if regular(&path) {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
        edit.audio[i] = false;
    }
    Ok(())
}

fn erase(edit: &mut Editor) -> Result<()> {
    let path = edit.folder.join(RECORD);
    if !regular(&path) || crate::workspace::read(&path, crate::workspace::LIMIT).ok() != edit.saved
    {
        return Err("Meeting changed on disk. Reopen it before deleting.".into());
    }
    erase_tracks(edit)?;
    fs::remove_file(&path).map_err(|e| e.to_string())?;
    // Leave any other files intact.
    let _ = fs::remove_dir(&edit.folder);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meeting_search_has_a_name_even_after_typing() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut meetings = Meetings::default();
        meetings.search = "team".into();
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| meetings.library(ui));
        });
        let tree = output.platform_output.accesskit_update.unwrap();
        assert!(tree.nodes.iter().any(|(_, node)| node.label()
            == Some("Search meeting titles and dates")
            && node.role() == egui::accesskit::Role::TextInput));
    }

    #[test]
    fn notes_transcript_export_and_delete_are_local_and_preserve_unrelated_files() {
        let dir = env::temp_dir().join(format!(
            "rafu-meeting-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut edit = Editor::create(&dir).unwrap();
        edit.data.title = "Review".into();
        edit.data.notes = "Notes".into();
        edit.data.summary = "Next steps".into();
        edit.data.speakers[1] = "Team".into();
        edit.data.transcript.push(Turn {
            source: 1,
            ms: 3500,
            text: "Hello".into(),
        });
        edit.save().unwrap();
        let mut record = Editor::open(&edit.folder).unwrap();
        assert_eq!(entries(&dir).unwrap().0[0].title, "Review");
        assert!(record.data.markdown().contains("00:00:03 · Team"));
        assert!(record.data.markdown().contains("## Summary\n\nNext steps"));
        let unrelated = record.folder.join("unrelated");
        fs::write(&unrelated, "keep").unwrap();
        erase(&mut record).unwrap();
        assert_eq!(fs::read_to_string(&unrelated).unwrap(), "keep");
        fs::remove_file(unrelated).unwrap();
        fs::remove_dir(record.folder).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn render_without_automatically_accessing_devices() {
        let mut app = Meetings::default();
        app.list = Some(vec![]);
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.show(ui, None);
                app.status(ui);
            });
        });
        assert!(app.capture.is_none() && app.recognition.is_none());
    }
}
