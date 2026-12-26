use super::*;
#[test]
fn file_chunks_bypass_chat_limit_and_survive_reload() {
    let ctx = Context::default();
    let mut app = app(&ctx);
    let mut msg = Message::new("assistant", "a".repeat(1_048_577));
    msg.file = files::requested("write a text file");
    app.chats[0].messages.push(msg);
    app.finish(&ctx, Ok(()));
    let path = app.store.root.clone();
    drop(app);
    let (_, _, chats) = Store::open_at(path).unwrap();
    let msg = &chats[0].messages[0];
    assert!(msg.file.as_ref().unwrap().complete);
    assert_eq!(msg.content.len(), 1_048_577);
}

#[test]
#[ignore = "requires local Ollama"]
fn live_html_file() {
    let ctx = Context::default();
    let mut app = app(&ctx);
    app.settings.model = "qwen-local:latest".into();
    app.models.push(app.settings.model.clone());
    app.settings.memory = "PRIVATE_PROFILE_CANARY".into();
    app.settings.terminal.think = Some(serde_json::json!(false));
    app.chats[0].draft = "genrate me a html file that teaches syntax of cpp interactively".into();
    app.send(&ctx);
    let start = std::time::Instant::now();
    while app.stream.is_some() && start.elapsed().as_secs() < 180 {
        app.poll(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    app.engine.shutdown();
    assert!(app.error.is_empty(), "{}", app.error);
    let reply = app.chats[0].messages.last().unwrap();
    assert!(reply.file.as_ref().unwrap().complete);
    assert!(!reply.content.contains("PRIVATE_PROFILE_CANARY"));
    assert!(reply.content.contains("<script"));
    std::fs::write("target/lesson-test.html", &reply.content).unwrap();
    println!("{} bytes", reply.content.len());
}
use eframe::egui::{Pos2, RawInput, Rect, Shape, vec2};
fn app(ctx: &Context) -> App {
    let root = std::env::temp_dir().join(format!(
        "lumen-test-{}-{}",
        std::process::id(),
        Chat::new().id
    ));
    let (store, settings, chats) = Store::open_at(root).unwrap();
    App::new_offline(ctx, store, settings, chats)
}
fn text(shapes: &[egui::epaint::ClippedShape], label: &str) -> Rect {
    shapes
        .iter()
        .find_map(|s| {
            if let Shape::Text(t) = &s.shape
                && t.galley.text().contains(label)
            {
                Some(t.visual_bounding_rect())
            } else {
                None
            }
        })
        .unwrap_or_else(|| panic!("Missing {label}"))
}
#[test]
fn long_memory_keeps_actions_visible_and_esc_cancels() {
    let ctx = Context::default();
    let mut app = app(&ctx);
    app.settings.memory = "Saved note".into();
    app.memory = Some("A long personal note with several lines of text.\n".repeat(250));
    for size in [vec2(640., 480.), vec2(1536., 840.)] {
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let mut shapes = Vec::new();
        for _ in 0..3 {
            shapes = ctx
                .run(
                    RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| app.draw(ctx),
                )
                .shapes;
        }
        for label in ["Save", "Cancel"] {
            let bounds = text(&shapes, label);
            assert!(
                screen.contains_rect(bounds),
                "{label} outside window: {bounds:?}"
            );
        }
    }
    let _ = ctx.run(
        RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ctx| app.draw(ctx),
    );
    assert!(app.memory.is_none());
    assert_eq!(app.settings.memory, "Saved note");
}

#[test]
fn chat_layout() {
    let ctx = Context::default();
    let mut app = app(&ctx);
    app.models.push("local".into());
    app.settings.model = "local".into();
    let chat = &mut app.chats[0];
    chat.messages
        .push(Message::new("user", "User prompt".into()));
    chat.messages
        .push(Message::new("assistant", "Assistant response".into()));
    for (w, h) in [(1100., 760.), (640., 480.)] {
        let mut shapes = vec![];
        for _ in 0..3 {
            shapes = ctx
                .run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, h))),
                        ..Default::default()
                    },
                    |ctx| app.draw(ctx),
                )
                .shapes;
        }
        let input = text(&shapes, "Message your local model");
        let reply = text(&shapes, "Assistant response");
        let send = text(&shapes, "Send");
        assert!(
            reply.top() > 60.
                && reply.bottom() < input.top()
                && input.top() > h - 220.
                && send.bottom() < h,
            "reply {reply:?} input {input:?} send {send:?}"
        );
    }
}
#[test]
fn store_roundtrip() {
    let ctx = Context::default();
    let mut app = app(&ctx);
    let root = app.store.root.clone();
    let mut message = Message::new("assistant", String::new());
    message.append("Hello\n:::ui\n{\"version\":\"1.0\",\"type\":\"interactive-ui\",\"title\":\"Score\",\"state\":{\"n\":2},\"components\":[{\"type\":\"metric\",\"value\":\"n\"}]}\n:::\n");
    let id = message.artifacts[0].id;
    app.chats[0].messages.push(message);
    app.settings.memory = "Example preference".into();
    app.save_settings();
    app.save();
    assert!(Store::open_at(root.clone()).is_err());
    drop(app);
    let (_, settings, mut chats) = Store::open_at(root).unwrap();
    assert_eq!(settings.memory, "Example preference");
    let m = &mut chats[0].messages[0];
    m.hydrate();
    assert_eq!(m.artifacts.len(), 1);
    assert_eq!(m.artifacts[0].id, id);
    assert_eq!(m.artifacts[0].version().output.state["n"], 2);
    let old: Message = serde_json::from_str(r#"{"role":"assistant","content":"Hello"}"#).unwrap();
    assert!(old.artifacts.is_empty());
}

#[test]
fn profile_and_commands() {
    let ctx = Context::default();
    let mut app = app(&ctx);
    app.settings.memory = "Existing memory".into();
    assert!(!app.settings.clear_legacy_profile());
    assert_eq!(app.settings.memory, "Existing memory");
    app.settings.profile_seeded = true;
    assert!(app.settings.clear_legacy_profile());
    assert!(app.settings.memory.is_empty());
    assert!(!app.settings.clear_legacy_profile());
    app.models = vec!["first:latest".into(), "second:latest".into()];
    app.settings.model = "first:latest".into();
    app.chats[0].draft = "/load second".into();
    app.send(&ctx);
    assert_eq!(app.settings.model, "second:latest");
    assert!(app.stream.is_none());
    app.run_command(&ctx, "/set nothink");
    assert!(!app.settings.show_thinking);
    app.run_command(&ctx, "/set think");
    assert!(app.settings.show_thinking);
    app.chats[0]
        .messages
        .push(Message::new("user", "Save this".into()));
    app.run_command(&ctx, "/save demo.json");
    assert!(app.command_output.as_ref().unwrap().starts_with("Saved "));
    app.run_command(&ctx, "/clear");
    assert!(app.chats[app.active].messages.is_empty());
    app.run_command(&ctx, "/load demo.json");
    assert_eq!(app.chats[app.active].messages[0].content, "Save this");
}

#[test]
fn slash_menu_is_drawn_above_the_composer() {
    let ctx = Context::default();
    let mut app = app(&ctx);
    app.chats[0].draft = "/no-th".into();
    let mut shapes = vec![];
    for _ in 0..3 {
        shapes = ctx
            .run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 760.))),
                    ..Default::default()
                },
                |ctx| app.draw(ctx),
            )
            .shapes;
    }
    assert!(text(&shapes, "Disable model thinking").bottom() < text(&shapes, "/no-th").top());
}

