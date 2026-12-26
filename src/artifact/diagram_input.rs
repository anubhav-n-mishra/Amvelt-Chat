use serde_json::{Value, json};

/// Compile data that the user supplied explicitly. Other diagrams use model output.
pub fn source(input: &str) -> Option<String> {
    let lower = input.to_ascii_lowercase();
    let spec = if ["trapping rain water", "trapping rainwater"]
        .iter()
        .any(|s| lower.contains(s))
    {
        let start = input.find('[')?;
        let offset = input[start..].find(']')? + start;
        let heights = serde_json::from_str::<Vec<u64>>(&input[start..=offset]).ok()?;
        if heights.is_empty() || heights.len() > 256 || heights.iter().any(|&h| h > 1_000_000_000) {
            return None;
        }
        json!({"title":"Trapped rain water","state":{"heights":heights},"components":[
            {"type":"text","label":format!("Heights: {}",json!(heights))},
            {"type":"bar","label":"Terrain","value":"heights","stack":"rainwater(heights)","stack_label":"Trapped water"},
            {"type":"metric","label":"Total trapped water","value":"sum(rainwater(heights))","suffix":" units"}
        ]})
    } else {
        let (prefix, body) = input.split_once(':')?;
        if !prefix.to_ascii_lowercase().contains("flowchart") {
            return None;
        }
        let mut labels = Vec::<String>::new();
        let mut edges = Vec::new();
        let mut edge = |from: &str, to: &str| -> Option<()> {
            let pair = [from, to].map(|label| label.trim().trim_end_matches('.'));
            if pair.iter().any(|s| s.is_empty() || s.len() > 100) {
                return None;
            }
            let [a, b] = pair.map(|label| {
                if let Some(index) = labels.iter().position(|x| *x == label) {
                    index
                } else {
                    let i = labels.len();
                    labels.push(label.to_owned());
                    i
                }
            });
            edges.push([a, b]);
            Some(())
        };
        if let Some((from, targets)) = body.split_once(" branches to ") {
            for target in targets.split(" and ").flat_map(|part| part.split(',')) {
                edge(from, target)?;
            }
        } else {
            for line in body.split(['\n', ';']) {
                let parts = line.trim().split("->").collect::<Vec<_>>();
                if parts.len() < 2 {
                    return None;
                }
                for pair in parts.windows(2) {
                    edge(pair[0], pair[1])?;
                }
            }
        }
        if labels.len() > 32 || edges.len() > 64 {
            return None;
        }
        json!({"title":"Flowchart","components":[{"type":"flowchart","value":labels,"edges":edges}]})
    };
    Some(wrap(spec))
}
fn wrap(mut spec: Value) -> String {
    spec["version"] = json!("1.0");
    spec["type"] = json!("interactive-ui");
    format!("\n\n:::ui\n{spec}\n:::\n")
}
