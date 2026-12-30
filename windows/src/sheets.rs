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
        sheet.name = format!("Ensemble {}", self.board.others.len() + 2);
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
    pub fn sheet_menu(&mut self, ui: &mut Ui) {
        let name = self.board.name.chars().take(12).collect::<String>();
        ui.menu_button(format!("{}  v", name), |ui| {
            ui.label("Rename current Ensemble");
            if ui
                .add(TextEdit::singleline(&mut self.board.name).char_limit(38))
                .changed()
            {
                self.board_dirty = true;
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
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
