use crate::{App, Chat, ollama};
use eframe::egui::{Context, ViewportCommand};
use std::{
    fs::{self, File},
    path::PathBuf,
};

pub const HELP: &str = "Commands\n\n/help or /? [set|show|shortcuts]\n/clear — start a new chat and clear the active context\n/load MODEL or /load NAME.json\n/save MODEL or /save NAME.json\n/show info|license|modelfile|parameters|system|template\n/set think [auto|true|false|low|medium|high], /set nothink\n/set system TEXT, /set parameter NAME VALUE\n/set format json, /set noformat\n/set history|nohistory|wordwrap|nowordwrap|verbose|quiet\n/bye or /exit\n\n/save and /load JSON use the Sessions folder inside the app data folder.";
pub const SET_HELP: &str = "/set think [auto|true|false|low|medium|high]\n/set nothink\n/set system TEXT\n/set parameter NAME VALUE\n/set format json / /set noformat\n/set history / /set nohistory\n/set wordwrap / /set nowordwrap\n/set verbose / /set quiet";
pub const SHOW_HELP: &str = "/show info|license|modelfile|parameters|system|template";
pub const SHORTCUTS: &str = "Enter to send · Shift+Enter for a new line\nCtrl+N starts a new chat\nCtrl+Up or Ctrl+Down recalls a saved slash command";

