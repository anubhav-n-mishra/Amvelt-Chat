use super::expr::{Expr, Result, State, number, valid};
use serde::Deserialize;
use serde_json::{Value as V, json};
use std::collections::BTreeMap;

pub type Actions = BTreeMap<String, Expr>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    version: String,
    #[serde(rename = "type")]
    kind: String,
    title: String,
    #[serde(default)]
    state: State,
    #[serde(default)]
    computed: BTreeMap<String, String>,
    #[serde(default)]
    tick: BTreeMap<String, V>,
    #[serde(default)]
    autoplay: bool,
    #[serde(default = "default_speed")]
    speed: f64,
    components: Vec<V>,
}
fn default_speed() -> f64 {
    1.
}
pub struct Spec {
    pub title: String,
    pub initial: State,
    pub computed: Vec<(String, Expr)>,
    pub tick: Actions,
    pub autoplay: bool,
    pub speed: f64,
    pub nodes: Vec<Node>,
}
#[derive(Default, serde::Serialize)]
pub struct Node {
    pub kind: String,
    pub label: String,
    pub bind: String,
    pub suffix: String,
    pub tooltip: String,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub value: Option<Expr>,
    pub when: Option<Expr>,
    pub y: Option<Expr>,
    pub set: Actions,
    pub children: Vec<Node>,
    pub options: Vec<V>,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<V>>,
    pub controls: Vec<String>,
    pub edges: Vec<[usize; 2]>,
    pub edge_labels: Vec<String>,
    pub stack: Option<Expr>,
    pub stack_label: String,
    pub points: Vec<Vec<V>>,
}
fn name(k: &str) -> bool {
    !k.is_empty()
        && k.len() <= 48
        && !k.as_bytes()[0].is_ascii_digit()
        && k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && !["true", "false", "item", "x"].contains(&k)
}
fn expression(s: &str) -> Result<Expr> {
    Expr::parse(s)
}
fn actions(raw: BTreeMap<String, V>, initial: &State, env: &State) -> Result<Actions> {
    raw.into_iter()
        .map(|(k, s)| {
            if !initial.contains_key(&k) {
                return Err(format!("Unknown target {k}"));
            }
            let expr = value(s, env)?;
            Ok((k, expr))
        })
        .collect()
}
impl Spec {
    pub fn parse(source: &str) -> Result<Self> {
        if source.len() > 65536 {
            return Err("Artifact exceeds 64 KiB".into());
        }
        let raw: Raw = serde_json::from_str(source).map_err(|e| e.to_string())?;
        if raw.version != "1.0"
            || raw.kind != "interactive-ui"
            || raw.title.trim().is_empty()
            || raw.title.len() > 160
            || raw.components.is_empty()
            || raw.state.len() > 64
            || raw.computed.len() > 32
        {
            return Err("Invalid UI header or size".into());
        }
        if !raw.state.iter().all(|(k, v)| name(k) && valid(v)) {
            return Err("Invalid state".into());
        }
        let mut env = raw.state.clone();
        let mut pending = raw
            .computed
            .into_iter()
            .map(|(k, s)| Ok((k, expression(&s)?)))
            .collect::<Result<BTreeMap<_, _>>>()?;
        let mut computed = Vec::new();
        while !pending.is_empty() {
            let k = pending
                .iter()
                .find(|(_, e)| e.check(&env).is_ok())
                .map(|(k, _)| k.clone())
                .ok_or("Cyclic or unknown computed reference")?;
            if !name(&k) || env.contains_key(&k) {
                return Err("Invalid computed name".into());
            }
            let e = pending.remove(&k).unwrap();
            env.insert(k.clone(), e.eval(&env)?);
            computed.push((k, e));
        }
        let tick = actions(raw.tick, &raw.state, &env)?;
        if !(0.1..=500.).contains(&raw.speed) || (raw.autoplay && tick.is_empty()) {
            return Err("Playback needs a valid speed and autoplay requires tick actions".into());
        }
        let mut count = 0;
        let nodes = raw
            .components
            .into_iter()
            .map(|v| Node::parse(v, &raw.state, &env, &mut count, 0, false))
            .collect::<Result<_>>()?;
        let spec = Self {
            title: raw.title,
            initial: raw.state,
            computed,
            tick,
            autoplay: raw.autoplay,
            speed: raw.speed,
            nodes,
        };
        spec.derive(&spec.initial)?;
        Ok(spec)
    }
    pub fn derive(&self, state: &State) -> Result<State> {
        if state.len() != self.initial.len()
            || !state
                .iter()
                .all(|(k, v)| valid(v) && self.initial.get(k).is_some_and(|old| same_type(old, v)))
            || serde_json::to_vec(state).unwrap().len() > 65536
        {
            return Err("Invalid state update".into());
        }
        let mut env = state.clone();
        for node in &self.nodes {
            node.validate_bindings(state)?;
        }
        for (k, e) in &self.computed {
            env.insert(k.clone(), e.eval(&env)?);
        }
        Ok(env)
    }
}
pub fn same_type(a: &V, b: &V) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}
// One normalization pass, followed by the same strict validator as native input.
pub fn normalize(source: &str) -> Result<String> {
    let mut root: V = serde_json::from_str(source).map_err(|e| e.to_string())?;
    let obj = root.as_object_mut().ok_or("Expected UI object")?;
    if let Some(play) = obj.remove("play") {
        if !play.is_object() || !obj.contains_key("tick") {
            return Err("Invalid play configuration".into());
        }
        obj.get_mut("components")
            .and_then(V::as_array_mut)
            .ok_or("Missing components")?
            .push(json!({"type":"timeline"}));
    }
    let mut missing = Vec::new();
    if let Some(nodes) = obj.get_mut("components").and_then(V::as_array_mut) {
        for node in nodes {
            let Some(o) = node.as_object_mut() else {
                continue;
            };
            match o.get("type").and_then(V::as_str) {
                Some("text-input") => {
                    if let Some(bind) = o.get("bind").and_then(V::as_str) {
                        missing.push(bind.to_owned());
                    }
                }
                Some("metric") => {
                    o.remove("max");
                }
                Some("line" | "bar" | "scatter") => {
                    if let Some(t) = o.remove("title") {
                        o.entry("label").or_insert(t);
                    }
                    for key in ["height", "width", "style", "suffix"] {
                        o.remove(key);
                    }
                }
                Some("text")
                    if o.get("value").and_then(V::as_str).is_some_and(|s| {
                        s.contains(' ')
                            && s.chars().any(|c| c.is_alphabetic())
                            && Expr::parse(s).is_err()
                    }) =>
                {
                    if let Some(v) = o.remove("value") {
                        o.insert("label".into(), v);
                    }
                }
                _ => (),
            }
        }
    }
    if let Some(state) = obj.get_mut("state").and_then(V::as_object_mut) {
        for key in missing {
            state.entry(key).or_insert(json!(""));
        }
    }
    serde_json::to_string(&root).map_err(|e| e.to_string())
}
fn field<T: serde::de::DeserializeOwned>(
    obj: &mut serde_json::Map<String, V>,
    key: &str,
    default: T,
) -> Result<T> {
    match obj.remove(key) {
        Some(v) => serde_json::from_value(v).map_err(|e| format!("{key}: {e}")),
        None => Ok(default),
    }
}
fn value(v: V, env: &State) -> Result<Expr> {
    let e = if let Some(s) = v.as_str() {
        expression(s)?
    } else if let Some(o) = v.as_object() {
        if o.len() != 1 {
            return Err("Invalid expression object".into());
        }
        expression(
            o.get("expression")
                .and_then(V::as_str)
                .ok_or("Expected expression")?,
        )?
    } else if valid(&v) {
        Expr::Literal(v)
    } else {
        return Err("Invalid value".into());
    };
    e.check(env)?;
    Ok(e)
}
impl Node {
    fn validate_bindings(&self, state: &State) -> Result<()> {
        if let Some(v) = state.get(&self.bind) {
            let within = |v: &V| v.as_f64().is_some_and(|x| x >= self.min && x <= self.max);
            let valid = match self.kind.as_str() {
                "slider" | "stepper" | "number" => within(v),
                "range" => v.as_array().is_some_and(|a| {
                    a.len() == 2 && a.iter().all(within) && a[0].as_f64() <= a[1].as_f64()
                }),
                "select" | "radio" => self.options.contains(v),
                _ => true,
            };
            if !valid {
                return Err(format!("Invalid value for {}", self.bind));
            }
        }
        self.children
            .iter()
            .try_for_each(|c| c.validate_bindings(state))
    }
    fn parse(
        v: V,
        initial: &State,
        env: &State,
        count: &mut usize,
        depth: usize,
        repeating: bool,
    ) -> Result<Self> {
        *count += 1;
        if *count > 128 || depth > 10 {
            return Err("Component limit exceeded".into());
        }
        let mut o = v.as_object().ok_or("Expected component")?.clone();
        let mut n = Node {
            kind: field(&mut o, "type", String::new())?,
            label: field(&mut o, "label", String::new())?,
            tooltip: field(&mut o, "tooltip", String::new())?,
            ..Default::default()
        };
        if n.label.len() > 4096 || n.tooltip.len() > 512 {
            return Err("Long component label".into());
        }
        if let Some(v) = o.remove("when") {
            n.when = Some(value(v, env)?)
        }
        let kind = n.kind.as_str();
        let mut child_env = env.clone();
        match kind {
            "row" | "column" | "container" | "card" | "grid" | "tabs" | "accordion" | "scroll"
            | "repeat" => {
                if kind == "repeat" {
                    if repeating {
                        return Err("Nested repeat".into());
                    }
                    n.value = Some(value(o.remove("value").ok_or("Missing collection")?, env)?);
                    child_env.insert("item".into(), json!(0));
                    child_env.insert("i".into(), json!(0));
                }
                let children: Vec<V> = field(&mut o, "children", vec![])?;
                if children.is_empty() {
                    return Err("Missing children".into());
                }
                n.children = children
                    .into_iter()
                    .map(|v| {
                        Self::parse(
                            v,
                            initial,
                            &child_env,
                            count,
                            depth + 1,
                            repeating || kind == "repeat",
                        )
                    })
                    .collect::<Result<_>>()?;
            }
            "slider" | "stepper" | "number" | "checkbox" | "toggle" | "text-input" | "date"
            | "select" | "radio" | "range" => {
                n.bind = field(&mut o, "bind", String::new())?;
                let v = initial.get(&n.bind).ok_or("Unknown input binding")?;
                match kind {
                    "checkbox" | "toggle" if v.is_boolean() => (),
                    "text-input" | "date" if v.is_string() => (),
                    "select" | "radio" => {
                        n.options = field(&mut o, "options", vec![])?;
                        if n.options.is_empty()
                            || n.options.len() > 64
                            || !n
                                .options
                                .iter()
                                .all(|x| valid(x) && same_type(x, v) && !x.is_array())
                        {
                            return Err("Invalid options".into());
                        }
                    }
                    "slider" | "stepper" | "number" | "range" => {
                        n.min = field(&mut o, "min", if kind == "number" { -1e9 } else { 0. })?;
                        n.max = field(&mut o, "max", if kind == "number" { 1e9 } else { 100. })?;
                        n.step = field(&mut o, "step", 1.)?;
                        if n.min >= n.max
                            || n.step <= 0.
                            || n.min.abs() > 1e15
                            || n.max.abs() > 1e15
                            || n.step > 1e15
                        {
                            return Err("Invalid numeric bounds".into());
                        }
                        if kind == "range" {
                            if !v
                                .as_array()
                                .is_some_and(|a| a.len() == 2 && a.iter().all(V::is_number))
                            {
                                return Err("Expected numeric pair".into());
                            }
                        } else {
                            number(v)?;
                        }
                    }
                    _ => return Err("Invalid input type".into()),
                }
                n.set = actions(field(&mut o, "set", BTreeMap::new())?, initial, env)?;
            }
            "button" => {
                n.set = actions(field(&mut o, "set", BTreeMap::new())?, initial, env)?;
                if n.set.is_empty() || n.label.is_empty() {
                    return Err("Button needs label and set".into());
                }
            }
            "text" | "code" | "math" | "metric" | "status" | "progress" => {
                n.suffix = field(&mut o, "suffix", String::new())?;
                if let Some(v) = o.remove("value") {
                    n.value = Some(value(v, env)?)
                } else if matches!(kind, "metric" | "progress" | "status") {
                    return Err("Missing value".into());
                }
                if kind == "progress" {
                    n.max = field(&mut o, "max", 100.)?;
                    if n.max <= 0. {
                        return Err("Invalid progress maximum".into());
                    }
                }
            }
            "line" | "bar" | "scatter" | "pie" | "histogram" | "heatmap" | "tree" | "graph"
            | "network" | "flowchart" => {
                n.value = Some(value(o.remove("value").ok_or("Missing chart data")?, env)?);
                if kind == "bar" {
                    if let Some(v) = o.remove("stack") {
                        n.stack = Some(value(v, env)?);
                    }
                    n.stack_label = field(&mut o, "stack_label", String::new())?;
                    if n.stack_label.len() > 100 {
                        return Err("Stack label is too long".into());
                    }
                }
                if let Some(y) = o.remove("y") {
                    child_env.insert("x".into(), json!(0));
                    n.y = Some(value(y, &child_env)?)
                }
                if matches!(kind, "graph" | "network" | "flowchart") {
                    n.edges = field(&mut o, "edges", vec![])?;
                    n.edge_labels = field(&mut o, "edge_labels", vec![])?;
                    if (!n.edge_labels.is_empty() && n.edge_labels.len() != n.edges.len())
                        || n.edge_labels.iter().any(|label| label.len() > 100)
                    {
                        return Err("Invalid edge labels".into());
                    }
                    if n.edges.len() > 256 {
                        return Err("Too many edges".into());
                    }
                }
            }
            "table" => {
                n.columns = field(&mut o, "columns", vec![])?;
                n.rows = field(&mut o, "rows", vec![])?;
                if n.columns.is_empty()
                    || n.columns.len() > 16
                    || n.rows.len() > 2048
                    || n.rows
                        .iter()
                        .any(|r| r.len() != n.columns.len() || !r.iter().all(valid))
                {
                    return Err("Invalid table".into());
                }
                if let Some(v) = o.remove("value") {
                    n.value = Some(value(v, env)?)
                }
                if n.value.is_some() && (n.columns.len() != 1 || !n.rows.is_empty()) {
                    return Err("Dynamic table needs one column".into());
                }
            }
            "canvas" | "svg" => {
                n.points = field(&mut o, "shapes", vec![])?;
                super::visual::validate_shapes(&n.points)?;
            }
            "timeline" => {
                n.controls = field(
                    &mut o,
                    "controls",
                    vec![
                        "play".into(),
                        "reset".into(),
                        "speed".into(),
                        "forward".into(),
                        "backward".into(),
                    ],
                )?;
                if n.controls.len() > 8
                    || n.controls.iter().any(|s| {
                        !["play", "pause", "reset", "speed", "forward", "backward"]
                            .contains(&s.as_str())
                    })
                {
                    return Err("Invalid control".into());
                }
            }
            "play" | "pause" | "reset" | "speed" | "forward" | "backward" | "divider" => (),
            _ => return Err(format!("Unknown component {kind}")),
        }
        if let Some(k) = o.keys().next() {
            return Err(format!("Unexpected property {k} on {kind}"));
        }
        Ok(n)
    }
}
