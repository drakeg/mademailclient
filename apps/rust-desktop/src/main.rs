mod account_dialog;
mod compose;
// Rust desktop evaluation. Never opens the Electron profile.
mod menus;
use eframe::egui;
use made_mail_core::{Mailbox, MessageKey, Scope};

struct MadeMail {
    mailbox: Mailbox,
    receiving: receive::state::Receiving,
    sample: bool,
    composer: compose::Composer,
    accounts: account_dialog::AccountDialog,
    scope: Scope,
    selected: Option<MessageKey>,
    move_prompt: Option<MessageKey>,
    status: String,
    _menus: menus::NativeMenus,
    folders: Vec<egui::Id>,
    rows: Vec<(egui::Id, MessageKey)>,
    reader: egui::Id,
    scroll_to: Option<MessageKey>,
    search: String,
    unread_only: bool,
    flagged_only: bool,
    auto_refresh: bool,
    next_refresh: std::time::Instant,
}
impl MadeMail {
    fn new(
        cc: &eframe::CreationContext<'_>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let compose_fixture = std::env::args().any(|arg| arg == "--compose-fixture");
        let sample = compose_fixture
            || std::env::args().any(|arg| arg == "--sample" || arg == "--account-fixture");
        let mut app = Self {
            mailbox: if sample {
                Mailbox::sample()
            } else {
                Mailbox {
                    accounts: vec![],
                    messages: vec![],
                }
            },
            receiving: Default::default(),
            sample,
            composer: Default::default(),
            accounts: account_dialog::AccountDialog::new(sample),
            scope: Scope::AllInboxes,
            selected: None,
            move_prompt: None,
            status: if sample {
                "FICTIONAL SAMPLE · no mail connections"
            } else {
                "Rust evaluation · add an account through File → Add Account"
            }
            .into(),
            _menus: menus::NativeMenus::install(cc)?,
            folders: Vec::new(),
            rows: Vec::new(),
            reader: egui::Id::unique("reader-text"),
            scroll_to: None,
            search: String::new(),
            unread_only: false,
            flagged_only: false,
            auto_refresh: false,
            next_refresh: std::time::Instant::now(),
        };
        if compose_fixture {
            app.compose(None);
        }
        Ok(app)
    }
    fn compose(&mut self, mode: Option<compose::Mode>) {
        if self.accounts.is_open() || self.move_prompt.is_some() || self.composer.is_open() {
            return;
        }
        let sample_info = compose::ReplyInfo {
            from: vec!["sender@example.invalid".into()],
            ..Default::default()
        };
        let seed = mode.and_then(|mode| {
            let message = self
                .mailbox
                .messages
                .iter()
                .find(|m| Some(&m.key) == self.selected.as_ref())?;
            let info = if self.sample {
                &sample_info
            } else {
                &self
                    .receiving
                    .reply
                    .as_ref()
                    .filter(|(key, _)| key == &message.key)?
                    .1
            };
            Some((message, info, mode))
        });
        if mode.is_some() && seed.is_none() {
            self.status = "Load the selected message before replying or forwarding.".into();
            return;
        }
        if let Err(e) = self.composer.open(self.sample, &self.mailbox, seed) {
            self.status = e.into();
        }
    }
    fn select(&mut self, key: MessageKey) {
        if self.receiving.is_remote(&key) {
            self.receiving.open(&key);
        } else if self.sample {
            self.mailbox.open(&key);
        }
        self.selected = Some(key);
    }
    fn flag_selected(&mut self, star: bool) {
        let Some(key) = self.selected.clone() else {
            return;
        };
        let Some(message) = self.mailbox.messages.iter_mut().find(|m| m.key == key) else {
            return;
        };
        let change = if star {
            receive::FlagChange::Star(!message.flagged)
        } else {
            receive::FlagChange::Read(message.unread)
        };
        if self.sample {
            change.apply(message);
        } else {
            self.receiving.flag(&key, change);
        }
    }
    fn prompt_move(&mut self) {
        if !self.accounts.is_open()
            && !self.composer.is_open()
            && let Some(key) = &self.selected
            && self.receiving.move_unavailable(key).is_none()
        {
            self.move_prompt = Some(key.clone());
        }
    }
    fn move_dialog(&mut self, ctx: &egui::Context) {
        let Some(key) = self.move_prompt.clone() else {
            return;
        };
        if self.selected.as_ref() != Some(&key) || self.accounts.is_open() {
            self.move_prompt = None;
            return;
        }
        let mut chosen = None;
        let response = egui::Modal::new(egui::Id::unique("move-message")).show(ctx, |ui| {
            ui.heading("Move message to folder");
            if let Some(message) = self.mailbox.messages.iter().find(|m| m.key == key) {
                ui.label(&message.subject);
                if let Some(account) = self.mailbox.accounts.iter().find(|a| a.id == key.account) {
                    ui.label(format!("{} · {}", account.label, message.folder));
                }
            }
            if let Some(reason) = self.receiving.move_unavailable(&key) {
                ui.label(reason);
            } else {
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for target in self.receiving.move_targets(&key) {
                            if ui
                                .button(self.receiving.move_label(&key, &target))
                                .on_hover_text(&target.path)
                                .clicked()
                            {
                                chosen = Some(target);
                            }
                        }
                    });
            }
            ui.button("Cancel").clicked()
        });
        if let Some(target) = chosen {
            self.receiving.move_selected(&key, &target);
            self.move_prompt = None;
        } else if response.inner || response.should_close() {
            self.move_prompt = None;
        }
    }
    fn keyboard(&mut self, ctx: &egui::Context) {
        let focus = ctx.memory(|memory| memory.focused());
        let reverse =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, egui::Key::F6));
        let forward =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F6));
        if reverse || forward {
            let mut panes = vec![];
            if let Some(id) = self.folders.first() {
                panes.push(*id);
            }
            if let Some((id, _)) = self
                .rows
                .iter()
                .find(|(_, key)| Some(key) == self.selected.as_ref())
                .or(self.rows.first())
            {
                panes.push(*id);
            }
            if self.selected.is_some() {
                panes.push(self.reader);
            }
            if !panes.is_empty() {
                let current = if focus == Some(self.reader) {
                    panes.len() - 1
                } else if self.rows.iter().any(|(id, _)| Some(*id) == focus) {
                    1
                } else {
                    0
                };
                let next = if reverse {
                    (current + panes.len() - 1) % panes.len()
                } else {
                    (current + 1) % panes.len()
                };
                ctx.memory_mut(|memory| memory.request_focus(panes[next]));
            }
            return;
        }
        let Some((_, current)) = self.rows.iter().find(|(id, _)| Some(*id) == focus) else {
            return;
        };
        let step = ctx.input_mut(|input| {
            use navigation::Step;
            [
                (egui::Key::ArrowUp, Step::Previous),
                (egui::Key::ArrowDown, Step::Next),
                (egui::Key::Home, Step::First),
                (egui::Key::End, Step::Last),
            ]
            .into_iter()
            .find_map(|(key, step)| {
                input
                    .consume_key(egui::Modifiers::NONE, key)
                    .then_some(step)
            })
        });
        if let Some(step) = step {
            let keys = self
                .mailbox
                .triage(
                    &self.scope,
                    &self.search,
                    self.unread_only,
                    self.flagged_only,
                )
                .iter()
                .map(|m| m.key.clone())
                .collect::<Vec<_>>();
            if let Some(key) = navigation::destination(&keys, current, step) {
                if let Some((id, _)) = self.rows.iter().find(|(_, k)| k == &key) {
                    ctx.memory_mut(|memory| memory.request_focus(*id));
                }
                self.scroll_to = Some(key.clone());
                self.select(key);
            }
        }
    }
}
impl eframe::App for MadeMail {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        while let Some(command) = menus::next_command() {
            match command.as_str() {
                "all-inboxes" => {
                    self.scope = Scope::AllInboxes;
                    self.selected = None;
                }
                "copy" => ctx.input_mut(|input| input.events.push(egui::Event::Copy)),
                "select-all" => ctx.input_mut(|input| {
                    input.events.push(egui::Event::Key {
                        key: egui::Key::A,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers {
                            command: true,
                            mac_cmd: cfg!(target_os = "macos"),
                            ctrl: cfg!(not(target_os = "macos")),
                            ..Default::default()
                        },
                    })
                }),
                "accounts" if !self.composer.is_open() => self.accounts.open(&ctx),
                "compose" => self.compose(None),
                "reply" => self.compose(Some(compose::Mode::Reply)),
                "reply-all" => self.compose(Some(compose::Mode::ReplyAll)),
                "forward" => self.compose(Some(compose::Mode::Forward)),
                "toggle-read"
                    if !self.accounts.is_open()
                        && self.move_prompt.is_none()
                        && !self.composer.is_open() =>
                {
                    self.flag_selected(false)
                }
                "toggle-star"
                    if !self.accounts.is_open()
                        && self.move_prompt.is_none()
                        && !self.composer.is_open() =>
                {
                    self.flag_selected(true)
                }
                "move-folder" => self.prompt_move(),
                "refresh" => {
                    self.receiving.refresh(&self.scope);
                    self.status = "Refresh requested for the current mailbox.".into();
                }
                "about" => {
                    self.status =
                        "Made Mail · original Rust desktop evaluation · no Electron or webview"
                            .into()
                }
                _ => {}
            }
        }
        self.accounts.show(&ctx);
        for id in self.accounts.removed.drain(..) {
            self.receiving.remove(&id, &mut self.mailbox);
            self.selected = None;
        }
        if let Some((id, label)) = self.accounts.take_receive() {
            if self.sample {
                self.mailbox = Mailbox {
                    accounts: vec![],
                    messages: vec![],
                };
                self.sample = false;
            }
            self.selected = None;
            self.scope = Scope::AllInboxes;
            self.receiving.load_account(id, label);
        }
        if self.auto_refresh && !self.sample {
            let now = std::time::Instant::now();
            if now >= self.next_refresh {
                // Avoid interrupting reading, account settings, or interactive requests.
                if self.selected.is_none()
                    && !self.accounts.is_open()
                    && self.receiving.can_auto_refresh()
                {
                    self.receiving.refresh(&Scope::AllInboxes);
                    self.next_refresh = now + std::time::Duration::from_secs(300);
                } else {
                    self.next_refresh = now + std::time::Duration::from_secs(15);
                }
            }
            ctx.request_repaint_after(self.next_refresh.saturating_duration_since(now));
        }
        self.receiving
            .poll(&mut self.mailbox, &mut self.status, &ctx);
        if self
            .selected
            .as_ref()
            .is_some_and(|key| !self.mailbox.messages.iter().any(|m| &m.key == key))
        {
            self.selected = None;
        }

