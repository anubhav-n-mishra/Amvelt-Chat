use crate::{App, ollama};
use eframe::egui::*;
use egui_commonmark::CommonMarkViewer;

const TEAL: Color32 = Color32::from_rgb(89, 49, 186);
const MINT: Color32 = Color32::from_rgb(198, 190, 255);

pub fn style(ctx: &Context, dark: bool) {
    let mut fonts = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/segoeui.ttf") {
        fonts
            .font_data
            .insert("Segoe".into(), FontData::from_owned(bytes).into());
        fonts
            .families
            .get_mut(&FontFamily::Proportional)
            .unwrap()
            .insert(0, "Segoe".into());
    }
    ctx.set_fonts(fonts);
    let mut style = Style::default();
    let v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    style.visuals = v;
    style.animation_time = 0.;
    let v = &mut style.visuals;
    v.text_cursor.blink = false;
    v.panel_fill = if dark {
        Color32::from_rgb(20, 20, 30)
    } else {
        Color32::from_rgb(251, 249, 255)
    };
    v.window_fill = v.panel_fill;
    v.extreme_bg_color = if dark {
        Color32::from_rgb(32, 32, 46)
    } else {
        Color32::WHITE
    };
    v.faint_bg_color = if dark {
        Color32::from_rgb(35, 34, 50)
    } else {
        Color32::from_rgb(237, 227, 254)
    };
    v.selection.bg_fill = if dark {
        Color32::from_rgb(60, 53, 100)
    } else {
        Color32::from_rgb(227, 212, 255)
    };
    v.selection.stroke = Stroke::new(1_f32, if dark { MINT } else { TEAL });
    v.hyperlink_color = v.selection.stroke.color;
    let foreground = if dark {
        Color32::from_rgb(248, 247, 255)
    } else {
        Color32::from_rgb(26, 25, 43)
    };
    let secondary = if dark {
        Color32::from_rgb(189, 186, 208)
    } else {
        Color32::from_rgb(75, 72, 100)
    };
    v.override_text_color = Some(foreground);
    v.weak_text_color = Some(secondary);
    v.widgets.noninteractive.fg_stroke.color = foreground;
    v.widgets.noninteractive.bg_stroke.color = if dark {
        Color32::from_rgb(94, 88, 119)
    } else {
        Color32::from_rgb(172, 167, 196)
    };
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
    ] {
        w.corner_radius = 9.into();
        w.fg_stroke.color = foreground;
    }
    v.widgets.inactive.weak_bg_fill = v.faint_bg_color;
    v.widgets.hovered.weak_bg_fill = v.selection.bg_fill;
    style.spacing.button_padding = vec2(11., 7.);
    style.spacing.item_spacing = vec2(8., 9.);
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(17.));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(16.));
    ctx.set_style(style);
}

fn primary(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).color(Color32::WHITE))
        .fill(TEAL)
        .corner_radius(10)
}
fn move_cursor_to_end(ctx: &Context, id: Id, draft: &str) {
    let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
    let cursor = text::CCursor::new(draft.chars().count());
    state
        .cursor
        .set_char_range(Some(text::CCursorRange::one(cursor)));
    state.store(ctx, id);
}

fn mark(ui: &mut Ui, size: f32) {
    let ctx = ui.ctx();
    let id = Id::new("amvelt-logo");
    let texture = ctx
        .data(|d| d.get_temp::<TextureHandle>(id))
        .unwrap_or_else(|| {
            let icon = crate::app_icon();
            let texture = ctx.load_texture(
                "Amvelt logo",
                ColorImage::from_rgba_unmultiplied(
                    [icon.width as usize, icon.height as usize],
                    &icon.rgba,
                ),
                TextureOptions::LINEAR,
            );
            ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
            texture
        });
    ui.image((texture.id(), Vec2::splat(size)));
}

