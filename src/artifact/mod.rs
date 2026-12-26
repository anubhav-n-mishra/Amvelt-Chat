mod export;
mod expr;
mod render;
pub mod sandbox;
mod schema;
#[cfg(test)]
mod tests;
mod visual;
use expr::{Result, State};
use schema::Spec;
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, time::Instant};
pub const INSTRUCTIONS: &str = include_str!("prompt.txt");

pub fn rainwater_question(input: &str) -> bool {
    let input = input.to_ascii_lowercase();
    input.contains("trapping rain water") || input.contains("trapping rainwater")
}

pub fn rainwater_diagram() -> String {
    let heights = [0, 1, 0, 2, 1, 0, 1, 3, 2, 1, 2, 1];
    let mut shapes = Vec::new();
    let mut total = 0;
    for (index, height) in heights.iter().copied().enumerate() {
        let left = *heights[..=index].iter().max().unwrap();
        let right = *heights[index..].iter().max().unwrap();
        let water = left.min(right) - height;
        total += water;
        let x = 12 + 32 * index;
        if height > 0 {
            shapes.push(serde_json::json!([
                "rect",
                x,
                178 - height * 48,
                28,
                height * 48,
                "#6842BE"
            ]));
        }
        if water > 0 {
            shapes.push(serde_json::json!([
                "rect",
                x,
                178 - (height + water) * 48,
                28,
                water * 48,
                "#19B8CE"
            ]));
        }
    }
    shapes.push(serde_json::json!(["line", 8, 179, 394, 179, "#716886"]));
    let spec = serde_json::json!({"version":"1.0","type":"interactive-ui","title":"Trapping Rain Water",
    "components":[
        {"type":"text","label":"Standard example · [0, 1, 0, 2, 1, 0, 1, 3, 2, 1, 2, 1]"},
        {"type":"canvas","shapes":shapes},
        {"type":"text","label":"Violet = terrain · Cyan = trapped water"},
        {"type":"metric","label":"Total trapped water","value":total,"suffix":" units"}
    ]});
    format!("\n\n:::ui\n{spec}\n:::\n")
}