#[test]
#[ignore = "requires a local Ollama model"]
fn installed_model_answers_from_composer() {
    let ctx = Context::default();
    let mut app = app(&ctx);
    let model = std::env::var("LUMEN_TEST_MODEL").unwrap_or_else(|_| "qwen-local:latest".into());
    app.models.push(model.clone());
    app.settings.model = model.clone();
    app.settings.memory = "I prefer concise replies.".into();
    app.settings.terminal.system = "Answer in one short sentence.".into();
    app.settings.terminal.think = Some(serde_json::json!(false));
    for prompt in [
        "Hello! Reply with a friendly greeting.",
        "Write a short neutral essay about Indian prime minister Narendra Modi.",
        "Visualize trapping rain water for exactly [4,0,2,0,3]. Use a stacked bar diagram with state heights and rainwater(heights).",
        "Make a flowchart: Receive order branches to Pack order and Cancel order.",
    ] {
        if prompt.starts_with("Visualize") || prompt.starts_with("Make a flowchart") {
            app.new_chat();
            app.settings.terminal.system.clear();
        }
        app.chats[app.active].draft = prompt.into();
        app.send(&ctx);
        assert!(app.stream.is_some());
        let start = std::time::Instant::now();
        while app.stream.is_some() && start.elapsed().as_secs() < 110 {
            app.poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(app.stream.is_none(), "Generation timed out");
        assert!(app.error.is_empty(), "{}", app.error);
        let last = app.chats[app.active].messages.last().unwrap();
        assert_eq!(last.role, "assistant");
        assert!(!last.content.trim().is_empty());
        if prompt.starts_with("Visualize") || prompt.starts_with("Make a flowchart") {
            assert_eq!(
                last.artifacts.len(),
                1,
                "Tutorial should include the rendered diagram"
            );
            let source: serde_json::Value =
                serde_json::from_str(&last.artifacts[0].version().source).unwrap();
            if prompt.starts_with("Visualize") {
                assert_eq!(
                    source["state"]["heights"],
                    serde_json::json!([4, 0, 2, 0, 3]),
                    "{source}"
                );
            } else {
                let source = source.to_string().to_lowercase();
                for label in ["receive order", "pack order", "cancel order"] {
                    assert!(source.contains(label), "{source}");
                }
            }
        } else {
            assert!(
                last.artifacts.is_empty(),
                "Ordinary chat emitted an artifact"
            );
        }
        if prompt.contains("Modi") {
            assert!(
                last.content.to_lowercase().contains("modi"),
                "{}",
                last.content
            );
        }
        assert!(
            app.engine.resident(&model),
            "Ollama unloaded the model between replies"
        );
        println!(
            "Received {} bytes in {:.2}s; model remains resident",
            last.content.len(),
            start.elapsed().as_secs_f64()
        );
    }
    app.engine.shutdown();
    for _ in 0..30 {
        if !app.engine.resident(&model) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("Ollama kept the model loaded after shutdown");
}