impl App {
    pub fn draw(&mut self, ctx: &Context) {
        if let Some(id) = self.workspace {
            self.workspace(ctx, id);
            self.edit_dialog(ctx);
            self.command_dialog(ctx);
            return;
        }
        let busy = self.stream.is_some();
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::N))
            && !busy
            && self.memory.is_none()
        {
            self.new_chat();
        }
        if self.sidebar {
            SidePanel::left("history")
                .resizable(false)
                .exact_width(if ctx.screen_rect().width() < 760. {
                    196.
                } else {
                    254.
                })
                .frame(
                    Frame::new()
                        .fill(ctx.style().visuals.faint_bg_color)
                        .inner_margin(16),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        mark(ui, 32.);
                        ui.label(
                            RichText::new("Amvelt Chats")
                                .size(if ctx.screen_rect().width() < 760. {
                                    17.
                                } else {
                                    21.
                                })
                                .strong(),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("‹").on_hover_text("Hide sidebar").clicked() {
                                self.sidebar = false;
                            }
                        });
                    });
                    ui.add_space(12.);
                    if ui
                        .add_enabled(
                            !busy,
                            primary("+  New chat").min_size(vec2(ui.available_width(), 38.)),
                        )
                        .clicked()
                    {
                        self.new_chat();
                    }
                    ui.add(
                        TextEdit::singleline(&mut self.search)
                            .hint_text("Search conversations")
                            .desired_width(f32::INFINITY)
                            .margin(Margin::same(9)),
                    );
                    ui.add_space(8.);
                    ui.label(RichText::new("Conversations").small().weak());
                    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                        if ui
                            .button(if self.settings.dark {
                                "Light mode"
                            } else {
                                "Dark mode"
                            })
                            .clicked()
                        {
                            self.settings.dark = !self.settings.dark;
                            style(ctx, self.settings.dark);
                            self.save_settings();
                        }
                        if ui.button("Personal memory").clicked() {
                            self.memory = Some(self.settings.memory.clone());
                        }
                        if ui
                            .checkbox(&mut self.settings.reduced_motion, "Reduced motion")
                            .changed()
                        {
                            self.save_settings();
                        }
                        ui.separator();
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ScrollArea::vertical().show(ui, |ui| {
                                let query = self.search.to_lowercase();
                                let mut selected = None;
                                for (index, chat) in self.chats.iter().enumerate() {
                                    if chat.messages.is_empty() && chat.draft.is_empty() {
                                        continue;
                                    }
                                    if !query.is_empty()
                                        && !chat.title.to_lowercase().contains(&query)
                                        && !chat
                                            .messages
                                            .iter()
                                            .any(|m| m.content.to_lowercase().contains(&query))
                                    {
                                        continue;
                                    }
                                    let item = Button::new(&chat.title)
                                        .selected(index == self.active)
                                        .truncate()
                                        .min_size(vec2(ui.available_width(), 34.));
                                    if ui
                                        .add_enabled(!busy, item)
                                        .on_hover_text(&chat.title)
                                        .clicked()
                                    {
                                        selected = Some(index);
                                    }
                                }
                                if let Some(i) = selected {
                                    self.select(i);
                                }
                            });
                        });
                    });
                });
        }
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(16),
            )
            .show(ctx, |ui| {
                self.header(ui);
                ui.add_space(5.);
                ui.separator();
                ui.vertical_centered(|ui| {
                    let width = ui.available_width().min(780.);
                    let height = ui.available_height();
                    ui.allocate_ui_with_layout(
                        vec2(width, height),
                        Layout::top_down(Align::Min),
                        |ui| {
                            let composer = if self.error.is_empty() { 166. } else { 195. }
                                + if self.chats[self.active].draft_images.is_empty() {
                                    0.
                                } else {
                                    36.
                                };
                            ui.allocate_ui_with_layout(
                                vec2(width, (height - composer).max(80.)),
                                Layout::top_down(Align::Min),
                                |ui| self.history(ui),
                            );
                            if !self.error.is_empty() {
                                ui.add(
                                    Label::new(
                                        RichText::new(&self.error)
                                            .color(ui.visuals().error_fg_color),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&self.error);
                            }
                            self.composer(ui);
                        },
                    );
                });
            });
        self.dialogs(ctx);
        self.edit_dialog(ctx);
        self.command_dialog(ctx);
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if !self.sidebar && ui.button("☰").on_hover_text("Show sidebar").clicked() {
                self.sidebar = true;
            }
            let busy = self.stream.is_some();
            let ready = self.models.contains(&self.settings.model);
            let label = if self.discovery.is_some() {
                "Connecting…"
            } else if ready {
                &self.settings.model
            } else {
                "No local models"
            };
            let label = label.to_owned();
            let mut changed = false;
            ui.add_enabled_ui(!busy, |ui| {
                ComboBox::from_id_salt("models")
                    .width(165.)
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for name in &self.models {
                            changed |= ui
                                .selectable_value(&mut self.settings.model, name.clone(), name)
                                .changed();
                        }
                    });
                if ui
                    .button("↻")
                    .on_hover_text("Refresh Ollama models")
                    .clicked()
                    && self.discovery.is_none()
                {
                    self.error.clear();
                    self.discovery = Some(ollama::discover(ui.ctx().clone()));
                }
            });
            if changed {
                self.save_settings();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(!busy, Button::new("•••")).clicked() {
                    self.rename = Some(self.chats[self.active].title.clone());
                }
                if ui.button("Memory").clicked() {
                    self.memory = Some(self.settings.memory.clone());
                }
                if ui.available_width() > 95. {
                    ui.menu_button("Resources", |ui| {
                        ui.strong("Context window");
                        ui.label("Larger windows use more memory.");
                        for (size, label) in [
                            (2048, "2K · Low memory"),
                            (4096, "4K · Balanced"),
                            (8192, "8K · Long context"),
                        ] {
                            if ui
                                .add_enabled(
                                    !busy,
                                    Button::new(label).selected(self.settings.context == size),
                                )
                                .clicked()
                            {
                                self.settings.context = size;
                                self.save_settings();
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui
                            .checkbox(
                                &mut self.settings.show_thinking,
                                "Show local model thinking",
                            )
                            .changed()
                        {
                            self.save_settings();
                        }
                        if ui
                            .add_enabled(
                                !busy,
                                Checkbox::new(
                                    &mut self.settings.prefer_gpu,
                                    "Prefer full GPU offload",
                                ),
                            )
                            .changed()
                        {
                            self.save_settings();
                        }
                        ui.label("Model stays loaded until you close Amvelt Chats.");
                    });
                }
            });
        });
    }

    fn composer(&mut self, ui: &mut Ui) {
        let busy = self.stream.is_some();
        let ready = self.models.contains(&self.settings.model);
        let mut send = false;
        let mut changed = false;
        let mut stop = false;
        let mut retry = false;
        let mut attach = false;
        let dropped = ui
            .ctx()
            .input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone()));
        let can_attach = ready
            && !busy
            && self.attachment_task.is_none()
            && self.chats[self.active].draft_images.len() < 2;
        let chat = &mut self.chats[self.active];
        let id = Id::new(("draft", chat.id));
        let composer = Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .stroke(Stroke::new(
                1_f32,
                ui.visuals().widgets.noninteractive.bg_stroke.color,
            ))
            .corner_radius(19)
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_max_height(156.);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    if self.focus
                        && self.memory.is_none()
                        && self.rename.is_none()
                        && !self.deleting
                    {
                        ui.memory_mut(|m| m.request_focus(id));
                        self.focus = false;
                    }
                    if !busy
                        && ui.memory(|m| m.has_focus(id))
                        && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
                    {
                        let items = crate::terminal::suggestions(&chat.draft);
                        if !self.slash_hidden
                            && let Some((cmd, _)) =
                                items.get(self.slash_index.min(items.len().saturating_sub(1)))
                            && *cmd != chat.draft.trim()
                        {
                            chat.draft = crate::terminal::insertion(cmd);
                            move_cursor_to_end(ui.ctx(), id, &chat.draft);
                            self.slash_hidden = true;
                            changed = true;
                        } else {
                            send = true;
                        }
                    }
                    if !busy && !self.slash_hidden && ui.memory(|m| m.has_focus(id)) {
                        let items = crate::terminal::suggestions(&chat.draft);
                        if !items.is_empty() {
                            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                                self.slash_hidden = true;
                            }
                            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                                self.slash_index = (self.slash_index + 1) % items.len();
                            }
                            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                                self.slash_index =
                                    (self.slash_index + items.len() - 1) % items.len();
                            }
                            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
                                chat.draft = crate::terminal::insertion(
                                    items[self.slash_index.min(items.len() - 1)].0,
                                );
                                move_cursor_to_end(ui.ctx(), id, &chat.draft);
                                self.slash_hidden = true;
                                changed = true;
                            }
                        }
                    }
                    if !busy && ui.memory(|m| m.has_focus(id)) {
                        let recent = &self.settings.terminal.recent;
                        let up = ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::ArrowUp));
                        let down = ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::ArrowDown));
                        if !recent.is_empty() && (up || down) {
                            let at = self.command_cursor.unwrap_or(recent.len());
                            let next = if up {
                                at.saturating_sub(1)
                            } else {
                                (at + 1).min(recent.len())
                            };
                            chat.draft = recent.get(next).cloned().unwrap_or_default();
                            self.command_cursor = Some(next);
                        }
                    }
                    ScrollArea::vertical()
                        .auto_shrink([false, true])
                        .max_height(54.)
                        .show(ui, |ui| {
                            let input = ui.add(
                                TextEdit::multiline(&mut chat.draft)
                                    .id(id)
                                    .frame(false)
                                    .desired_rows(2)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("Message your local model…"),
                            );
                            if input.changed() {
                                changed = true;
                                self.slash_hidden = false;
                                self.slash_index = 0;
                            }
                        });
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if busy {
                                stop = ui.add(primary("■  Stop")).clicked();
                            } else {
                                send |= ui
                                    .add_enabled(
                                        (ready
                                            || chat.draft.trim_start().starts_with('/')
                                            || (chat.draft_images.is_empty()
                                                && (crate::artifact::counter_range(&chat.draft)
                                                    .is_some()
                                                    || crate::artifact::calculator_source(
                                                        &chat.draft,
                                                    )
                                                    .is_some())))
                                            && (!chat.draft.trim().is_empty()
                                                || !chat.draft_images.is_empty()),
                                        primary("↑  Send"),
                                    )
                                    .clicked();
                                if !chat.messages.is_empty() {
                                    retry =
                                        ui.add_enabled(ready, Button::new("Regenerate")).clicked();
                                }
                            }
                            attach = ui
                                .add_enabled(can_attach, Button::new("Attach file"))
                                .on_hover_text("PDF, text, PNG or JPEG")
                                .clicked();
                            if ui.available_width() > 110. {
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    if self.settings.memory.trim().is_empty(){
                                        if ui.small_button("+ Add memory").clicked(){self.memory=Some(self.settings.memory.clone());}
                                    }else{
                                        if ui.add_enabled(!busy,Button::new("Use memory once").selected(self.use_memory))
                                            .on_hover_text("Include your saved notes with the next request only.")
                                            .clicked(){self.use_memory = !self.use_memory;}
                                    }
                                });
                            }
                        });
                    });
                });
            });
        let items = crate::terminal::suggestions(&chat.draft);
        if !busy && !self.slash_hidden && !items.is_empty() {
            let rect = composer.response.rect;
            let mut selected = None;
            let index = self.slash_index.min(items.len() - 1);
            let ctx = ui.ctx();
            Area::new(Id::new(("slash", chat.id)))
                .order(Order::Foreground)
                .pivot(Align2::LEFT_BOTTOM)
                .fixed_pos(rect.left_top() - vec2(0., 8.))
                .show(ctx, |ui| {
                    Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width((rect.width() - 16.).clamp(160., 420.));
                        ui.label(RichText::new("Commands").strong());
                        ScrollArea::vertical()
                            .max_height((rect.top() - 120.).clamp(90., 240.))
                            .show(ui, |ui| {
                                for (i, (command, description)) in items.iter().enumerate() {
                                    let row = ui.add_sized(
                                        [ui.available_width(), 29.],
                                        Button::new(format!("{command}   {description}"))
                                            .selected(i == index)
                                            .truncate(),
                                    );
                                    if i == index && !ui.clip_rect().contains_rect(row.rect) {
                                        row.scroll_to_me(None);
                                    }
                                    if row.clicked() {
                                        selected = Some(*command);
                                    }
                                }
                            });
                        ui.weak("↑ ↓ Select  ·  Tab Complete  ·  Esc Close");
                    });
                });
            if let Some(command) = selected {
                chat.draft = crate::terminal::insertion(command);
                move_cursor_to_end(ui.ctx(), id, &chat.draft);
                self.slash_hidden = true;
                self.focus = true;
                changed = true;
            }
        }
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new("Enter to send   ·   Shift + Enter for a new line")
                    .size(13.)
                    .weak(),
            );
        });
        if !chat.draft_images.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let mut remove = None;
                for (index, image) in chat.draft_images.iter().enumerate() {
                    if ui
                        .small_button(format!(
                            "{} ×",
                            image.name.chars().take(24).collect::<String>()
                        ))
                        .on_hover_text(&image.name)
                        .clicked()
                    {
                        remove = Some(index);
                    }
                }
                if let Some(index) = remove {
                    chat.draft_images.remove(index);
                    changed = true;
                }
            });
        }
        if can_attach && (attach || dropped.is_some()) {
            let (tx, rx) = std::sync::mpsc::channel();
            self.attachment_task = Some((chat.id, rx));
            let engine = self.engine.clone();
            let model = self.settings.model.clone();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let result = match dropped {
                    Some(path) => crate::attachments::read(&path),
                    None => crate::attachments::pick(),
                }
                .and_then(|file| {
                    if file.kind.is_image() && !engine.vision(&model)? {
                        return Err(format!(
                            "{model} does not advertise vision support. Select a vision model."
                        ));
                    }
                    Ok(file)
                });
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        }
        if stop {
            self.finish(ui.ctx(), Err("Stopped".into()));
        }
        if send {
            self.send(ui.ctx());
        } else if retry {
            self.generate(ui.ctx());
        } else if changed && !busy {
            self.save();
        }
        if self.error.is_empty() && !ready && self.discovery.is_none() {
            ui.label("Install a model with ollama pull, then refresh. Type /help for commands.");
        }
    }

    fn history(&mut self, ui: &mut Ui) {
        let chat = &mut self.chats[self.active];
        let mut actions = crate::panel::Actions::default();
        let streaming = self.stream.is_some() && self.revision.is_none();
        let message_count = chat.messages.len();
        let mut resume = false;
        if chat.messages.is_empty() {
            ui.add_space(ui.available_height() * 0.25);
            ui.vertical_centered(|ui| {
                mark(ui, 54.);
                ui.add_space(9.);
                ui.label(RichText::new("What’s on your mind?").size(30.).strong());
                ui.label(RichText::new("Your conversations stay on this device.").weak());
            });
            return;
        }
        ScrollArea::vertical()
            .id_salt(chat.id)
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, message) in chat.messages.iter_mut().enumerate() {
                    ui.push_id(i, |ui| {
                        ui.add_space(12.);
                        if message.role == "user" {
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                Frame::new()
                                    .fill(ui.visuals().selection.bg_fill)
                                    .inner_margin(13)
                                    .corner_radius(16)
                                    .show(ui, |ui| {
                                        ui.set_max_width(ui.available_width() * 0.79);
                                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                            ui.label(&message.content);
                                            for image in &message.images {
                                                ui.weak(format!(
                                                    "{} · {}",
                                                    image.kind.label(),
                                                    image.name
                                                ));
                                            }
                                        });
                                    });
                            });
                        } else {
                            ui.horizontal(|ui| {
                                mark(ui, 23.);
                                ui.label(RichText::new("Amvelt").strong());
                            });
                            let active =
                                streaming && i + 1 == message_count && self.repair.is_none();
                            if self.settings.show_thinking && !message.thinking.is_empty() {
                                CollapsingHeader::new(if active && message.content.is_empty() {
                                    "Local model is thinking…"
                                } else {
                                    "Local model thinking"
                                })
                                .id_salt("think")
                                .show(ui, |ui| {
                                    ScrollArea::vertical().max_height(180.).show(ui, |ui| {
                                        ui.label(&message.thinking);
                                    });
                                });
                            }
                            if let Some(file) = &message.file {
                                let last = i + 1 == message_count;
                                Frame::new()
                                    .fill(ui.visuals().faint_bg_color)
                                    .inner_margin(14)
                                    .corner_radius(12)
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(RichText::new(&file.name).strong().size(18.));
                                            ui.weak(format!("{} bytes", message.content.len()));
                                            if active {
                                                ui.label("Writing…");
                                            } else if !file.complete {
                                                ui.weak("Incomplete");
                                                if last
                                                    && self.stream.is_none()
                                                    && self.models.contains(&self.settings.model)
                                                    && ui.button("Resume").clicked()
                                                {
                                                    resume = true;
                                                }
                                            }
                                            if !active
                                                && !message.content.is_empty()
                                                && ui
                                                    .add(primary(if file.complete {
                                                        "Save As…"
                                                    } else {
                                                        "Save draft…"
                                                    }))
                                                    .clicked()
                                            {
                                                let result = crate::files::destination(&file.name)
                                                    .and_then(|dest| {
                                                        let Some(path) = dest else {
                                                            return Ok(None);
                                                        };
                                                        let bytes = file
                                                            .bytes(&message.content)
                                                            .map_err(|e| e.to_string())?;
                                                        std::fs::write(&path, bytes)
                                                            .map_err(|e| e.to_string())?;
                                                        Ok(Some(path.display().to_string()))
                                                    });
                                                match result {
                                                    Ok(Some(path)) => {
                                                        self.command_output =
                                                            Some(format!("Saved {path}"))
                                                    }
                                                    Err(e) => self.error = e,
                                                    Ok(None) => (),
                                                }
                                            }
                                        });
                                        if !message.content.is_empty() {
                                            ui.collapsing("Preview", |ui| {
                                                ScrollArea::vertical().max_height(250.).show(
                                                    ui,
                                                    |ui| {
                                                        ui.monospace(
                                                            message
                                                                .content
                                                                .chars()
                                                                .take(3000)
                                                                .collect::<String>(),
                                                        );
                                                    },
                                                );
                                            });
                                        }
                                    });
                                return;
                            }
                            if !active {
                                message.hydrate();
                            }
                            if message.content.is_empty() {
                                if active && message.thinking.is_empty() {
                                    ui.weak("Starting model…");
                                }
                            } else {
                                for (index, part) in message.parser.parts.iter().enumerate() {
                                    ui.push_id(index, |ui| match part {
                                        crate::artifact::Part::Text(text) => {
                                            if active {
                                                if self.settings.terminal.wordwrap {
                                                    ui.label(text);
                                                } else {
                                                    ScrollArea::horizontal().show(ui, |ui| {
                                                        ui.add(
                                                            Label::new(text)
                                                                .wrap_mode(TextWrapMode::Extend),
                                                        );
                                                    });
                                                }
                                            } else {
                                                CommonMarkViewer::new().show(
                                                    ui,
                                                    &mut self.cache,
                                                    text,
                                                );
                                            }
                                        }
                                        crate::artifact::Part::Invalid(error, source) => {
                                            crate::panel::fallback(ui, error, source)
                                        }
                                        crate::artifact::Part::Widget(index) => {
                                            let widget = &mut message.artifacts[*index];
                                            let key = ui.id().with((
                                                "artifact-size",
                                                widget.id,
                                                widget.current,
                                            ));
                                            let height =
                                                ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(160.);
                                            if ui.is_rect_visible(Rect::from_min_size(
                                                ui.cursor().min,
                                                vec2(ui.available_width(), height),
                                            )) {
                                                let response = ui.scope(|ui| {
                                                    actions.panel(
                                                        ui,
                                                        widget,
                                                        &self.store.root,
                                                        false,
                                                        self.stream.is_some(),
                                                        self.settings.reduced_motion,
                                                    )
                                                });
                                                ui.data_mut(|d| {
                                                    d.insert_temp(
                                                        key,
                                                        response.response.rect.height(),
                                                    )
                                                });
                                            } else {
                                                widget.suspend();
                                                ui.allocate_space(vec2(
                                                    ui.available_width(),
                                                    height,
                                                ));
                                            }
                                        }
                                    });
                                }
                                if self.repair.is_some() && i + 1 == message_count {
                                    ui.horizontal(|ui| {
                                        ui.weak("Repairing interactive artifact…");
                                    });
                                }
                                if message.parser.pending() {
                                    ui.horizontal(|ui| {
                                        ui.weak("Preparing interactive artifact…");
                                    });
                                } else if !message.parser.tail.is_empty() {
                                    ui.label(&message.parser.tail);
                                }
                                if !active && ui.small_button("Copy").clicked() {
                                    ui.ctx().copy_text(message.content.clone());
                                }
                                if !message.stats.is_empty() {
                                    ui.weak(&message.stats);
                                }
                            }
                        }
                    });
                }
                ui.add_space(8.);
            });
        self.dirty |= actions.changed;
        if actions.open.is_some() {
            for widget in chat.messages.iter_mut().flat_map(|m| &mut m.artifacts) {
                if Some(widget.id) != actions.open {
                    widget.suspend();
                }
            }
            self.workspace = actions.open;
        }
        if actions.edit.is_some() {
            self.edit = actions.edit;
        }
        if resume {
            self.continue_file(ui.ctx());
        }
    }

    fn dialogs(&mut self, ctx: &Context) {
        if let Some(mut text) = self.memory.take() {
            let screen = ctx.screen_rect();
            let save = ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::S));
            let cancel = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
            let modal = Modal::new(Id::new("memory")).show(ctx, |ui| {
                ui.set_width((screen.width() - 48.).min(620.));
                ui.heading("Personal memory");
                ui.label("Notes stay on this PC. Select Use memory once to include them in your next request.");
                let height = (screen.height() - 190.).clamp(90., 560.);
                ScrollArea::vertical()
                    .id_salt("memory-editor")
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add(
                            TextEdit::multiline(&mut text)
                                .desired_rows(7)
                                .desired_width(f32::INFINITY)
                                .hint_text("Your name, preferences, projects…"),
                        );
                    });
                ui.horizontal(|ui| {
                    let save = ui.add(primary("Save")).on_hover_text("Ctrl+S").clicked() || save;
                    let cancel = ui.button("Cancel").on_hover_text("Esc").clicked() || cancel;
                    (save, cancel)
                })
                .inner
            });
            let (save, cancel) = modal.inner;
            if save && !cancel {
                self.settings.memory = text.trim().into();
                self.save_settings();
            } else if !cancel && !modal.should_close() {
                self.memory = Some(text);
            }
            self.focus = self.memory.is_none();
        }
        if let Some(mut title) = self.rename.take() {
            let modal = Modal::new(Id::new("rename")).show(ctx, |ui| {
                ui.heading("Conversation");
                ui.text_edit_singleline(&mut title);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!title.trim().is_empty(), primary("Rename"))
                        .clicked()
                    {
                        self.chats[self.active].title = title.trim().into();
                        self.save();
                        return true;
                    }
                    if ui.button("Delete…").clicked() {
                        self.deleting = true;
                        return true;
                    }
                    ui.button("Cancel").clicked()
                })
                .inner
            });
            if !modal.inner && !modal.should_close() {
                self.rename = Some(title);
            }
        }
        if self.deleting {
            let modal = Modal::new(Id::new("delete")).show(ctx, |ui| {
                ui.heading("Delete this conversation?");
                ui.label(&self.chats[self.active].title);
                ui.horizontal(|ui| {
                    if ui.button("Delete").clicked() {
                        match self.store.delete(&self.chats[self.active]) {
                            Ok(()) => {
                                self.chats.remove(self.active);
                                self.new_chat();
                            }
                            Err(e) => self.error = e.to_string(),
                        }
                        return true;
                    }
                    ui.button("Cancel").clicked()
                })
                .inner
            });
            self.deleting = !modal.inner && !modal.should_close();
        }
    }
}
