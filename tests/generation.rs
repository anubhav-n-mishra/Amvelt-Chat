#![allow(dead_code)]
#[path = "../src/artifact/mod.rs"]
mod artifact;
#[path = "../src/attachments.rs"]
mod attachments;
#[path = "../src/files.rs"]
mod files;
#[path = "../src/ollama.rs"]
mod ollama;
#[path = "../src/store.rs"]
mod store;
#[path = "../src/terminal.rs"]
mod terminal;
use store::Message;

const SCENARIOS: [&str; 10] = [
    "Create an interactive counter from 1 to 1000000. Include play, speed, pause and reset.",
    "Build a load balancer simulator. Traffic, servers and capacity per server are sliders. Display utilization and dropped requests.",
    "Build an interactive sorting visualizer. Edit the array via text-input and split(text) into numbers. Show bars at each step, use swap and tick to advance.",
    "Build an interactive binary search tree. Use a tree component with value an array of numbers in insertion order, and buttons using push and remove and index to insert and delete values.",
    "Build an interactive compound interest calculator with a line plot over years and adjustable rate and principal.",
    "Build an interactive projectile motion visualization. Use a line plot with x time, y height and adjustable speed and angle.",
    "Build an interactive cache hits and misses simulator. Use contains, push, remove, and counters. Let me choose the request key.",
    "Create an interactive educational quiz with scoring, multiple questions and answer buttons.",
    "Build an interactive database indexing visualizer. Compare linear and indexed lookup using a bar chart and a row count slider.",
    "Design a small playable game using :::app XHTML with update(state,event) and buttons. Use your own game design.",
];

#[test]
#[ignore = "requires a running local Ollama instance"]
fn generate_scenarios() {
    let ctx = eframe::egui::Context::default();
    let engine = ollama::Engine::default();
    let model = std::env::var("LUMEN_TEST_MODEL").unwrap_or_else(|_| "qwen-local:latest".into());
    for (index, prompt) in SCENARIOS.iter().enumerate() {
        if let Ok(only) = std::env::var("LUMEN_CASES")
            && !only.split(',').any(|n| n == format!("{}", index + 1))
        {
            continue;
        }
        let hint = [
            "Use tick, timeline, metric. Use n, not state.n.",
            "Use 3 sliders and 2 metrics with value expressions. Multiply utilization by 100. Do not use a chart.",
            "Use :::ui, state {a:[5,3,2,1],i:0,text:'5,3,2,1'}. Use text-input bind text, button with set a:split(text), bar value a, tick using swap(a,i,i+1) when at(a,i)>at(a,i+1), advance i modulo len(a)-1, timeline.",
            "Use :::ui. State keys tree (array) and key (number). slider bind key. Two buttons with set tree expressions push(tree,key) and remove(tree,index(tree,key)). Last component type tree value tree.",
            "Use :::ui. Three sliders, then a line chart value range(years+1), y principal*(1+rate/100)^x. No computed values.",
            "Use :::ui. State speed, angle. Sliders and a line chart value range(51), y max(0,speed*sin(angle*0.01745)*x/10-4.9*(x/10)^2). No other fields.",
            "Use :::ui. State cache array of strings, key string, hits, misses. text-input bind key. Button set hits:hits+if(contains(cache,key),1,0), misses:misses+if(contains(cache,key),0,1), cache:if(contains(cache,key),cache,push(cache,key)). Two metrics.",
            "Use :::ui. State q and score numbers. Two text questions each using when q==0 or q==1. Buttons with same when, set q to q+1 and score to score+1 for correct answers. Metric value score.",
            "Use :::ui. Slider bind n, bar value [n,log2(n)]. No other components.",
            "Use :::app. Create a playable rock-paper-scissors game with buttons rock, paper, scissors and outputs score and result. No DOM. Use function update(state,event). Random computer choice using Math.random(). Return {state:{score},fields:{score,result}}. No canvas.",
        ][index];
        let history = [Message::new(
            "user",
            format!("{prompt} {hint} Output a single compact interactive block only. /no_think"),
        )];
        let structured = std::env::var_os("LUMEN_STRUCTURED").is_some();
        let rx = if structured {
            let instruction = match index {
                2 => {
                    r#"Sorting visualizer. Start with a root tick object: "tick":{"a":"if(at(a,j)>at(a,j+1),swap(a,j,j+1),a)","j":"(j+1)%(len(a)-1)"}. Use state a=[5,3,1,2], text="5,3,1,2", j=0. Include bar value a, timeline, text-input bind text, button set a to split(text) and j to 0. Include tick at root."#
                }
                3 => {
                    r#"Binary search tree. Use state tree=[], key=3. Components: {"type":"stepper","bind":"key"}, {"type":"button","label":"Insert","set":{"tree":"push(tree,key)"}}, {"type":"button","label":"Delete","set":{"tree":"remove(tree,index(tree,key))"}}, {"type":"tree","value":"tree"}. Use these elements and give it your own title."#
                }
                6 => hint,
                _ => hint,
            };
            ollama::structured(
                ctx.clone(),
                &model,
                instruction.into(),
                ollama::Inference {
                    context: 4096,
                    prefer_gpu: true,
                    terminal: Default::default(),
                },
                &engine,
            )
        } else {
            ollama::generate(
                ctx.clone(),
                &model,
                &history,
                "",
                ollama::Inference {
                    context: 4096,
                    prefer_gpu: true,
                    terminal: Default::default(),
                },
                &engine,
            )
        };
        let mut output = String::new();
        for event in rx {
            match event {
                ollama::Event::Text(text) => output.push_str(&text),
                ollama::Event::Thinking(_) | ollama::Event::Stats(_) | ollama::Event::Limit => (),
                ollama::Event::Finished(result) => result.unwrap(),
            }
        }
        if structured {
            output = format!(":::ui\n{output}\n:::");
        }
        std::fs::write(
            format!(
                "target/{}-{}.txt",
                if structured {
                    "final"
                } else if index == 9 {
                    "game"
                } else {
                    "guided"
                },
                index + 1
            ),
            &output,
        )
        .unwrap();
        let mut parser = artifact::Parser::default();
        let mut widgets = vec![];
        parser.feed(&output, &mut widgets);
        parser.finish(&mut widgets);
        println!(
            "{}: {} bytes, {} valid",
            index + 1,
            output.len(),
            widgets.len()
        );
        for part in parser.parts {
            if let artifact::Part::Invalid(e, _) = part {
                println!("{e}")
            }
        }
    }
    engine.shutdown();
}
