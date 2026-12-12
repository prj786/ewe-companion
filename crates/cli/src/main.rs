//! `ewe-companion`: the companion's CLI and agent hook relay.
//!
//! Every verb prints one JSON object and exits 0 (rule 5). `hook` speaks
//! its host's dialect instead: Claude Code's hook JSON, or nothing at all;
//! so does `mcp` (MCP's JSON-RPC, for the Assistant's runs).

mod client;
mod hook;
mod mcp;
mod statusline;
mod verbs;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("hook") => return hook::run(&args[1..]),
        Some("statusline") => return statusline::run(),
        // Shaun's Assistant's tools, for the Claude Code run it starts
        Some("mcp") => return mcp::run(&args[1..]),
        _ => {}
    }
    println!("{}", verbs::run(&args));
}
