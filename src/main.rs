#![windows_subsystem = "windows"]
mod artifact;
mod attachments;
mod commands;
mod files;
mod ollama;
mod panel;
#[cfg(test)]
mod regression;
mod store;
mod terminal;
mod ui;

use eframe::egui::{self, Context};
use egui_commonmark::CommonMarkCache;
use ollama::Event;
use std::sync::mpsc::{Receiver, TryRecvError};
use store::{Chat, Message, Settings, Store};

struct App {
    use_memory: bool,
    file_memory: String,
    file_start: usize,
    file_limited: bool,
    attachment_task: Option<(u128, Receiver<Result<attachments::Attachment, String>>)>,
    engine: ollama::Engine,
    command_output: Option<String>,
    command_task: Option<Receiver<Result<String, String>>>,
    command_cursor: Option<usize>,
    slash_index: usize,
    slash_hidden: bool,
    workspace: Option<u128>,
    edit: Option<(u128, String)>,
    revision: Option<(u128, String)>,
    checkpoint: std::time::Instant,
    dirty: bool,
    repair: Option<String>,
    store: Store,
    settings: Settings,
    chats: Vec<Chat>,
    active: usize,
    models: Vec<String>,
    discovery: Option<Receiver<Result<Vec<String>, String>>>,
    stream: Option<ollama::Generation>,
    error: String,
    search: String,
    sidebar: bool,
    memory: Option<String>,
    rename: Option<String>,
    deleting: bool,
    focus: bool,
    cache: CommonMarkCache,
}

impl App {
    fn new(ctx: &Context, store: Store, settings: Settings, chats: Vec<Chat>) -> Self {
        let mut app = Self::new_offline(ctx, store, settings, chats);
        if app.settings.clear_legacy_profile() {
            app.save_settings();
        }
        app.discovery = Some(ollama::discover(ctx.clone()));
        app
    }
    fn new_offline(ctx: &Context, store: Store, settings: Settings, mut chats: Vec<Chat>) -> Self {
        if chats.is_empty() {
            chats.push(Chat::new());
        }
        ui::style(ctx, settings.dark);
        Self {
            use_memory: false,
            file_memory: String::new(),
            file_start: 0,
            file_limited: false,
            attachment_task: None,
            engine: Default::default(),
            command_output: None,
            command_task: None,
            command_cursor: None,
            slash_index: 0,
            slash_hidden: false,
            workspace: None,
            edit: None,
            revision: None,
            checkpoint: std::time::Instant::now(),
            dirty: false,
            repair: None,
            store,
            settings,
            chats,
            active: 0,
            models: Vec::new(),
            discovery: None,
            stream: None,
            error: String::new(),
            search: String::new(),
            sidebar: true,
            memory: None,
            rename: None,
            deleting: false,
            focus: true,
            cache: CommonMarkCache::default(),
        }
    }

    fn save(&mut self) {
        self.checkpoint = std::time::Instant::now();
        self.dirty = false;
        if let Err(e) = self.store.save(&self.chats[self.active]) {
            self.error = format!("Could not save chat. {e}");
        }
    }

    fn save_settings(&mut self) {
        if let Err(e) = self.store.settings(&self.settings) {
            self.error = format!("Could not save settings. {e}");
        }
    }

    fn select(&mut self, index: usize) {
        self.use_memory = false;
        if self.dirty {
            self.save();
        }
        for widget in self.chats[self.active]
            .messages
            .iter_mut()
            .flat_map(|m| &mut m.artifacts)
        {
            widget.suspend();
        }
        self.workspace = None;
        self.active = index;
        self.error.clear();
        self.focus = true;
        self.cache = CommonMarkCache::default();
    }

    fn new_chat(&mut self) {
        self.search.clear();
        if let Some(i) = self
            .chats
            .iter()
            .position(|c| c.messages.is_empty() && c.draft.is_empty() && c.draft_images.is_empty())
        {
            self.select(i);
        } else {
            self.chats.insert(0, Chat::new());
            self.select(0);
        }
    }

