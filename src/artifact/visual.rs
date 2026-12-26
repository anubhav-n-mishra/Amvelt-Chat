use super::{
    expr::{Result, State, display, number},
    schema::Node,
};
use eframe::egui::*;
use serde_json::Value as V;
pub type Shapes = Vec<Vec<V>>;

pub fn validate_shapes(shapes: &Shapes) -> Result<()> {
    if shapes.len() > 512 {
        return Err("Canvas limit exceeded".into());
    }
    for s in shapes {
        if s.len() != 6
            || !matches!(s[0].as_str(), Some("line" | "rect" | "circle"))
            || s[1..5]
                .iter()
                .any(|v| !v.as_f64().is_some_and(|x| x.abs() <= 10000.))
            || !s[5].as_str().is_some_and(|v| {
                v.len() == 7 && v.starts_with('#') && v[1..].bytes().all(|b| b.is_ascii_hexdigit())
            })
        {
            return Err("Invalid canvas command".into());
        }
    }
    Ok(())
}
pub fn canvas(ui: &mut Ui, shapes: &Shapes) {
    let w = ui.available_width().min(720.);
    let (r, _) = ui.allocate_exact_size(vec2(w, w / 2.), Sense::hover());
    let p = ui.painter().with_clip_rect(r);
    let scale = w / 400.;
    for s in shapes {
        let n = |i: usize| s[i].as_f64().unwrap() as f32 * scale;
        let pos = r.min + vec2(n(1), n(2));
        let size = vec2(n(3), n(4));
        let color = Color32::from_hex(s[5].as_str().unwrap()).unwrap_or(Color32::GRAY);
        match s[0].as_str().unwrap() {
            "line" => {
                p.line_segment([pos, r.min + size], Stroke::new(2_f32, color));
            }
            "circle" => {
                p.circle_filled(pos, size.x.abs(), color);
            }
            _ => {
                p.rect_filled(Rect::from_two_pos(pos, pos + size), 2., color);
            }
        }
    }
}
pub fn svg(shapes: &Shapes) -> String {
    let mut out =
        String::from("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 200\">");
    for s in shapes {
        let (x, y, w, h, c) = (&s[1], &s[2], &s[3], &s[4], s[5].as_str().unwrap());
        out.push_str(&match s[0].as_str().unwrap() {
            "circle" => format!("<circle cx=\"{x}\" cy=\"{y}\" r=\"{w}\" fill=\"{c}\"/>"),
            "line" => format!("<line x1=\"{x}\" y1=\"{y}\" x2=\"{w}\" y2=\"{h}\" stroke=\"{c}\"/>"),
            _ => format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"{c}\"/>"),
        });
    }
    out.push_str("</svg>");
    out
}

