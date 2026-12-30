use super::*;

impl Board {
    pub fn all_cards(&self) -> impl Iterator<Item = &board::Card> {
        std::iter::once(&self.sheet)
            .chain(&self.others)
            .flat_map(|s| s.cards.iter())
    }
    pub fn all_cards_mut(&mut self) -> impl Iterator<Item = &mut board::Card> {
        std::iter::once(&mut self.sheet)
            .chain(&mut self.others)
            .flat_map(|s| s.cards.iter_mut())
    }
}
impl App {
    pub fn create_board(&mut self) {
        if self.board.others.len() >= 9 || self.board_error {
            self.status = "Each workspace can have up to 10 Ensembles.".into();
            return;
        }
        let mut sheet = Board::default().sheet;
        sheet.name = (2..=12)
            .map(|n| format!("Ensemble {n}"))
            .find(|n| self.name_error(n).is_none() && !self.board.name.eq_ignore_ascii_case(n))
            .unwrap();
        self.board.others.push(sheet);
        self.switch_board(self.board.others.len() - 1);
    }
    fn switch_board(&mut self, i: usize) {
        std::mem::swap(&mut self.board.sheet, &mut self.board.others[i]);
        self.board_generation += 1;
        self.link = None;
        self.selected = None;
        self.board_dirty = true;
        self.page = Page::Workbench;
        self.active = None;
        self.expanded_terminal = None;
    }
    fn name_error(&self, name: &str) -> Option<&'static str> {
        let name = name.trim();
        if name.is_empty() || name.contains(char::is_control) {
            Some("Enter a name.")
        } else if self
            .board
            .others
            .iter()
            .any(|s| s.name.trim().to_lowercase() == name.to_lowercase())
        {
            Some("An Ensemble already has this name.")
        } else {
            None
        }
    }
    pub fn rename_ui(&mut self, ctx: &Context) {
        let Some((mut draft, focus)) = self.rename.take() else {
            return;
        };
        Modal::new("rename-ensemble".into()).show(ctx, |ui| {
            ui.set_width(330.);
            let title = ui.heading("Rename Ensemble");
            let r = ui
                .add(
                    TextEdit::singleline(&mut draft)
                        .char_limit(38)
                        .desired_width(f32::INFINITY),
                )
                .labelled_by(title.id);
            if focus {
                r.request_focus();
            }
            let error = self.name_error(&draft);
            if let Some(text) = error {
                ui.colored_label(view::accent_color(), text);
            }
            ui.horizontal(|ui| {
                let save = ui
                    .add_enabled(error.is_none(), Button::new("Save name"))
                    .clicked()
                    || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    return;
                }
                if save && error.is_none() {
                    self.board.name = draft.trim().into();
                    self.board_dirty = true;
                } else {
                    self.rename = Some((draft, save));
                }
            });
        });
    }
    pub fn sheet_menu(&mut self, ui: &mut Ui) {
        let selector = ComboBox::from_id_salt("ensemble")
            .selected_text(&self.board.name)
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                if ui.button("Rename Ensemble…").clicked() {
                    self.rename = Some((self.board.name.clone(), true));
                    ui.close();
                }
                if ui.button("Tidy cards").clicked() {
                    self.board.tidy(self.viewport);
                    self.board_dirty = true;
                    ui.close();
                }
                if ui
                    .add_enabled(self.board.can_undo(), Button::new("Undo layout"))
                    .clicked()
                {
                    self.board.undo_layout(self.viewport);
                    self.board_dirty = true;
                    ui.close();
                }
                ui.separator();
                for i in 0..self.board.others.len() {
                    if ui
                        .button(format!(
                            "{}  ·  {} cards",
                            self.board.others[i].name,
                            self.board.others[i].cards.len()
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.switch_board(i);
                        return;
                    }
                }
                if ui.button("+ New Ensemble").clicked() {
                    ui.close();
                    self.create_board();
                }
                if ui.button("+ Whiteboard").clicked() {
                    ui.close();
                    self.action(ui.ctx(), Action::Draw);
                }
                for (action, label) in [
                    (Action::Diagram, "+ Diagram"),
                    (Action::Generated, "+ Generated view"),
                    (Action::Web, "+ Web link"),
                ] {
                    if ui.button(label).clicked() {
                        ui.close();
                        self.action(ui.ctx(), action);
                    }
                }
                if !self.board.others.is_empty()
                    && self.board.cards.is_empty()
                    && ui.button("Remove empty Ensemble").clicked()
                {
                    ui.close();
                    let i = self.board.others.len() - 1;
                    self.switch_board(i);
                    self.board.others.pop();
                }
            })
            .response
            .on_hover_text(&self.board.name);
        selector.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::ComboBox,
                true,
                format!("Choose Ensemble · {}", self.board.name),
            )
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rename_modal_validates_names_saves_and_cancels() {
        let mut app = App::default();
        app.create_board();
        assert!(app.name_error("   ").is_some());
        assert!(app.name_error(" ensemble 1 ").is_some());
        let ctx = Context::default();
        for (key, name) in [(Key::Enter, "Review"), (Key::Escape, "Discard")] {
            app.rename = Some((name.into(), true));
            let _ = ctx.run(RawInput::default(), |ctx| app.rename_ui(ctx));
            let mut input = RawInput::default();
            input.events.push(eframe::egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            let _ = ctx.run(input, |ctx| app.rename_ui(ctx));
            assert!(app.rename.is_none());
            let saved: Board = serde_json::from_str(&app.board.encode().unwrap()).unwrap();
            assert_eq!(saved.name, "Review");
        }
    }
    #[test]
    fn boards_keep_cards_separate() {
        let mut app = App::default();
        app.add(Content::Note("one".into()), String::new());
        app.create_board();
        assert!(app.board.cards.is_empty());
        app.add(Content::Drawing(vec![vec![[0.1, 0.2]]]), String::new());
        app.switch_board(0);
        let reloaded: Board = serde_json::from_str(&app.board.encode().unwrap()).unwrap();
        assert_eq!(reloaded.all_cards().count(), 2);
        assert!(matches!(&reloaded.cards[0].content,Content::Note(n) if n=="one"));
    }
}

