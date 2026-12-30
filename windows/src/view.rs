use super::*;
pub use crate::appearance::*;
pub fn theme(ctx: &Context) {
    #[cfg(windows)]
    if let Some(base) = std::env::var_os("WINDIR") {
        let mut fonts = FontDefinitions::default();
        for (name, family) in [
            ("segoeui.ttf", FontFamily::Proportional),
            ("consola.ttf", FontFamily::Monospace),
        ] {
            if let Ok(data) = std::fs::read(PathBuf::from(&base).join("Fonts").join(name)) {
                fonts
                    .font_data
                    .insert(name.into(), FontData::from_owned(data).into());
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .insert(0, name.into());
            }
        }
        ctx.set_fonts(fonts);
    }
    apply_colors(ctx);
}
pub fn apply_colors(ctx: &Context) {
    let mode = if light_mode() {
        Theme::Light
    } else {
        Theme::Dark
    };
    let mut v = if light_mode() {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    v.panel_fill = panel_color();
    v.window_fill = panel_color();
    v.extreme_bg_color = background_color();
    v.faint_bg_color = tile_color();
    v.override_text_color = Some(text_color());
    v.widgets.inactive.bg_fill = tile_color();
    v.widgets.hovered.bg_fill = border_color();
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, border_color());
    v.selection.bg_fill = selection_color();
    ctx.set_theme(mode);
    ctx.set_visuals_of(mode, v);
    ctx.style_mut_of(mode, |s| {
        s.spacing.item_spacing = vec2(6., 5.);
        s.spacing.button_padding = vec2(10., 7.);
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(14.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(14.));
    });
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}

pub fn button(ui: &mut Ui, label: &str, on: bool) -> Response {
    ui.add(
        Button::new(RichText::new(label).color(if on { accent_color() } else { text_color() }))
            .selected(on)
            .fill(if on { accent_fill() } else { tile_color() })
            .corner_radius(6),
    )
}

pub fn checkbox(ui: &mut Ui, selected: &mut bool, label: impl Into<WidgetText>) -> Response {
    ui.scope(|ui| {
        let stroke = Stroke::new(1.5_f32, secondary_color());
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_stroke = stroke;
        w.hovered.bg_stroke = Stroke::new(1.5_f32, text_color());
        w.active.bg_stroke = w.hovered.bg_stroke;
        let response = ui.checkbox(selected, label);
        if response.has_focus() {
            ui.painter().rect_stroke(
                response.rect.expand(2.),
                3,
                Stroke::new(1.5_f32, accent_color()),
                StrokeKind::Outside,
            );
        }
        response
    })
    .inner
}
pub fn primary(ui: &mut Ui, label: &str) -> Response {
    ui.add(
        Button::new(RichText::new(label).strong().color(contrast_color()))
            .fill(accent_color())
            .corner_radius(6),
    )
}

pub fn mark(p: &Painter, center: Pos2, s: f32) {
    let at = |x: f32, y: f32| center + vec2(x, y) * s;
    for x in [-0.31, 0.31] {
        p.rect_filled(
            Rect::from_center_size(at(x, 0.), vec2(0.5, 1.15) * s),
            s * 0.09,
            border_color(),
        );
    }
    p.line(
        vec![
            at(-0.14, -0.43),
            at(0.14, -0.28),
            at(-0.14, -0.13),
            at(0.14, 0.02),
            at(-0.14, 0.17),
            at(0.14, 0.32),
            at(-0.14, 0.47),
        ],
        Stroke::new(s * 0.075, accent_color()),
    );
}