    fn send(&mut self, ctx: &Context) {
        if self.stream.is_some() {
            return;
        }
        let draft = self.chats[self.active].draft.trim().to_owned();
        if draft.starts_with('/') && !draft.starts_with("//") {
            self.chats[self.active].draft.clear();
            self.run_command(ctx, &draft);
            return;
        }
        if !self.models.contains(&self.settings.model)
            && (!self.chats[self.active].draft_images.is_empty()
                || (artifact::counter_range(&draft).is_none()
                    && artifact::calculator_source(&draft).is_none()))
        {
            return;
        }
        let chat = &mut self.chats[self.active];
        let content = chat.draft.trim().to_owned();
        if content.is_empty() && chat.draft_images.is_empty() {
            return;
        }
        chat.draft.clear();
        if chat.messages.is_empty() {
            chat.title = if content.is_empty() {
                "Image chat".into()
            } else {
                content
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(60)
                    .collect()
            };
        }
        let lower = content.to_lowercase();
        if lower.starts_with("remember that ") || lower.starts_with("remember: ") {
            let note = content.split_once(' ').unwrap().1;
            let note = note.strip_prefix("that ").unwrap_or(note);
            if !self.settings.memory.lines().any(|line| line == note) {
                if !self.settings.memory.is_empty() {
                    self.settings.memory.push('\n');
                }
                self.settings.memory.push_str(note);
                self.save_settings();
            }
        }
        let chat = &mut self.chats[self.active];
        let mut message = Message::new("user", content);
        message.images = std::mem::take(&mut chat.draft_images);
        chat.messages.push(message);
        self.generate(ctx);
    }

    fn generate(&mut self, ctx: &Context) {
        self.error.clear();
        let memory = if std::mem::take(&mut self.use_memory) {
            self.settings.memory.as_str()
        } else {
            ""
        };
        let chat = &mut self.chats[self.active];
        if chat.messages.last().is_some_and(|m| m.role == "assistant") {
            chat.messages.pop();
        }
        if let Some(user) = chat.messages.last()
            && user.role == "user"
            && user.images.is_empty()
            && let Some(source) = artifact::counter_source(&user.content)
                .or_else(|| artifact::calculator_source(&user.content))
        {
            let mut reply = Message::new("assistant", String::new());
            reply.append(&source);
            reply.parser.finish(&mut reply.artifacts);
            chat.messages.push(reply);
            self.save();
            self.focus = true;
            return;
        }
        if let Some(user) = chat.messages.last()
            && let Some(file) = files::requested(&user.content)
        {
            self.file_memory = memory.to_owned();
            let mut message = Message::new("assistant", String::new());
            message.file = Some(file);
            chat.messages.push(message);
            self.continue_file(ctx);
            self.save();
            return;
        }
        self.stream = Some(ollama::generate(
            ctx.clone(),
            &self.settings.model,
            &chat.messages,
            memory,
            self.settings.inference(),
            &self.engine,
        ));
        chat.messages.push(Message::new("assistant", String::new()));
        self.save();
        self.focus = true;
    }

    fn continue_file(&mut self, ctx: &Context) {
        let chat = &self.chats[self.active];
        self.file_start = chat.messages.last().unwrap().content.len();
        self.file_limited = false;
        self.error.clear();
        self.stream = Some(ollama::generate_file(
            ctx.clone(),
            &self.settings.model,
            &chat.messages,
            &self.file_memory,
            self.settings.inference(),
            &self.engine,
        ));
    }

