//! WASAPI microphone and optional loopback on a selected output. Callbacks
//! enqueue short packets. File I/O and resampling happen on a worker thread.
use super::{Path, Result};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
    },
    thread::JoinHandle,
};

pub(super) const TRACKS: [&str; 2] = ["microphone.wav", "system.wav"];
#[cfg(any(windows, test))]
const RATE: u32 = 16_000;

pub(super) fn length(path: &Path) -> Option<u64> {
    let reader = hound::WavReader::open(path).ok()?;
    let rate = reader.spec().sample_rate as u64;
    (reader.duration() as u64).div_ceil(rate.max(1)).into()
}

#[derive(Default)]
pub(super) struct DevicePicker {
    selected: [Option<String>; 2],
    #[cfg(windows)]
    names: [Vec<String>; 2],
    #[cfg(windows)]
    discovery: Option<JoinHandle<Result<[Vec<String>; 2]>>>,
    #[cfg(windows)]
    error: String,
}

// CPAL 0.15 exposes friendly names. Never substitute a different device
// when a selected name disappears or denotes multiple endpoints.
#[cfg(any(windows, test))]
fn named_device<T>(devices: impl IntoIterator<Item = (String, T)>, selected: &str) -> Result<T> {
    let mut matches = devices.into_iter().filter(|(name, _)| name == selected);
    let device = matches
        .next()
        .ok_or("The selected audio device is unavailable. Refresh the list.")?
        .1;
    if matches.next().is_some() {
        return Err(
            "Several devices have this name. Rename one in Windows or choose the Windows default."
                .into(),
        );
    }
    Ok(device)
}

impl DevicePicker {
    #[cfg(windows)]
    pub fn show(&mut self, ui: &mut eframe::egui::Ui, enabled: [bool; 2]) {
        if self
            .discovery
            .as_ref()
            .is_some_and(|task| task.is_finished())
        {
            let result = self
                .discovery
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Audio device lookup stopped.".into()));
            match result {
                Ok(names) => self.names = names,
                Err(e) => self.error = e,
            }
        }
        ui.horizontal_wrapped(|ui| {
            if self.discovery.is_some() {
                ui.spinner();
                ui.label("Checking audio devices");
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            } else if ui.button("Refresh audio devices").clicked() {
                self.error.clear();
                self.discovery = Some(std::thread::spawn(windows::list_devices));
                ui.ctx().request_repaint();
            }
            if !self.error.is_empty() {
                ui.label(&self.error);
            }
        });
        use crate::view::Accessible;
        for (channel, label) in ["Microphone", "System playback"].into_iter().enumerate() {
            if !enabled[channel] {
                continue;
            }
            let selected = &mut self.selected[channel];
            let default = "Windows default";
            eframe::egui::ComboBox::new(("audio-device", channel), label)
                .selected_text(selected.as_deref().unwrap_or(default))
                .show_ui(ui, |ui| {
                    ui.selectable_value(selected, None, default);
                    for name in &self.names[channel] {
                        ui.selectable_value(selected, Some(name.clone()), name);
                    }
                })
                .response
                .named(label);
        }
    }
}

#[derive(Default)]
struct State {
    paused: AtomicBool,
    stop: AtomicBool,
    clock: AtomicU64,
    levels: [AtomicU32; 2],
}
pub(super) struct Capture {
    state: Arc<State>,
    job: Option<JoinHandle<Result<()>>>,
}
impl Capture {
    pub fn start(folder: &Path, enabled: [bool; 2], picker: &DevicePicker) -> Result<Self> {
        let selected = picker.selected.clone();
        #[cfg(windows)]
        {
            if !enabled.contains(&true) {
                return Err("Choose an audio source.".into());
            }
            let state = Arc::new(State::default());
            let control = state.clone();
            let dir = folder.to_owned();
            let job = std::thread::Builder::new()
                .name("meeting capture".into())
                .spawn(move || windows::record(&dir, enabled, selected, control))
                .map_err(|e| e.to_string())?;
            Ok(Self {
                state,
                job: Some(job),
            })
        }
        #[cfg(not(windows))]
        {
            let _ = (folder, enabled, selected);
            Err("Recording requires Windows.".into())
        }
    }
    pub fn paused(&self) -> bool {
        self.state.paused.load(Relaxed)
    }
    pub fn toggle(&self) {
        self.state.paused.fetch_xor(true, Relaxed);
    }
    pub fn level(&self, i: usize) -> f32 {
        if self.paused() {
            0.
        } else {
            self.state.levels[i].swap(0, Relaxed) as f32 / 32768.
        }
    }
    pub fn seconds(&self) -> u64 {
        self.state.clock.load(Relaxed) / 1000
    }
    pub fn finished(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.is_finished())
    }
    pub fn stop(mut self) -> Result<()> {
        self.state.stop.store(true, Relaxed);
        self.job
            .take()
            .unwrap()
            .join()
            .map_err(|_| "The audio worker stopped.")?
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.state.stop.store(true, Relaxed);
        if let Some(job) = self.job.take() {
            let _ = job.join();
        }
    }
}

