//! Opt-in stdio language server. We only send the current text document.
//! No server-supplied commands, edits, dialogs or resource fetches run here.
use super::{
    Document,
    language::{Action, Target},
};
use eframe::egui::Context;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    time::{Duration, Instant},
};
use url::Url;

const MAX_FRAME: usize = 2 * 1024 * 1024;
const MAX_DOCUMENT: usize = 256 * 1024;
const DEADLINE: Duration = Duration::from_secs(20);

fn read_frame(input: &mut impl BufRead) -> io::Result<Value> {
    let mut length = None;
    let mut header = String::new();
    loop {
        let offset = header.len();
        let n = input.take(4097).read_line(&mut header)?;
        if n == 0 || header.len() > 4096 {
            return Err(io::Error::other(
                "Missing or oversized language server header",
            ));
        }
        let line = header[offset..].trim();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let n = length
        .filter(|&n| n <= MAX_FRAME)
        .ok_or_else(|| io::Error::other("Missing length or message exceeds 2 MiB"))?;
    let mut data = vec![0; n];
    input.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}

fn write_frame(output: &mut impl Write, message: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(message)?;
    write!(output, "Content-Length: {}\r\n\r\n", bytes.len())?;
    output.write_all(&bytes)?;
    output.flush()
}

pub(super) fn position(text: &str, byte: usize) -> Value {
    let before = &text[..byte];
    let line = before.bytes().filter(|&b| b == b'\n').count();
    let character = before
        .rsplit('\n')
        .next()
        .unwrap_or("")
        .encode_utf16()
        .count();
    json!({"line":line,"character":character})
}

pub(super) fn offset(text: &str, pos: &Value) -> Option<usize> {
    let line = usize::try_from(pos["line"].as_u64()?).ok()?;
    let character = usize::try_from(pos["character"].as_u64()?).ok()?;
    let start = super::address(text, line.checked_add(1)?, 1)?;
    let current = text[start..].split('\n').next()?;
    let mut units = 0;
    for (i, c) in current.char_indices() {
        if units == character {
            return Some(start + i);
        }
        if units > character {
            return None;
        }
        units += c.len_utf16();
    }
    (units == character).then_some(start + current.len())
}

pub(super) fn uri(path: &Path) -> Result<String, String> {
    Url::from_file_path(path)
        .map(|url| url.to_string())
        .map_err(|_| "Invalid workspace path.".into())
}

fn readable(path: &Path, source: &str, location: &Value) -> Option<Target> {
    let raw = location["uri"]
        .as_str()
        .or_else(|| location["targetUri"].as_str())?;
    let url = Url::parse(raw).ok()?;
    if url.scheme() != "file" || url.host().is_some() {
        return None;
    }
    let local = url.to_file_path().ok()?;
    #[cfg(windows)]
    let local = local.canonicalize().ok()?;
    let relative = local.strip_prefix(path).ok()?;
    if !relative
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return None;
    }
    let start = if location["range"].is_object() {
        &location["range"]["start"]
    } else {
        &location["targetSelectionRange"]["start"]
    };
    let line = usize::try_from(start["line"].as_u64()?)
        .ok()?
        .checked_add(1)?;
    Some(Target {
        path: relative.to_owned(),
        line,
        label: source.into(),
    })
}

pub(super) fn targets(root: &Path, result: &Value) -> Vec<Target> {
    let rows = result
        .as_array()
        .map_or(std::slice::from_ref(result), Vec::as_slice);
    rows.iter()
        .take(200)
        .filter_map(|loc| readable(root, "", loc))
        .collect()
}

pub(super) fn language(ext: &str) -> &str {
    match ext {
        "rs" => "rust",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "javascriptreact",
        "ts" => "typescript",
        "tsx" => "typescriptreact",
        "py" => "python",
        "rb" => "ruby",
        "cs" => "csharp",
        "cpp" | "cxx" | "cc" | "hpp" => "cpp",
        "h" => "c",
        "kt" => "kotlin",
        "md" => "markdown",
        "sh" => "shellscript",
        "ps1" => "powershell",
        "yml" => "yaml",
        "" => "plaintext",
        other => other,
    }
}

struct Open {
    path: PathBuf,
    uri: String,
    text: String,
    version: i32,
    last_sync: Instant,
}