// History identifies a conversation by CLI and account. Those fields alone
// do not establish a role, especially with two sessions on the same account.
fn matches_stopped_role(card: &board::Card, target: &agents::Identity) -> bool {
    matches!(card.content, Content::Terminal(_))
        && card.terminal.as_ref().is_none_or(|t| t.end.is_some())
        && card.identity.as_ref().is_some_and(|id| {
            !id.role.trim().is_empty()
                && id.role.chars().count() <= 40
                && !id.role.contains(char::is_control)
                && id.agent() == target.agent()
                && id.profile == target.profile
        })
}

impl App {
    pub(super) fn resume_ui(&mut self, ctx: &Context) {
        let Some(mut launch) = self.resume.take() else {
            return;
        };
        let mut selected = None;
        let mut new_card = false;
        let mut cancel = false;
        Modal::new("resume-agent".into()).show(ctx,|ui|{
            ui.set_width(400.);
            ui.heading("Resume conversation");
            ui.label(launch.identity.label());
            ui.label("Choose a new card or confirm the stopped role for this conversation. Rafu cannot infer a role from an account.");
            ui.label("Live links stay disconnected. To reconnect, prepare links and connect the new sessions in Terminals. Previous approvals and messages do not transfer.");
            self.link_options(ui);
            ui.separator();
            new_card=ui.button("Resume in a new card").clicked();
            ScrollArea::vertical().max_height(200.).show(ui,|ui|{
                for (i,c) in self.board.cards.iter().enumerate(){
                    if matches_stopped_role(c,&launch.identity) && ui.button(format!("Resume as {} · Terminal {}",c.identity.as_ref().unwrap().role,i+1)).clicked(){
                        selected=Some(i);
                    }
                }
            });
            cancel=ui.button("Cancel").clicked()||ui.input(|i|i.key_pressed(Key::Escape));
        });
        if cancel {
            return;
        }
        if new_card {
            self.new_agent_card(ctx, launch);
        } else if let Some(i) = selected
            && let Some(root) = self.root.clone()
        {
            let c = &self.board.cards[i];
            if !matches_stopped_role(c, &launch.identity) {
                self.status = "Role no longer available.".into();
                return;
            }
            launch.set_role(&c.identity.as_ref().unwrap().role);
            self.active = None;
            self.page = Page::Workbench;
            self.expanded_terminal = Some(i);
            self.start_agent(i, launch, &root, ctx);
        } else {
            self.resume = Some(launch);
        }
    }
}

#[test]
fn stopped_role_resume_requires_matching_agent_and_profile() {
    let mut b = Board::default();
    b.add(
        Content::Terminal(Shell::Command),
        String::new(),
        vec2(800., 500.),
    )
    .unwrap();
    let mut wanted = agents::Identity::default();
    assert!(!matches_stopped_role(&b.cards[0], &wanted));
    let mut id = wanted.clone();
    id.role = "Builder".into();
    b.cards[0].identity = Some(id);
    assert!(matches_stopped_role(&b.cards[0], &wanted));
    wanted.profile = "Other".into();
    assert!(!matches_stopped_role(&b.cards[0], &wanted));
    let claude =
        serde_json::from_value(serde_json::json!({"tool":"Claude","role":"","profile":""}))
            .unwrap();
    assert!(!matches_stopped_role(&b.cards[0], &claude));
}