        if !self.accounts.is_open() && self.move_prompt.is_none() && !self.composer.is_open() {
            self.keyboard(&ctx);
        }
        self.folders.clear();
        self.rows.clear();
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("New Message / Draft…").clicked() {
                        self.compose(None);
                        ui.close();
                    }
                    if ui.button("Accounts…").clicked() {
                        self.accounts.open(&ctx);
                    }
                });
                ui.menu_button("Mailbox", |ui| {
                    if ui.button("Refresh Current Folder").clicked() {
                        self.receiving.refresh(&self.scope);
                    }
                });
                ui.menu_button("Message", |ui| {
                    if let Some(message) = self
                        .mailbox
                        .messages
                        .iter()
                        .find(|m| Some(&m.key) == self.selected.as_ref())
                    {
                        let enabled = !self.accounts.is_open()
                            && (self.sample
                                || self.receiving.flag_unavailable(&message.key).is_none());
                        let read = ui
                            .add_enabled(
                                enabled,
                                egui::Button::new(if message.unread {
                                    "Mark Read"
                                } else {
                                    "Mark Unread"
                                }),
                            )
                            .clicked();
                        let star = ui
                            .add_enabled(
                                enabled,
                                egui::Button::new(if message.flagged { "Unstar" } else { "Star" }),
                            )
                            .clicked();
                        let move_clicked = ui
                            .add_enabled(
                                !self.accounts.is_open()
                                    && self.receiving.move_unavailable(&message.key).is_none(),
                                egui::Button::new("Move to Folder…"),
                            )
                            .clicked();
                        let ready = !self.accounts.is_open()
                            && !self.composer.is_open()
                            && (self.sample
                                || self
                                    .receiving
                                    .reply
                                    .as_ref()
                                    .is_some_and(|(key, _)| key == &message.key));
                        for (label, mode) in [
                            ("Reply", compose::Mode::Reply),
                            ("Reply All", compose::Mode::ReplyAll),
                            ("Forward", compose::Mode::Forward),
                        ] {
                            if ui.add_enabled(ready, egui::Button::new(label)).clicked() {
                                self.compose(Some(mode));
                                ui.close();
                            }
                        }
                        if move_clicked {
                            self.prompt_move();
                            ui.close();
                        }
                        if read || star {
                            self.flag_selected(star);
                            ui.close();
                        }
                    } else {
                        ui.label("Choose a message.");
                    }
                });
                ui.menu_button("View", |ui| {
                    if ui.button("All Inboxes").clicked() {
                        self.scope = Scope::AllInboxes;
                        self.selected = None;
                    }
                });
            });
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.label(&self.status);
            if !self.receiving.action_status.is_empty() {
                ui.label(&self.receiving.action_status);
            }
        });
        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Made Mail");
                ui.separator();
                if ui.add_enabled(!self.composer.is_open() && !self.accounts.is_open(), egui::Button::new("New Message / Draft…")).clicked() { self.compose(None); }
                ui.label(if self.sample {
                    "Fictional sample"
                } else {
                    "Mail evaluation"
                });
                if !self.sample && ui.checkbox(&mut self.auto_refresh, "Auto-refresh inboxes (5 min)").on_hover_text("Session only. Refreshes loaded inboxes when idle; resets inbox pagination.").changed() {
                    self.next_refresh = std::time::Instant::now() + std::time::Duration::from_secs(300);
                }
            });
        });
        egui::Panel::left("folders")
            .default_size(220.0)
            .resizable(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(12.0);
                    let all = ui.selectable_label(
                        self.scope == Scope::AllInboxes,
                        self.mailbox
                            .navigation_label(&Scope::AllInboxes, "All Inboxes"),
                    );
                    self.folders.push(all.id);
                    if all.clicked() {
                        self.scope = Scope::AllInboxes;
                        self.selected = None;
                    }
                    ui.separator();
                    let mut load = None;
                    for account in &self.mailbox.accounts {
                        ui.label(&account.label);
                        let scope = Scope::Inbox(account.id.clone());
                        let inbox = ui.selectable_label(
                            self.scope == scope,
                            self.mailbox
                                .navigation_label(&scope, &format!("Inbox — {}", account.label)),
                        );
                        self.folders.push(inbox.id);
                        if inbox.clicked() {
                            self.scope = scope;
                            self.selected = None;
                            load = Some((account.id.clone(), "INBOX".to_owned()));
                        }
                        if let Some(folders) = self.receiving.folders.get(&account.id) {
                            for folder in folders
                                .iter()
                                .filter(|f| !f.path.eq_ignore_ascii_case("INBOX"))
                            {
                                let scope = Scope::Folder {
                                    account: account.id.clone(),
                                    path: folder.path.clone(),
                                };
                                let row = ui.add_enabled(
                                    folder.selectable,
                                    egui::Button::new(
                                        self.mailbox.navigation_label(&scope, &folder.label),
                                    )
                                    .selected(self.scope == scope),
                                );
                                if folder.selectable {
                                    self.folders.push(row.id);
                                }
                                if row.clicked() {
                                    self.scope = scope;
                                    self.selected = None;
                                    load = Some((account.id.clone(), folder.path.clone()));
                                }
                            }
                        }
                        ui.add_space(10.0);
                    }
                    if let Some((account, path)) = load {
                        self.receiving.folder(&account, &path);
                    }
                });
            });
        let mut opened = None;
        egui::Panel::left("messages")
            .default_size(320.0)
            .resizable(true)
            .show(ui, |ui| {
                ui.heading(match &self.scope {
                    Scope::Folder { path, .. } => path.as_str(),
                    _ => "Inbox",
                });
                let changed = ui
                    .add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text("Search loaded sender or subject"),
                    )
                    .changed();
                let unread_changed = ui.checkbox(&mut self.unread_only, "Unread only").changed();
                let flagged_changed = ui
                    .checkbox(&mut self.flagged_only, "Starred only")
                    .changed();
                let cleared = ui.button("Clear filters").clicked();
                if cleared {
                    self.search.clear();
                    self.unread_only = false;
                    self.flagged_only = false;
                }
                if changed || unread_changed || flagged_changed || cleared {
                    self.selected = None;
                }
                let count = self
                    .mailbox
                    .triage(
                        &self.scope,
                        &self.search,
                        self.unread_only,
                        self.flagged_only,
                    )
                    .len();
                ui.label(format!("{count} matching loaded messages"));
                if !self.sample && self.scope != Scope::AllInboxes {
                    let reason = self.receiving.older_unavailable(&self.scope);
                    let button =
                        ui.add_enabled(reason.is_none(), egui::Button::new("Load older messages"));
                    if let Some(reason) = reason {
                        button.on_disabled_hover_text(reason);
                        ui.label(reason);
                    } else if button.clicked() {
                        self.receiving.load_older(&self.scope);
                    }
                }
                if count == 0 {
                    ui.label("No matching loaded messages. Clear filters or load a folder.");
                }
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for message in self.mailbox.triage(
                        &self.scope,
                        &self.search,
                        self.unread_only,
                        self.flagged_only,
                    ) {
                        let mut title = format!(
                            "{}{}{}\n{}",
                            if message.flagged { "★ " } else { "" },
                            if message.unread { "Unread · " } else { "" },
                            message.sender,
                            message.subject
                        );
                        if self.scope == Scope::AllInboxes
                            && let Some(account) = self
                                .mailbox
                                .accounts
                                .iter()
                                .find(|a| a.id == message.key.account)
                        {
                            title.push_str(&format!("\n{}", account.label));
                        }
                        let row = ui
                            .push_id((&message.key.account, message.key.id), |ui| {
                                ui.selectable_label(
                                    self.selected.as_ref() == Some(&message.key),
                                    title,
                                )
                            })
                            .inner;
                        self.rows.push((row.id, message.key.clone()));
                        if row.has_focus() {
                            ui.memory_mut(|memory| {
                                memory.set_focus_lock_filter(
                                    row.id,
                                    egui::EventFilter {
                                        vertical_arrows: true,
                                        ..Default::default()
                                    },
                                )
                            });
                        }
                        if self.scroll_to.as_ref() == Some(&message.key) {
                            row.scroll_to_me(Some(egui::Align::Center));
                        }
                        if row.clicked() {
                            row.request_focus();
                            ui.memory_mut(|memory| {
                                memory.set_focus_lock_filter(
                                    row.id,
                                    egui::EventFilter {
                                        vertical_arrows: true,
                                        ..Default::default()
                                    },
                                )
                            });
                            opened = Some(message.key.clone());
                        }
                        ui.separator();
                    }
                });
            });
        self.scroll_to = None;
        if let Some(key) = opened {
            self.select(key);
        }
        let selected = self
            .mailbox
            .messages
            .iter()
            .find(|m| Some(&m.key) == self.selected.as_ref());
        let actionable = selected
            .is_some_and(|m| self.sample || self.receiving.flag_unavailable(&m.key).is_none())
            && !self.accounts.is_open()
            && !self.composer.is_open();
        self._menus.update_message(
            actionable,
            selected.is_some_and(|m| m.unread),
            selected.is_some_and(|m| m.flagged),
            !self.accounts.is_open()
                && self.move_prompt.is_none()
                && !self.composer.is_open()
                && selected.is_some_and(|m| self.receiving.move_unavailable(&m.key).is_none()),
            !self.accounts.is_open()
                && !self.composer.is_open()
                && self.move_prompt.is_none()
                && selected.is_some_and(|m| {
                    self.sample
                        || self
                            .receiving
                            .reply
                            .as_ref()
                            .is_some_and(|(key, _)| key == &m.key)
                }),
        );
        let mut flag_action = None;
        let mut move_action = false;
        let mut compose_action = None;
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(14.0);
            if let Some(message) = self
                .mailbox
                .messages
                .iter()
                .find(|m| Some(&m.key) == self.selected.as_ref())
            {
                self.reader =
                    egui::Id::unique(("reader-text", &message.key.account, message.key.id));
                ui.heading(&message.subject);
                ui.label(format!("From: {}", message.sender));
                if let Some(account) = self
                    .mailbox
                    .accounts
                    .iter()
                    .find(|a| a.id == message.key.account)
                {
                    ui.label(format!("Account: {} · {}", account.label, message.folder));
                }
                ui.separator();
                let reason = if self.accounts.is_open() {
                    Some("Close account settings first.")
                } else if self.sample {
                    None
                } else {
                    self.receiving.flag_unavailable(&message.key)
                };
                ui.horizontal_wrapped(|ui| {
                    let read = ui.add_enabled(
                        reason.is_none(),
                        egui::Button::new(if message.unread {
                            "Mark read"
                        } else {
                            "Mark unread"
                        }),
                    );
                    let star = ui.add_enabled(
                        reason.is_none(),
                        egui::Button::new(if message.flagged { "Unstar" } else { "Star" }),
                    );
                    if read.clicked() {
                        flag_action = Some(false);
                    }
                    if star.clicked() {
                        flag_action = Some(true);
                    }
                    if let Some(reason) = reason {
                        read.on_disabled_hover_text(reason);
                        star.on_disabled_hover_text(reason);
                    }
                    let move_reason = if self.accounts.is_open() {
                        Some("Close account settings first.")
                    } else {
                        self.receiving.move_unavailable(&message.key)
                    };
                    let button =
                        ui.add_enabled(move_reason.is_none(), egui::Button::new("Move to…"));
                    move_action = button.clicked();
                    if let Some(reason) = move_reason {
                        button.on_disabled_hover_text(reason);
                    }
                    let ready = !self.accounts.is_open()
                        && !self.composer.is_open()
                        && (self.sample
                            || self
                                .receiving
                                .reply
                                .as_ref()
                                .is_some_and(|(key, _)| key == &message.key));
                    for (label, mode) in [
                        ("Reply", compose::Mode::Reply),
                        ("Reply All", compose::Mode::ReplyAll),
                        ("Forward", compose::Mode::Forward),
                    ] {
                        if ui.add_enabled(ready, egui::Button::new(label)).clicked() {
                            compose_action = Some(mode);
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut body = message.body.as_str();
                    ui.add(
                        egui::TextEdit::multiline(&mut body)
                            .id(self.reader)
                            .desired_width(f32::INFINITY)
                            .desired_rows(20)
                            .frame(egui::Frame::NONE),
                    );
                });
            } else {
                ui.heading("Choose a message");
                ui.label(
                    "Choose a message, or use File → Add Account to save settings and load mail.",
                );
            }
        });
        if let Some(star) = flag_action {
            self.flag_selected(star);
        }
        if move_action {
            self.prompt_move();
        }
        if let Some(mode) = compose_action {
            self.compose(Some(mode));
        }
        self.move_dialog(&ctx);
        self.composer.show(&ctx);
        // Native menu clicks need servicing even when the window is otherwise idle.
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
}
fn main() -> eframe::Result {
    eframe::run_native(
        "Made Mail — Rust Evaluation",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1200.0, 760.0])
                .with_min_inner_size([800.0, 540.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(MadeMail::new(cc)?))),
    )
}

mod navigation;

mod accounts;

mod verify;

mod receive;

mod provider_presets;
