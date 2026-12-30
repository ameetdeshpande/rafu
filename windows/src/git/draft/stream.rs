//! Small bounded server-sent event reader for reviewed commit drafts.
//! A partial response is display-only. Only a complete stream can be applied.
use super::{Provider, Result, Value};
use std::{
    io::{BufRead, BufReader, Read},
    sync::atomic::{AtomicBool, Ordering},
};

const INVALID: &str = "The provider returned an invalid or incomplete stream.";
const FAILED: &str =
    "The provider could not complete the draft. Check model access and token limits.";

fn append(out: &mut String, delta: &Value) -> Result<()> {
    let text = delta.as_str().ok_or(INVALID)?;
    if out.len() + text.len() > 16384
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(INVALID.into());
    }
    out.push_str(text);
    Ok(())
}

fn event(provider: Provider, data: &str, out: &mut String) -> Result<bool> {
    if data == "[DONE]" && provider == Provider::CompatibleChat {
        return Ok(true);
    }
    let value: Value = serde_json::from_str(data).map_err(|_| INVALID)?;
    let kind = value["type"].as_str().unwrap_or_default();
    if value.get("error").is_some_and(|e| !e.is_null()) || kind == "error" {
        return Err(FAILED.into());
    }
    match provider {
        Provider::OpenAI | Provider::CompatibleResponses => match kind {
            "response.output_text.delta" => append(out, &value["delta"])?,
            "response.completed" => return Ok(true),
            "response.failed" | "response.incomplete" | "response.refusal.delta" => {
                return Err(FAILED.into());
            }
            _ => {}
        },
        Provider::CompatibleChat => {
            let choice = &value["choices"][0];
            if let Some(reason) = choice["finish_reason"].as_str()
                && reason != "stop"
            {
                return Err(FAILED.into());
            }
            if !choice["delta"]["content"].is_null() {
                append(out, &choice["delta"]["content"])?;
            }
        }
        Provider::Anthropic => match kind {
            "content_block_delta" if value["delta"]["type"] == "text_delta" => {
                append(out, &value["delta"]["text"])?
            }
            "message_delta"
                if value["delta"]["stop_reason"]
                    .as_str()
                    .is_some_and(|s| !matches!(s, "end_turn" | "stop_sequence")) =>
            {
                return Err(FAILED.into());
            }
            "message_stop" => return Ok(true),
            _ => {}
        },
        Provider::Gemini => {
            let candidate = &value["candidates"][0];
            if let Some(parts) = candidate["content"]["parts"].as_array() {
                for part in parts {
                    if part["thought"] != true && part.get("text").is_some() {
                        append(out, &part["text"])?;
                    }
                }
            }
            if let Some(finish) = candidate["finishReason"].as_str() {
                return if finish == "STOP" {
                    Ok(true)
                } else {
                    Err(FAILED.into())
                };
            }
        }
    }
    Ok(false)
}

pub(super) fn read(
    reader: impl Read,
    provider: Provider,
    cancel: &AtomicBool,
    mut progress: impl FnMut(&str),
) -> Result<String> {
    let mut lines = BufReader::new(reader.take(256 * 1024)).lines();
    let mut data = String::new();
    let mut out = String::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Draft cancelled.".into());
        }
        let line = lines.next().ok_or(INVALID)?.map_err(|_| INVALID)?;
        if line.is_empty() && !data.is_empty() {
            let before = out.len();
            let complete = event(provider, &data, &mut out)?;
            if cancel.load(Ordering::Relaxed) {
                return Err("Draft cancelled.".into());
            }
            if complete {
                return if out.trim().is_empty() {
                    Err(INVALID.into())
                } else {
                    Ok(out.trim().to_owned())
                };
            }
            if out.len() > before {
                progress(&out[before..]);
            }
            data.clear();
        } else if let Some(field) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(field.strip_prefix(' ').unwrap_or(field));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_stream_never_yields_an_applicable_message() {
        let chunk = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\n";
        let done = "data: {\"type\":\"response.completed\"}\n\n";
        let cancel = AtomicBool::new(false);
        let mut partial = String::new();
        let result = read(
            format!("{chunk}{done}").as_bytes(),
            Provider::OpenAI,
            &cancel,
            |s| {
                partial.push_str(s);
                cancel.store(true, Ordering::Relaxed);
            },
        );
        assert_eq!(partial, "partial");
        assert!(result.is_err());
        cancel.store(false, Ordering::Relaxed);
        for body in [
            chunk.to_string(),
            format!("{chunk}data: invalid\n\n{done}"),
            format!("{chunk}data: {{\"error\":\"private\"}}\n\n{done}"),
            format!("{chunk}{}\n\n{done}", ":".repeat(256 * 1024)),
            format!("{}{done}", chunk.repeat(2400)),
        ] {
            let err = read(body.as_bytes(), Provider::OpenAI, &cancel, |_| {}).unwrap_err();
            assert!(!err.contains("private"));
        }
    }
}
