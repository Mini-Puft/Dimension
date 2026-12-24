//! A conversation with the server over its standard input and output. The long one, compared with the Python version, is
//! rust/tools/compare_talk.py.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn answers(lines: &str) -> Vec<Value> {
    let mut server = Command::new(env!("CARGO_BIN_EXE_Dimension-mcp")).arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    server.stdin.take().unwrap().write_all(lines.as_bytes()).unwrap();
    let out = server.wait_with_output().unwrap(); // it ends with its input
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

#[test]
fn it_answers_each_request_and_survives_nonsense() {
    let said = answers(concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#, "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, "\n",
        "not json\n\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"add_note","arguments":{"text":"X","x":NaN,"y":1}}}"#, "\n",
        r#"[{"jsonrpc":"2.0","id":3,"method":"ping"},{"jsonrpc":"2.0","id":4,"method":"nothing"}]"#, "\n",
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"get_status","arguments":{}}}"#, "\n",
    ));
    assert_eq!(said.len(), 5);
    assert_eq!(said[0]["result"]["serverInfo"]["name"], "dimension");
    assert_eq!(said[1]["error"]["code"], -32700);
    assert_eq!(said[2]["result"]["isError"], true);
    assert_eq!((&said[3][0]["result"], &said[3][1]["error"]["code"]), (&json!({}), &json!(-32601)));
    assert!(said[4]["result"]["isError"] != true);
}
