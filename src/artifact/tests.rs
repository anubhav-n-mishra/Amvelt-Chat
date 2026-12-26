use super::*;
use render::{Command, actions, apply};
use serde_json::json;
const COUNTER: &str = r#"{"type":"interactive-ui","version":"1.0","title":"Counter","state":{"n":1},"computed":{"total":"n*2"},"tick":{"n":"min(1000000,n+1)"},"components":[{"type":"metric","value":"total"},{"type":"button","label":"Add","set":{"n":"n+1"}},{"type":"timeline"}]}"#;

#[test]
fn counter_autoplays_and_reaches_exact_target() {
    let source = counter_source("count from 1 to 200,000").unwrap();
    let (_, mut widgets) = parse(&source);
    let widget = &mut widgets[0];
    widget.init().unwrap();
    assert!(widget.live.running);
    let Program::Ui(spec) = widget.live.program.take().unwrap() else {
        panic!()
    };
    assert_eq!(widget.live.speed, 30.);
    let state = &mut widget.versions[0].output.state;
    apply(&spec, state, &mut widget.live, Command::Pause).unwrap();
    assert!(!widget.live.running);
    apply(&spec, state, &mut widget.live, Command::Play).unwrap();
    for _ in 0..601 {
        apply(&spec, state, &mut widget.live, Command::Tick).unwrap();
    }
    assert_eq!(state["n"].as_f64(), Some(200000.));
    assert!(!widget.live.running);
    apply(&spec, state, &mut widget.live, Command::Reset).unwrap();
    assert_eq!(state["n"], 1);
}