#[cfg(any(windows, test))]
struct Track {
    out: hound::WavWriter<std::io::BufWriter<std::fs::File>>,
    phase: u32,
    sum: f32,
    count: u32,
}

#[cfg(any(windows, test))]
impl Track {
    fn new(path: &Path) -> Result<Self> {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let file = std::fs::File::create_new(path).map_err(|e| e.to_string())?;
        let out = hound::WavWriter::new(std::io::BufWriter::new(file), spec)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            out,
            phase: 0,
            sum: 0.,
            count: 0,
        })
    }
    fn append(&mut self, samples: &[f32], rate: u32, end_ms: u64) -> hound::Result<()> {
        // Loopback input goes quiet when Windows has no active render stream.
        // Reinsert the gap to keep both sets of timestamps aligned.
        let target = (end_ms * RATE as u64 / 1000)
            .saturating_sub(samples.len() as u64 * RATE as u64 / rate as u64);
        let gap = target.saturating_sub(self.out.duration() as u64);
        if gap > RATE as u64 / 10 {
            for _ in 0..gap {
                self.out.write_sample(0i16)?;
            }
        }
        for &sample in samples {
            self.phase += RATE;
            self.count += 1;
            self.sum += sample;
            if self.phase >= rate {
                let value = (self.sum / self.count as f32).clamp(-1., 1.);
                while self.phase >= rate {
                    self.out.write_sample((value * i16::MAX as f32) as i16)?;
                    self.phase -= rate;
                }
                self.sum = 0.;
                self.count = 0;
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
    use std::time::{Duration, Instant};

    struct Packet {
        channel: usize,
        rate: u32,
        end_ms: u64,
        samples: Vec<f32>,
    }

    fn stream(
        device: &cpal::Device,
        config: cpal::SupportedStreamConfig,
        channel: usize,
        state: Arc<State>,
        send: SyncSender<Packet>,
        error: Arc<AtomicBool>,
    ) -> Result<cpal::Stream> {
        let channels = config.channels() as usize;
        let rate = config.sample_rate().0;
        if channels == 0 || rate == 0 || rate > 1_000_000 {
            return Err("Invalid device format.".into());
        }
        let sample_format = config.sample_format();
        if !matches!(
            sample_format,
            cpal::SampleFormat::F32
                | cpal::SampleFormat::I16
                | cpal::SampleFormat::I32
                | cpal::SampleFormat::U16
        ) {
            return Err("Use a 16-bit or 32-bit audio device.".into());
        }
        let failed = error.clone();
        device
            .build_input_stream_raw(
                &config.into(),
                sample_format,
                move |data, _| {
                    if state.paused.load(Relaxed) || state.stop.load(Relaxed) {
                        return;
                    }
                    let end_ms = state.clock.load(Relaxed);
                    let mut samples = Vec::with_capacity(data.len() / channels);
                    macro_rules! mix {
                        ($t:ty,$convert:expr) => {
                            if let Some(slice) = data.as_slice::<$t>() {
                                for frame in slice.chunks_exact(channels) {
                                    samples.push(
                                        frame.iter().copied().map($convert).sum::<f32>()
                                            / channels as f32,
                                    );
                                }
                            }
                        };
                    }
                    match sample_format {
                        cpal::SampleFormat::F32 => mix!(f32, |v| v),
                        cpal::SampleFormat::I16 => mix!(i16, |v| v as f32 / 32768.),
                        cpal::SampleFormat::I32 => mix!(i32, |v| v as f32 / 2147483648.),
                        cpal::SampleFormat::U16 => mix!(u16, |v| v as f32 / 32768. - 1.),
                        _ => return,
                    }
                    let peak = samples.iter().fold(0f32, |a, x| a.max(x.abs()));
                    state.levels[channel].fetch_max((peak.min(1.) * 32768.) as u32, Relaxed);
                    if send
                        .try_send(Packet {
                            channel,
                            rate,
                            end_ms,
                            samples,
                        })
                        .is_err()
                    {
                        failed.store(true, Relaxed);
                    }
                },
                move |_| error.store(true, Relaxed),
                None,
            )
            .map_err(|e| format!("Cannot open audio device. Check Windows privacy settings. {e}"))
    }

    fn devices(host: &cpal::Host, channel: usize) -> Result<Vec<(String, cpal::Device)>> {
        let raw: Vec<_> = if channel == 0 {
            host.input_devices()
                .map_err(|_| "Cannot list microphones.")?
                .collect()
        } else {
            host.output_devices()
                .map_err(|_| "Cannot list playback devices.")?
                .collect()
        };
        Ok(raw
            .into_iter()
            .filter_map(|device| {
                let name = device.name().ok()?;
                (!name.trim().is_empty() && !name.chars().any(char::is_control))
                    .then_some((name, device))
            })
            .collect())
    }

    pub(super) fn list_devices() -> Result<[Vec<String>; 2]> {
        let host = cpal::default_host();
        let mut names: [Vec<String>; 2] = Default::default();
        for (i, channel) in names.iter_mut().enumerate() {
            channel.extend(devices(&host, i)?.into_iter().map(|(name, _)| name));
            channel.sort();
            channel.dedup();
        }
        Ok(names)
    }

    pub(super) fn record(
        folder: &Path,
        enabled: [bool; 2],
        selected: [Option<String>; 2],
        state: Arc<State>,
    ) -> Result<()> {
        let host = cpal::default_host();
        let (send, rx) = sync_channel(256);
        let failed = Arc::new(AtomicBool::new(false));
        let mut streams = Vec::new();
        let mut tracks: [Option<Track>; 2] = [None, None];
        for (i, on) in enabled.iter().enumerate() {
            if !on {
                continue;
            }
            let device = if let Some(name) = &selected[i] {
                named_device(devices(&host, i)?, name)?
            } else if i == 0 {
                host.default_input_device()
                    .ok_or("No default microphone.")?
            } else {
                host.default_output_device()
                    .ok_or("No default playback device.")?
            };
            let config = if i == 0 {
                device.default_input_config()
            } else {
                device.default_output_config()
            }
            .map_err(|e| e.to_string())?;
            streams.push(stream(
                &device,
                config,
                i,
                state.clone(),
                send.clone(),
                failed.clone(),
            )?);
        }
        for (i, on) in enabled.iter().enumerate() {
            if *on {
                tracks[i] = Some(Track::new(&folder.join(TRACKS[i]))?);
            }
        }
        drop(send);
        for s in &streams {
            s.play().map_err(|e| e.to_string())?;
        }
        let mut last = Instant::now();
        let mut elapsed = Duration::ZERO;
        let mut flush = Instant::now();
        let mut stopped = false;
        loop {
            if !state.paused.load(Relaxed) && !stopped {
                elapsed += last.elapsed();
            }
            last = Instant::now();
            state.clock.store(elapsed.as_millis() as u64, Relaxed);
            if !stopped
                && (state.stop.load(Relaxed)
                    || failed.load(Relaxed)
                    || elapsed.as_secs() >= 4 * 3600)
            {
                stopped = true;
                streams.clear();
            }
            match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(packet) => {
                    if let Some(track) = tracks[packet.channel].as_mut() {
                        track
                            .append(&packet.samples, packet.rate, packet.end_ms)
                            .map_err(|e| e.to_string())?;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) if stopped => break,
                _ => {}
            }
            if flush.elapsed() >= Duration::from_secs(2) {
                for t in tracks.iter_mut().flatten() {
                    t.out.flush().map_err(|e| e.to_string())?;
                }
                flush = Instant::now();
            }
        }
        for track in tracks.into_iter().flatten() {
            track.out.finalize().map_err(|e| e.to_string())?;
        }
        if failed.load(Relaxed) {
            Err("The device disconnected or audio could not be written fast enough.".into())
        } else if !stopped {
            Err("The audio stream ended unexpectedly.".into())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_device_choice_and_pause_are_explicit() {
        assert!(DevicePicker::default().selected.iter().all(Option::is_none));
        let list = [
            ("A".to_string(), 1),
            ("B".to_string(), 2),
            ("B".to_string(), 3),
        ];
        assert_eq!(named_device(list.clone(), "A").unwrap(), 1);
        assert!(named_device(list.clone(), "B").is_err());
        assert!(named_device(list, "C").is_err());
        let capture = Capture {
            state: Arc::default(),
            job: None,
        };
        capture.state.levels[0].store(16384, Relaxed);
        capture.toggle();
        assert!(capture.paused());
        assert_eq!(capture.level(0), 0.);
        capture.toggle();
        assert!(!capture.paused());
        assert_eq!(capture.level(0), 0.5);
        assert_eq!(capture.level(1), 0.);
    }

    #[test]
    fn downsampled_audio_tracks_preserve_gaps_and_cannot_overwrite() {
        let p = std::env::temp_dir().join(format!("rafu-track-{}.wav", std::process::id()));
        let mut track = Track::new(&p).unwrap();
        track.append(&vec![0.5; 48000], 48000, 1000).unwrap();
        assert_eq!(track.out.duration(), 16000);
        track.append(&vec![0.; 44100], 44100, 3000).unwrap();
        track.out.finalize().unwrap();
        assert_eq!(length(&p), Some(3));
        assert!(Track::new(&p).is_err());
        std::fs::remove_file(p).unwrap();
    }
}
