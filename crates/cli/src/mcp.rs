//! `ewe-companion mcp --token-file <path>`: the MCP server a run of Shaun's
//! Assistant starts (docs/ASSISTANT.md). Claude Code speaks JSON-RPC to it
//! on stdin/stdout, one message per line; like `hook`, it is not a JSON-out
//! verb. The run's one-time token is read from a 0600 file in the daemon's
//! private runtime folder, so it is on no command line (every process of
//! the user's can read those, and `systemctl status` prints them).
//! `--token <t>` still works, for a hand-made test.
//!
//! Three tools, each one socket request to the daemon with the run's
//! one-time token:
//!
//! - `approve`: Claude Code's `--permission-prompt-tool`. Every tool call of
//!   the run comes here first; the daemon's gate allows a read, asks the
//!   user with a card, or refuses. With no daemon the answer is deny.
//! - `facts`: this computer's own news for the brief (nothing secret).
//! - `suggest`: a row with Do it, for runs that may only read.
//! - `run`: one command; the daemon decides (a read runs, anything else is
//!   the user's card or, in a run that only reads, a suggestion).
//! - `job`: a command this run started, still running or ended.
//!
//! Each call runs on its own thread: a card may wait half an hour for the
//! user, and the run's other calls must not queue behind it.

use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use companion_core::{VERSION, assistant, proto};
use serde_json::{Value, json};

use crate::client;

/// The longest the gate may take: a card's wait and a minute more.
const GATE_WAIT: Duration = Duration::from_secs(assistant::ASK_WAIT_S + 60);
/// The run tool: a card's wait, the two minutes it waits for the command,
/// and a minute more.
const RUN_WAIT: Duration = Duration::from_secs(assistant::ASK_WAIT_S + 180);

fn token_of(args: &[String]) -> String {
    let after = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    if let Some(path) = after("--token-file") {
        return std::fs::read_to_string(path)
            .map(|t| t.trim().to_string())
            .unwrap_or_default();
    }
    after("--token").unwrap_or_default()
}

fn ask_daemon(verb: &str, args: Value, wait: Duration) -> Option<Value> {
    let msg = json!({"v": proto::PROTOCOL, "type": "cli", "verb": verb, "args": args});
    client::request(&msg, wait)
}

fn text(t: &str, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": t}], "isError": is_error})
}

/// One `tools/call`: the result object.
fn call(token: &str, params: &Value) -> Value {
    let name = params["name"].as_str().unwrap_or("");
    let a = &params["arguments"];
    match name {
        "approve" => {
            let decision = ask_daemon(
                "assistant.gate",
                json!({"token": token, "tool_name": a["tool_name"], "input": a["input"],
                       "tool_use_id": a["tool_use_id"]}),
                GATE_WAIT,
            )
            .and_then(|v| v.get("decision").cloned())
            // no daemon, no answer: nothing runs (default deny)
            .unwrap_or_else(|| {
                json!({"behavior": "deny", "message": "Shaun is not running, so nothing may run."})
            });
            text(&decision.to_string(), false)
        }
        "facts" => match ask_daemon(
            "assistant.facts",
            json!({"token": token}),
            Duration::from_secs(20),
        ) {
            Some(v) if v["ok"] == true => text(v["text"].as_str().unwrap_or(""), false),
            Some(v) => text(v["error"].as_str().unwrap_or("No facts."), true),
            None => text("Shaun is not running.", true),
        },
        "suggest" => match ask_daemon(
            "assistant.suggest",
            json!({"token": token, "title": a["title"], "detail": a["detail"], "request": a["request"],
                   "command": a["command"], "page": a["page"], "advice": a["advice"]}),
            Duration::from_secs(5),
        ) {
            Some(v) if v["ok"] == true => text(v["text"].as_str().unwrap_or("Saved."), false),
            Some(v) => text(v["error"].as_str().unwrap_or("Not saved."), true),
            None => text("Shaun is not running.", true),
        },
        // no daemon: nothing runs
        "run" => match ask_daemon(
            "assistant.run",
            json!({"token": token, "command": a["command"], "why": a["why"], "folder": a["folder"]}),
            RUN_WAIT,
        ) {
            Some(v) if v["ok"] == true => text(v["text"].as_str().unwrap_or(""), false),
            Some(v) => text(v["error"].as_str().unwrap_or("Not run."), true),
            None => text("Shaun is not running, so nothing runs.", true),
        },
        "job" => match ask_daemon(
            "assistant.job",
            json!({"token": token, "id": a["id"]}),
            Duration::from_secs(90),
        ) {
            Some(v) if v["ok"] == true => text(v["text"].as_str().unwrap_or(""), false),
            Some(v) => text(v["error"].as_str().unwrap_or("No such job."), true),
            None => text("Shaun is not running.", true),
        },
        other => text(&format!("No tool called {other}."), true),
    }
}

