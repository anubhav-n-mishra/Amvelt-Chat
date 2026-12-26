use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const COMMANDS: &[(&str, &str)] = &[
    ("/help", "See available commands"),
    ("/file", "Generate a file from a prompt"),
    ("/no-think", "Disable model thinking"),
    ("/think", "Enable model thinking"),
    ("/load", "Switch model or import a session"),
    ("/save", "Export a session or save a local model"),
    ("/list", "Refresh installed models"),
    ("/clear", "Start with an empty chat context"),
    ("/set think", "Choose a thinking level"),
    ("/set nothink", "Disable model thinking"),
    ("/set system", "Set custom instructions"),
    ("/set parameter", "Set an inference option"),
    ("/set format json", "Request JSON"),
    ("/set noformat", "Restore standard output"),
    ("/set history", "Enable command recall"),
    ("/set nohistory", "Clear and disable command recall"),
    ("/set wordwrap", "Wrap streaming replies"),
    ("/set nowordwrap", "Use horizontal scrolling"),
    ("/set verbose", "Show generation speed"),
    ("/set quiet", "Hide generation speed"),
    ("/show info", "Inspect the selected model"),
    ("/show parameters", "View model parameters"),
    ("/show system", "View model system instructions"),
    ("/show template", "View the prompt template"),
    ("/show license", "View the model license"),
    ("/show modelfile", "View the model definition"),
    ("/exit", "Close Amvelt Chats"),
    ("/bye", "Close Amvelt Chats"),
    ("/?", "See available commands"),
];
pub fn suggestions(input: &str) -> Vec<(&'static str, &'static str)> {
    let query = input
        .trim_start()
        .to_ascii_lowercase()
        .replace("/no_think", "/no-think");
    if !query.starts_with('/') || query.starts_with("//") || query.contains('\n') {
        return vec![];
    }
    COMMANDS
        .iter()
        .copied()
        .filter(|(cmd, _)| cmd.starts_with(&query))
        .collect()
}

pub fn insertion(cmd: &str) -> String {
    if [
        "/load",
        "/file",
        "/save",
        "/set think",
        "/set parameter",
        "/set system",
    ]
    .contains(&cmd)
    {
        format!("{cmd} ")
    } else {
        cmd.into()
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Terminal {
    pub think: Option<Value>,
    pub system: String,
    pub parameters: BTreeMap<String, Value>,
    pub json: bool,
    pub history: bool,
    pub wordwrap: bool,
    pub verbose: bool,
    pub recent: Vec<String>,
}
impl Default for Terminal {
    fn default() -> Self {
        Self {
            think: None,
            system: String::new(),
            parameters: BTreeMap::new(),
            json: false,
            history: true,
            wordwrap: true,
            verbose: false,
            recent: vec![],
        }
    }
}
impl Terminal {
    pub fn set(&mut self, option: &str, value: &str) -> Result<(), String> {
        match option {
            "think" => {
                self.think = Some(match value {
                    "" | "true" => json!(true),
                    "false" => json!(false),
                    "low" | "medium" | "high" => json!(value),
                    "auto" => {
                        self.think = None;
                        return Ok(());
                    }
                    _ => return Err("Use /set think [auto|true|false|low|medium|high].".into()),
                })
            }
            "nothink" => self.think = Some(json!(false)),
            "system" => self.system = value.chars().take(4096).collect(),
            "format" if value == "json" => self.json = true,
            "format" => return Err("Use /set format json.".into()),
            "noformat" => self.json = false,
            "history" => self.history = true,
            "nohistory" => {
                self.history = false;
                self.recent.clear();
            }
            "wordwrap" => self.wordwrap = true,
            "nowordwrap" => self.wordwrap = false,
            "verbose" => self.verbose = true,
            "quiet" => self.verbose = false,
            "parameter" => {
                let (key, value) = value
                    .split_once(char::is_whitespace)
                    .ok_or("Use /set parameter NAME VALUE.")?;
                let value = value.trim();
                let n = |min: i64, max: i64| {
                    value
                        .parse::<i64>()
                        .ok()
                        .filter(|v| (*v >= min) && (*v <= max))
                        .map(|v| json!(v))
                };
                let f = |min: f64, max: f64| {
                    value
                        .parse::<f64>()
                        .ok()
                        .filter(|v| (*v >= min) && (*v <= max))
                        .map(|v| json!(v))
                };
                let parsed = match key {
                    "num_ctx" => n(256, 131072),
                    "num_predict" => n(-2, 1048576),
                    "num_thread" => n(1, 256),
                    "num_gpu" => n(0, 999),
                    "num_keep" => n(0, 131072),
                    "seed" => n(-1, i32::MAX as i64),
                    "top_k" => n(0, 2048),
                    "repeat_last_n" => n(-1, 131072),
                    "temperature" => f(0., 10.),
                    "top_p" | "min_p" | "typical_p" | "tfs_z" => f(0., 1.),
                    "repeat_penalty" => f(0., 10.),
                    "presence_penalty" | "frequency_penalty" => f(-2., 2.),
                    "mirostat" => n(0, 2),
                    "mirostat_tau" | "mirostat_eta" => f(0., 10.),
                    "stop" if !value.is_empty() && value.len() <= 256 => {
                        let mut stops = self
                            .parameters
                            .get(key)
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        if stops.len() >= 16 {
                            return Err("Stop sequence limit reached.".into());
                        }
                        stops.push(json!(
                            value
                                .strip_prefix('"')
                                .and_then(|s| s.strip_suffix('"'))
                                .unwrap_or(value)
                        ));
                        Some(json!(stops))
                    }
                    "stop" => None,
                    _ => return Err(format!("Unsupported parameter {key}")),
                }
                .ok_or("Invalid parameter value")?;
                self.parameters.insert(key.into(), parsed);
            }
            _ => return Err("Unknown setting. Try /help set.".into()),
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn settings_validate() {
    let mut terminal = Terminal::default();
    terminal.set("think", "high").unwrap();
    assert_eq!(terminal.think, Some(json!("high")));
    terminal.set("parameter", "temperature 0.3").unwrap();
    assert_eq!(terminal.parameters["temperature"], json!(0.3));
    assert!(terminal.set("parameter", "top_p NaN").is_err());
    assert!(terminal.set("parameter", "num_ctx -1").is_err());
    terminal.set("think", "auto").unwrap();
    assert_eq!(terminal.think, None);
}