fn split(s: &str) -> (&str, &str) {
    s.split_once(char::is_whitespace)
        .map_or((s, ""), |(a, b)| (a, b.trim()))
}
fn name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        && s != "."
        && s != ".."
}
impl App {
    pub fn run_command(&mut self, ctx: &Context, line: &str) {
        let (command, args) = split(line);
        if self.settings.terminal.history && !(command == "/set" && split(args).0 == "system") {
            let recent = &mut self.settings.terminal.recent;
            if recent.last().is_none_or(|s| s != line) && line.len() <= 512 {
                recent.push(line.into());
                if recent.len() > 50 {
                    recent.remove(0);
                }
                self.save_settings();
            }
        }
        self.command_cursor = None;
        self.error.clear();
        let result: Result<Option<String>, String> = (|| {
            match command{
                "/help"|"/?"=>Ok(Some(match args{"set"|"/set"=>SET_HELP,"show"|"/show"=>SHOW_HELP,"shortcut"|"shortcuts"=>SHORTCUTS,_=>HELP}.into())),
                "/clear"=>{self.new_chat();Ok(None)}
                "/file"=>{
                    if args.is_empty(){return Err("Use /file NAME.ext followed by a description.".into())}
                    if !self.models.contains(&self.settings.model){return Err("Select a local model first.".into())}
                    self.chats[self.active].draft=format!("Generate a file {args}");
                    self.send(ctx);
                    Ok(None)
                }
                "/bye"|"/exit"=>{ctx.send_viewport_cmd(ViewportCommand::Close);Ok(None)}
                "/set"=>{
                    let (option,value)=split(args);
                    if option.is_empty(){return Ok(Some(SET_HELP.into()))}
                    self.settings.terminal.set(option,value)?;
                    if option=="nothink"{self.settings.show_thinking=false;}
                    if option=="think"{self.settings.show_thinking=true;}
                    self.save_settings();
                    Ok(Some(format!("Updated {option}.")))
                }
                "/show"=>{
                    if args.is_empty(){return Ok(Some(SHOW_HELP.into()))}
                    if !["info","license","modelfile","parameters","system","template"].contains(&args){return Err(SHOW_HELP.into())}
                    if self.settings.model.is_empty(){return Err("Select an installed model first.".into())}
                    self.command_task=Some(ollama::show(ctx.clone(),self.settings.model.clone(),args.into(),self.engine.clone()));
                    Ok(Some("Reading model information…".into()))
                }
                "/load"=>{
                    if args.is_empty(){return Err("Use /load MODEL or /load NAME.json.".into())}
                    if let Some(model)=self.models.iter().find(|m|m.as_str()==args || m.strip_suffix(":latest")==Some(args)){
                        self.settings.model=model.clone();self.save_settings();return Ok(Some(format!("Selected {}.",self.settings.model)))
                    }
                    let path=self.session_path(args)?;
                    let file=File::open(&path).map_err(|e|format!("{} ({e})",path.display()))?;
                    if file.metadata().map_err(|e|e.to_string())?.len()>16*1024*1024{return Err("Session exceeds 16 MiB.".into())}
                    let value:serde_json::Value=serde_json::from_reader(file).map_err(|e|e.to_string())?;
                    let mut chat=if value.get("id").is_some(){serde_json::from_value::<Chat>(value).map_err(|e|e.to_string())?}
                        else{let mut chat=Chat::new();chat.title=args.into();chat.messages=serde_json::from_value(value.get("messages").cloned().unwrap_or(value)).map_err(|e|e.to_string())?;chat};
                    if chat.messages.iter().flat_map(|m|&m.artifacts).any(|a|a.current>=a.versions.len()||a.versions.len()>16){return Err("Invalid artifact version.".into())}
                    if self.dirty{self.save();}
                    chat.id=Chat::new().id;
                    self.chats.insert(0,chat);self.select(0);self.save();
                    Ok(None)
                }
                "/save"=>{
                    if args.is_empty(){return Err("Use /save MODEL or /save NAME.json.".into())}
                    if args.ends_with(".json"){
                        let path=self.session_path(args)?;
                        let file=File::create_new(&path).map_err(|e|format!("{} ({e})",path.display()))?;
                        serde_json::to_writer(file,&self.chats[self.active]).map_err(|e|e.to_string())?;
                        return Ok(Some(format!("Saved {}",path.display())))
                    }
                    if !name(args)||self.settings.model.is_empty(){return Err("Use a new local model name and select a source model first.".into())}
                    let messages=&self.chats[self.active].messages;
                    let mut request=serde_json::json!({"model":args,"from":self.settings.model,"stream":false,
                        "messages":messages.iter().map(|m|serde_json::json!({"role":m.role,"content":m.content})).collect::<Vec<_>>(),
                        "parameters":self.settings.terminal.parameters});
                    if !self.settings.terminal.system.is_empty(){request["system"]=serde_json::json!(self.settings.terminal.system);}
                    self.command_task=Some(ollama::save_model(ctx.clone(),request,self.engine.clone()));
                    Ok(Some("Saving local model…".into()))
                }
                "/list"=>{self.discovery=Some(ollama::discover(ctx.clone()));Ok(Some(self.models.join("\n")))}
                "/think"|"/no_think"|"/no-think"=>{
                    self.settings.terminal.think=Some(serde_json::json!(command=="/think"));
                    self.settings.show_thinking=command=="/think";
                    self.save_settings();
                    Ok(Some(if command=="/think"{"Thinking enabled."}else{"Thinking disabled."}.into()))
                }
                _=>Err("Unknown command. Type /help for available commands, or start with // to send literal slash text.".into())
            }
        })();
        match result {
            Ok(text) => self.command_output = text,
            Err(e) => self.command_output = Some(e),
        }
        self.focus = true;
        if !self.chats[self.active].messages.is_empty() {
            self.save();
        }
    }

    fn session_path(&self, args: &str) -> Result<PathBuf, String> {
        if !name(args) || !args.ends_with(".json") {
            return Err("Enter a session filename such as example.json.".into());
        }
        let root = self.store.root.join("Sessions");
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        Ok(root.join(args))
    }

    pub fn command_dialog(&mut self, ctx: &Context) {
        if let Some(value) = self.command_output.take() {
            let modal =
                eframe::egui::Modal::new(eframe::egui::Id::new("command-output")).show(ctx, |ui| {
                    ui.set_width(ui.ctx().screen_rect().width().min(560.) - 40.);
                    ui.heading("Ollama command");
                    eframe::egui::ScrollArea::both()
                        .max_height(300.)
                        .show(ui, |ui| {
                            ui.label(&value);
                        });
                    ui.horizontal(|ui| {
                        if ui.button("Copy").clicked() {
                            ctx.copy_text(value.clone());
                        }
                        ui.button("Close").clicked()
                    })
                    .inner
                });
            if !modal.inner && !modal.should_close() {
                self.command_output = Some(value);
            }
        }
    }
}
