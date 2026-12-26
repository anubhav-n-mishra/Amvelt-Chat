use super::{
    expr::{Expr, State},
    schema::{Node, Spec},
    visual,
};
use eframe::egui::*;
use std::fmt::Write;

fn portable(expr: &Expr) -> bool {
    match expr {
        Expr::Call(op, args) => {
            matches!(
                op.as_str(),
                "+" | "-"
                    | "*"
                    | "/"
                    | "%"
                    | "^"
                    | "neg"
                    | "abs"
                    | "sqrt"
                    | "round"
                    | "floor"
                    | "ceil"
                    | "sin"
                    | "cos"
                    | "log"
                    | "log2"
                    | "max"
                    | "min"
                    | "pow"
                    | "if"
                    | "=="
                    | "!="
                    | "<"
                    | "<="
                    | ">"
                    | ">="
                    | "&&"
                    | "||"
                    | "!"
            ) && args.iter().all(portable)
        }
        _ => true,
    }
}
fn supported(node: &Node) -> bool {
    matches!(
        node.kind.as_str(),
        "text"
            | "metric"
            | "progress"
            | "status"
            | "button"
            | "slider"
            | "number"
            | "stepper"
            | "checkbox"
            | "toggle"
            | "text-input"
            | "row"
            | "column"
            | "grid"
            | "card"
            | "container"
            | "divider"
    ) && node
        .value
        .iter()
        .chain(&node.when)
        .chain(node.set.values())
        .all(portable)
        && node.children.iter().all(supported)
}
pub fn html(spec: &Spec, state: &State) -> Option<String> {
    if !spec.nodes.iter().all(supported)
        || !spec.computed.iter().all(|(_, e)| portable(e))
        || !spec.tick.is_empty()
    {
        return None;
    }
    let data = serde_json::json!({"title":spec.title,"state":state,"computed":spec.computed,"nodes":spec.nodes});
    // Only a typed tree is embedded. No model text is inserted into executable code.
    let encoded = data
        .to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026");
    Some(include_str!("standalone.html").replace("<!--DATA-->", &encoded))
}

fn find(nodes: &[Node]) -> Option<&Node> {
    nodes.iter().find_map(|n| {
        if matches!(
            n.kind.as_str(),
            "line"
                | "bar"
                | "scatter"
                | "pie"
                | "histogram"
                | "heatmap"
                | "tree"
                | "graph"
                | "network"
                | "flowchart"
        ) {
            Some(n)
        } else {
            find(&n.children)
        }
    })
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn color(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}
pub fn chart_svg(nodes: &[Node], env: &State) -> Option<String> {
    let node = find(nodes)?;
    let ctx = Context::default();
    let mut ok = false;
    let mut height = 0.;
    let out = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(720., 3300.))),
            ..Default::default()
        },
        |ctx| {
            ctx.set_visuals(Visuals::light());
            CentralPanel::default().frame(Frame::new()).show(ctx, |ui| {
                ok = visual::chart(ui, node, env).is_ok();
                height = ui.min_rect().height();
            });
        },
    );
    if !ok {
        return None;
    }
    let mut svg =
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 720 {height}\">");
    for clipped in out.shapes {
        match clipped.shape {
            Shape::LineSegment {
                points: [a, b],
                stroke,
            } => write!(
                svg,
                "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"{}\"/>",
                a.x,
                a.y,
                b.x,
                b.y,
                color(stroke.color),
                stroke.width
            )
            .ok()?,
            Shape::Rect(r) => write!(
                svg,
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
                r.rect.left(),
                r.rect.top(),
                r.rect.width(),
                r.rect.height(),
                color(r.fill)
            )
            .ok()?,
            Shape::Circle(c) => write!(
                svg,
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{}\"/>",
                c.center.x,
                c.center.y,
                c.radius,
                color(c.fill)
            )
            .ok()?,
            Shape::Path(p) => {
                let pts = p
                    .points
                    .iter()
                    .map(|q| format!("{},{}", q.x, q.y))
                    .collect::<Vec<_>>()
                    .join(" ");
                write!(
                    svg,
                    "<polygon points=\"{pts}\" fill=\"{}\"/>",
                    color(p.fill)
                )
                .ok()?;
            }
            Shape::Text(t) => write!(
                svg,
                "<text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"13\">{}</text>",
                t.pos.x,
                t.pos.y + 13.,
                escape(t.galley.text())
            )
            .ok()?,
            _ => (),
        }
    }
    svg.push_str("</svg>");
    Some(svg)
}