pub fn chart(ui: &mut Ui, node: &Node, env: &State) -> Result<()> {
    let data = node.value.as_ref().unwrap().eval(env)?;
    let values = data.as_array().ok_or("Expected chart array")?;
    if values.is_empty() {
        ui.weak("No data");
        return Ok(());
    }
    if matches!(
        node.kind.as_str(),
        "tree" | "graph" | "network" | "flowchart"
    ) {
        return diagram(ui, node, values);
    }
    let mut local = env.clone();
    let mut samples = Vec::with_capacity(values.len());
    if node.kind == "pie" && values.len() > 64 {
        return Err("Pie limited to 64 segments".into());
    }
    for x in values {
        let y = if let Some(expr) = &node.y {
            local.insert("x".into(), x.clone());
            number(&expr.eval(&local)?)?
        } else {
            number(x)?
        };
        if y.abs() > 1e30 {
            return Err("Chart value too large".into());
        }
        samples.push(y);
    }
    if node.kind == "histogram" {
        let lo = samples.iter().copied().reduce(f64::min).unwrap();
        let hi = samples.iter().copied().reduce(f64::max).unwrap();
        let mut bins = vec![0.; 10];
        for v in samples {
            bins[(((v - lo) / (hi - lo).max(f64::EPSILON) * 10.) as usize).min(9)] += 1.;
        }
        samples = bins;
    }
    let w = ui.available_width().min(720.);
    let (r, response) = ui.allocate_exact_size(vec2(w, 190.), Sense::hover());
    let r = r.shrink(8.);
    let p = ui.painter().with_clip_rect(r.expand(5.));
    let accent = ui.visuals().hyperlink_color;
    let lo = samples.iter().copied().fold(0., f64::min);
    let stack = node
        .stack
        .as_ref()
        .map(|expr| -> Result<Vec<f64>> {
            let data = expr.eval(env)?;
            let values = data.as_array().ok_or("Expected stack array")?;
            if values.len() != samples.len() {
                return Err("Bar and stack lengths differ".into());
            }
            let extra = values.iter().map(number).collect::<Result<Vec<_>>>()?;
            if samples.iter().any(|&v| v < 0.) || extra.iter().any(|&v| !(0.0..=1e30).contains(&v))
            {
                return Err("Stacked bars need nonnegative values".into());
            }
            Ok(extra)
        })
        .transpose()?;
    let hi = samples
        .iter()
        .enumerate()
        .map(|(i, &v)| v + stack.as_ref().map_or(0., |extra| extra[i]))
        .fold(0., f64::max);
    let stack_color = Color32::from_rgb(0, 153, 174);
    let height = |v: f64| ((v - lo) / (hi - lo).max(1e-12)) as f32;
    let step = r.width() / samples.len() as f32;
    let base = r.bottom() - height(0.) * r.height();
    p.hline(
        r.x_range(),
        base,
        Stroke::new(1_f32, ui.visuals().weak_text_color()),
    );
    if node.kind == "pie" {
        let total = samples.iter().map(|v| v.max(0.)).sum::<f64>();
        let mut start = 0.;
        for (i, &v) in samples.iter().enumerate() {
            let angle = (v.max(0.) / total.max(1e-12)) as f32 * std::f32::consts::TAU;
            let mut points = vec![r.center()];
            for j in 0..=32 {
                points.push(
                    r.center()
                        + Vec2::angled(start + angle * j as f32 / 32.)
                            * r.height().min(r.width())
                            * 0.48,
                );
            }
            for pair in points[1..].windows(2) {
                p.add(Shape::convex_polygon(
                    vec![r.center(), pair[0], pair[1]],
                    accent.gamma_multiply(0.45 + 0.55 * ((i % 5) as f32) / 4.),
                    Stroke::NONE,
                ));
            }
            start += angle;
        }
    } else {
        let mut previous = None;
        for (i, &v) in samples.iter().enumerate() {
            let pt = pos2(
                r.left() + step * (i as f32 + 0.5),
                r.bottom() - height(v) * r.height(),
            );
            match node.kind.as_str() {
                "line" => {
                    if let Some(prev) = previous {
                        p.line_segment([prev, pt], Stroke::new(2_f32, accent));
                    }
                    previous = Some(pt);
                }
                "scatter" => {
                    p.circle_filled(pt, 3., accent);
                }
                "heatmap" => {
                    let cols = (samples.len() as f32).sqrt().ceil();
                    let cell = vec2(r.width() / cols, r.height() / cols);
                    let pos = r.min
                        + vec2(
                            (i as f32 % cols) * cell.x,
                            (i as f32 / cols).floor() * cell.y,
                        );
                    p.rect_filled(
                        Rect::from_min_size(pos, cell).shrink(1.),
                        2.,
                        accent.gamma_multiply(0.15 + 0.85 * height(v)),
                    );
                }
                _ => {
                    p.rect_filled(
                        Rect::from_two_pos(
                            pos2(pt.x - step * 0.4, base),
                            pos2(pt.x + step * 0.4, pt.y),
                        ),
                        2.,
                        accent,
                    );
                    if let Some(extra) = &stack
                        && extra[i] > 0.
                    {
                        let top = r.bottom() - height(v + extra[i]) * r.height();
                        p.rect_filled(
                            Rect::from_min_max(
                                pos2(pt.x - step * 0.4, top),
                                pos2(pt.x + step * 0.4, pt.y),
                            ),
                            1.,
                            stack_color,
                        );
                    }
                }
            }
        }
    }
    if let Some(pos) = response.hover_pos() {
        let index = (((pos.x - r.left()) / step) as usize).min(samples.len() - 1);
        if matches!(node.kind.as_str(), "line" | "bar" | "scatter") {
            let x = r.left() + step * (index as f32 + 0.5);
            p.vline(
                x,
                r.y_range(),
                Stroke::new(1_f32, ui.visuals().weak_text_color()),
            );
            p.circle_filled(
                pos2(x, r.bottom() - height(samples[index]) * r.height()),
                4.,
                accent,
            );
        }
        let mut detail = format!("Index {index} · {}", samples[index]);
        if let Some(extra) = &stack {
            detail.push_str(&format!(" + {} {}", extra[index], node.stack_label));
        }
        response.on_hover_text(detail);
    }
    if stack.is_some() {
        ui.colored_label(
            stack_color,
            if node.stack_label.is_empty() {
                "Stack"
            } else {
                &node.stack_label
            },
        );
    }
    ui.weak(format!(
        "{} samples   ·   {:.2} to {:.2}",
        samples.len(),
        lo,
        hi
    ));
    Ok(())
}

