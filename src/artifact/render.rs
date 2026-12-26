use super::{
    Artifact, Live, Program,
    expr::{Result, State, display, number, truth},
    schema::{Actions, Node, Spec},
    visual,
};
use eframe::egui::*;
use serde_json::{Value as V, json};
use std::{
    sync::mpsc::TryRecvError,
    time::{Duration, Instant},
};

pub enum Command {
    Set(State),
    Tick,
    Back,
    Reset,
    Play,
    Pause,
    Speed(f64),
    Seek(u64),
}
pub(super) fn apply(spec: &Spec, state: &mut State, live: &mut Live, cmd: Command) -> Result<bool> {
    let mut next = state.clone();
    let mut save = true;
    let mut step = live.step;
    match cmd {
        Command::Set(changes) => {
            next.extend(changes);
            step = 0;
        }
        Command::Tick => {
            for (k, e) in &spec.tick {
                next.insert(k.clone(), e.eval(&live.env)?);
            }
            if next == *state {
                live.running = false;
                return Ok(false);
            }
            step += 1;
        }
        Command::Reset => {
            next = spec.initial.clone();
            live.running = false;
            step = 0;
            live.fraction = 0.;
        }
        Command::Back => {
            if let Some(prev) = live.undo.pop_back() {
                live.redo.push(state.clone());
                next = prev;
                step = step.saturating_sub(1);
            }
            live.running = false;
            save = false;
        }
        Command::Play => {
            live.running = !live.running;
            live.last = None;
            return Ok(false);
        }
        Command::Pause => {
            live.running = false;
            return Ok(false);
        }
        Command::Speed(s) => {
            live.speed = s;
            return Ok(false);
        }
        Command::Seek(target) => {
            live.running = false;
            if target < step {
                next = spec.initial.clone();
                step = 0;
            }
            for _ in step..target {
                let env = spec.derive(&next)?;
                for (k, e) in &spec.tick {
                    next.insert(k.clone(), e.eval(&env)?);
                }
            }
            step = target;
        }
    }
    let env = spec.derive(&next)?;
    live.step = step;
    if save && next != *state {
        live.undo.push_back(state.clone());
        if live.undo.len() > 32 {
            live.undo.pop_front();
        }
        live.redo.clear();
    }
    let changed = *state != next;
    *state = next;
    live.env = env;
    Ok(changed)
}

impl Artifact {
    pub fn render(&mut self, ui: &mut Ui, reduced: bool) -> Result<bool> {
        self.init()?;
        let live = &mut self.live;
        let output = &mut self.versions[self.current].output;
        let mut changed = false;
        let program = live.program.take().unwrap();
        let result = (|| {
            match &program {
                Program::App(app) => {
                    if let Some(rx) = &live.pending {
                        match rx.try_recv() {
                            Ok(result) => {
                                live.pending = None;
                                *output = result?;
                                changed = true;
                            }
                            Err(TryRecvError::Disconnected) => {
                                live.pending = None;
                                return Err("Worker disconnected".into());
                            }
                            Err(TryRecvError::Empty) => (),
                        }
                    }
                    let event = ui
                        .add_enabled_ui(live.pending.is_none(), |ui| app.draw(ui, output))
                        .inner;
                    if !live.initialized || event.is_some() {
                        live.initialized = true;
                        live.pending = Some(
                            app.dispatch(&output.state, event.unwrap_or(json!({"id":"init"}))),
                        );
                    }
                    if live.pending.is_some() {
                        ui.spinner();
                        ui.ctx().request_repaint_after(Duration::from_millis(30));
                    }
                }
                Program::Ui(spec) => {
                    let mut cmd = None;
                    let mut budget = 384;
                    draw(ui, &spec.nodes, &live.env, live, &mut cmd, &mut budget)?;
                    let now = Instant::now();
                    let dt = live
                        .last
                        .replace(now)
                        .map_or(0., |time| now.duration_since(time).as_secs_f64().min(0.25));
                    let result = (|| {
                        let mut update = false;
                        if let Some(cmd) = cmd {
                            match apply(spec, &mut output.state, live, cmd) {
                                Ok(v) => {
                                    update = v;
                                    live.notice.clear();
                                }
                                Err(e) => {
                                    live.notice = e;
                                    live.running = false;
                                }
                            }
                        }
                        if live.running {
                            live.fraction += dt * live.speed;
                            let ticks = (live.fraction as usize).min(128);
                            live.fraction -= ticks as f64;
                            for _ in 0..ticks {
                                update |= apply(spec, &mut output.state, live, Command::Tick)?;
                                if !live.running {
                                    break;
                                }
                            }
                            ui.ctx()
                                .request_repaint_after(Duration::from_millis(if reduced {
                                    150
                                } else {
                                    30
                                }));
                        }
                        if !live.notice.is_empty() {
                            ui.colored_label(ui.visuals().error_fg_color, &live.notice);
                        }
                        Ok::<_, String>(update)
                    })();
                    changed = result?;
                }
            }
            Ok(changed)
        })();
        live.program = Some(program);
        result
    }
    pub fn undo(&mut self, redo: bool) -> Result<()> {
        let state = &mut self.versions[self.current].output.state;
        let live = &mut self.live;
        if let Some(Program::Ui(s)) = &live.program {
            live.running = false;
            if redo {
                if let Some(next) = live.redo.pop() {
                    live.undo.push_back(state.clone());
                    *state = next;
                    live.env = s.derive(state)?;
                }
            } else {
                if let Some(prev) = live.undo.pop_back() {
                    live.redo.push(state.clone());
                    *state = prev;
                    live.env = s.derive(state)?;
                    live.step = live.step.saturating_sub(1);
                }
            }
        }
        Ok(())
    }
}

