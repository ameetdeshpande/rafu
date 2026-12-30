//! Per-provider installation hints and local, explicit account checks.
//! No credential, auth or shell profile files are opened.
use super::*;

impl Tool {
    fn docs(self) -> &'static str {
        match self {
            Self::Codex => "https://developers.openai.com/codex/cli/",
            Self::Claude => "https://code.claude.com/docs/en/setup",
            Self::OpenCode => "https://opencode.ai/docs/",
            Self::Gemini => "https://geminicli.com/docs/get-started/installation/",
            Self::Cline => "https://docs.cline.bot/",
            Self::Kimi => "https://github.com/MoonshotAI/kimi-cli",
            Self::CursorCli | Self::Cursor => "https://cursor.com/cli",
            Self::Grok => {
                "https://docs.grok.com/build/agents-window/enterprise/deployment-patterns"
            }
            Self::Antigravity => "https://antigravity.google/",
        }
    }
    fn hint(self) -> &'static str {
        match self {
            Self::Codex => {
                "Install Codex for Windows or its global npm package. Only a native executable supports meeting requests."
            }
            Self::Claude => {
                "Choose the Windows native installer for Claude Code. Sign in from a visible terminal after setup."
            }
            Self::Gemini => {
                "Install Node.js and the global @google/gemini-cli package. Select gemini.cmd if npm uses a custom prefix."
            }
            Self::OpenCode => {
                "Choose OpenCode for Windows. Run /connect in its terminal to connect a provider."
            }
            Self::Cline => {
                "Install Cline for Windows or the global cline package with its optional native dependencies. Rafu starts the interactive interface with --tui."
            }
            Self::Kimi => {
                "Install the Kimi CLI and add its executable folder to PATH. Choose a model from the CLI."
            }
            Self::Grok => {
                r"Install the native Grok Build CLI from xAI. Select Refresh to check %USERPROFILE%\.grok\bin\grok.exe even if your PATH has not updated."
            }
            Self::Cursor => "Select Cursor CLI for a new session.",
            Self::CursorCli => {
                r"Install Cursor CLI for Windows. Refresh to check %LOCALAPPDATA%\cursor-agent. For a custom location select cursor-agent.cmd. The Cursor editor is a separate program."
            }
            Self::Antigravity => {
                "Install Antigravity CLI for Windows. The editor alone does not provide the agy command."
            }
        }
    }
}

pub(super) fn guidance(ui: &mut Ui, tool: Tool, custom: bool) {
    ui.label(tool.hint());
    if tool.unsupported() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.hyperlink_to("Installation guide", tool.docs());
        ui.label("Expected program");
        if tool == Tool::CursorCli {
            ui.monospace("cursor-agent.cmd · bundled Node.js");
        } else if tool == Tool::Gemini {
            ui.monospace("node.exe + @google/gemini-cli");
        } else {
            ui.monospace(format!("{}.exe", tool.exe()));
        }
    });
    if custom {
        ui.small("A manual path is set. Clear it and apply to retry automatic discovery.");
    } else {
        ui.small("After installing, refresh this page. Restart Rafu if the installer changed PATH. You can also set the executable location below.");
    }
}

#[derive(Default)]
pub(super) struct Check {
    tool: Tool,
    profile: String,
    source: Option<PathBuf>,
    history: Option<bool>,
    models: Vec<String>,
    inspected: bool,
}

fn model_names(bytes: &str) -> Result<Vec<String>, String> {
    let value: Value = serde_json::from_str(bytes).map_err(|_| "Invalid Codex model cache.")?;
    let models = value["models"]
        .as_array()
        .ok_or("No model list in the local cache.")?;
    let mut names = vec![];
    for item in models {
        if item["visibility"].as_str().is_some_and(|s| s != "list") {
            continue;
        }
        let Some(slug) = item["slug"].as_str() else {
            continue;
        };
        let choice = Choice {
            model: slug.to_owned(),
            ..Default::default()
        };
        if !slug.is_empty()
            && slug.trim() == slug
            && arguments(&choice, Action::Start).is_ok()
            && !names.contains(&choice.model)
        {
            names.push(choice.model);
        }
        if names.len() >= 64 {
            break;
        }
    }
    Ok(names)
}

fn local_models(folder: &Path, root: &Path) -> Result<Vec<String>, String> {
    let path = folder.join("models_cache.json");
    if !path.symlink_metadata().is_ok_and(|m| m.is_file()) || !trusted_file(&path, root) {
        return Ok(vec![]);
    }
    let bytes = crate::workspace::read(&path, 2 * 1024 * 1024)
        .map_err(|_| "Cannot read the local model list.")?;
    model_names(&bytes)
}

impl Check {
    fn inspect(settings: &Settings, choice: &Choice, root: &Path) -> Result<Self, String> {
        let tool = choice.tool;
        let profile = choice.profile.clone();
        let folder = settings
            .folder(choice, root)?
            .or_else(|| tool.default_folder())
            .ok_or("No default account folder.")?;
        if !local_path(&folder) || !folder.is_dir() {
            return Err("No local account folder yet. Start this CLI to finish setup.".into());
        }
        let folder = folder
            .canonicalize()
            .map_err(|_| "Cannot check the account folder.")?;
        if !outside(&folder, root) {
            return Err("Select an account folder outside this workspace.".into());
        }
        let history = match tool {
            Tool::Codex => folder.join("sessions").is_dir(),
            Tool::Claude => folder.join("projects").is_dir(),
            Tool::Antigravity => {
                folder.join("conversation_summaries.db").is_file() && folder.join("brain").is_dir()
            }
            _ => return Err("This CLI does not expose local session files.".into()),
        };
        let models = if tool == Tool::Codex {
            local_models(&folder, root)?
        } else {
            vec![]
        };
        Ok(Self {
            tool,
            profile,
            source: Some(folder),
            models,
            history: Some(history),
            inspected: true,
        })
    }
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        settings: &Settings,
        choice: &mut Choice,
        root: &Path,
        notice: &mut String,
    ) {
        if self.inspected && (self.tool != choice.tool || self.profile != choice.profile) {
            *self = Self::default();
        }
        ui.horizontal_wrapped(|ui|{
            if ui.button("Check local files").on_hover_text("Look for session storage and locally cached models. No sign-in or network request.").clicked(){
                match Self::inspect(settings,choice,root){
                    Ok(check)=>{*self=check;notice.clear();}
                    Err(e)=>{*self=Self::default();*notice=e;}
                }
            }
            if let Some(history)=self.history{
                ui.colored_label(if history{success_color()}else{secondary_color()},
                    if history{"History folder found"}else{"No local history yet"});
            }
            if self.inspected && choice.tool==Tool::Codex{
                if self.models.is_empty(){ui.small("No cached models. Use a model ID below.");}
                else{
                    picker(ui, "Cached models", "Cached models".into(), |ui|{
                        for slug in &self.models{ui.selectable_value(&mut choice.model,slug.clone(),slug);}
                    });
                }
            }
        });
        if let Some(path) = &self.source {
            ui.add(
                Label::new(
                    RichText::new(path.display().to_string())
                        .small()
                        .color(secondary_color()),
                )
                .wrap(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cached_models_respect_visibility_order_and_argument_validation() {
        let data = r#"{"models":[{"slug":"a","visibility":"list"},{"slug":"b","visibility":"hide"},{"slug":"--config"},{"slug":"c\ninvalid"},{"slug":"a"},{"slug":"d-2"}]}"#;
        assert_eq!(model_names(data).unwrap(), ["a", "d-2"]);
        assert!(model_names("{}").is_err());
    }
}