fn diagram(ui: &mut Ui, node: &Node, values: &[V]) -> Result<()> {
    if values.len() > 64 {
        return Err("Diagram limited to 64 nodes".into());
    }
    let mut edges = node.edges.clone();
    let mut positions = Vec::new();
    if node.kind == "tree" {
        let nums = values.iter().map(number).collect::<Result<Vec<_>>>()?;
        let mut links = vec![[None, None]; nums.len()];
        positions.push((0.5, 0.));
        for i in 1..nums.len() {
            let (mut j, mut offset) = (0, 0.25);
            loop {
                let side = usize::from(nums[i] >= nums[j]);
                if let Some(next) = links[j][side] {
                    j = next;
                    offset *= 0.5;
                } else {
                    links[j][side] = Some(i);
                    edges.push([j, i]);
                    let (x, y) = positions[j];
                    positions.push((x + if side == 0 { -offset } else { offset }, y + 1.));
                    break;
                }
            }
        }
    } else if node.kind == "flowchart" {
        positions = flow_positions(values.len(), &edges)?;
    } else {
        for i in 0..values.len() {
            let angle = std::f32::consts::TAU * i as f32 / values.len() as f32;
            positions.push((0.5 + 0.36 * angle.cos(), 0.5 + 0.40 * angle.sin()));
        }
    }
    let depth = positions.iter().map(|v| v.1).fold(1_f32, f32::max);
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), (depth * 82. + 80.).max(230.)),
        Sense::hover(),
    );
    let p = ui.painter().with_clip_rect(r);
    let pts = positions
        .iter()
        .map(|&(x, y)| {
            pos2(
                r.left() + x * r.width(),
                r.top() + 24. + y / depth * (r.height() - 48.),
            )
        })
        .collect::<Vec<_>>();
    let node_width = if node.kind == "flowchart" {
        (r.width() / 3. - 10.).clamp(38., 168.)
    } else {
        (r.width() * 0.18).clamp(42., 126.)
    };
    let half = vec2(node_width / 2., 19.);
    for (index, [i, j]) in edges.into_iter().enumerate() {
        if i >= pts.len() || j >= pts.len() {
            return Err("Edge outside diagram".into());
        }
        let stroke = Stroke::new(1.5_f32, ui.visuals().hyperlink_color);
        if i == j {
            p.circle_stroke(pts[i] + vec2(half.x - 8., -19.), 12., stroke);
            continue;
        }
        let vector = pts[j] - pts[i];
        if vector.length() < 1. {
            continue;
        }
        let direction = vector.normalized();
        let border = (half.x / direction.x.abs())
            .min(half.y / direction.y.abs())
            .min(vector.length() * 0.42);
        let from = pts[i] + direction * border;
        let to = pts[j] - direction * border;
        let wing = vec2(-direction.y, direction.x) * 4.;
        p.line_segment([from, to], stroke);
        p.line_segment([to, to - direction * 8. + wing], stroke);
        p.line_segment([to, to - direction * 8. - wing], stroke);
        if let Some(label) = node.edge_labels.get(index).filter(|s| !s.is_empty()) {
            let center = from.lerp(to, 0.5) + vec2(8., 0.);
            let layout = p.layout_no_wrap(
                label.chars().take(24).collect(),
                FontId::proportional(11.),
                ui.visuals().text_color(),
            );
            let rect = Rect::from_center_size(center, layout.size() + vec2(8., 4.));
            p.rect_filled(rect, 4., ui.visuals().extreme_bg_color);
            p.galley(
                center - layout.size() / 2.,
                layout,
                ui.visuals().text_color(),
            );
        }
    }
    for (i, &pt) in pts.iter().enumerate() {
        let label = display(&values[i]);
        let rect = Rect::from_center_size(pt, half * 2.);
        p.rect_filled(rect, 9., ui.visuals().selection.bg_fill);
        let layout = p.layout(
            label.clone(),
            FontId::proportional(13.),
            ui.visuals().text_color(),
            node_width - 10.,
        );
        p.with_clip_rect(rect.shrink(3.)).galley(
            pt - layout.size() / 2.,
            layout,
            ui.visuals().text_color(),
        );
        ui.interact(rect, ui.id().with(i), Sense::hover())
            .on_hover_text(label);
    }
    Ok(())
}

fn flow_positions(count: usize, edges: &[[usize; 2]]) -> Result<Vec<(f32, f32)>> {
    let mut outgoing = vec![Vec::new(); count];
    let mut incoming = vec![0_usize; count];
    for &[from, to] in edges {
        if from >= count || to >= count {
            return Err("Edge outside diagram".into());
        }
        if from != to {
            outgoing[from].push(to);
            incoming[to] += 1;
        }
    }
    let mut ranks = vec![0; count];
    let mut queue = (0..count)
        .filter(|&i| incoming[i] == 0)
        .collect::<std::collections::VecDeque<_>>();
    let mut seen = vec![false; count];
    for fallback in 0..count {
        if !seen[fallback] && queue.is_empty() {
            queue.push_back(fallback);
        }
        while let Some(from) = queue.pop_front() {
            if std::mem::replace(&mut seen[from], true) {
                continue;
            }
            for &to in &outgoing[from] {
                if seen[to] {
                    continue;
                }
                ranks[to] = ranks[to].max(ranks[from] + 1);
                incoming[to] = incoming[to].saturating_sub(1);
                if incoming[to] == 0 {
                    queue.push_back(to);
                }
            }
        }
    }
    let mut rows = vec![Vec::new(); count];
    for (index, rank) in ranks.into_iter().enumerate() {
        rows[rank].push(index);
    }
    let mut positions = vec![(0., 0.); count];
    let mut row = 0;
    for row_nodes in rows {
        for group in row_nodes.chunks(3) {
            for (column, &node) in group.iter().enumerate() {
                positions[node] = ((column as f32 + 0.5) / group.len() as f32, row as f32);
            }
            row += 1;
        }
    }
    Ok(positions)
}