pub fn file_name(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn folder_icon(p: &Painter, c: Pos2, open: bool) {
    let color = if open {
        accent_color()
    } else {
        secondary_color()
    };
    let stroke = Stroke::new(1.3_f32, color);
    p.line(
        vec![
            c + vec2(-7., 5.),
            c + vec2(-7., -6.),
            c + vec2(-2., -6.),
            c + vec2(0., -4.),
            c + vec2(7., -4.),
            c + vec2(7., 5.),
            c + vec2(-7., 5.),
        ],
        stroke,
    );
    if open {
        p.line_segment([c + vec2(-7., -1.), c + vec2(7., -1.)], stroke);
    }
}

impl App {
    fn keys(&mut self, ctx: &Context) {
        let key = |k| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        if self.root.is_some() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::P)) {
                self.action(ctx, Action::Commands);
            } else if key(Key::P) {
                self.action(ctx, Action::Files);
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab)) {
                self.cycle_tab(true);
            } else if key(Key::Tab) {
                self.cycle_tab(false);
            }
            if key(Key::Num1) {
                self.mode = Mode::Files;
                self.side_hidden = false;
                self.page = Page::Workbench;
            }
            if key(Key::Num2) {
                self.mode = Mode::Search;
                self.side_hidden = false;
                self.focus_search = true;
                self.page = Page::Workbench;
            }
            if key(Key::Num3) {
                self.page = Page::Git;
                self.git_panel.refresh(ctx);
            }
            if key(Key::Num4) {
                self.page = Page::Terminals;
            }
            if key(Key::Num5) {
                self.agents.profiles();
                self.page = Page::Agents;
            }
            if key(Key::Num6) {
                self.agents.ensembles();
                self.page = Page::Agents;
            }
            if key(Key::Num7) {
                self.agents.history();
                self.page = Page::Agents;
            }
        }
        if key(Key::T) {
            if let Some(i) = self.expanded_terminal
                && self.page == Page::Workbench
            {
                self.split_shell(ctx, i, false);
            } else {
                self.new_terminal(ctx);
            }
        }
        if key(Key::O) {
            self.choose(ctx);
        }
        if key(Key::S) {
            self.save(ctx);
        }
        if key(Key::B) {
            self.side_hidden = !self.side_hidden;
        }
        if key(Key::W) && self.page == Page::Workbench {
            if let Some(i) = self.active {
                self.close(ctx, self.focused_doc(i));
            } else if let Some(i) = self.expanded_terminal {
                self.confirm = Some(Close::Terminal(i));
            }
        }
        if key(Key::F) && self.page == Page::Workbench {
            self.focus_search = true;
            if self.active.is_some() {
                self.find = Some(String::new());
                self.find_offset = 0;
            } else {
                self.side_hidden = false;
                self.mode = Mode::Search;
            }
        }
        if key(Key::Num0) {
            self.page = Page::Workbench;
            self.expanded_terminal = None;
            self.active = None;
            self.find = None;
        }
        if key(Key::N) && self.root.is_some() {
            self.add(Content::Note(String::new()), String::new());
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.find = None;
            self.link = None;
            self.selected = None;
        }
        let drops = ctx.input(|i| i.raw.dropped_files.clone());
        for file in drops.into_iter().take(10) {
            if let Some(path) = file.path.and_then(|p| p.canonicalize().ok()) {
                if path.is_dir() {
                    self.open_workspace(ctx, path);
                } else if let Some(root) = &self.root
                    && let Ok(rel) = path.strip_prefix(root)
                {
                    self.open(ctx, rel.to_owned(), self.active.is_none());
                } else {
                    self.status = "Drop a file from the current workspace.".into();
                }
            }
        }
    }

    pub(super) fn top(&mut self, ctx: &Context) {
        TopBottomPanel::top("toolbar")
            .exact_height(54.)
            .frame(
                Frame::new()
                    .fill(panel_color())
                    .inner_margin(Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(25., 28.), Sense::hover());
                    mark(ui.painter(), rect.center(), 21.);
                    ui.label(RichText::new("Rafu").size(20.).strong())
                        .on_hover_text(concat!("Rafu ", env!("CARGO_PKG_VERSION")));
                    ui.add_space(12.);
                    let sidebar = button(ui, "☰", false).on_hover_text("Toggle sidebar   Ctrl+B");
                    sidebar.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Toggle sidebar")
                    });
                    if sidebar.clicked() {
                        self.side_hidden = !self.side_hidden;
                    }
                    if self.root.is_some() {
                        for (page, label) in [
                            (Page::Workbench, "Workspace"),
                            (Page::Git, "Git"),
                            (Page::Terminals, "Terminals"),
                            (Page::Agents, "Agents"),
                        ] {
                            if button(ui, label, self.page == page).clicked() {
                                self.page = page;
                                if page == Page::Git {
                                    self.git_panel.refresh(ctx);
                                }
                            }
                        }
                    }
                    if button(ui, "Meetings", self.page == Page::Meetings).clicked() {
                        self.page = if self.page == Page::Meetings {
                            Page::Workbench
                        } else {
                            Page::Meetings
                        };
                    }
                    if self.root.is_some()
                        && button(ui, "...", false)
                            .on_hover_text("Commands   Ctrl+Shift+P")
                            .clicked()
                    {
                        self.action(ctx, Action::Commands);
                    }
                    if ui.available_width() > 500.
                        && let Some(root) = &self.root
                    {
                        ui.label(RichText::new(" / ").color(secondary_color()));
                        ui.add_sized(
                            [ui.available_width() - 300., 24.],
                            Label::new(RichText::new(file_name(root)).size(15.)).truncate(),
                        )
                        .on_hover_text(root.display().to_string());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.root.is_some()
                            && self.page == Page::Workbench
                            && primary(ui, "Save   Ctrl+S").clicked()
                        {
                            self.save(ctx);
                        }
                        if ui.available_width() > 224. {
                            self.recent_menu(ui);
                        }
                        if button(ui, "Open folder", false)
                            .on_hover_text("Ctrl+O   •   Opens a separate window")
                            .clicked()
                        {
                            self.choose(ctx);
                        }
                    });
                });
            });
        TopBottomPanel::bottom("status")
            .exact_height(30.)
            .frame(
                Frame::new()
                    .fill(panel_color())
                    .inner_margin(Margin::symmetric(14, 0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    self.appearance.menu(ui);
                    if ui.small_button("AI providers").clicked() {
                        self.providers = Some(git::draft::Session::settings());
                    }
                    let pending = self.board.links.pending();
                    if pending > 0 && ui.button(format!("{pending} pending")).clicked() {
                        self.page = Page::Terminals;
                    }
                    self.meetings.status(ui);
                    self.playing.show(ui);
                    if ui.available_width() > 300. {
                        ui.colored_label(success_color(), "•  Local");
                    }
                    ui.separator();
                    let caption = if let Some(i) = self.active {
                        format!(
                            "{}    {} bytes",
                            self.docs[i].encoding.label(),
                            self.docs[i].text.len()
                        )
                    } else {
                        format!(
                            "{} cards    {} links",
                            self.board.cards.len(),
                            self.board.edges.len()
                        )
                    };
                    ui.colored_label(secondary_color(), caption);
                    if !self.tasks.is_empty() {
                        ui.spinner();
                    }
                    ui.add_space(10.);
                    ui.add(
                        Label::new(RichText::new(&self.status).color(accent_color())).truncate(),
                    )
                    .on_hover_text(&self.status);
                });
            });
    }

    fn row(&mut self, ui: &mut Ui, p: &Path, dir: bool, depth: usize, detail: &str) {
        let expanded = self.expanded.contains(p);
        let width = ui.available_width();
        let (r, response) = ui.allocate_exact_size(
            vec2(width, if detail.is_empty() { 28. } else { 45. }),
            Sense::click(),
        );
        if !ui.is_rect_visible(r) {
            if expanded && dir {
                self.folder(ui, p, depth + 1);
            }
            return;
        }
        let active = self.active.is_some_and(|i| self.docs[i].path == p);
        if response.hovered() || active {
            ui.painter()
                .rect_filled(r, 5, if active { border_color() } else { tile_color() });
        }
        let c = r.left_top() + vec2(13. + (depth as f32 * 14.).min(width * 0.45), 14.);
        let painter = ui.painter_at(r.shrink2(vec2(1., 0.)));
        if dir {
            folder_icon(&painter, c, expanded);
        } else {
            painter.text(
                c,
                Align2::CENTER_CENTER,
                if p.extension().is_some_and(|s| s == "md") {
                    "M"
                } else {
                    "#"
                },
                FontId::monospace(13.),
                if detail.is_empty() {
                    info_color()
                } else {
                    success_color()
                },
            );
        }
        painter.with_clip_rect(r.shrink2(vec2(29., 0.))).text(
            c + vec2(16., 0.),
            Align2::LEFT_CENTER,
            file_name(p),
            FontId::proportional(14.),
            text_color(),
        );
        if !detail.is_empty() {
            painter.text(
                c + vec2(16., 18.),
                Align2::LEFT_CENTER,
                detail,
                FontId::proportional(12.),
                secondary_color(),
            );
        }
        let ctx = ui.ctx().clone();
        if !dir {
            let pin = Rect::from_center_size(r.right_center() - vec2(14., 0.), vec2(26., 26.));
            let add = ui
                .interact(pin, response.id.with("pin"), Sense::click())
                .on_hover_text("Add file to Canvas");
            painter.text(
                pin.center(),
                Align2::CENTER_CENTER,
                "+",
                FontId::proportional(18.),
                if add.hovered() {
                    accent_color()
                } else {
                    secondary_color()
                },
            );
            if add.clicked() {
                self.open(&ctx, p.to_owned(), true);
                return;
            }
        }
        self.explorer_menu(&response, p, dir);
        if response.on_hover_text(p.display().to_string()).clicked() {
            if dir {
                if !self.expanded.remove(p) {
                    self.expanded.insert(p.to_owned());
                    if !self.tree.contains_key(p) {
                        self.load_folder(&ctx, p.to_owned());
                    }
                }
            } else {
                if let Some(line) = detail
                    .strip_prefix("Line ")
                    .and_then(|s| s.split_whitespace().next())
                    .and_then(|s| s.parse().ok())
                {
                    self.editing.go_to(p.to_owned(), line);
                }
                self.open(&ctx, p.to_owned(), false);
            }
        }
        if expanded && dir {
            self.folder(ui, p, depth + 1);
        }
    }

    fn folder(&mut self, ui: &mut Ui, dir: &Path, depth: usize) {
        if let Some(rows) = self.tree.get(dir).cloned() {
            for (path, is_dir) in rows.iter() {
                self.row(ui, path, *is_dir, depth, "");
            }
        }
    }

    pub(super) fn side(&mut self, ctx: &Context) {
        SidePanel::left("side")
            .default_width(self.session.side_width())
            .width_range(232.0..=420.)
            .frame(Frame::new().fill(panel_color()).inner_margin(12))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (m, label) in [
                        (Mode::Files, "Files"),
                        (Mode::Search, "Search"),
                        (Mode::Changes, "Changes"),
                    ] {
                        if button(ui, label, self.mode == m).clicked() {
                            self.mode = m;
                            if m == Mode::Changes {
                                self.git(ctx);
                            }
                            if m == Mode::Search {
                                self.focus_search = true;
                            }
                        }
                    }
                });
                ui.add_space(13.);
                if self.mode == Mode::Search {
                    self.search_tools(ui);
                } else {
                    if self.mode == Mode::Files {
                        self.folder_tools(ui);
                    }
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(if self.mode == Mode::Files {
                                "EXPLORER"
                            } else {
                                "GIT CHANGES"
                            })
                            .size(11.)
                            .color(secondary_color())
                            .strong(),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if self.mode == Mode::Files {
                                ui.menu_button("+ New", |ui| {
                                    for (a, label) in [
                                        (Action::CreateFile, "File"),
                                        (Action::CreateDir, "Folder"),
                                        (Action::Terminal, "Terminal"),
                                        (Action::Note, "Note"),
                                        (Action::Draw, "Whiteboard"),
                                        (Action::NewBoard, "Ensemble"),
                                    ] {
                                        if ui.button(label).clicked() {
                                            ui.close();
                                            self.action(ctx, a);
                                        }
                                    }
                                });
                            }
                            if ui.small_button("Refresh").clicked() {
                                if self.mode == Mode::Files {
                                    self.expanded.clear();
                                    self.tree.clear();
                                    self.load_folder(ctx, PathBuf::new());
                                } else {
                                    self.git(ctx);
                                }
                            }
                        });
                    });
                }
                ui.add_space(4.);
                ScrollArea::vertical()
                    .id_salt("explorer")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.;
                        if self.mode == Mode::Files {
                            self.folder(ui, Path::new(""), 0);
                        } else {
                            let rows = if self.mode == Mode::Changes {
                                self.changes.clone()
                            } else {
                                self.results.clone()
                            };
                            for (p, state) in rows.iter() {
                                let detail = format!(
                                    "{}   {}",
                                    state,
                                    p.parent().unwrap_or(Path::new("")).display()
                                );
                                self.row(ui, p, false, 0, &detail);
                            }
                        }
                    });
            });
    }

    fn cycle_tab(&mut self, reverse: bool) {
        let mut tabs = vec![(None, None)];
        for (i, c) in self.board.cards.iter().enumerate() {
            if matches!(c.content, Content::Terminal(_))
                && self
                    .board
                    .groups
                    .iter()
                    .all(|g| !g.contains(i) || g.first() == i)
            {
                tabs.push((Some(i), None));
            }
        }
        tabs.extend((0..self.docs.len()).map(|i| (None, Some(i))));
        let terminal = self.expanded_terminal.map(|i| {
            self.board
                .groups
                .iter()
                .find(|g| g.contains(i))
                .map_or(i, |g| g.first())
        });
        let at = tabs
            .iter()
            .position(|v| *v == (terminal, self.active))
            .unwrap_or(0);
        (self.expanded_terminal, self.active) =
            tabs[(at + if reverse { tabs.len() - 1 } else { 1 }) % tabs.len()];
        self.page = Page::Workbench;
        self.find = None;
        if let Some(i) = self.expanded_terminal
            && let Some(t) = &mut self.board.cards[i].terminal
        {
            t.request_focus();
        }
    }

    pub(super) fn tabs(&mut self, ui: &mut Ui) {
        let current = (self.board_generation, self.expanded_terminal, self.active);
        let reveal = self.revealed_tab != Some(current);
        self.revealed_tab = Some(current);
        let tab = |ui: &mut Ui, label: &str, selected: bool| {
            let r = button(ui, label, selected);
            r.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, label)
            });
            if selected && reveal {
                r.scroll_to_me(Some(Align::Center));
            }
            r
        };
        let mut close = None;
        ScrollArea::horizontal().id_salt("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                if tab(
                    ui,
                    if self.board_dirty {
                        "Canvas  •"
                    } else {
                        "Canvas"
                    },
                    self.active.is_none() && self.expanded_terminal.is_none(),
                )
                .on_hover_text("Ctrl+0")
                .clicked()
                {
                    self.expanded_terminal = None;
                    self.active = None;
                    self.find = None;
                }
                let sheet = &mut self.board.sheet;
                for (i, c) in sheet.cards.iter_mut().enumerate() {
                    let group = sheet.groups.iter().find(|g| g.contains(i));
                    if group.is_some_and(|g| g.first() != i) {
                        continue;
                    }
                    if let Content::Terminal(_) = c.content
                        && tab(
                            ui,
                            &format!(
                                "{} {}{}",
                                if group.is_some() { "Group" } else { "Terminal" },
                                i + 1,
                                c.identity.as_ref().map_or_else(String::new, |id| format!(
                                    " · {}",
                                    id.label().chars().take(36).collect::<String>()
                                ))
                            ),
                            self.expanded_terminal == Some(i)
                                || group.is_some_and(|g| {
                                    self.expanded_terminal.is_some_and(|j| g.contains(j))
                                }),
                        )
                        .clicked()
                    {
                        self.active = None;
                        self.find = None;
                        self.expanded_terminal = Some(i);
                        if let Some(t) = &mut c.terminal {
                            t.request_focus();
                        }
                    }
                }
                for (i, doc) in self.docs.iter().enumerate() {
                    let label = format!(
                        "{}{}",
                        file_name(&doc.path),
                        if doc.dirty { "  •" } else { "" }
                    );
                    let response = tab(ui, &label, self.active == Some(i))
                        .on_hover_text(doc.path.display().to_string());
                    if response.clicked() {
                        self.expanded_terminal = None;
                        self.active = Some(i);
                        self.find = None;
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text("Close   Ctrl+W")
                        .clicked()
                        || response.middle_clicked()
                    {
                        close = Some(i);
                    }
                }
            });
        });
        if let Some(i) = close {
            self.close(ui.ctx(), i);
        }
        ui.add_space(4.);
        ui.separator();
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.process(ctx);
        self.check_search(ctx);
        self.track_session(ctx);
        self.next_picture(ctx);
        for card in self.board.all_cards_mut() {
            if let Some(terminal) = &mut card.terminal {
                terminal.poll();
                if terminal.end.is_some() {
                    terminal.endpoint = None;
                }
            }
        }
        let running = self
            .board
            .all_cards()
            .any(|c| c.terminal.as_ref().is_some_and(|t| t.end.is_none()));
        if ctx.input(|i| i.viewport().close_requested())
            && !self.exit
            && (running
                || self.meetings.close_warning().is_some()
                || self.board_dirty
                || self.docs.iter().any(|d| d.dirty))
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.confirm = Some(Close::Window);
        }
        if ctx.memory(|m| m.top_modal_layer().is_none())
            && self.resume.is_none()
            && self.rename.is_none()
            && self.providers.is_none()
            && self.source.is_none()
            && self.media.viewer.is_none()
            && !self.explorer.visible()
            && self.confirm.is_none()
            && self.palette.mode.is_none()
        {
            self.keys(ctx);
        }
        self.top(ctx);
        if self.page == Page::Workbench && self.root.is_some() && !self.side_hidden {
            self.side(ctx);
        }
        CentralPanel::default()
            .frame(Frame::new().fill(background_color()).inner_margin(12))
            .show(ctx, |ui| {
                if self.providers.is_some()
                    || self.resume.is_some()
                    || self.rename.is_some()
                    || self.source.is_some()
                    || self.media.viewer.is_some()
                    || self.explorer.visible()
                    || self.confirm.is_some()
                    || self.palette.mode.is_some()
                {
                    ui.disable();
                }
                if self.page == Page::Meetings {
                    self.meetings.show(ui, self.root.as_deref());
                } else if self.root.is_none() {
                    ui.add_space(ui.available_height() * 0.28);
                    ui.vertical_centered(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(80., 80.), Sense::hover());
                        mark(ui.painter(), r.center(), 60.);
                        ui.add_space(12.);
                        ui.label(RichText::new("Rafu").size(34.).strong());
                        ui.label(
                            RichText::new(
                                "Open a repository to edit files and arrange your canvas.",
                            )
                            .color(secondary_color())
                            .size(16.),
                        );
                        ui.add_space(15.);
                        if primary(ui, "Open folder    Ctrl+O").clicked() {
                            self.choose(ctx);
                        }
                        ui.label(RichText::new("or drop a folder here").color(secondary_color()));
                        if button(ui, "Open folder and start terminal   Ctrl+T", false).clicked() {
                            self.new_terminal(ctx);
                        }
                        self.recent_home(ui);
                    });
                } else if self.page == Page::Git {
                    if let Some(path) = self.git_panel.show(ui, self.root.as_ref().unwrap()) {
                        self.open(ctx, path, false);
                    }
                } else if self.page == Page::Agents {
                    crate::view::checkbox(ui,&mut self.prepare_links,"Prepare Codex and Claude Code for live links (MCP)").on_hover_text("Applies to new interactive launches in this window. Connect peers and review requests in Terminals. CLI consent may be required.");
                    for launch in self.agents.show(ui, self.root.as_ref().unwrap()) {
                        self.run_agent(ctx, launch);
                    }
                } else if self.page == Page::Terminals {
                    self.terminal_list(ui);
                } else {
                    self.tabs(ui);
                    if let Some(i) = self.active {
                        self.editor(ui, i);
                    } else {
                        self.canvas(ui);
                    }
                }
            });
        if self.confirm.is_none() {
            if let Some(s) = &mut self.providers
                && s.show(ctx, &mut String::new())
            {
                self.providers = None;
            }
            self.rename_ui(ctx);
            self.resume_ui(ctx);
            self.explorer_ui(ctx);
            self.palette_ui(ctx);
            self.source_ui(ctx);
            if self.palette.mode.is_none() {
                self.picture_ui(ctx);
            }
        }
        if self.confirm.is_some() {
            Modal::new("close".into()).show(ctx, |ui| {
                ui.set_width(360.);
                ui.heading(
                    if matches!(self.confirm, Some(Close::Terminal(_)))
                        || running && matches!(self.confirm, Some(Close::Window))
                    {
                        "Close running terminals?"
                    } else if matches!(self.confirm, Some(Close::Note(_))) {
                        "Remove card"
                    } else {
                        "Unsaved changes"
                    },
                );
                if matches!(self.confirm, Some(Close::Window))
                    && let Some(msg) = self.meetings.close_warning()
                {
                    ui.colored_label(accent_color(), msg);
                }
                let saving = self.saving_board || self.docs.iter().any(|d| d.saving);
                ui.label(if saving {
                    "A save is in progress."
                } else if matches!(self.confirm, Some(Close::Terminal(_))) {
                    "This will end the shell and remove its card."
                } else if running && matches!(self.confirm, Some(Close::Window)) {
                    "Closing this window ends active shells and discards any unsaved edits."
                } else if matches!(self.confirm, Some(Close::Note(_))) {
                    "Remove this card and its links?"
                } else if matches!(self.confirm, Some(Close::Window)) {
                    "Discard all unsaved file and canvas changes?"
                } else {
                    "Discard changes to this file?"
                });
                ui.horizontal(|ui| {
                    if !saving && button(ui, "Discard", false).clicked() {
                        match self.confirm.take() {
                            Some(Close::Tab(i)) => {
                                self.docs[i].dirty = false;
                                self.close(ctx, i);
                            }
                            Some(Close::Note(i) | Close::Terminal(i)) => self.remove_card(i),
                            Some(Close::Window) => {
                                self.exit = true;
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                            }
                            _ => {}
                        }
                    }
                    if primary(ui, "Keep editing").clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        self.confirm = None;
                    }
                });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Event as InputEvent;

    fn press(key: Key, modifiers: Modifiers) -> InputEvent {
        InputEvent::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }
    #[test]
    fn overflow_tab_reveal_and_accessible_stopped_cards() {
        let ctx = Context::default();
        ctx.enable_accesskit();
        theme(&ctx);
        let mut app = App {
            root: Some("repo".into()),
            viewport: vec2(500., 250.),
            ..Default::default()
        };
        for n in 0..14 {
            app.add(Content::Terminal(Shell::Command), String::new());
            app.board.cards[n].identity = Some(
                serde_json::from_value(
                    serde_json::json!({"tool":"Claude","role":"Reviewer","profile":"QA"}),
                )
                .unwrap(),
            );
        }
        let saved = app.board.encode().unwrap();
        app.board = serde_json::from_str(&saved).unwrap();
        assert!(app.board.all_cards().all(|c| c.terminal.is_none()));
        app.cycle_tab(true);
        assert_eq!(app.expanded_terminal, Some(13));
        let frame = |app: &mut App, time: f64| {
            ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(510., 320.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        app.tabs(ui);
                        app.canvas(ui);
                    });
                },
            )
            .platform_output
            .accesskit_update
            .unwrap()
        };
        for n in 0..20 {
            frame(&mut app, n as f64 * 0.1);
        }
        let tree = frame(&mut app, 3.);
        let names: Vec<_> = tree
            .nodes
            .iter()
            .filter_map(|(_, node)| node.label())
            .collect();
        assert!(
            names.contains(&"Fresh agent") && names.contains(&"Start shell"),
            "{names:?}"
        );
        let tab = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                node.label()
                    .is_some_and(|s| s.starts_with("Terminal 14 · Reviewer"))
            })
            .expect("active tab in accessibility tree");
        let rect = tab.1.bounds().unwrap();
        assert!(rect.x0 >= 0. && rect.x1 <= 510., "{rect:?}");
        app.cycle_tab(false);
        assert_eq!(app.expanded_terminal, None);
        app.remove_card(4);
        assert_eq!(app.board.cards.len(), 13);
    }
    #[test]
    fn shortcut_opens_and_types_into_workspace_terminal() {
        let path = std::env::temp_dir().join(format!("rafu UI test {}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        let root = path.canonicalize().unwrap();
        let ctx = Context::default();
        theme(&ctx);
        let mut app = App {
            root: Some(root.clone()),
            board: Board::empty(root),
            viewport: vec2(980., 660.),
            ..Default::default()
        };
        let frame = |app: &mut App, events: Vec<InputEvent>| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1250., 820.))),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    app.keys(ctx);
                    app.top(ctx);
                    app.side(ctx);
                    CentralPanel::default().show(ctx, |ui| {
                        app.tabs(ui);
                        app.canvas(ui);
                    });
                },
            );
        };
        frame(&mut app, vec![]);
        frame(
            &mut app,
            vec![press(Key::T, Modifiers::CTRL | Modifiers::COMMAND)],
        );
        assert_eq!(app.board.cards.len(), 1);
        frame(&mut app, vec![]);
        frame(
            &mut app,
            vec![
                InputEvent::Text("echo RafuTerminalOK > marker.txt".into()),
                press(Key::Enter, Modifiers::NONE),
            ],
        );
        frame(
            &mut app,
            vec![
                InputEvent::Text("exit".into()),
                press(Key::Enter, Modifiers::NONE),
            ],
        );
        let session = app.board.cards[0].terminal.as_mut().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(35);
        while session.end.is_none() && std::time::Instant::now() < deadline {
            session.poll();
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        assert!(
            session
                .end
                .as_deref()
                .is_some_and(|s| s.starts_with("Shell exited")),
            "{:?} {}",
            session.end,
            session.text()
        );
        assert_eq!(
            std::fs::read_to_string(path.join("marker.txt"))
                .unwrap()
                .trim(),
            "RafuTerminalOK"
        );
        let restored: Board = serde_json::from_str(&app.board.encode().unwrap()).unwrap();
        assert!(restored.cards[0].terminal.is_none());
        std::fs::remove_dir_all(path).unwrap();
    }
}
