use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub reduced_motion: bool,
    pub memory: String,
    pub model: String,
    pub dark: bool,
    #[serde(default = "default_context")]
    pub context: u32,
    #[serde(default = "gpu_default")]
    pub prefer_gpu: bool,
    #[serde(default)]
    pub terminal: crate::terminal::Terminal,
    #[serde(default)]
    pub profile_seeded: bool,
    #[serde(default = "gpu_default")]
    pub show_thinking: bool,
}
fn gpu_default() -> bool {
    true
}
impl Settings {
    pub fn inference(&self) -> crate::ollama::Inference {
        crate::ollama::Inference {
            context: self.context,
            prefer_gpu: self.prefer_gpu,
            terminal: self.terminal.clone(),
        }
    }
    pub fn clear_legacy_profile(&mut self) -> bool {
        if !self.profile_seeded {
            return false;
        }
        self.memory.clear();
        self.profile_seeded = false;
        true
    }
}
fn default_context() -> u32 {
    2048
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            reduced_motion: true,
            memory: String::new(),
            model: String::new(),
            dark: false,
            context: default_context(),
            prefer_gpu: true,
            terminal: Default::default(),
            profile_seeded: false,
            show_thinking: true,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Message {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<crate::files::OutputFile>,
    pub role: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<crate::attachments::Attachment>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thinking: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stats: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<crate::artifact::Artifact>,
    #[serde(skip)]
    pub parser: crate::artifact::Parser,
}

impl Message {
    pub fn new(role: &str, content: String) -> Self {
        Self {
            role: role.into(),
            file: None,
            content,
            images: vec![],
            thinking: String::new(),
            stats: String::new(),
            artifacts: vec![],
            parser: Default::default(),
        }
    }
    pub fn append(&mut self, text: &str) {
        self.content.push_str(text);
        self.parser.feed(text, &mut self.artifacts);
    }
    pub fn hydrate(&mut self) {
        if self.role == "assistant" && self.file.is_none() && self.parser.parts.is_empty() {
            self.parser.feed(&self.content, &mut self.artifacts);
            self.parser.finish(&mut self.artifacts);
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Chat {
    pub id: u128,
    pub title: String,
    pub messages: Vec<Message>,
    #[serde(default)]
    pub draft: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub draft_images: Vec<crate::attachments::Attachment>,
}

impl Chat {
    pub fn new() -> Self {
        Self {
            id: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            title: "New chat".into(),
            messages: Vec::new(),
            draft: String::new(),
            draft_images: vec![],
        }
    }
}

pub struct Store {
    pub root: PathBuf,
    _lock: File,
}

impl Store {
    pub fn open() -> io::Result<(Self, Settings, Vec<Chat>)> {
        let root = PathBuf::from(
            std::env::var_os("LOCALAPPDATA")
                .ok_or_else(|| io::Error::other("Missing LocalAppData"))?,
        )
        .join("Lumen Chat");
        Self::open_at(root)
    }
    pub(crate) fn open_at(root: PathBuf) -> io::Result<(Self, Settings, Vec<Chat>)> {
        fs::create_dir_all(&root)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("session.lock"))?;
        lock.try_lock()
            .map_err(|_| io::Error::other("Amvelt Chats is already open."))?;
        let mut settings = Settings::default();
        let mut chats = Vec::new();
        for entry in fs::read_dir(&root)? {
            let path = entry?.path();
            if path.file_name().is_some_and(|n| n == "settings.json") {
                settings = serde_json::from_reader(File::open(path)?)?;
            } else if path.extension().is_some_and(|e| e == "chat") {
                let chat: Chat = serde_json::from_reader(File::open(&path)?)?;
                if chat
                    .messages
                    .iter()
                    .flat_map(|m| &m.artifacts)
                    .any(|a| a.current >= a.versions.len() || a.versions.len() > 16)
                {
                    return Err(io::Error::other("Invalid artifact version"));
                }
                if path != root.join(format!("{}.chat", chat.id)) {
                    return Err(io::Error::other("Invalid chat filename"));
                }
                chats.push(chat);
            }
        }
        chats.sort_by_key(|chat| std::cmp::Reverse(chat.id));
        Ok((Self { root, _lock: lock }, settings, chats))
    }

    fn write(&self, name: &str, value: &impl Serialize) -> io::Result<()> {
        let tmp = self.root.join("saving.tmp");
        let mut file = File::create(&tmp)?;
        serde_json::to_writer(&mut file, value)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        fs::rename(tmp, self.root.join(name))
    }

    pub fn settings(&self, settings: &Settings) -> io::Result<()> {
        self.write("settings.json", settings)
    }

    pub fn save(&self, chat: &Chat) -> io::Result<()> {
        self.write(&format!("{}.chat", chat.id), chat)
    }

    pub fn delete(&self, chat: &Chat) -> io::Result<()> {
        fs::remove_file(self.root.join(format!("{}.chat", chat.id)))
    }
}