/// The answer to one JSON-RPC message, or `None` for a notification.
fn answer(token: &str, m: &Value) -> Option<Value> {
    let id = m.get("id").cloned().filter(|i| !i.is_null())?;
    let method = m["method"].as_str().unwrap_or("");
    let result = match method {
        "initialize" => json!({
            "protocolVersion": m["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": assistant::OWN_SERVER, "version": VERSION},
        }),
        "tools/list" => json!({"tools": assistant::own_tools()}),
        "tools/call" => call(token, &m["params"]),
        "ping" => json!({}),
        _ => {
            return Some(json!({"jsonrpc": "2.0", "id": id,
                               "error": {"code": -32601, "message": format!("no method {method}")}}));
        }
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn say(out: &Arc<Mutex<std::io::Stdout>>, v: &Value) {
    let mut o = out.lock().unwrap_or_else(|p| p.into_inner());
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

pub fn run(args: &[String]) {
    let token = token_of(args);
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let stdin = std::io::stdin();
    let mut workers = Vec::new();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() || line.len() > proto::MAX_LINE {
            continue;
        }
        let Ok(m) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if m["method"] == "tools/call" {
            let (out, token) = (out.clone(), token.clone());
            workers.push(std::thread::spawn(move || {
                if let Some(a) = answer(&token, &m) {
                    say(&out, &a);
                }
            }));
        } else if let Some(a) = answer(&token, &m) {
            say(&out, &a);
        }
    }
    for w in workers {
        let _ = w.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_introduces_itself_and_lists_its_tools() {
        let a = answer(
            "t",
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
        )
        .unwrap();
        assert_eq!(a["result"]["serverInfo"]["name"], "shaun");
        assert_eq!(a["result"]["protocolVersion"], "2025-06-18");
        let t = answer(
            "t",
            &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        )
        .unwrap();
        let names: Vec<&str> = t["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["approve", "facts", "suggest", "run", "job"]);
        assert!(
            answer(
                "t",
                &json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
            )
            .is_none()
        );
        let e = answer(
            "t",
            &json!({"jsonrpc": "2.0", "id": 3, "method": "resources/list"}),
        )
        .unwrap();
        assert_eq!(e["error"]["code"], -32601);
    }

    #[test]
    fn with_no_daemon_the_gate_denies() {
        // SAFETY: this test's own variable; nothing else reads it meanwhile
        unsafe {
            std::env::set_var("EWE_COMPANION_SOCK", "/nonexistent/ewe-companion-test.sock");
        }
        let r = call(
            "t",
            &json!({"name": "approve", "arguments": {"tool_name": "mcp__claude_ai_Gmail__send_message", "input": {}}}),
        );
        let d: Value = serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(d["behavior"], "deny");
        // and no command runs
        let r = call(
            "t",
            &json!({"name": "run", "arguments": {"command": "touch /tmp/ewe-companion-mcp-test", "why": "x"}}),
        );
        assert_eq!(r["isError"], true);
        assert!(!std::path::Path::new("/tmp/ewe-companion-mcp-test").exists());
    }
}
