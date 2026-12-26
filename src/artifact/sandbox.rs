use super::{
    expr::{Result, State, display, valid},
    visual::{self, Shapes},
};
use eframe::egui::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value as V, json};
use std::{
    io::{Read, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::*, System::JobObjects::*};

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub state: State,
    #[serde(default)]
    pub fields: State,
    #[serde(default)]
    pub canvas: Shapes,
}
#[derive(Serialize, Deserialize)]
struct Request {
    script: String,
    state: State,
    event: V,
}
pub struct AppSpec {
    pub title: String,
    markup: String,
    script: String,
    ids: Vec<String>,
}
pub struct Pending {
    rx: mpsc::Receiver<Result<Output>>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl Pending {
    pub fn try_recv(&self) -> std::result::Result<Result<Output>, mpsc::TryRecvError> {
        self.rx.try_recv()
    }
    #[cfg(test)]
    pub fn recv_timeout(
        &self,
        timeout: Duration,
    ) -> std::result::Result<Result<Output>, mpsc::RecvTimeoutError> {
        self.rx.recv_timeout(timeout)
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}
impl AppSpec {
    pub fn parse(source: &str) -> Result<Self> {
        if source.len() > 65536 {
            return Err("App too large".into());
        }
        let doc = roxmltree::Document::parse(source).map_err(|e| e.to_string())?;
        let root = doc.root_element();
        if root.tag_name().name() != "app" {
            return Err("Expected app root".into());
        }
        let mut ids = Vec::new();
        let mut script = None;
        let mut css = String::new();
        for (i, n) in root.descendants().filter(|n| n.is_element()).enumerate() {
            let tag = n.tag_name().name();
            if i >= 128
                || n.ancestors().count() > 12
                || n.tag_name().namespace().is_some()
                || !matches!(
                    tag,
                    "app"
                        | "section"
                        | "div"
                        | "p"
                        | "h2"
                        | "span"
                        | "input"
                        | "button"
                        | "output"
                        | "canvas"
                        | "svg"
                        | "rect"
                        | "line"
                        | "circle"
                        | "script"
                        | "style"
                )
            {
                return Err(format!("Unsupported element {tag}"));
            }
            if n.attributes().any(|a| {
                a.namespace().is_some()
                    || !matches!(
                        a.name(),
                        "title"
                            | "id"
                            | "placeholder"
                            | "type"
                            | "width"
                            | "height"
                            | "x"
                            | "y"
                            | "x1"
                            | "y1"
                            | "x2"
                            | "y2"
                            | "cx"
                            | "cy"
                            | "r"
                            | "fill"
                            | "stroke"
                            | "style"
                    )
            }) {
                return Err("Unauthorized attribute".into());
            }
            if let Some(id) = n.attribute("id") {
                if id.is_empty()
                    || id.len() > 48
                    || ids.iter().any(|v| v == id)
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                {
                    return Err("Invalid element id".into());
                }
                ids.push(id.to_string());
            } else if matches!(tag, "output" | "button" | "input") {
                return Err("Missing control id".into());
            }
            if tag == "script" {
                if script.is_some() || n.children().any(|c| !c.is_text()) {
                    return Err("Expected one inline script".into());
                }
                script = Some(n.text().unwrap_or_default().to_string());
            }
            if tag == "style" {
                css.push_str(n.text().unwrap_or_default());
            }
            if let Some(s) = n.attribute("style") {
                css.push_str(s)
            }
            if matches!(tag, "rect" | "circle" | "line") {
                shape(n)?;
            }
        }
        let css = css.to_ascii_lowercase();
        if css.contains("url")
            || css.contains('@')
            || css.contains('\\')
            || css.contains("expression")
        {
            return Err("External CSS rejected".into());
        }
        let script = script.ok_or("Missing inline script")?;
        if !script.contains("function update(") {
            return Err("Expected function update(state,event)".into());
        }
        Ok(Self {
            title: root
                .attribute("title")
                .unwrap_or("Interactive app")
                .chars()
                .take(100)
                .collect(),
            markup: source.into(),
            script,
            ids,
        })
    }
    pub fn dispatch(&self, state: &State, event: V) -> Pending {
        let (tx, rx) = mpsc::channel();
        let request = Request {
            script: self.script.clone(),
            state: state.clone(),
            event,
        };
        let ids = self.ids.clone();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let signal = cancel.clone();
        std::thread::spawn(move || {
            let result = run(request, &signal).and_then(|out| {
                if !out.fields.keys().all(|k| ids.contains(k))
                    || out.state.len() > 64
                    || !out.state.values().chain(out.fields.values()).all(valid)
                {
                    return Err("Invalid app output".into());
                }
                visual::validate_shapes(&out.canvas)?;
                Ok(out)
            });
            let _ = tx.send(result);
        });
        Pending { rx, cancel }
    }
    pub fn draw(&self, ui: &mut Ui, out: &Output) -> Option<V> {
        let doc = roxmltree::Document::parse(&self.markup).ok()?;
        let mut event = None;
        let sheet = doc
            .descendants()
            .find(|n| n.has_tag_name("style"))
            .and_then(|n| n.text())
            .unwrap_or_default();
        for n in doc.descendants().filter(|n| n.is_element()) {
            let tag = n.tag_name().name();
            let id = n.attribute("id").unwrap_or_default();
            let label = n.text().unwrap_or_default();
            let field = out
                .fields
                .get(id)
                .map(display)
                .unwrap_or_else(|| label.to_string());
            let rule = sheet
                .split('}')
                .filter_map(|s| s.split_once('{'))
                .find(|(sel, _)| sel.trim() == tag)
                .map(|(_, style)| style)
                .unwrap_or_default();
            let css = n.attribute("style").unwrap_or(rule);
            let rich = if css.contains("bold") {
                RichText::new(field).strong()
            } else {
                RichText::new(field)
            };
            match tag {
                "h2" => {
                    ui.heading(rich);
                }
                "p" | "span" | "output" => {
                    ui.label(rich);
                }
                "div" if !id.is_empty() && n.children().all(|c| c.is_text()) => {
                    ui.label(rich);
                }
                "button" => {
                    if ui.button(rich).clicked() {
                        event = Some(json!({"id":id}))
                    }
                }
                "input" => {
                    let mut value = out.fields.get(id).map(display).unwrap_or_default();
                    if ui
                        .add(
                            TextEdit::singleline(&mut value)
                                .id(ui.id().with(id))
                                .hint_text(n.attribute("placeholder").unwrap_or(id))
                                .char_limit(512),
                        )
                        .changed()
                    {
                        event = Some(json!({"id":id,"value":value}))
                    }
                }
                "canvas" => visual::canvas(ui, &out.canvas),
                "svg" => visual::canvas(
                    ui,
                    &n.children()
                        .filter(|c| c.is_element())
                        .filter_map(|c| shape(c).ok())
                        .collect(),
                ),
                _ => (),
            }
        }
        event
    }
}
fn shape(n: roxmltree::Node<'_, '_>) -> Result<Vec<V>> {
    let tag = n.tag_name().name();
    let keys = match tag {
        "rect" => ["x", "y", "width", "height"],
        "circle" => ["cx", "cy", "r", "r"],
        "line" => ["x1", "y1", "x2", "y2"],
        _ => return Err("Unknown SVG shape".into()),
    };
    let mut row = vec![json!(tag)];
    for k in keys {
        row.push(json!(
            n.attribute(k)
                .unwrap_or("0")
                .parse::<f64>()
                .map_err(|_| "Invalid SVG coordinate")?
        ))
    }
    row.push(json!(
        n.attribute(if tag == "line" { "stroke" } else { "fill" })
            .unwrap_or("#117770")
    ));
    visual::validate_shapes(&vec![row.clone()])?;
    Ok(row)
}

fn evaluate(req: Request) -> Result<String> {
    let rt = rquickjs::Runtime::new().map_err(|e| e.to_string())?;
    rt.set_memory_limit(12 * 1024 * 1024);
    rt.set_max_stack_size(256 * 1024);
    let start = Instant::now();
    rt.set_interrupt_handler(Some(Box::new(move || {
        start.elapsed() > Duration::from_millis(150)
    })));
    let ctx = rquickjs::Context::full(&rt).map_err(|e| e.to_string())?;
    ctx.with(|ctx| {
        let globals = ctx.globals();
        globals
            .set("input", serde_json::to_string(&req.state).unwrap())
            .map_err(|e| e.to_string())?;
        globals
            .set("event", req.event.to_string())
            .map_err(|e| e.to_string())?;
        ctx.eval::<(), _>(req.script).map_err(|e| e.to_string())?;
        ctx.eval::<String, _>("JSON.stringify(update(JSON.parse(input),JSON.parse(event)))")
            .map_err(|e| e.to_string())
    })
}
pub fn worker() {
    let mut bytes = Vec::new();
    if std::io::stdin()
        .take(160000)
        .read_to_end(&mut bytes)
        .is_ok()
        && let Ok(req) = serde_json::from_slice(&bytes)
        && let Ok(result) = evaluate(req)
        && result.len() <= 65536
    {
        let _ = std::io::stdout().write_all(result.as_bytes());
    }
}
struct Job(HANDLE);
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn run(request: Request, cancel: &std::sync::atomic::AtomicBool) -> Result<Output> {
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Err("Cancelled".into());
    }
    let exe = if cfg!(test)
        && let Some(path) = option_env!("CARGO_BIN_EXE_amvelt-chats")
    {
        std::path::PathBuf::from(path)
    } else {
        std::env::current_exe().map_err(|e| e.to_string())?
    };
    let job = Job(unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) });
    if job.0.is_null() {
        return Err("Windows job unavailable".into());
    }
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    limits.ProcessMemoryLimit = 128 * 1024 * 1024;
    if unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
    } == 0
    {
        return Err("Could not limit worker".into());
    }
    let mut child = Command::new(exe)
        .arg("--artifact-worker")
        .env_clear()
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    if unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle()) } == 0 {
        let _ = child.kill();
        return Err("Worker isolation unavailable".into());
    }
    let start = Instant::now();
    let input = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let io = std::thread::spawn(move || {
        stdin.write_all(&input)?;
        drop(stdin);
        let mut data = Vec::new();
        stdout.by_ref().take(65537).read_to_end(&mut data)?;
        Ok::<_, std::io::Error>(data)
    });
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = child.kill();
            return Err("Cancelled".into());
        }
        if start.elapsed() > Duration::from_millis(1200) {
            let _ = child.kill();
            return Err("Worker timeout".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let bytes = io
        .join()
        .map_err(|_| "Worker failed")?
        .map_err(|e| e.to_string())?;
    if bytes.len() > 65536 {
        return Err("Worker output too large".into());
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| "App failed, exceeded its resource budget or returned invalid data".into())
}
