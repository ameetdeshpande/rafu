//! Local speech recognition via the installed Windows System.Speech engine.
//! Static script. Only the two app-owned file paths are passed via environment.
use super::{Path, Result, Turn};
#[cfg(windows)]
use super::{audio, regular};
#[cfg(any(windows, test))]
use std::io::Read;

pub(super) struct Job {
    pub dictation: bool,
    #[cfg(windows)]
    started: std::time::Instant,
    #[cfg(windows)]
    child: std::process::Child,
    #[cfg(windows)]
    reader: Option<std::thread::JoinHandle<Result<Vec<Turn>>>>,
}

#[cfg(windows)]
const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
Add-Type -AssemblyName System.Speech
$engines = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers()
if ($engines.Count -eq 0) { exit 2 }
$engine = $engines | Where-Object { $_.Culture.Name -eq [Globalization.CultureInfo]::CurrentUICulture.Name } | Select-Object -First 1
if (!$engine) { $engine = $engines[0] }
if ($env:RAFU_DICTATE -eq '1') {
    $recognizer = [System.Speech.Recognition.SpeechRecognitionEngine]::new($engine)
    try {
        $recognizer.LoadGrammar([System.Speech.Recognition.DictationGrammar]::new())
        $recognizer.SetInputToDefaultAudioDevice()
        $utterance = $recognizer.Recognize([TimeSpan]::FromSeconds(12))
        if ($null -ne $utterance -and $utterance.Text.Length -gt 0) {
            $row = @{ms=0;source=0;text=$utterance.Text}
            [Console]::WriteLine(($row | ConvertTo-Json -Compress))
        }
    } finally {
        $recognizer.Dispose()
    }
    exit 0
}
for ($i=0; $i -lt 2; $i++) {
    $file = [Environment]::GetEnvironmentVariable("RAFU_TRACK_" + $i)
    if ([string]::IsNullOrEmpty($file)) { continue }
    $recognizer = [System.Speech.Recognition.SpeechRecognitionEngine]::new($engine)
    try {
        $recognizer.LoadGrammar([System.Speech.Recognition.DictationGrammar]::new())
        $recognizer.SetInputToWaveFile($file)
        while ($true) {
            $match = $recognizer.Recognize()
            if ($null -eq $match) { break }
            if ($match.Text.Length -gt 0) {
                $row = @{ms=[int64]$match.Audio.AudioPosition.TotalMilliseconds;source=$i;text=$match.Text}
                [Console]::WriteLine(($row | ConvertTo-Json -Compress))
            }
        }
    } finally {
        $recognizer.Dispose()
    }
}
"#;

#[cfg(any(windows, test))]
fn read_turns(stream: impl Read) -> Result<Vec<Turn>> {
    const MAX: u64 = 2 * 1024 * 1024;
    let mut bytes = Vec::new();
    stream
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX {
        return Err("Transcript exceeds 2 MiB.".into());
    }
    let mut turns = Vec::new();
    for line in bytes.split(|b| *b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let turn: Turn =
            serde_json::from_slice(line).map_err(|_| "Could not read the speech engine output.")?;
        if turn.source >= 2 || turn.text.trim().is_empty() || turn.ms > 5 * 3600 * 1000 {
            return Err("Invalid speech segment.".into());
        }
        turns.push(turn);
    }
    turns.sort_by_key(|t| t.ms);
    Ok(turns)
}

impl Job {
    pub fn start(folder: Option<&Path>) -> Result<Self> {
        #[cfg(not(windows))]
        {
            let _ = folder;
            Err("Transcription requires Windows Speech Recognition.".into())
        }
        #[cfg(windows)]
        {
            use std::{
                env,
                os::windows::process::CommandExt,
                path::PathBuf,
                process::{Command, Stdio},
            };
            let root = env::var_os("SystemRoot")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .ok_or("Cannot find Windows.")?;
            let system = root.join("System32");
            let shell = system.join(r"WindowsPowerShell\v1.0\powershell.exe");
            let mut cmd = Command::new(shell);
            cmd.current_dir(&system)
                .creation_flags(0x08000000)
                .args([
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    SCRIPT,
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .env_remove("RAFU_TRACK_0")
                .env_remove("RAFU_TRACK_1");
            let dictation = folder.is_none();
            cmd.env("RAFU_DICTATE", if dictation { "1" } else { "0" });
            if let Some(folder) = folder {
                let mut have_track = false;
                for (i, name) in audio::TRACKS.iter().enumerate() {
                    let path = folder.join(name);
                    if regular(&path) && audio::length(&path).is_some_and(|n| n > 0) {
                        cmd.env(format!("RAFU_TRACK_{i}"), path);
                        have_track = true;
                    }
                }
                if !have_track {
                    return Err("Record speech before transcribing.".into());
                }
            }
            let mut child = cmd
                .spawn()
                .map_err(|e| format!("Could not start Windows Speech Recognition. {e}"))?;
            let stream = child.stdout.take().unwrap();
            let reader = Some(std::thread::spawn(move || read_turns(stream)));
            Ok(Self {
                child,
                reader,
                dictation,
                started: std::time::Instant::now(),
            })
        }
    }
    pub fn poll(&mut self) -> Option<Result<Vec<Turn>>> {
        #[cfg(not(windows))]
        {
            Some(Err("Windows Speech Recognition is unavailable.".into()))
        }
        #[cfg(windows)]
        {
            if self.dictation && self.started.elapsed().as_secs() > 30 {
                return Some(Err("Dictation timed out. Try another short phrase.".into()));
            }
            let status = match self.child.try_wait() {
                Ok(Some(status)) => status,
                Ok(None) => return None,
                Err(e) => return Some(Err(e.to_string())),
            };
            let result = self
                .reader
                .take()?
                .join()
                .unwrap_or_else(|_| Err("Speech worker interrupted.".into()));
            if result.is_err() || status.success() {
                Some(result)
            } else {
                Some(Err("Windows Speech Recognition failed. Check that a speech language pack is installed under Settings > Time & language > Speech.".into()))
            }
        }
    }
}

#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merge_speech_tracks_in_time_order_and_reject_invalid_sources() {
        let output = br#"{"ms":2000,"source":0,"text":"Hi"}
{"ms":1000,"source":1,"text":"Hello"}"#;
        let turns = read_turns(output.as_slice()).unwrap();
        assert_eq!(turns[0].text, "Hello");
        assert!(read_turns(br#"{"ms":1,"source":2,"text":"Bad"}"#.as_slice()).is_err());
    }
}
