//! companion-core — what the daemon, the CLI and the hook relay share.
//!
//! - [`proto`]: the socket protocol (docs/PROTOCOL.md), one JSON object per
//!   line.
//! - [`claude`]: Claude Code's hook dialect: which events wait, the cards
//!   they become, and the exact JSON a human's answer maps back to.
//! - [`trim`]: shrinking a hook payload before it crosses the socket.
//! - [`paths`]: the socket, the state dir, and the checks on both.
//! - [`commands`], [`intent`], [`persona`]: what the companion can do, the
//!   offline matcher that understands plain commands, and how a model asks
//!   for one.
//! - [`find`]: what "find pdfs about tax" asks for, and how well a name
//!   answers it (the daemon's finder walks the disk with it).
//! - [`calc`]: plain arithmetic and percentages ("15% of 80"), roots and
//!   powers, offline.
//! - [`units`]: unit conversions ("10 km in miles", "20 c in f").
//! - [`dates`]: date arithmetic ("days until christmas") and which time
//!   zone a place means.
//! - [`typo`]: the matcher's second try with its own words' typos fixed.
//!
//! - [`assistant`]: Shaun's Assistant (docs/ASSISTANT.md): the gate that
//!   sees every tool call, the cards' words, routines, the prompts.
//! - [`inspect`]: the read-only commands the Assistant may run without a
//!   card (an allowlist, parsed into argv: never a shell).
//! - [`advisor`]: "What you can do": setup ideas for this computer from
//!   the facts the daemon reads.
//! - [`redact`]: secrets out of what a command printed, before the island
//!   or a model sees it.
//!
//! Pure code only: no I/O beyond reading the environment, so every rule here
//! is unit-tested.

pub mod advisor;
pub mod assistant;
pub mod calc;
pub mod claude;
pub mod commands;
pub mod dates;
pub mod find;
pub mod id;
pub mod inspect;
pub mod intent;
pub mod knowledge;
pub mod lang;
pub mod media;
pub mod paths;
pub mod persona;
pub mod proto;
pub mod redact;
pub mod shell;
pub mod trim;
pub mod typo;
pub mod units;
pub mod wiki;

/// The version every binary reports (`VERSION` at the repo root).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