    fn finish(&mut self, ctx: &egui::Context, result: Result<(), String>) {
        self.stream = None;
        if self.repair.is_none()
            && self.revision.is_none()
            && let Some(message) = self.chats[self.active].messages.last_mut()
            && let Some(file) = &mut message.file
        {
            let source = &mut message.content;
            if let Err(error) = result {
                self.error = error;
            } else {
                let added = &source[self.file_start..];
                if added.trim().is_empty()
                    || (self.file_start > 0
                        && (source[..self.file_start].ends_with(added) || file.restarted(added)))
                {
                    source.truncate(self.file_start);
                    self.error =
                        "The model stopped making progress. Resume the file to try again.".into();
                } else if !self.file_limited && file.valid(file.normalized(source)) {
                    let cleaned = file.normalized(source);
                    if cleaned.len() != source.len() {
                        *source = cleaned.to_owned();
                    }
                    file.complete = true;
                } else {
                    self.save();
                    self.continue_file(ctx);
                    return;
                }
            }
            self.file_memory.clear();
            self.save();
            self.focus = true;
            return;
        }
        if let Some(source) = self.repair.take() {
            if result.is_ok() && artifact::Artifact::new("ui", &source).is_ok() {
                let mut msg = Message::new("assistant", String::new());
                msg.append(&format!(":::ui\n{source}\n:::"));
                msg.parser.finish(&mut msg.artifacts);
                *self.chats[self.active].messages.last_mut().unwrap() = msg;
            } else {
                self.error =
                    "Unable to repair the artifact. Original source is available below.".into();
            }
            self.save();
            return;
        }
        if let Some((id, source)) = self.revision.take() {
            if let Err(e) = result {
                self.error = e;
                return;
            }
            let mut parser = artifact::Parser::default();
            let mut widgets = Vec::new();
            parser.feed(&source, &mut widgets);
            parser.finish(&mut widgets);
            if widgets.len() == 1
                && !parser
                    .parts
                    .iter()
                    .any(|p| matches!(p, artifact::Part::Invalid(..)))
            {
                if let Some(a) = self.chats[self.active]
                    .messages
                    .iter_mut()
                    .flat_map(|m| &mut m.artifacts)
                    .find(|a| a.id == id)
                    && let Err(e) = a.revise(widgets.remove(0))
                {
                    self.error = e;
                }
            } else {
                self.error = "Invalid revision. The previous version is still available.".into();
            }
            self.save();
            return;
        }
        let messages = &mut self.chats[self.active].messages;
        let diagram = messages
            .iter()
            .rfind(|m| m.role == "user")
            .and_then(|m| artifact::diagram_input::source(&m.content));
        if let Some(m) = messages.last_mut() {
            m.parser.finish(&mut m.artifacts);
            if result.is_ok()
                && m.artifacts.is_empty()
                && let Some(source) = diagram
            {
                m.append(&source);
                m.parser.finish(&mut m.artifacts);
            }
        }
        if result.is_ok()
            && let Some(m) = messages.last()
            && let [artifact::Part::Invalid(reason, source)] = m.parser.parts.as_slice()
            && m.content.trim_start().starts_with(":::ui")
            && source.len() < 6000
            && self.models.contains(&self.settings.model)
        {
            let prompt = format!(
                "Repair this UI. Error: {reason}. Original request: {}\nSource: {source}",
                messages
                    .iter()
                    .rev()
                    .nth(1)
                    .map(|m| m.content.chars().take(512).collect::<String>())
                    .unwrap_or_default()
            );
            self.repair = Some(String::new());
            self.stream = Some(ollama::structured(
                ctx.clone(),
                &self.settings.model,
                prompt,
                self.settings.inference(),
                &self.engine,
            ));
            return;
        }
        if messages
            .last()
            .is_some_and(|m| m.content.is_empty() && m.thinking.is_empty())
        {
            messages.pop();
        }
        if let Err(error) = result {
            self.error = error;
        }
        self.save();
        self.focus = true;
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some((id, rx)) = &self.attachment_task {
            match rx.try_recv() {
                Ok(result) => {
                    let id = *id;
                    self.attachment_task = None;
                    match result {
                        Ok(image) => {
                            if let Some(chat) = self
                                .chats
                                .iter_mut()
                                .find(|c| c.id == id && c.draft_images.len() < 2)
                            {
                                chat.draft_images.push(image);
                                if let Err(e) = self.store.save(chat) {
                                    self.error = e.to_string();
                                }
                            }
                        }
                        Err(e) if !e.is_empty() => self.error = e,
                        Err(_) => (),
                    }
                }
                Err(TryRecvError::Disconnected) => self.attachment_task = None,
                Err(TryRecvError::Empty) => (),
            }
        }
        if let Some(rx) = &self.command_task {
            match rx.try_recv() {
                Ok(result) => {
                    self.command_output = Some(result.unwrap_or_else(|e| e));
                    self.command_task = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.command_task = None;
                    self.command_output = Some("Ollama command disconnected.".into());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.discovery {
            match rx.try_recv() {
                Ok(result) => {
                    self.discovery = None;
                    match result {
                        Ok(models) => {
                            self.models = models;
                            if !self.models.contains(&self.settings.model) {
                                self.settings.model =
                                    self.models.first().cloned().unwrap_or_default();
                            }
                        }
                        Err(e) => self.error = format!("Ollama unavailable. {e}"),
                    }
                }
                Err(TryRecvError::Disconnected) => self.discovery = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        while let Some(rx) = &self.stream {
            match rx.try_recv() {
                Ok(Event::Thinking(text)) => {
                    if self.settings.show_thinking
                        && self.repair.is_none()
                        && self.revision.is_none()
                        && let Some(m) = self.chats[self.active].messages.last_mut()
                        && m.thinking.len() + text.len() <= 131072
                    {
                        m.thinking.push_str(&text);
                    }
                }
                Ok(Event::Stats(stats)) => {
                    if self.settings.terminal.verbose
                        && self.revision.is_none()
                        && self.repair.is_none()
                        && let Some(m) = self.chats[self.active].messages.last_mut()
                    {
                        m.stats = stats;
                    }
                }
                Ok(Event::Text(text)) => {
                    if self.repair.is_none()
                        && self.revision.is_none()
                        && let Some(message) = self.chats[self.active].messages.last_mut()
                        && message.file.is_some()
                    {
                        message.content.push_str(&text);
                        continue;
                    }
                    let length = if let Some(source) = &self.repair {
                        source.len()
                    } else if let Some((_, source)) = &self.revision {
                        source.len()
                    } else {
                        self.chats[self.active]
                            .messages
                            .last()
                            .map_or(0, |m| m.content.len())
                    };
                    if length.saturating_add(text.len()) > 1_048_576 {
                        self.finish(ctx, Err("Response exceeded the 1 MiB limit.".into()));
                        break;
                    }
                    if let Some(source) = &mut self.repair {
                        source.push_str(&text);
                    } else if let Some((_, source)) = &mut self.revision {
                        source.push_str(&text);
                    } else {
                        self.chats[self.active]
                            .messages
                            .last_mut()
                            .unwrap()
                            .append(&text);
                    }
                }
                Ok(Event::Limit) => self.file_limited = true,
                Ok(Event::Finished(result)) => self.finish(ctx, result),
                Err(TryRecvError::Disconnected) => {
                    self.finish(ctx, Err("Connection interrupted.".into()))
                }
                Err(TryRecvError::Empty) => break,
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.poll(ctx);
        self.draw(ctx);
        if self.dirty {
            if self.checkpoint.elapsed().as_millis() > 750 {
                self.save();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(750));
            }
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if self.stream.is_some() {
            self.finish(&egui::Context::default(), Err("Stopped".into()));
        }
        let chat = &self.chats[self.active];
        if !chat.draft.is_empty() || !chat.messages.is_empty() {
            self.save();
        }
        self.engine.shutdown();
    }
}

fn main() -> eframe::Result {
    if std::env::args().nth(1).as_deref() == Some("--artifact-worker") {
        artifact::sandbox::worker();
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(app_icon())
            .with_inner_size([1100., 760.])
            .with_min_inner_size([640., 480.]),
        ..Default::default()
    };
    eframe::run_native(
        "Amvelt Chats",
        options,
        Box::new(|cc| match Store::open() {
            Ok((store, settings, chats)) => {
                Ok(Box::new(App::new(&cc.egui_ctx, store, settings, chats)))
            }
            Err(e) => Ok(Box::new(ErrorScreen(e.to_string()))),
        }),
    )
}
fn app_icon() -> egui::IconData {
    let mut reader =
        png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/amvelt.png")))
            .read_info()
            .expect("Bundled icon");
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).expect("Bundled RGBA icon");
    egui::IconData {
        rgba,
        width: info.width,
        height: info.height,
    }
}

struct ErrorScreen(String);
impl eframe::App for ErrorScreen {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Unable to open Amvelt Chats");
            ui.label(&self.0);
        });
    }
}