/// Fast path for an unambiguous request to count through an integer range.
pub fn counter_range(input: &str) -> Option<(i64, i64)> {
    let normalized = input
        .trim()
        .trim_end_matches(['.', '!', '?'])
        .to_ascii_lowercase();
    let mut words = normalized.split_whitespace();
    if words.next()? != "count" || words.next()? != "from" {
        return None;
    }
    let start = words.next()?.replace(',', "").parse::<i64>().ok()?;
    if words.next()? != "to" {
        return None;
    }
    let end = words.next()?.replace(',', "").parse::<i64>().ok()?;
    let suffix = words.collect::<Vec<_>>().join(" ");
    if !matches!(
        suffix.as_str(),
        "" | "using an interactive player"
            | "using a interactive player"
            | "with an interactive player"
    ) {
        return None;
    }
    if start.unsigned_abs() > 1_000_000_000 || end.unsigned_abs() > 1_000_000_000 {
        return None;
    }
    Some((start, end))
}
pub fn counter_source(input: &str) -> Option<String> {
    let (start, end) = counter_range(input)?;
    let span = start.abs_diff(end);
    let increment = span.div_ceil(600).max(1);
    let advance = if start <= end {
        format!("min(n+{increment},target)")
    } else {
        format!("max(n-{increment},target)")
    };
    let spec = serde_json::json!({
        "version":"1.0","type":"interactive-ui","title":format!("Count from {start} to {end}"),
        "state":{"n":start,"target":end},
        "autoplay":true,"speed":30,
        "tick":{"n":advance},
        "components":[
            {"type":"grid","children":[{"type":"metric","label":"Count","value":"n"},{"type":"metric","label":"Remaining","value":"abs(target-n)"}]},
            {"type":"progress","label":"Progress","max":100,"value":if span==0{"100".into()}else{format!("100*(1-abs(target-n)/{span})")},"suffix":"%"},
            {"type":"row","children":[{"type":"play"},{"type":"speed"},{"type":"reset"}]}
        ]
    });
    Some(format!(":::ui\n{spec}\n:::"))
}
pub fn calculator_source(input: &str) -> Option<String> {
    let input = input
        .trim()
        .trim_end_matches(['.', '!', '?'])
        .to_ascii_lowercase();
    if !matches!(
        input.as_str(),
        "make a calculator" | "build a calculator" | "create a calculator" | "basic calculator"
    ) {
        return None;
    }
    Some(concat!(":::ui\n",r#"{"version":"1.0","type":"interactive-ui","title":"Calculator","state":{"a":0,"b":0,"op":"+"},"components":[{"type":"row","children":[{"type":"number","label":"First number","bind":"a"},{"type":"select","label":"Operation","bind":"op","options":["+","-","×","÷"]},{"type":"number","label":"Second number","bind":"b"}]},{"type":"metric","label":"Result","value":"if(op=='+',a+b,if(op=='-',a-b,if(op=='×',a*b,if(b==0,'Cannot divide by zero',a/b))))"}]}"#,"\n:::").into())
}

pub enum Part {
    Text(String),
    Widget(usize),
    Invalid(String, String),
}
#[derive(Default)]
pub struct Parser {
    pub parts: Vec<Part>,
    pub tail: String,
    block: Option<(String, String)>,
    fence: Option<(char, usize)>,
    index: usize,
    bytes: usize,
}
impl Parser {
    pub fn pending(&self) -> bool {
        self.block.is_some()
    }
    fn text(&mut self, s: &str) {
        if let Some(Part::Text(t)) = self.parts.last_mut() {
            t.push_str(s)
        } else {
            self.parts.push(Part::Text(s.into()))
        }
    }
    pub fn feed(&mut self, chunk: &str, widgets: &mut Vec<Artifact>) {
        self.tail.push_str(chunk);
        let mut offset = 0;
        while let Some(end) = self.tail[offset..].find('\n') {
            let limit = offset + end + 1;
            let line = self.tail[offset..limit].to_owned();
            self.line(&line, widgets);
            offset = limit;
        }
        self.tail.drain(..offset);
    }
    fn line(&mut self, line: &str, widgets: &mut Vec<Artifact>) {
        let s = line.trim();
        if let Some((_, source)) = &mut self.block {
            if s == ":::" {
                let (mode, source) = self.block.take().unwrap();
                let source = source.trim().to_owned();
                self.bytes += source.len();
                if self.index >= 12 || self.bytes > 262144 {
                    self.parts
                        .push(Part::Invalid("Message limit exceeded".into(), source));
                    return;
                }
                if self.index < widgets.len() {
                    self.parts.push(Part::Widget(self.index));
                    self.index += 1;
                    return;
                }
                match Artifact::new(&mode, &source) {
                    Ok(widget) => {
                        widgets.push(widget);
                        self.parts.push(Part::Widget(self.index));
                        self.index += 1;
                    }
                    Err(e) => self.parts.push(Part::Invalid(e, source)),
                }
            } else {
                source.push_str(line)
            }
        } else if self.fence.is_none() && matches!(s, ":::ui" | ":::app") {
            self.block = Some((s[3..].into(), String::new()));
        } else {
            if s.starts_with("```") || s.starts_with("~~~") {
                let f = s.chars().next().unwrap();
                let count = s.chars().take_while(|c| *c == f).count();
                if self
                    .fence
                    .is_some_and(|(ch, n)| ch == f && count >= n && s.len() == count)
                {
                    self.fence = None
                } else if self.fence.is_none() {
                    self.fence = Some((f, count))
                }
            }
            self.text(line);
        }
    }
    pub fn finish(&mut self, widgets: &mut Vec<Artifact>) {
        let line = std::mem::take(&mut self.tail);
        if !line.is_empty() {
            self.line(&line, widgets)
        }
        if let Some((_, s)) = self.block.take() {
            self.parts
                .push(Part::Invalid("Unfinished artifact".into(), s))
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Version {
    pub mode: String,
    pub source: String,
    pub output: sandbox::Output,
}
pub enum Program {
    Ui(Spec),
    App(sandbox::AppSpec),
}
impl Program {
    fn compile(mode: &str, source: &str) -> Result<Self> {
        match mode {
            "ui" => Spec::parse(source).map(Self::Ui),
            "app" => sandbox::AppSpec::parse(source).map(Self::App),
            _ => Err("Unknown artifact mode".into()),
        }
    }
    fn title(&self) -> &str {
        match self {
            Self::Ui(s) => &s.title,
            Self::App(s) => &s.title,
        }
    }
}
#[derive(Default)]
struct Live {
    autoplay_pending: bool,
    program: Option<Program>,
    env: State,
    undo: VecDeque<State>,
    redo: Vec<State>,
    running: bool,
    speed: f64,
    last: Option<Instant>,
    fraction: f64,
    step: u64,
    pending: Option<sandbox::Pending>,
    error: String,
    notice: String,
    initialized: bool,
}
#[derive(Serialize, Deserialize)]
pub struct Artifact {
    pub id: u128,
    pub versions: Vec<Version>,
    pub current: usize,
    #[serde(skip)]
    live: Live,
}
impl Artifact {
    pub fn title(&mut self) -> String {
        match self.init() {
            Ok(()) => self.live.program.as_ref().unwrap().title().to_owned(),
            Err(e) => e,
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.live.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.live.redo.is_empty()
    }
    pub fn stop(&mut self) {
        self.live.running = false;
        if self.live.pending.take().is_some() {
            self.live.error = "Stopped".into();
        }
    }
    pub fn busy(&self) -> bool {
        self.live.pending.is_some() || self.live.running
    }
    pub fn error(&self) -> &str {
        &self.live.error
    }
    pub fn fail(&mut self, error: String) {
        self.live.running = false;
        self.live.error = error;
    }
    pub fn export_svg(&self) -> Option<String> {
        let shapes = match self.live.program.as_ref()? {
            Program::App(_) => &self.version().output.canvas,
            Program::Ui(s) => {
                if let Some(n) = s.nodes.iter().find(|n| !n.points.is_empty()) {
                    &n.points
                } else {
                    return export::chart_svg(&s.nodes, &self.live.env);
                }
            }
        };
        if shapes.is_empty() {
            return None;
        }
        Some(visual::svg(shapes))
    }
    pub fn export_html(&self) -> Option<String> {
        let Program::Ui(spec) = self.live.program.as_ref()? else {
            return None;
        };
        export::html(spec, &self.version().output.state)
    }
    pub fn new(mode: &str, source: &str) -> Result<Self> {
        if source.len() > 65536 {
            return Err("Artifact exceeds 64 KiB".into());
        }
        let mut source = source.to_owned();
        let program = match Program::compile(mode, &source) {
            Ok(p) => p,
            Err(e) if mode == "ui" => {
                source = schema::normalize(&source).map_err(|_| e)?;
                Program::compile(mode, &source)?
            }
            Err(e) if mode == "app" => {
                let (markup, rest) = source.split_once("<script>").ok_or(e)?;
                let (script, tail) = rest
                    .split_once("</script>")
                    .ok_or("Missing closing script")?;
                let markup = markup.trim_end();
                let root = if let Some(root) = markup.strip_suffix("</app>") {
                    if !tail.trim().is_empty() {
                        return Err("Unexpected app suffix".into());
                    }
                    root
                } else {
                    if tail.trim() != "</app>" {
                        return Err("Unexpected app suffix".into());
                    }
                    markup
                };
                if script.contains("]]>") || script.contains("<script") {
                    return Err("Invalid script content".into());
                }
                source = format!("{root}<script><![CDATA[{script}]]></script></app>");
                Program::compile(mode, &source)?
            }
            Err(e) => return Err(e),
        };
        let mut output = sandbox::Output::default();
        let autoplay_pending = matches!(&program,Program::Ui(spec) if spec.autoplay);
        if let Program::Ui(spec) = &program {
            output.state = spec.initial.clone()
        }
        let version = Version {
            mode: mode.into(),
            source,
            output,
        };
        Ok(Self {
            id: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            versions: vec![version],
            current: 0,
            live: Live {
                autoplay_pending,
                ..Default::default()
            },
        })
    }
    pub fn version(&self) -> &Version {
        &self.versions[self.current]
    }
    pub fn restore(&mut self, index: usize) {
        if index < self.versions.len() {
            self.current = index;
            self.live = Live::default()
        }
    }
    pub fn revise(&mut self, mut artifact: Artifact) -> Result<()> {
        if self.versions.len() >= 16 {
            return Err("Version limit reached".into());
        }
        self.versions.push(artifact.versions.remove(0));
        self.restore(self.versions.len() - 1);
        Ok(())
    }
    fn init(&mut self) -> Result<()> {
        if self.live.program.is_none() {
            let v = self.version();
            let program = Program::compile(&v.mode, &v.source)?;
            if let Program::Ui(s) = &program {
                self.live.env = s.derive(&v.output.state)?;
                self.live.speed = s.speed;
                self.live.running = std::mem::take(&mut self.live.autoplay_pending);
            } else {
                visual::validate_shapes(&v.output.canvas)?;
                self.live.initialized = !v.output.fields.is_empty() || !v.output.state.is_empty();
            }
            self.live.program = Some(program);
        }
        Ok(())
    }
    pub fn suspend(&mut self) {
        self.live.last = None;
        self.live.pending = None;
        self.live.initialized =
            !self.version().output.fields.is_empty() || !self.version().output.state.is_empty();
    }
    pub fn reset(&mut self) {
        let v = &mut self.versions[self.current];
        v.output = sandbox::Output::default();
        if let Some(Program::Ui(s)) = &self.live.program {
            v.output.state = s.initial.clone()
        }
        self.live = Live::default();
    }
}
