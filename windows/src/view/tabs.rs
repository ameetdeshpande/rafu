//! Keep the active tab fully visible without moving a clipped tab under the
//! mouse. The overflow list includes the full title of every open item.
use super::*;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Ensemble,
    Terminal(usize),
    File(usize),
}

impl App {
    fn open_tabs(&self) -> (Vec<Tab>, usize) {
        let mut tabs = vec![Tab::Ensemble];
        let mut active = 0;
        for (i, c) in self.board.cards.iter().enumerate() {
            if !matches!(c.content, Content::Terminal(_)) {
                continue;
            }
            let group = self.board.groups.iter().find(|g| g.contains(i));
            if group.is_some_and(|g| g.first() != i) {
                continue;
            }
            if self
                .expanded_terminal
                .is_some_and(|j| j == i || group.is_some_and(|g| g.contains(j)))
            {
                active = tabs.len();
            }
            tabs.push(Tab::Terminal(i));
        }
        if let Some(i) = self.active.filter(|&i| i < self.docs.len()) {
            active = tabs.len() + i;
        }
        tabs.extend((0..self.docs.len()).map(Tab::File));
        (tabs, active)
    }

    fn select_tab(&mut self, target: Tab) {
        self.page = Page::Workbench;
        self.find = None;
        self.active = None;
        self.expanded_terminal = None;
        match target {
            Tab::Ensemble => (),
            Tab::File(i) => self.active = Some(i),
            Tab::Terminal(i) => {
                self.expanded_terminal = Some(i);
                if let Some(t) = &mut self.board.cards[i].terminal {
                    t.request_focus();
                }
            }
        }
    }

    pub(super) fn cycle_tab(&mut self, reverse: bool) {
        let (tabs, active) = self.open_tabs();
        let step = if reverse { tabs.len() - 1 } else { 1 };
        self.select_tab(tabs[(active + step) % tabs.len()]);
    }

    fn tab_title(&self, tab: Tab) -> String {
        match tab {
            Tab::Ensemble => if self.board_dirty {
                "Ensemble  •"
            } else {
                "Ensemble"
            }
            .into(),
            Tab::Terminal(i) => {
                let kind = if self.board.groups.iter().any(|g| g.first() == i) {
                    "Group"
                } else {
                    "Terminal"
                };
                let mut label = format!("{kind} {}", i + 1);
                if let Some(identity) = &self.board.cards[i].identity {
                    label.push_str(" · ");
                    label.push_str(&identity.label());
                }
                label
            }
            Tab::File(i) => {
                let mut name = file_name(&self.docs[i].path);
                if self.docs[i].dirty {
                    name.push_str("  •");
                }
                name
            }
        }
    }

    pub(crate) fn tabs(&mut self, ui: &mut Ui) {
        let (tabs, active) = self.open_tabs();
        let gap = ui.spacing().item_spacing.x;
        let font = TextStyle::Button.resolve(ui.style());
        let available = ui.available_width();
        let menu = 82.;
        let close = 26.;
        let cap = (available - menu - close - gap * 3.).clamp(48., 226.);
        let labels: Vec<_> = tabs.iter().map(|&tab| self.tab_title(tab)).collect();
        let widths: Vec<_> = labels
            .iter()
            .zip(&tabs)
            .map(|(s, tab)| {
                let w = ui
                    .painter()
                    .layout_no_wrap(s.clone(), font.clone(), text_color())
                    .size()
                    .x;
                (w.ceil() + ui.spacing().button_padding.x * 2. + 2.).min(cap)
                    + if matches!(tab, Tab::File(_)) {
                        close + gap
                    } else {
                        0.
                    }
            })
            .collect();
        let total = widths.iter().sum::<f32>() + (tabs.len() - 1) as f32 * gap;
        let overflow = total > available;
        let (mut first, mut last) = (0, tabs.len());
        if overflow {
            first = active;
            last = active + 1;
            let mut spare = available - menu - gap - widths[active];
            while first > 0 && spare >= gap + widths[first - 1] {
                first -= 1;
                spare -= widths[first] + gap;
            }
            while last < tabs.len() && spare >= gap + widths[last] {
                spare -= widths[last] + gap;
                last += 1;
            }
        }

        let (mut pick, mut dismiss) = (None, None);
        ui.horizontal(|ui| {
            for n in first..last {
                let target = tabs[n];
                let selected = n == active;
                let file = if let Tab::File(i) = target {
                    Some(i)
                } else {
                    None
                };
                let width = widths[n] - if file.is_some() { close + gap } else { 0. };
                let label = &labels[n];
                let hint = match target {
                    Tab::File(i) => self.docs[i].path.display().to_string(),
                    Tab::Ensemble => "Ensemble   Ctrl+0".into(),
                    Tab::Terminal(_) => label.clone(),
                };
                ui.push_id(("tab", n), |ui| {
                    let button = Button::new(RichText::new(label).color(if selected {
                        accent_color()
                    } else {
                        text_color()
                    }))
                    .selected(selected)
                    .fill(if selected {
                        accent_fill()
                    } else {
                        tile_color()
                    })
                    .corner_radius(6)
                    .truncate();
                    let r = ui.add_sized([width, 32.], button).on_hover_text(hint);
                    r.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::SelectableLabel,
                            ui.is_enabled(),
                            selected,
                            label,
                        )
                    });
                    if r.clicked() {
                        pick = Some(target);
                    }
                    if let Some(i) = file {
                        let x = ui
                            .add_sized([close, 28.], Button::new("×"))
                            .on_hover_text("Close   Ctrl+W");
                        x.ctx.accesskit_node_builder(x.id, |node| {
                            node.set_label(format!("Close {label}"))
                        });
                        if x.clicked() || r.middle_clicked() {
                            dismiss = Some(i);
                        }
                    }
                });
            }
            if overflow {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.menu_button("All tabs", |ui| {
                        ui.set_width(288.);
                        ScrollArea::vertical()
                            .max_height(290.)
                            .show(ui, |ui| {
                                for (n, &tab) in tabs.iter().enumerate() {
                                    let text = match tab {
                                        Tab::File(i) => self.docs[i].path.display().to_string(),
                                        _ => labels[n].clone(),
                                    };
                                    if ui
                                        .add(Button::selectable(n == active, text).wrap())
                                        .clicked()
                                    {
                                        pick = Some(tab);
                                        ui.close();
                                    }
                                }
                            })
                            .name_scrollbars(ui, "All tabs");
                    });
                });
            }
        });
        if let Some(target) = pick {
            self.select_tab(target);
        }
        if let Some(i) = dismiss {
            self.close(ui.ctx(), i);
        }
        ui.add_space(4.);
        ui.separator();
    }
}