#[test]
fn numeric_action_literal() {
    let source = COUNTER.replace(r#""n":"n+1""#, r#""n":0"#);
    let spec = Spec::parse(&source).unwrap();
    assert_eq!(
        actions(&spec.nodes[1].set, &spec.initial).unwrap()["n"],
        json!(0)
    );
}
#[test]
fn data_driven_diagrams() {
    let chart = r#"{"version":"1.0","type":"interactive-ui","title":"Water","state":{"h":[4,0,2,0,3]},"components":[{"type":"bar","value":"h","stack":"rainwater(h)","stack_label":"Water"}]}"#;
    let mut artifact = Artifact::new("ui", chart).unwrap();
    render_at(&mut artifact, 360.);
    let expr = expr::Expr::parse("rainwater([4,0,2,0,3])").unwrap();
    assert_eq!(
        expr.eval(&State::new()).unwrap(),
        json!([0., 3., 1., 3., 0.])
    );
    let branching = r#"{"version":"1.0","type":"interactive-ui","title":"Order fulfillment","components":[{"type":"flowchart","value":["Receive payment","Ship order","Request retry"],"edges":[[0,1],[0,2]],"edge_labels":["Paid","Failed"]}]}"#;
    let mut artifact = Artifact::new("ui", branching).unwrap();
    render_at(&mut artifact, 360.);
    let svg = artifact.export_svg().unwrap();
    assert!(svg.contains("Ship order") && svg.contains("Failed"));
}

#[test]
fn explicit_diagram_inputs_are_preserved() {
    let source = diagram_input::source("Visualize trapping rain water [9,0,2,7]").unwrap();
    let (_, mut artifacts) = parse(&source);
    assert_eq!(
        artifacts[0].version().output.state["heights"],
        json!([9, 0, 2, 7])
    );
    render_at(&mut artifacts[0], 360.);
    let source = diagram_input::source(
        "Draw a flowchart: Intake -> Review; Review -> Accept; Review -> Reject",
    )
    .unwrap();
    let (_, mut artifacts) = parse(&source);
    let artifact = &mut artifacts[0];
    render_at(artifact, 360.);
    let spec: serde_json::Value = serde_json::from_str(&artifact.version().source).unwrap();
    assert_eq!(
        spec["components"][0]["edges"],
        json!([[0, 1], [1, 2], [1, 3]])
    );
    assert_eq!(
        spec["components"][0]["value"],
        json!(["Intake", "Review", "Accept", "Reject"])
    );
}
#[test]
fn calculator_divides_safely() {
    let (_, mut widgets) = parse(&calculator_source("make a calculator").unwrap());
    let widget = &mut widgets[0];
    widget.init().unwrap();
    let Program::Ui(spec) = widget.live.program.as_ref().unwrap() else {
        panic!()
    };
    let value = spec.nodes[1].value.as_ref().unwrap();
    let mut input = spec.initial.clone();
    input.insert("a".into(), json!(12));
    input.insert("op".into(), json!("÷"));
    assert_eq!(value.eval(&input).unwrap(), "Cannot divide by zero");
    input.insert("b".into(), json!(4));
    assert_eq!(value.eval(&input).unwrap().as_f64(), Some(3.));
}

fn parse(s: &str) -> (Parser, Vec<Artifact>) {
    let mut parser = Parser::default();
    let mut apps = vec![];
    for c in s.chars() {
        parser.feed(&c.to_string(), &mut apps);
    }
    parser.finish(&mut apps);
    (parser, apps)
}
#[test]
fn stream_mixed() {
    let s = format!(
        "Intro\n```json\n:::ui\n{COUNTER}\n:::\n```\n:::ui\n{COUNTER}\n:::\nMore\n:::ui\n{COUNTER}\n:::\nEnd"
    );
    let (p, a) = parse(&s);
    assert_eq!(a.len(), 2);
    assert!(matches!(
        &p.parts[..],
        [
            Part::Text(_),
            Part::Widget(0),
            Part::Text(_),
            Part::Widget(1),
            Part::Text(_)
        ]
    ));
    assert_ne!(a[0].id, a[1].id);
    for s in [
        ":::ui\n{",
        ":::app\n<script>",
        ":::ui\n{}\n:::",
        ":::app\n<app/>\n:::",
    ] {
        let (p, a) = parse(s);
        assert!(a.is_empty());
        assert!(matches!(&p.parts[..], [Part::Invalid(..)]));
    }
}
#[test]
fn invalid_schema() {
    for bad in [
        "unknown",
        "badAction",
        "invalidComputed",
        "cyclic",
        "oversized",
    ] {
        let mut v: serde_json::Value = serde_json::from_str(COUNTER).unwrap();
        match bad {
            "unknown" => v["components"][0]["type"] = json!("iframe"),
            "badAction" => v["tick"] = json!({"secret":"n"}),
            "invalidComputed" => v["computed"] = json!({"total":"1/0"}),
            "cyclic" => v["computed"] = json!({"total":"total+1"}),
            _ => v["state"]["n"] = json!(vec![1; 2049]),
        }
        assert!(Artifact::new("ui", &v.to_string()).is_err());
    }
}
#[test]
fn persistence_versions() {
    let mut app = Artifact::new("ui", COUNTER).unwrap();
    app.init().unwrap();
    let id = app.id;
    let Program::Ui(spec) = app.live.program.take().unwrap() else {
        panic!()
    };
    apply(
        &spec,
        &mut app.versions[0].output.state,
        &mut app.live,
        Command::Tick,
    )
    .unwrap();
    assert_eq!(app.live.env["total"].as_f64(), Some(4.));
    app.revise(Artifact::new("ui", COUNTER).unwrap()).unwrap();
    let mut stored: Artifact = serde_json::from_str(&serde_json::to_string(&app).unwrap()).unwrap();
    assert_eq!(stored.id, id);
    assert_eq!(stored.version().output.state["n"], 1);
    stored.restore(0);
    stored.init().unwrap();
    assert_eq!(stored.live.env["total"].as_f64(), Some(4.));
    stored.reset();
    assert_eq!(stored.version().output.state["n"], 1);
}
#[test]
fn no_external_markup() {
    for element in [
        "<img src='https://example.org'/>",
        "<button id='b' onclick='x()'/>",
        "<iframe/>",
        "<style>p{background:url(x)}</style>",
        "<script src='x'/>",
        "<svg onload='x()'/>",
    ] {
        let source = format!(
            "<app>{element}<script>function update(s,e){{return {{state:s}}}}</script></app>"
        );
        assert!(Artifact::new("app", &source).is_err());
    }
}
fn render_at(a: &mut Artifact, width: f32) {
    let ctx = eframe::egui::Context::default();
    let input = eframe::egui::RawInput {
        screen_rect: Some(eframe::egui::Rect::from_min_size(
            eframe::egui::Pos2::ZERO,
            eframe::egui::vec2(width, 760.),
        )),
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        eframe::egui::CentralPanel::default().show(ctx, |ui| {
            a.render(ui, false).unwrap();
        });
    });
    assert!(!output.shapes.is_empty());
}
#[test]
fn responsive() {
    for width in [320., 640., 1100.] {
        render_at(&mut Artifact::new("ui", COUNTER).unwrap(), width);
    }
}
#[test]
fn exports_are_inert_and_offline() {
    let mut widget=Artifact::new("ui",r#"{"type":"interactive-ui","version":"1.0","title":"</script><script>alert(1)</script>","state":{"n":2},"components":[{"type":"metric","value":"n"}]}"#).unwrap();
    widget.init().unwrap();
    let html = widget.export_html().unwrap();
    assert!(!html.contains("<script>alert"));
    assert!(html.contains("connect-src 'none'"));
    let mut chart=Artifact::new("ui",r#"{"type":"interactive-ui","version":"1.0","title":"Plot","components":[{"type":"line","value":"range(9)","y":"x*x"}]}"#).unwrap();
    chart.init().unwrap();
    let svg = chart.export_svg().unwrap();
    assert!(svg.contains("<line"));
    assert!(!svg.contains("<script"));
}
#[test]
#[ignore = "run with cargo test --test generation replay_scenarios -- --ignored"]
fn replay_scenarios() {
    for n in 1..=10 {
        let output = std::fs::read_to_string(format!("tests/fixtures/qwen-{n}.txt")).unwrap();
        let (p, mut apps) = parse(&output);
        for part in p.parts {
            if let Part::Invalid(e, _) = part {
                panic!("{n}: {e}")
            }
        }
        assert_eq!(apps.len(), 1);
        let a = &mut apps[0];
        render_at(a, 360.);
        if n == 10 {
            let Program::App(app) = a.live.program.as_ref().unwrap() else {
                panic!()
            };
            let output = app
                .dispatch(&State::new(), json!({"id":"rock"}))
                .recv_timeout(std::time::Duration::from_secs(3))
                .unwrap()
                .unwrap();
            assert!(
                ["Draw", "You Win", "You Lose"]
                    .contains(&output.fields["result"].as_str().unwrap())
            );
            assert_eq!(
                output.state["score"],
                if output.fields["result"] == "Draw" {
                    0
                } else {
                    1
                }
            );
            println!("Scenario 10 executed in a Windows job");
            continue;
        }
        render_at(a, 920.);
        let Program::Ui(spec) = a.live.program.take().unwrap() else {
            panic!()
        };
        let state = &mut a.versions[0].output.state;
        for _ in 0..match n {
            1 => 3,
            3 => 12,
            _ => 0,
        } {
            apply(&spec, state, &mut a.live, Command::Tick).unwrap();
        }
        match n {
            1 => assert_eq!(state["n"].as_f64(), Some(4.)),
            2 => assert_eq!(
                spec.nodes[4]
                    .value
                    .as_ref()
                    .unwrap()
                    .eval(&a.live.env)
                    .unwrap()
                    .as_f64(),
                Some(20.)
            ),
            3 => assert_eq!(state["a"], json!([1, 2, 3, 5])),
            4 | 7 | 8 => {
                for index in match n {
                    4 => vec![1, 2],
                    7 => vec![1, 1],
                    _ => vec![1, 4, 7],
                } {
                    let changes = actions(&spec.nodes[index].set, &a.live.env).unwrap();
                    apply(&spec, state, &mut a.live, Command::Set(changes)).unwrap();
                    if n == 4 && index == 1 {
                        assert_eq!(state["tree"], json!([3]));
                    }
                }
                if n == 4 {
                    assert_eq!(state["tree"], json!([]));
                }
                if n == 7 {
                    assert_eq!(state["hits"].as_f64(), Some(1.));
                    assert_eq!(state["misses"].as_f64(), Some(1.));
                }
                if n == 8 {
                    assert_eq!(state["score"].as_f64(), Some(3.));
                }
            }
            _ => (),
        }
        println!("Scenario {n} rendered");
    }
}
#[test]
fn expressions() {
    let env = State::new();
    assert_eq!(
        expr::Expr::parse("2+3*4")
            .unwrap()
            .eval(&env)
            .unwrap()
            .as_f64(),
        Some(14.)
    );
    assert!(expr::Expr::parse("fetch('http')").is_err());
    assert!(expr::Expr::parse("1/0").unwrap().eval(&env).is_err());
}