pub(super) struct Client {
    process: Child,
    tx: SyncSender<Value>,
    rx: Receiver<io::Result<Value>>,
    initialized: bool,
    incremental: bool,
    language: String,
    root: PathBuf,
    opened: Option<Open>,
    pending: Option<(i64, Action, Instant)>,
    id: i64,
    pub diagnostics: Vec<Target>,
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Client {
    pub fn start(
        ctx: &Context,
        root: &Path,
        language: &str,
        executable: &str,
        arguments: &str,
    ) -> Result<Self, String> {
        let exe = Path::new(executable.trim());
        if !exe.is_absolute() || !exe.is_file() {
            return Err(
                "Enter an absolute path to an installed language server executable.".into(),
            );
        }
        #[cfg(windows)]
        if !exe
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("exe"))
        {
            return Err(
                "Choose an .exe file. Scripts must be passed to an explicit interpreter.".into(),
            );
        }
        let mut command = Command::new(exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut process = command
            .args(arguments.lines().map(str::trim).filter(|s| !s.is_empty()))
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut input = BufReader::new(process.stdout.take().unwrap());
        let mut output = process.stdin.take().unwrap();
        let (tx, send) = sync_channel(4);
        let (receive, rx) = sync_channel(4);
        let paint = ctx.clone();
        std::thread::spawn(move || {
            while let Ok(msg) = send.recv() {
                if write_frame(&mut output, &msg).is_err() {
                    break;
                }
            }
        });
        std::thread::spawn(move || {
            loop {
                let msg = read_frame(&mut input);
                let done = msg.is_err();
                if receive.send(msg).is_err() {
                    break;
                }
                paint.request_repaint();
                if done {
                    break;
                }
            }
        });
        let client = Self {
            process,
            tx,
            rx,
            initialized: false,
            incremental: false,
            language: language.into(),
            root: root.to_owned(),
            opened: None,
            pending: Some((1, Action::Settings, Instant::now())),
            id: 1,
            diagnostics: vec![],
        };
        let root_uri = uri(root)?;
        client.send(json!({"id":1,"method":"initialize","params":{
            "processId":std::process::id(),"rootUri":root_uri,
            "clientInfo":{"name":"Rafu"},
            "capabilities":{
                "general":{"positionEncodings":["utf-16"]},
                "textDocument":{"hover":{"contentFormat":["plaintext","markdown"]},"completion":{"completionItem":{"snippetSupport":false}}}
            }
        }}))?;
        Ok(client)
    }

    fn send(&self, mut msg: Value) -> Result<(), String> {
        msg["jsonrpc"] = json!("2.0");
        self.tx
            .try_send(msg)
            .map_err(|_| "Language server stopped accepting messages.".into())
    }

    pub fn status(&self) -> String {
        if !self.initialized {
            return "Initializing…".into();
        }
        if self.pending.is_some() {
            return "Waiting for response…".into();
        }
        if self.opened.is_none() {
            return format!("Ready for {} files up to 256 KiB", self.language);
        }
        format!("Connected • {}", self.language)
    }

    pub fn close(&mut self, path: &Path) {
        if self.opened.as_ref().is_some_and(|d| d.path == path) {
            let _ = self.close_active();
        }
    }

    fn close_active(&mut self) -> Result<(), String> {
        if let Some(doc) = self.opened.take() {
            self.send(
                json!({"method":"textDocument/didClose","params":{"textDocument":{"uri":doc.uri}}}),
            )?;
            self.diagnostics.clear();
            self.pending = None;
        }
        Ok(())
    }

    pub fn sync(
        &mut self,
        ctx: &Context,
        doc: &Document,
        language: &str,
        force: bool,
    ) -> Result<(), String> {
        if !self.initialized {
            return Ok(());
        }
        if doc.text.len() > MAX_DOCUMENT || self.language != language {
            return self.close_active();
        }
        if self.opened.as_ref().is_some_and(|d| d.path != doc.path) {
            self.close_active()?;
        }
        if let Some(open) = &self.opened {
            if open.text == doc.text {
                return Ok(());
            }
            if !force && open.last_sync.elapsed() < Duration::from_millis(180) {
                ctx.request_repaint_after(Duration::from_millis(180));
                return Ok(());
            }
            let mut change = json!({"text":doc.text});
            if self.incremental {
                change["range"] = json!({"start":{"line":0,"character":0},"end":position(&open.text,open.text.len())});
            }
            self.send(json!({"method":"textDocument/didChange","params":{
                "textDocument":{"uri":open.uri,"version":open.version+1},"contentChanges":[change]
            }}))?;
            let open = self.opened.as_mut().unwrap();
            open.version += 1;
            open.text.clone_from(&doc.text);
            open.last_sync = Instant::now();
            self.pending = None;
            self.diagnostics.clear();
        } else {
            let uri = uri(&self.root.join(&doc.path))?;
            self.send(
                json!({"method":"textDocument/didOpen","params":{"textDocument":{
                    "uri":uri,"version":1,"text":doc.text,"languageId":language
                }}}),
            )?;
            self.opened = Some(Open {
                uri,
                path: doc.path.clone(),
                text: doc.text.clone(),
                version: 1,
                last_sync: Instant::now(),
            });
        }
        Ok(())
    }

    pub fn request(&mut self, action: Action, offset: usize) -> Result<(), String> {
        let Some(open) = &self.opened else {
            return Err(self.status());
        };
        let method = match action {
            Action::Definition => "definition",
            Action::References => "references",
            Action::Hover => "hover",
            Action::Completion => "completion",
            _ => return Ok(()),
        };
        self.id += 1;
        let mut params =
            json!({"textDocument":{"uri":open.uri},"position":position(&open.text,offset)});
        if action == Action::References {
            params["context"] = json!({"includeDeclaration":true});
        }
        self.send(json!({"id":self.id,"method":format!("textDocument/{method}"),"params":params}))?;
        self.pending = Some((self.id, action, Instant::now()));
        Ok(())
    }

    pub fn poll(&mut self, ctx: &Context) -> Result<Option<(Action, Value)>, String> {
        if let Some((_, _, start)) = self.pending {
            if start.elapsed() > DEADLINE {
                return Err("Language server request timed out.".into());
            }
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        for _ in 0..8 {
            let message = match self.rx.try_recv() {
                Ok(v) => v.map_err(|e| e.to_string())?,
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => return Err("Language server exited.".into()),
            };
            if let Some(method) = message["method"].as_str() {
                if !message["id"].is_null() {
                    let id = &message["id"];
                    let answer = if method == "workspace/configuration" {
                        let n = message["params"]["items"]
                            .as_array()
                            .map_or(0, Vec::len)
                            .min(128);
                        json!({"id":id,"result":vec![Value::Null;n]})
                    } else {
                        json!({"id":id,"error":{"code":-32601,"message":"Unsupported client method"}})
                    };
                    self.send(answer)?;
                } else if method == "textDocument/publishDiagnostics"
                    && let Some(doc) = &self.opened
                {
                    let params = &message["params"];
                    if params["uri"] == doc.uri
                        && params["version"]
                            .as_i64()
                            .is_none_or(|v| v == i64::from(doc.version))
                    {
                        self.diagnostics = params["diagnostics"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .take(200)
                            .filter_map(|v| {
                                Some(Target {
                                    path: doc.path.clone(),
                                    line: usize::try_from(v["range"]["start"]["line"].as_u64()?)
                                        .ok()?
                                        .checked_add(1)?,
                                    label: v["message"].as_str()?.chars().take(512).collect(),
                                })
                            })
                            .collect();
                    }
                }
                continue;
            }
            let Some((id, action, _)) = self.pending else {
                continue;
            };
            if message["id"] != id {
                continue;
            }
            self.pending = None;
            if !message["error"].is_null() {
                return Err(message["error"]["message"]
                    .as_str()
                    .unwrap_or("Language server request failed.")
                    .into());
            }
            let result = &message["result"];
            if id == 1 {
                let caps = &result["capabilities"];
                if caps["positionEncoding"]
                    .as_str()
                    .is_some_and(|e| e != "utf-16")
                {
                    return Err("Language server does not support UTF-16 positions.".into());
                }
                self.incremental =
                    caps["textDocumentSync"] == 2 || caps["textDocumentSync"]["change"] == 2;
                self.initialized = true;
                ctx.request_repaint();
                self.send(json!({"method":"initialized","params":{}}))?;
            } else {
                return Ok(Some((action, result.clone())));
            }
        }
        ctx.request_repaint();
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framing_handles_unicode_and_rejects_large_packets() {
        let msg = json!({"result":"αβ雪"});
        let mut data = vec![];
        write_frame(&mut data, &msg).unwrap();
        assert_eq!(read_frame(&mut data.as_slice()).unwrap(), msg);
        assert!(read_frame(&mut b"Content-Length: 3000000\r\n\r\n".as_slice()).is_err());
        assert!(read_frame(&mut b"Content-Length: 4\r\n\r\n{}".as_slice()).is_err());
    }

    #[test]
    fn utf16_offsets_reject_split_surrogates() {
        let text = "heading\na😀bc";
        let pos = position(text, 13);
        assert_eq!(pos, json!({"line":1,"character":3}));
        assert_eq!(offset(text, &pos), Some(13));
        assert_eq!(offset(text, &json!({"line":1,"character":2})), None);
    }
}
