use std::{
    io::Write,
    process::{Command, Stdio},
};
fn worker(script: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_amvelt-chats"))
        .arg("--artifact-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            serde_json::to_string(
                &serde_json::json!({"script":script,"event":{"id":"tap"},"state":{"n":1}}),
            )
            .unwrap()
            .as_bytes(),
        )
        .unwrap();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}
#[test]
fn isolated_worker() {
    let result = worker("function update(s,e){return {state:{n:s.n+1},fields:{id:e.id}}}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&result).unwrap()["state"]["n"],
        2
    );
}
#[test]
fn no_host_apis() {
    let result = worker(
        "function update(){return {state:{api:[typeof fetch,typeof WebSocket,typeof require,typeof process,typeof document,typeof window,typeof localStorage,typeof std,typeof os]}}}",
    );
    let data: serde_json::Value = serde_json::from_str(&result).unwrap();
    assert!(
        data["state"]["api"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x == "undefined")
    );
    for script in [
        "function update(){return fetch('http://127.0.0.1:11434/api/tags')}",
        "function update(){return require('fs').readFileSync('a')}",
        "import * as os from 'os';function update(){return os}",
    ] {
        assert!(worker(script).is_empty());
    }
}
#[test]
fn budgets() {
    for script in [
        "function update(){while(true){}}",
        "function update(){return 'x'.repeat(100000000)}",
        "function update(){return 'x'.repeat(100000)}",
    ] {
        assert!(worker(script).is_empty());
    }
}