pub(super) fn actions(set: &Actions, env: &State) -> Result<State> {
    set.iter()
        .map(|(k, e)| Ok((k.clone(), e.eval(env)?)))
        .collect()
}
fn draw(
    ui: &mut Ui,
    nodes: &[Node],
    env: &State,
    live: &Live,
    cmd: &mut Option<Command>,
    budget: &mut usize,
) -> Result<()> {
    for (i, node) in nodes.iter().enumerate() {
        *budget = budget.checked_sub(1).ok_or("Render budget exceeded")?;
        if let Some(e) = &node.when
            && !truth(&e.eval(env)?)
        {
            continue;
        }
        let response = ui.push_id(i, |ui| draw_node(ui, node, env, live, cmd, budget));
        if !node.tooltip.is_empty() {
            response.response.on_hover_text(&node.tooltip);
        }
        response.inner?;
    }
    Ok(())
}
fn draw_node(
    ui: &mut Ui,
    n: &Node,
    env: &State,
    live: &Live,
    cmd: &mut Option<Command>,
    budget: &mut usize,
) -> Result<()> {
    let kind = n.kind.as_str();
    let label = &n.label;
    let value = || n.value.as_ref().map_or(Ok(V::Null), |e| e.eval(env));
    let child = |ui: &mut Ui, cmd: &mut Option<Command>, budget: &mut usize| {
        draw(ui, &n.children, env, live, cmd, budget)
    };
    if !n.bind.is_empty() {
        let mut v = env[&n.bind].clone();
        let title = if label.is_empty() { &n.bind } else { label };
        let mut changed = false;
        match kind {
            "toggle" => {
                let b = truth(&v);
                changed = ui
                    .selectable_label(b, format!("{} · {}", title, if b { "On" } else { "Off" }))
                    .clicked();
                v = json!(!b);
            }
            "checkbox" => {
                let mut b = truth(&v);
                changed = ui.checkbox(&mut b, title).changed();
                v = json!(b)
            }
            "date" => {
                ui.label(title);
                let mut parts = display(&v)
                    .split('-')
                    .map(|s| s.parse::<u32>().unwrap_or(1))
                    .collect::<Vec<_>>();
                parts.resize(3, 1);
                ui.horizontal_wrapped(|ui| {
                    for (index, caption) in ["Year", "Month", "Day"].iter().enumerate() {
                        let max = match index {
                            0 => 9999,
                            1 => 12,
                            _ => match parts[1] {
                                2 if parts[0].is_multiple_of(400)
                                    || (parts[0].is_multiple_of(4)
                                        && !parts[0].is_multiple_of(100)) =>
                                {
                                    29
                                }
                                2 => 28,
                                4 | 6 | 9 | 11 => 30,
                                _ => 31,
                            },
                        };
                        changed |= ui
                            .add(
                                DragValue::new(&mut parts[index])
                                    .range(1..=max)
                                    .prefix(format!("{caption} ")),
                            )
                            .changed();
                        if parts[index] > max {
                            parts[index] = max;
                            changed = true;
                        }
                    }
                });
                v = json!(format!("{:04}-{:02}-{:02}", parts[0], parts[1], parts[2]));
            }
            "text-input" => {
                ui.label(title);
                let mut s = display(&v);
                changed = ui
                    .add(TextEdit::singleline(&mut s).char_limit(1024))
                    .changed();
                v = json!(s);
            }
            "radio" | "select" => {
                ui.label(title);
                let selected = display(&v);
                let choices = |ui: &mut Ui| {
                    for option in &n.options {
                        changed |= ui
                            .selectable_value(&mut v, option.clone(), display(option))
                            .changed()
                    }
                };
                if kind == "select" {
                    ComboBox::from_id_salt("select")
                        .selected_text(selected)
                        .show_ui(ui, choices);
                } else {
                    ui.horizontal_wrapped(choices);
                }
            }
            "range" => {
                ui.label(title);
                let mut low = number(&v[0])?;
                let mut high = number(&v[1])?;
                changed = ui
                    .add(Slider::new(&mut low, n.min..=high).step_by(n.step))
                    .changed();
                changed |= ui
                    .add(Slider::new(&mut high, low..=n.max).step_by(n.step))
                    .changed();
                v = json!([low, high]);
            }
            _ => {
                let mut x = number(&v)?;
                ui.label(title);
                if kind == "slider" {
                    changed = ui
                        .add(Slider::new(&mut x, n.min..=n.max).step_by(n.step))
                        .changed();
                } else {
                    ui.horizontal_wrapped(|ui| {
                        if kind == "stepper" && ui.button("−").clicked() {
                            x = (x - n.step).max(n.min);
                            changed = true
                        }
                        changed |= ui
                            .add(DragValue::new(&mut x).range(n.min..=n.max).speed(n.step))
                            .changed();
                        if kind == "stepper" && ui.button("+").clicked() {
                            x = (x + n.step).min(n.max);
                            changed = true
                        }
                    });
                }
                v = json!(x);
            }
        }
        if changed {
            let mut context = env.clone();
            context.insert(n.bind.clone(), v.clone());
            let mut changes = actions(&n.set, &context)?;
            changes.insert(n.bind.clone(), v);
            *cmd = Some(Command::Set(changes));
        }
        return Ok(());
    }
    match kind {
        "button" => {
            if ui.button(label).clicked() {
                *cmd = Some(Command::Set(actions(&n.set, env)?))
            }
        }
        "text" | "code" | "metric" | "math" | "status" | "progress" => {
            let v = value()?;
            let text = if v.is_null() {
                label.clone()
            } else {
                format!("{}{}", display(&v), n.suffix)
            };
            if !v.is_null() && !label.is_empty() {
                ui.weak(label);
            }
            match kind {
                "metric" => {
                    Frame::new()
                        .fill(ui.visuals().selection.bg_fill)
                        .corner_radius(9)
                        .inner_margin(8)
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(text)
                                    .color(ui.visuals().hyperlink_color)
                                    .size(26.)
                                    .strong(),
                            );
                        });
                }
                "status" => {
                    ui.colored_label(ui.visuals().hyperlink_color, format!("● {text}"));
                }
                "progress" => {
                    ui.add(
                        ProgressBar::new((number(&v)? / n.max) as f32)
                            .fill(Color32::from_rgb(0, 119, 103))
                            .text(RichText::new(text).color(ui.visuals().text_color()))
                            .desired_height(22.),
                    );
                }
                "math" | "code" => {
                    ui.monospace(text);
                }
                _ => {
                    ui.label(text);
                }
            }
        }
        "divider" => {
            ui.separator();
        }
        "row" | "grid" => {
            let cols = ((ui.available_width() / 180.) as usize)
                .clamp(1, if kind == "row" { 4 } else { 3 });
            for (i, group) in n.children.chunks(cols).enumerate() {
                ui.push_id(i, |ui| {
                    ui.columns(group.len(), |cols| {
                        for (col, elem) in cols.iter_mut().zip(group) {
                            draw(col, std::slice::from_ref(elem), env, live, cmd, budget)?
                        }
                        Ok::<_, String>(())
                    })
                })
                .inner?;
            }
        }
        "tabs" => {
            let id = ui.id().with("tabs");
            let mut tab = ui
                .data_mut(|d| d.get_temp::<usize>(id).unwrap_or(0))
                .min(n.children.len() - 1);
            ui.horizontal_wrapped(|ui| {
                for (i, c) in n.children.iter().enumerate() {
                    ui.selectable_value(&mut tab, i, &c.label);
                }
            });
            ui.data_mut(|d| d.insert_temp(id, tab));
            draw(
                ui,
                std::slice::from_ref(&n.children[tab]),
                env,
                live,
                cmd,
                budget,
            )?;
        }
        "card" | "container" | "column" | "accordion" | "scroll" => {
            if kind == "accordion" {
                if let Some(r) = ui
                    .collapsing(label, |ui| child(ui, cmd, budget))
                    .body_returned
                {
                    r?
                }
            } else {
                if !label.is_empty() {
                    ui.strong(label);
                }
                if kind == "scroll" {
                    ScrollArea::vertical()
                        .max_height(220.)
                        .show(ui, |ui| child(ui, cmd, budget))
                        .inner?
                } else if kind == "card" {
                    Frame::new()
                        .fill(ui.visuals().faint_bg_color)
                        .inner_margin(12)
                        .corner_radius(12)
                        .show(ui, |ui| child(ui, cmd, budget))
                        .inner?
                } else {
                    child(ui, cmd, budget)?
                }
            }
        }
        "repeat" => {
            let values = value()?;
            let list = values.as_array().ok_or("Expected array")?;
            if list.len() > 64 {
                return Err("Repeat limited to 64 entries".into());
            }
            let mut scope = env.clone();
            for (i, v) in list.iter().enumerate() {
                scope.insert("item".into(), v.clone());
                scope.insert("i".into(), json!(i));
                ui.push_id(i, |ui| draw(ui, &n.children, &scope, live, cmd, budget))
                    .inner?;
            }
        }
        "table" => {
            let data = value()?;
            let dynamic = if data.is_null() {
                None
            } else {
                Some(data.as_array().ok_or("Expected array")?)
            };
            let count = dynamic.map_or(n.rows.len(), Vec::len);
            let width = (ui.available_width() / n.columns.len() as f32).max(58.);
            ScrollArea::both().max_height(240.).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for c in &n.columns {
                        ui.add_sized(
                            [width, 22.],
                            Label::new(RichText::new(c).strong()).truncate(),
                        );
                    }
                });
                ScrollArea::vertical()
                    .max_height(205.)
                    .show_rows(ui, 24., count, |ui, range| {
                        for i in range {
                            let row = if let Some(values) = dynamic {
                                std::slice::from_ref(&values[i])
                            } else {
                                &n.rows[i]
                            };
                            ui.horizontal(|ui| {
                                for v in row {
                                    ui.add_sized([width, 24.], Label::new(display(v)).truncate());
                                }
                            });
                        }
                    });
            });
        }
        "svg" | "canvas" => visual::canvas(ui, &n.points),
        "timeline" | "play" | "pause" | "reset" | "speed" | "forward" | "backward" => {
            let controls = if kind == "timeline" {
                n.controls.iter().map(String::as_str).collect()
            } else {
                vec![kind]
            };
            ui.horizontal_wrapped(|ui| {
                for control in controls {
                    match control {
                        "play" => {
                            if ui
                                .add(
                                    Button::new(
                                        RichText::new(if live.running { "Pause" } else { "Play" })
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgb(91, 50, 191)),
                                )
                                .clicked()
                            {
                                *cmd = Some(Command::Play)
                            }
                        }
                        "pause" => {
                            if ui.button("Pause").clicked() {
                                *cmd = Some(Command::Pause)
                            }
                        }
                        "reset" => {
                            if ui.button("Reset").clicked() {
                                *cmd = Some(Command::Reset)
                            }
                        }
                        "forward" => {
                            if ui.button("Next").clicked() {
                                *cmd = Some(Command::Tick)
                            }
                        }
                        "backward" => {
                            if ui.button("Back").clicked() {
                                *cmd = Some(Command::Back)
                            }
                        }
                        "speed" => {
                            let mut speed = live.speed;
                            if ui
                                .add(
                                    Slider::new(&mut speed, 0.1..=500.)
                                        .logarithmic(true)
                                        .suffix(" /s"),
                                )
                                .changed()
                            {
                                *cmd = Some(Command::Speed(speed))
                            }
                        }
                        _ => (),
                    }
                }
            });
            if kind == "timeline" {
                let mut step = live.step.min(512);
                if ui
                    .add(Slider::new(&mut step, 0..=512).text("Step"))
                    .changed()
                {
                    *cmd = Some(Command::Seek(step))
                }
            }
        }
        _ => {
            if !label.is_empty() {
                ui.strong(label);
            }
            visual::chart(ui, n, env)?
        }
    }
    Ok(())
}
