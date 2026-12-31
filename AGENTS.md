# ewe-companion — map for agents

This file is the entry point for any agent working on the companion. It
says what exists, how the pieces talk, where each kind of change goes, how
to check it, and which traps have already been hit. Read it whole before
the first edit. Two guides go deeper:

- [`docs/EXTENDING.md`](docs/EXTENDING.md): one recipe per kind of change
  (a command, a topic, a provider, a protocol message, a card, a section…),
  with the files to touch, the tests to add and the docs to update.
- [`docs/TESTING.md`](docs/TESTING.md): every test layer, the island
  harness (`tests/island.sh`), the virtual mouse, real Claude Code runs, and
  deploying to the owner's desktop.

The island (the QML half) lives in the sibling repo
[`ewe-plugin-companion`](../ewe-plugin-companion), with its own
[`AGENTS.md`](../ewe-plugin-companion/AGENTS.md). Most features touch both.

## What this is

**Shaun**, the desktop companion of **ewe**, an Arch-only Hyprland +
Quickshell desktop (`../ewe`). Shaun is the user-facing name (owner,
2026-10-17): the notch's word, the plugin's name, the persona, the
knowledge pack. Every id stays `companion` (the package, the binaries, the
plugin id `ewe.companion`, the IPC target, the socket, the keyring
service): ids are public API (rule 4).

A notch hangs from the top bar's centre (the plugin `ewe.companion`). It
shows what your AI agents are doing, drops a card when
Claude Code wants permission or asks a question, glances at what needs you,
runs quick actions, and has a small chat that runs commands in plain words,
opens apps and folders, finds files, works with Safe (the password manager)
and ewe browser (a site's own search, bookmarks, tabs, workspaces,
downloads), flips the desktop's switches (Wi-Fi, Bluetooth and its devices,
airplane mode, keep awake), keeps timers and reminders, does sums, tells
the time anywhere and converts units, reads this computer's battery,
memory, CPU, disks and network, moves windows and switches workspaces,
remembers what you tell it to, answers questions about ewe (and every ewe
command-line tool) from a built-in knowledge pack, and proposes shell
commands that run only on a click. With a model it answers fast (Claude
Code lean and warm, answers streaming in), looks things up before it
answers, and does up to three things in one reply (0.3). Knowledge 2.0
(0.3, the 2026-11-21 wave): the pack follows ewe to 0.47 with a coverage
test and release notes ("what's new"), BM25 search, the ArchWiki and
manual pages offline, the user's own notes (`~/Documents/Shaun`, "learn
this: …"), music from the library and links in Player, "why won't
this play", keyboard layouts and typing in other languages, "translate
this" (with a model), plocate in the finder, and the dock's displays and
the bar fold by asking (proposals with Undo).

This repo is the Rust half: the daemon `ewe-companiond`, the CLI and hook
relay `ewe-companion`, the knowledge pack, the Claude Code plugin, packaging
and tests. Version **0.5.3-beta** (2027-01-01: knowledge for ewe 0.61, commands from the account wait for a yes, `ewe-tidy`, the logo's character; folders open in Files, never Nemo; the plugin 0.10.1 in ewe 0.61); 0.5.2-beta (2026-12-30: knowledge for ewe 0.60, Glass everywhere and the click effect; the plugin 0.10.0 in ewe 0.60); 0.5.1-beta (2026-12-30: the apps by their plain names; the plugin 0.9.1 in ewe 0.59); 0.5.0-beta (2026-12-14: "What you can do" setup ideas and the terminal Shaun watches, `docs/ASSISTANT.md` rules 13–14; the plugin 0.9.0 in ewe 0.57); 0.4.0-beta (2026-12-12: Shaun's Assistant, Claude Duet's powers behind one gate, `docs/ASSISTANT.md`; the plugin 0.8.0 in ewe 0.56); 0.3.0-beta (2026-11-21: faster, wiser, knowledge 2.0; the plugin 0.7.0 in ewe 0.47); first released as
0.1.0-beta on 2026-10-17 (the package in [ewe]; the plugin in ewe
0.29.0-beta, 0.5.0 in ewe 0.30.0-beta). P1 is done, P2 works end
to end with a few tasks left, P2.5 to P2.8 are done (2026-10-14), and P2.9
(Safe, ewe browser, the finder: ewe-safe's `docs/TRIO.md` §C1) is built
(2026-10-15), and so is P2.10 (wave 2, 2026-10-18: more powers, for the next
release); P3 (notifications) is next. The phase list with open tasks
is `docs/PLAN.md` §20.

| document | holds |
|---|---|
| `../ewe/docs/RFC-007-companion.md` | why, the rules C1–C8, the owner's nine decisions |
| `docs/PLAN.md` | how: processes, schemas, every phase's task list and gate, §25 lessons |
| `docs/PROTOCOL.md` | the socket contract (public API between our repos) |
| `docs/ASSISTANT.md` | Shaun's Assistant (Claude Duet's powers, built 2026-12-12): what it does, its 14 security rules (13: its terminal and its sandbox, 14: setup checks), its protocol |
| `README.md` | the user's view: what it does, honest limits |
| `../project-map/10-Roadmap/Roadmap — ewe-companion.md` | the vault's status note |

## Read first (the house)

ewe has house rules that override anything here. Before touching code:

1. `../AGENTS.md` (the workspace) and `../project-map/00 Onboarding.md`;
2. `../project-map/09-Rules/Rules of the House.md`;
3. `../project-map/08-Decisions/RFC-007 — ewe Companion.md`.

The repos win over the vault; the vault wins over memory. When this file
and a house rule disagree, the house rule wins and this file is wrong: fix
it.

## The rules that bite here

House rules (the numbers are the vault's):

- **1.** `ewe-conf` is the only writer of `ewe.conf`. The companion reads it
  and never writes it; `shell.rs` refuses a command that writes it.
- **2.** Secrets never enter `ewe.conf` (it syncs). API keys go to the
  keyring (`daemon/keyring.rs`, service `ewe-companion`), typed into the
  island, never a plugin setting.
- **3.** Layer-shell surfaces stay in the shell: the notch is QML in the
  plugin, never a window of ours.
- **4.** IPC verbs and protocol message types are public API: add fields,
  never rename or remove.
- **5.** Every CLI verb prints one JSON object and exits 0. The hook relay
  is the one exception: it prints Claude Code's JSON or nothing.
- **8.** No raw colour, size or duration in QML: design tokens only.
- **9.** Never edit `generated/` files or the deployed `~/.config`.
- **10.** No partial upgrades: `pacman -Sy` without `u` is refused.

RFC-007's rules, in code:

- **C1 — it never decides for you.** No allow without a human's click.
  "Always" only echoes back one of Claude's own `permission_suggestions`.
  A shell command runs only from its Run click (`run_shell` is refused by
  `commands::run`, so no path skips the click).
- **C2 — it fails back to the old way.** Daemon down, island down, screen
  locked, no ack within 800 ms, no answer within 108 s: the relay prints
  nothing, exits 0, and Claude asks in its own terminal.
- **C3 — secrets never reach a model.** No key, no password, no `ewe.conf`
  as a whole in a prompt. Logs carry types, ids and timings, never prompt
  text, commands or answers.
- **C4 — untrusted text cannot act.** Notifications, pages, file names and
  agent output are data. A turn that carries them cannot auto-run a
  command. In code since P2.9: a page goes to a model inside
  `<untrusted source="web page">`, and an ACTION in that reply is a "Do it"
  button (`chat::about_page`). What ewe browser's `untrusted` tools return
  reaches a model only as a count.
- **Values never cross, names stay local** (TRIO.md, RFC-008 S8). The
  companion asks Safe to copy; it never calls `show` or `reveal`, and
  `shell::assess` refuses a proposed command that would print a password
  manager's values or names (`ewe-safe read`, `op read`, `pass show` …),
  since a run's output goes back into the conversation. Safe's
  titles and usernames, found files and the browser's pages show on the
  island; the conversation keeps the outcome's `private` line ("done", a
  count), and nothing of them is stored or logged. `tests/canary.sh`
  proves it.
- **C5 — it works with no AI.** Commands, the knowledge pack's answers,
  cards and the glance work with no provider. The offline matcher goes
  first.
- **C6 — attention is a budget.** Levels: log, glance, peek, card. No modal,
  no focus steal (a card that drops by itself takes no keyboard).
- **C7 — it holds no subscription credential.** Your own Claude Code, Codex
  or OpenCode login stays in that app; the companion only runs it.
- **The Assistant** (`docs/ASSISTANT.md`): off by default, per machine,
  Claude Code only. Every tool call of a run goes to one gate
  (`assistant::gate`, through `ewe-companion mcp`'s `approve`, Claude
  Code's `--permission-prompt-tool`): a read of a connector that is on runs;
  a write is a card (an outward one never gets "Always"); everything else
  is refused. A brief, a check-in or a setup check only reads and suggests.
  No shell of its own and no file tools: commands go only through Shaun's
  `mcp__shaun__run` (0.5, `assistant::run_tool`), where a read from
  `core/inspect.rs`'s allowlist runs as argv with no shell inside
  bubblewrap (`jobs::run_read`: no `/run`, no network, its own `/dev` and
  process ids; a program that needs a service gets that one socket back),
  anything else is a card with the exact command and its resolved folder
  (never Always), and keys, histories, credentials, Shaun's own switches and
  other agents are refused outright, judged as a shell would read the
  command and where its paths really point. The run's token is on no
  command line (`mcp --token-file`). None of the user's
  Claude Code setup. Its switches come from the
  user's words, the island or the CLI, never from the catalog a model calls
  (`a_model_can_never_reach_the_assistant`).
- **C8 — it uses ewe's pipelines.** Settings through `ewe-conf`, sync
  through ewe-sync, packages through Komble. See *Open questions*: P2.8's
  knowledge `run:` lines stretch this.

The owner's decision 6 sets the tiers: **T1** desktop actions (volume, Do not
disturb, opening things, Wi-Fi, Bluetooth, a timer) run at once with an
Undo; **T2/T3** (settings, files, the system) always ask first. Every command
in the catalog is T0 (a read that shows rows: the finder, the browser's
history and tabs, Safe's state, a sum) or T1, except the ones in
`commands::PROPOSALS` (`run_shell`, `theme_mode`, `power`, `empty_trash`,
`force_quit`, `dock_display`, `bar_fold`), which never run from the
catalog: they only ever become a proposal with Run. A setting's proposal
may carry the command that puts it back (`Outcome::propose_undo`): after
the Run click the reply offers Undo (`Undo::Shell`, made by the daemon,
never by a model). ewe browser's own tiers are respected: a tool it marks tier 2 (closing
a tab) becomes a proposal too.

## Commands

```sh
cargo build                                   # debug: target/debug/ewe-companion{,d}
cargo test                                    # core 176, daemon 98, cli 2 unit tests (the sandbox
                                              #   tests need a working bwrap: CI installs it)
cargo clippy --all-targets -- -D warnings     # CI runs it with --locked
cargo fmt --all --check
tests/chat.sh                                 # 213 checks: the chat path vs a mock LLM, Safe,
                                              #   ewe browser, the finder, the desktop's
                                              #   switches, the clock, system facts, windows,
                                              #   memory, notes, the wiki, manuals, media,
                                              #   keyboards, settings with Undo, translate
                                              #   vs tests/fakes/ (PATH shims)
tests/brain.sh                                # 28 checks: streaming, look-ups (the wiki,
                                              #   why-no-play), several actions, compound
                                              #   lines, memory in the notes, Claude Code
                                              #   lean and warm (a fake claude)
tests/relay-failsafe.sh                       # 26 checks: the hook relay's fail-safes
tests/assistant.sh                            # 136 checks: the Assistant's gate before every tool
                                              #   call (a fake claude starts the real `mcp`),
                                              #   cards, Always for drafts only, the kill switch,
                                              #   forged tokens, no content in logs; its terminal
                                              #   (reads, suggestions, command cards, sudo, Off);
                                              #   the security review's and its re-check's probes
                                              #   (the token on no command line, quotes, globs,
                                              #   symlinks, settings secrets); a setup check after
                                              #   an ewe update (no connectors, none at 90 %)
tests/advisor.sh                              # 72 checks: "What you can do" (the setup ideas: when,
                                              #   Do it with Undo, Not now, never, the version) and
                                              #   watched commands (jobs, Stop, a failure explained,
                                              #   a watched terminal that keeps no typed password)
tests/canary.sh                               # 10 checks: Safe's, the browser's, Bluetooth's,
                                              #   songs' and files' names reach no model,
                                              #   log or store
scripts/coverage.py                           # rewrite knowledge/coverage.json from the repos
scripts/news.sh                               # which releases news.md still owes a topic
BIN=target/release tests/relay-failsafe.sh    # the same against a release build
tests/island.sh up --scale 1.8                # the island in ewe's nested harness
```

The scripts run the binaries in `target/debug` as they are: `cargo test`
does not rebuild them, so **build first**, or they test stale code. Run the
whole loop (build, test, clippy, fmt, the three scripts) after any Rust
change; CI (`.github/workflows/ci.yml`) runs the same on every push to
`main` and every PR. After a QML or knowledge change, look at the island in the
harness and read the screenshot before you report.

## Layout

```
Cargo.toml              workspace: crates/core, crates/daemon, crates/cli; pinned deps
VERSION                 0.5.3-beta (every binary reports it)
crates/core/            companion-core: pure code, no I/O, every rule unit-tested
  src/lib.rs            the module list
  src/proto.rs          the socket protocol: Inbound messages, Card, Action, Peek, Env; decode(), line()
  src/claude.rs         Claude Code's hook dialect: which events wait, card_for(), render() of the answer
  src/trim.rs           shrink a hook payload (2 KiB strings, diffs up to 256 KiB)
  src/paths.rs          the socket path, the state dir, the private-dir check
  src/id.rs             short time-ordered ids
  src/commands.rs       the command CATALOG, validate(), PROPOSALS, the Settings/Komble/Quick settings
                        pages, the browser's own pages
  src/intent.rs         the offline matcher: plain words → a Call (regex rules, order matters); about_page();
                        site_of (a site's search), duration_secs and clock_of (timers)
  src/calc.rs           the calculator: arithmetic, percentages, roots and powers, offline
  src/units.rs          convert: length, mass, temperature, volume, data (1000s; GiB in 1024s),
                        speed, time; no currencies
  src/dates.rs          date_math: until, since, weekday, offset; Easter; no date crate
  src/typo.rs           the matcher's second pass: misspelt command words corrected (1 edit up to
                        6 letters, 2 from 7; one closest word only; free text never)
  src/find.rs           the finder's rules: what "find pdfs about tax" asks for, rank()
  src/persona.rs        the stable system prompt (Brief), the turn's <notes> (Turn, with_notes), the
                        ACTION protocol (parse_actions: up to 3), LOOKS (reads a model may see the
                        results of), visible() (a streaming answer without its ACTION lines)
  src/knowledge.rs      the knowledge pack: parse, BM25F search (keys, title, text; SYNONYMS; typos),
                        CONFIDENT, Topic::answer; parse_note (the user's notes), news topics; the
                        coverage test over knowledge/coverage.json
  src/lang.rs           languages: xkb layouts by name, input-method languages (ewe-ime ids), foreign()
  src/media.rs          ffprobe's streams in words, the GStreamer decoders each codec needs
  src/wiki.rs           wiki-search's list and pages (sections, the part that fits), man pages
  src/shell.rs          assess(cmd): Fine, Risky(why) or Refused(why), plus "needs a terminal"
  src/inspect.rs        the Assistant's read-only allowlist: split (argv stages, no shell), by_spec
                        (getopt to the letter: a long option's value only after `=`), read_only → Read
                        {stages, files, profile} (a service's argv rebuilt: systemctl, hyprctl, ewe-conf),
                        Profile (what the sandbox gives back), path_allowed / real_path_allowed (ETC_FILES,
                        ETC_DIRS, CONFIG_OK), EWE_CONF_KEYS, network_capable, auto_allowed;
                        assistant_refuses_in (keys, histories, credentials, Shaun, agents: shell_words
                        reads quotes, `~`, `$HOME`; could_be_secret judges globs and `$X`), command_paths
  src/redact.rs         secrets out of command output: token shapes (in paths and URLs too), `secret:
                        value` / `NAME,value` / `key "value"` lines, secret flags, URL passwords, Basic
                        and Bearer, quoted long hex, Luhn cards
  src/advisor.rs        "What you can do": Facts, the rules (ideas), Act (conf · settings · command · call),
                        ADVICE_KEYS / ADVICE_CALLS, displays_of (hyprctl), the chat's words
  src/assistant.rs      the Assistant's pure half: effect() (read · private · outward, danger), classify()
                        (the gate's judgement), describe() (a card's fields), routines in words
                        (parse_routine, Schedule::next), parse_chat, SYSTEM, job_prompt, parse_result
crates/daemon/          ewe-companiond (tokio)
  src/main.rs           start-up, logging (EWE_COMPANION_LOG), the accept loop
  src/server.rs         per-connection: hello (island), agent (hook), cli; the CLI verbs
  src/hub.rs            the state (one Mutex) and the store (its own); push_state(), shell_do(), tokens
  src/store.rs          SQLite (WAL) at ~/.local/state/ewe/companion/companion.db; migrations
  src/store/migrations/ numbered .sql files, compiled in (001 the schema, 002 timers, 003 memories,
                        004 the Assistant's settings, routines, runs, suggestions, rules, gate log, 005 the
                        setup ideas and a suggestion's command)
  src/assistant.rs      the Assistant: settings (store kv), state.assistant (refresh), the scheduler
                        (run), runs (start, claude_command, drive: budgets, Stop), the gate (gate, ask:
                        Hub::add_ask / end_ask), facts, suggest, scrub, the chat's words (chat), act, cli
  src/chat.rs           one chat line in, one Reply out: matcher → compound ("X and Y") → pack →
                        provider; look_up (looks, then ask again); several ACTIONs → combine (one
                        Undo); partial_sink (streaming to the island); warm(); proposals; confirm()
  src/commands.rs       runs a catalog Call (argv only, never a shell); Outcome {ok, line, undo, miss,
                        rows, action, private, propose, facts (what a look-up hands a model)}
  src/browser.rs        ewe browser's command line: detect (commands, the schemas' args), read (tier 0),
                        act via the island (tier 1; act_verb for 0.4's verbs), undo steps; search,
                        site_search, open (in a workspace), play, history, bookmarks, tabs, tab, tab_do,
                        nav, workspace, downloads, download, page_open, page
  src/desktop.rs        Wi-Fi (nmcli), Bluetooth and its devices (ewe-bt), airplane mode, keep awake
                        (qs ipc ewe.insomnia); the proposals: dark/light, power, the trash
  src/timers.rs         timers and reminders: set, list, cancel, the scheduler, notify-send when due
  src/clock.rs          clock (here, or a place: /usr/share/zoneinfo + aliases, `date` with TZ in the
                        child only) and date_math with today's local date
  src/system.rs         system_info (battery, memory, CPU from two /proc samples, uptime, network,
                        disk, overview) and disk_usage (5 s, kept 10 min); program rows with Quit
  src/windows.rs        workspace (the display's block × 10 + N), window (move, fullscreen, maximise,
                        float, minimise, restore; close only from a one-time token's button) and
                        force_quit (a proposal), through `hyprctl dispatch` in Lua
  src/memory.rs         remember / memories / forget (100 at most; looks_secret refuses),
                        prompt_block for the model's notes
  src/notes.rs          the user's notes (~/Documents/Shaun, $EWE_COMPANION_NOTES) in the pack's index
                        (notes::pack, rebuilt on change); learn (Undo deletes) and notes
  src/lookup.rs         wiki (arch-wiki-lite), man_page (man, else --help), whats_new (the installed
                        ewe's release notes)
  src/media.rs          Player: play_local, play_link, now_playing (playerctl), why_no_play
                        (ffprobe, gst-inspect-1.0, yt-dlp); show_file / open_with (Files); start()
                        asks the island's `do app`
  src/safe.rs           Safe's command line: copy, login, lock, unlock (and what waited for it), status
  src/finder.rs         files and folders under home by name (the ignore crate, 1.5 s) and plocate, rows
  src/places.rs         folders by the words people use; default apps via xdg-mime
  src/providers.rs      PROVIDERS: CLI lane (claude-code, codex, opencode) and API lane; Sink (streaming);
                        SSE for the APIs; Claude Code lean (claude_command) and warm (warm, take_warm,
                        the reaper: 3 idle minutes)
  src/keyring.rs        secret-tool, key on stdin
  src/context.rs        "this computer now" for a model: installed part (kept 60 s, prefetch() on
                        chat.warm) + live part (the time, uptime, memory, load, online, disks, battery …)
  src/glance.rs         disks and waiting updates for the home panel
  src/runner.rs         runs a proposal's Undo command (bash -c, 120 s, last 12 lines)
  src/jobs.rs           watched commands: a proposal's Run (its own process group, 8 s then a job, 30 min,
                        Stop), a watched terminal (`script -O log -I in`, exit file, pid; scrub_typed),
                        clean_lines, hand_to_user (a run's end), the Assistant's reads in bubblewrap
                        (sandbox, needs: one socket per Profile, sandbox_argv, run_read), the sweeper (3 h)
  src/advisor.rs        the setup ideas: gather (ewe-game, ewe-power, hyprctl, /sys, fwupd, Safe, ewe-conf),
                        check (after start, install, update; on demand), do_it (ewe-conf with Undo, a page,
                        a proposal), the setup run, facts_for_model, the Assistant's suggest
  src/term.rs           jump to an agent's terminal: Hyprland window, kitty tab, tmux pane
crates/cli/             ewe-companion (std-only: it starts in milliseconds)
  src/main.rs           dispatch: verbs, hook, statusline
  src/verbs.rs          status, say, history, sessions, jump, ask, key, agents, debug …
  src/hook.rs           the hook relay: Claude Code stdin → daemon → Claude's JSON, or nothing
  src/statusline.rs     forwards rate_limits for the plan-usage bars, then runs your old status line
  src/mcp.rs            `mcp --token-file`: the Assistant run's MCP server (approve · facts · suggest · run ·
                        job), a thread per tools/call; no daemon → approve denies, run runs nothing
  src/client.rs         connect within a budget, check the peer uid, one line out, one back
knowledge/              the pack (Markdown, compiled in): primer.md + apps, howto, keys, fix, safe, browser, cli,
                        media, languages, news; coverage.json (what must have a topic)
scripts/                coverage.py (writes knowledge/coverage.json), news.sh (releases news.md owes)
integrations/claude-code/  a Claude Code plugin (hooks.json) + a local marketplace
packaging/              PKGBUILD, ewe-companion.service (user unit, no [Install])
tests/                  chat.sh, brain.sh, relay-failsafe.sh, canary.sh, assistant.sh, advisor.sh, island.sh, vptr.py,
                        mock-llm.py
                        (SSE when asked; MOCK_DELAY), fake-island.py (--do answers `do`; --caps, --say,
                        --warm), fakes/ (ewe-safe, ewe-browser, claude, and the PATH
                        shims nmcli, ewe-bt, qs, notify-send, ewe-theme, gio, hyprctl, ip, playerctl,
                        wl-paste, ffprobe, gst-inspect-1.0, yt-dlp, wiki-search, man, locate, ewe-ime,
                        ewe-conf, ewe-plugin, ewe-player, ewe-files-app, ewe-game, ewe-power, fwupdmgr),
                        payloads/claude/*.json (recorded hook payloads)
docs/                   PLAN.md, PROTOCOL.md, EXTENDING.md, TESTING.md, ASSISTANT.md
```

`docs/PLAN.md` §4 is the layout as planned on 2026-10-13 (watchers/,
providers/, an app/ window…). Those parts do not exist yet; this list is
what does.

## How the pieces talk

```
 Claude Code ──hook──▶ ewe-companion hook claude ─┐  (one connection per hook call)
 a terminal ─────────▶ ewe-companion <verb> ──────┤  (one request, one reply)
                                                  ▼
                      $XDG_RUNTIME_DIR/ewe-companion.sock  (0600, SO_PEERCRED same uid)
                                                  ▼
                                  ewe-companiond (user unit)
                                  hub · store · chat · providers · runner
                                                  ▲
                                   hello, then stays connected
                                                  │
                 Quickshell ── plugin ewe.companion: Service.qml ⇄ CompanionState ⇄ Drop.qml
```

One JSON object per line, `{"v":1,"type":…}`. The first line says who is
calling: `hello` (the island stays), `agent` (a hook relay), `cli`. The
daemon sends the island a full `state` after every change, so an island that
missed a message is right again at the next one. Contract:
`docs/PROTOCOL.md`.

**Why the split.** The daemon outlives shell restarts (an agent waiting on a
card must not lose it), sockets and model calls do not belong in the QML
engine, and the relay runs on every hook so it must start in milliseconds.
What only the shell can do (Do not disturb, opening apps, screenshots, the
browser) the daemon asks of the island with a `do` message, so an app the
companion opens belongs to the desktop, not to the daemon's unit.

### A permission request (scene 1)

1. Claude Code runs `ewe-companion hook claude PermissionRequest` with the
   event on stdin (`integrations/claude-code/…/hooks.json`).
2. The relay trims the payload, adds the terminal it runs in (kitty window,
   socket, parent pids) and sends `agent` with `wait:true`.
3. `server.rs` makes a card (`claude::card_for`), `hub.add_card` stores it
   and sends `card` + `state`.
4. The island draws it and sends `card.shown` (the ack). No ack in 800 ms →
   "none".
5. A click sends `card.answer`; the daemon replies one line
   (`{"decision":"allow",…}`); the relay renders Claude's JSON
   (`claude::render`). Anything else, including a timeout, prints nothing.

### A chat line

1. The island sends `chat.send {text}` (or `ewe-companion ask`).
2. `chat::send` broadcasts `chat.reply {kind:"thinking"}`, then
   `chat::answer`:
   - `$ cmd` → a proposal (below);
   - the matcher (`intent::match_text`) → `commands::run` → a done line with
     Undo. A miss ("open the pod bay doors": no such app) falls through;
   - the knowledge pack (`pack().search`): with no provider, a confident hit
     is the answer, with its `open:` button and `run:` proposal;
   - otherwise the provider, told the persona, the primer, the topics that
     fit and `context::snapshot`. A reply that is an `ACTION {json}` line
     runs that command (or proposes `run_shell`).
3. The answer goes out as `chat.reply` under the same id.

### A proposed command

1. A model's `run_shell`, a topic's `run:` line or the user's `$ cmd` goes
   through `shell::assess`. Refused: an error, nothing offered. Otherwise
   `hub.keep_proposal` stores it under a one-time token (15 minutes, the
   last 8).
2. The reply carries `confirm {token, command, about, risk, reason,
   terminal}`; the island shows the exact command with Run and In terminal.
3. The click sends `confirm.run {token, mode}`. `chat::confirm` takes the
   token (once), then `jobs::start_run` (bash in home, its own process
   group): ended within 8 s, the reply says how (`output`), as before;
   otherwise it carries on as a job (`state.jobs`, Stop, 30 minutes), and
   its end comes later as a notification with no content and a
   `chat.reply` (a failure, with a model, explained). In terminal is
   `jobs::start_terminal` → `do term {command, watch}`: kitty runs it
   through `script` into a private log, Shaun reads the end. What a command
   printed goes into the conversation cleaned (`core/redact.rs`), its
   command too.

### A `do` round trip

`hub.shell_do(action, args)` broadcasts `do {id, action, args}` and waits
3 s for `do.result {id, ok, error, data}`. The island's `Service.qml`
`perform()` holds one `case` per action: `dnd`, `open`, `launch`, `term`,
`screenshot`, `browse`, `browser` (ewe browser's command line; 20 s, through
`hub.shell_do_within`), `safe_unlock` (Safe's prompt) and, from plugin 0.7,
`app` (Player, Files or Viewer with arguments; `media::start`
falls back to `launch` with one argument on an older island). No island →
"The island is not running."

## Where each change goes

| you want | touch (details in docs/EXTENDING.md) |
|---|---|
| a new thing it can do on its own (T1) | `core/commands.rs` CATALOG + `validate`, `core/intent.rs` words, `daemon/commands.rs` run arm |
| something only the shell can do | the above + a `do` action: `hub.shell_do` + `Service.qml` `perform()` + PROTOCOL |
| it should understand new words | `core/intent.rs` (specific rules before the generic `open X`) |
| it should know something about ewe | `knowledge/*.md` (a topic: `## Title`, `keys:`, `open:`, `run:`) |
| a guard rule for proposed commands | `core/shell.rs` `assess` + its tests |
| a new provider | `daemon/providers.rs` PROVIDERS (+ an `ask_*` or `ask_cli` arm), the plugin's `manifest.json` choices |
| a fact the model should see | `daemon/context.rs` (installed part or live part) |
| a power through another ewe app's command line (Safe, ewe browser) | `daemon/safe.rs` or `daemon/browser.rs` (one fn per command, returning an `Outcome` with rows and a `private` line), + recipe 1; a fake in `tests/fakes/` and checks in `tests/chat.sh` |
| a CLI verb | `cli/verbs.rs` + `daemon/server.rs` `cli()` + PROTOCOL |
| a protocol message | `core/proto.rs` + `daemon/server.rs` + `Service.qml` `onLine` + PROTOCOL |
| a card kind | `core/proto.rs`, `hub.add_card`, plugin `cards/` + `Drop.qml` Loader |
| a home section or quick action | the plugin: `sections/` + `Drop.qml` body |
| something stored | `daemon/store/migrations/00N_*.sql` + `store.rs` |
| what the Assistant's gate counts as a read, a private or an outward write | `core/assistant.rs` `WRITE_WORDS` / `READ_WORDS` / `private_write` + `effects_of_real_connector_tools`; a wrong "read" lets a write run unasked, so add the tool's real name to the test |
| what the Assistant may do or say | `core/assistant.rs` (`classify`, `SYSTEM`, `job_prompt`), `daemon/assistant.rs`; `tests/assistant.sh`; `docs/ASSISTANT.md` |
| what the Assistant may run without a card | `core/inspect.rs` (a program's `Spec`, `path_allowed`'s lists, `NETWORK`); a wrong "read" runs unasked, so add both a read and its write to the tests |
| a setup idea ("What you can do") | `core/advisor.rs` (a rule fn + `ideas` + `RULE_IDS`; a conf key into `ADVICE_KEYS`), the fact in `daemon/advisor.rs` `gather` (optional, with a budget), a fake in `tests/fakes/` and a check in `tests/advisor.sh` |
| another agent (Codex, OpenCode, Gemini) | P6: a dialect module like `core/claude.rs`, `hook <agent>`, `integrations/<agent>/` |

## Deploying to the owner's desktop

The owner runs the companion live. Only when they ask to try a change:

```sh
cargo build --release && BIN=target/release tests/relay-failsafe.sh   # release timing differs
install -m755 target/release/ewe-companiond target/release/ewe-companion ~/.local/bin/
systemctl --user restart ewe-companion.service
systemctl --user restart ewe.service      # only after QML changes: restarts the whole shell
```

The plugin is a symlink, `~/.local/share/ewe/plugins/ewe.companion` →
`../ewe-plugin-companion`, so QML edits are live after the shell restart.
Restarting the shell is visible to the owner: say so first. Knowledge-pack
edits need the release build (the pack is compiled in).

## Traps already hit

- **The scratch daemon acts on the real machine.** Volume, mute,
  brightness, media, game mode and lock run for real even in the harness
  (lock locks the owner's screen). A test once muted the owner's speakers.
  Test with what the nested shell performs, or restore at once.
- **Never test hooks against the real `~/.claude`.** Use a scratch project
  (docs/TESTING.md).
- **The owner's Claude Code runs in `bypassPermissions`.** It fires no
  `PermissionRequest`, so permission cards never appear for them; questions
  and sessions still work. Test cards with `--permission-mode default`.
- **Real `permission_suggestions` are not the documented example**
  (`addDirectories`, `setMode` …). The card words what it can and leaves the
  rest to the terminal.
- **The daemon's own `claude -p` must not relay to itself:** providers.rs
  sets `EWE_COMPANION_INTERNAL=1`, and the relay goes quiet under it.
- **Unix socket paths hold 108 bytes.** Test sockets go in
  `$XDG_RUNTIME_DIR`, never under a long scratch path.
- **Hyprland 0.56 dispatches in Lua:** `hl.dsp.focus({ window =
  "address:0x…" })`, not `focuswindow pid:`.
- **kitty's remote-control socket is a file** in `$XDG_RUNTIME_DIR`, not an
  abstract `@socket` (no permissions there).
- **A user unit may lack `HYPRLAND_INSTANCE_SIGNATURE`.** The island sends
  the shell's in `env.hypr`; use `hub.env().hypr`.
- **tracing's macros import `debug`:** a local `let debug` breaks
  `info!(…, debug, …)`.
- **Settings 0.18 to 0.22 ignored `--page`; 0.24 opens the page.**
  Replies say "Opened Settings → Keyboard and mouse"
  (`commands::page_label`, whose labels follow ewe-settings'
  `src/lib/pages.js`). Komble and Quick settings pages open too (Quick
  settings has no rail since ewe 0.39: a page opens in place of home).
- **Never `pkill -f` a pattern that appears in your own command** (it kills
  your shell). Find the PID and check `readlink /proc/PID/exe`;
  `tests/island.sh down` does.
- **ewe browser 0.1.0-beta has no command line.** Its `ewe-browser` is
  the Electron binary, so a verb opens as a page (`ewe-browser commands`
  searches "commands"). `browser::cli()` asks only a `#!` script.
- **An app a command line starts joins the caller's cgroup.** ewe browser's
  `search`/`open`/`play` start the browser when it is closed; from the
  daemon's unit it would die with the unit. Acts go through the island
  (`do browser`); reads stay in the daemon.
- **The conversation is model context.** A reply's text used to be kept
  as is, which would have carried Safe's names into the next question.
  Anything that shows names sets `Outcome::private`; `tests/canary.sh`
  fails otherwise.
- **The real `ewe-safe` reaches the owner's real safe.** Tests and the
  harness use `tests/fakes/` (`EWE_COMPANION_SAFE`,
  `EWE_COMPANION_BROWSER`); `tests/island.sh` sets them unless you name
  others. Never point them at the real ones.
- **The scratch daemon's new switches are fakes in tests.** Wi-Fi,
  Bluetooth, Insomnia, timers' notifications, the theme and the trash go
  through tools on PATH; `tests/chat.sh`, `tests/canary.sh` and
  `tests/island.sh` put `tests/fakes` first, and the two scripts refuse to
  run otherwise. A daemon you start by hand has the real ones: never type
  "wifi off" or "bluetooth off" into it.
- **ewe browser 0.4 is coded against the wave plan's Contract 1.** Its new
  acts run by their documented argv (`workspace activate <name>`, `back`,
  `download show <id>`); `search`'s `site` and `open`'s `workspace` are
  JSON arguments, used only when `commands`' schema names them. If the
  browser's final CLI differs, the fake and `browser.rs` change together.
- **A store guard lives to the end of its statement.**
  `hub.store().list().into_iter().filter(|t| hub.store().remove(..))`
  locks the store twice on one thread: the timer scheduler deadlocked the
  daemon the first time a timer fired. Take the list into a `let` first.
  The same in an `if let`: its scrutinee's guard lives through the whole
  block (edition 2024 too), so `if let Some(c) = hub.store().items_open()…
  { hub.store().item_close(..) }` deadlocked the daemon on a command
  suggestion's Run (found by the re-check's test, 2026-12-14).
- **`claude -p` brings the user's whole Claude Code along** unless told
  not to: `--system-prompt` and `--tools ""` still load their plugins,
  skills, MCP servers and settings (~94k tokens, 7.5 s for "2+2" on the
  owner's machine). Keep `--disable-slash-commands --strict-mcp-config
  --setting-sources ""` (`claude_runs_lean` tests them). Never `--bare`: it
  reads no OAuth, so the user's own login stops working.
- **The system prompt must not change between questions.** The warm
  `claude` is keyed by model + system prompt, and Anthropic caches it: the
  turn's topics, "this computer now" and memories go in `<notes>` with the
  question (`persona::with_notes`), never in `system_prompt`.
- **A warm `claude` holds ~190 MB.** It starts on the island's first
  keystroke (`chat.warm`) and after an answer, never when the notch opens,
  and the reaper drops it after 3 idle minutes.
- **Tests must never run the real `claude`.** `tests/brain.sh` puts
  `tests/fakes/claude` first on the daemon's PATH and refuses to run
  otherwise; a daemon started by hand with provider `claude-code` spends the
  owner's own login.
- **Window commands were never run on a live compositor** (by rule): the
  close (`{ window = "address:…" }`) and fullscreen `action` arguments come
  from Hyprland 0.57.1's own error strings, and `windows::dispatch` counts
  only error-looking output as a failure. Check them on a real desktop.
- **`libc::tm` holds a raw pointer:** a `tm` alive across an `.await`
  makes the future non-`Send`, and `tokio::spawn` refuses it. Read its
  fields into plain numbers first.
- **The typo pass must never touch free text:** "remind me to take a break"
  became "make a break" until everything after remind, remember, open,
  search, close, kill … counted as free text.
- **`pkill -x` matches the 15-character process name;** names with spaces
  are skipped. The desktop's own (`commands::SESSION`: Hyprland, the shell,
  PipeWire …) are refused, so a program row never offers Quit for them.
- **A refused secret was kept in the history:** the store refused "remember
  my pin is …", but `chat::remember` pushed the user's words into the
  conversation. A command line that `memory::looks_secret` is now kept as a
  placeholder (`tests/brain.sh` checks the next request).
- **CI's runner has a multi-call coreutils** (uutils): a copy of `sleep`
  renamed to fake a program exits at once ("coreutils: unknown program"),
  even with `exec -a sleep`. A fake process with a name is `python3`
  through a link of that name (`tests/chat.sh`'s firefox).
- **A key with a hyphen counts twice** in the pack's search ("ewe-browser"
  is the words of "ewe browser"): keep one spelling per key. So do two
  keys with the same stem ("ssh key" and "ssh keys", "window" and
  "windows"): such a topic outranks a better one (0.2.3's "connect my
  github with an ssh key" went to the SSH topic). And a one-word key that
  stems to a stop word ("computers" → "computer") fails the parse test.
- **A one-word key makes any question with that word confident** (the
  pack's BM25 keeps "a key phrase said whole" as CONFIDENT): "how do I use
  rsync to exclude a folder" went to Sync ("folders"). With no model,
  "how do I use <program>" reads its manual first; a typo fix needs six
  letters ("rsync" is not "sync"); a phrase never ends inside a hyphenated
  name, and one cut short by a longer name that follows ("what is ewe
  sync") counts as words only. Probe with `QS="q1|q2" cargo test -p
  companion-core calibrate -- --ignored --nocapture`.
- **The island drew answers as rich text**: `<url>` in a topic vanished.
  Answers are `Text.PlainText` (plugin 0.7); keep angle brackets out of a
  row's title anyway (the shell's ListRow is not ours).
- **wiki-search opens `dialog` when it is installed** (then waits on a
  terminal) and writes `/tmp/.wiki-search.$USER.tmp`: `wiki_width` is set
  for every call. This box has no man-db: `man_page` falls back to
  `--help`, never for the programs on `lookup::NO_HELP`.
- **The harness daemon reads the real home** (`tests/island.sh`): give it
  `EWE_MUSIC_DIR`, `XDG_CACHE_HOME` and `EWE_COMPANION_NOTES` in your
  scratchpad before `up`, or a music search shows the owner's library.
- **The Assistant's connectors come late** (2026-12-12): Claude Code in
  `-p` may start the first turn before the claude.ai connectors connect,
  and then a run has no Gmail. `claude_command` sets
  `CLAUDE_CODE_MCP_CONNECTOR_PREWAIT_MS=20000` and
  `MCP_CONNECTION_NONBLOCKING=false`. `--setting-sources ""` keeps the
  claude.ai connectors (they come from the account) and drops the user's
  plugins' servers; `--strict-mcp-config` would drop the connectors too.
- **The gate sees reads too**: with `--permission-prompt-tool`, every MCP
  call asks, reads included, so `assistant::gate` must allow reads itself.
  Never pre-allow with `--allowedTools`: the gate is the one place that
  decides and logs.
- **The Assistant's cards are not hooks' cards**: they live in `Hub.asks`,
  so locking the screen (`release_waits`) does not answer them; a run has
  no terminal to fall back to. They end by a click, the run's end, Off, or
  30 minutes.
- **Never test the Assistant against the real `claude` in a script**:
  `tests/assistant.sh` uses the fake, which starts the real `mcp`. A real
  run spends the owner's plan and reads their mail: once, by hand, haiku,
  only Gmail on, every write denied (TESTING.md).
- **Never probe `sudo` with a made-up password** (2026-12-13): a test of
  what `script` keeps sent "hunter2" to the real sudo twice, and faillock
  counted both (three in 15 minutes locks sudo for 10). Probe a silent
  prompt with bash's `read -s` instead; `tests/advisor.sh` does.
- **`script` keeps more than the screen's lines:** its log starts with
  "Script started on … [COMMAND=…]" and ends with COMMAND_EXIT_CODE, even
  with `-q`; and what was typed *before* a silent prompt (type-ahead) is
  echoed into it. `jobs::clean_lines` drops both, and the line before every
  password prompt; the raw log is deleted when the job ends.
- **The user-text secret check is wrong for output:** `memory::looks_secret`
  dots out `7.3.8-arch1-1` (ten characters, three kinds, two digits). Command
  output goes through `core/redact.rs`, which looks for what secrets look
  like.
- **A state must follow every change the island lists:** a Run that became
  a job printed nothing more, so no state was sent and the island never
  listed it (`jobs::hand_over` pushes one now). Found only in the harness.
- **The kill switch stops runs before it refuses their cards:** refused
  first, a run could finish ("done") before its stop arrived.
- **A long option takes its value only after `=`** (the security review,
  2026-12-13): `--color` took the next word as its value, so in `grep
  --color . .zsh_history /etc/hostname` the history was never checked and a
  read sent Claude Code's OAuth tokens to the model. `by_spec` now parses
  like getopt and reports which words were values; every file operand is
  checked, relative ones refused, again after symlinks; and the read runs
  in bubblewrap whatever the parser said.
- **Never allow a tool by prefix:** `ewe-* status` let `ewe-setup status`
  redeploy (it ignores its arguments) and `ewe-cloud status` sign in. ewe's
  tools are exact (tool, arguments) pairs, each read in its source.
- **`systemctl --user` needs the host's process ids in bwrap** (the user
  manager checks who asks: "No data available" under `--unshare-pid`); every
  other read gets its own pid namespace. So its argv is rebuilt by Shaun
  from the parsed verb, unit and properties, never the model's words.
- **Command lines carry tokens** (the adversarial re-check, 2026-12-14):
  `systemctl --user status <unit> -n 0` printed Claude Code's whole
  `--mcp-config` JSON with the run's token, and `systemctl status
  user.slice` 145 processes' command lines (a `--pw`, a URL password).
  `status`, `loginctl`, `ps` and `/proc/<pid>` are no reads; the token
  lives in a 0600 file (`mcp --token-file`), never on a command line; and
  32+ hex after a quote is dotted out.
- **A sandbox with `/run` is no sandbox** (same re-check): DNS answered
  through `/run/systemd/resolve`, the passed `DBUS_SESSION_BUS_ADDRESS`
  let `busctl --user … StartTransientUnit` run a program outside bwrap, and
  Hyprland's and Shaun's sockets answered. `/run` is an empty tmpfs now,
  `/dev` the sandbox's own, the bus/Wayland/Hyprland variables gone, and a
  program that needs a service gets that one socket back (`jobs::needs`).
- **Match what a shell reads, not what was typed** (same re-check):
  `cat ~/.cl''aude/.credentials.json`, `claud''e` and `ewe-compan''ion`
  beat a raw-text refusal, and a symlink in `~/.config/hypr` pointed at a
  history. `assistant_refuses_in` reads the command as a shell would (and
  again inside `bash -c '…'`), judges globs and `$X` by what they could
  become, and the daemon follows every path through symlinks.
- **The last pass found what the first two missed** (2026-12-14, against
  bd48cda): `journalctl -u user@1000.service` was the whole user journal
  (sudo's `COMMAND=` lines are logged under `user@1000.service` and a
  kitty scope); only the first `ewe-companion` in a line was checked;
  Shaun's runtime folder (typed keys, a run's token) and the island's IPC
  (`qs ipc call ewe.companion ask …`) were cards; `python3 -c` and `| bash`
  could not be shown honestly on a card; `grep -r … ~` read everything; and
  the system bus was given back whole. Journal units are services, sockets
  and timers only, with a sudo/polkit/login filter stage after every
  journal read; every name is checked; inline code, pipes into
  interpreters and whole-home reads are refused; the system bus goes
  through `xdg-dbus-proxy --filter` (`jobs::BUS_RULES`).
- **Re-read only what a shell runs:** re-lexing every quoted word as a
  command turned awk's `'$3 > 1000'` into a `$3` program (an agent?).
  Only a shell's `-c` value and `eval`/`watch` words are commands again;
  other quoted words are checked for the places they name only.
- **"sh" is not a duration:** the prefix parser took words made of
  `smhd.` as `timeout`'s numbers, so `xargs sh -c` hid its shell. A
  duration starts with a digit.
- **Settings folders hold secrets too:** kitty's `remote_control_password`,
  environment.d's `SMTP_PASS=`, Hyprland's `env = SMTP_PASS,…` and an
  `exec-once … --pw …`. kitty and environment.d are no reads; redact.rs
  knows `_pass`, `_pw`, `NAME,value`, `key "value"`, `--pw`, URL passwords
  and `Basic …`.
- **`script -I` logs what is typed, its header too:** the input log starts
  with "Script started on …"; `typed_lines` skips it. Every typed line is
  taken out of the output (`scrub_typed`), so a password typed ahead of a
  prompt in any language never shows; the input log goes when the job ends.
- **A run's end must not kill what the user allowed:** a `sudo pacman -Syu`
  would stop mid-transaction when the model ended its turn. The run hands
  its jobs to the user (`hand_to_user`); only Off, Pause or Stop end them.
- **QML traps** (a Qt Column skips zero-width children, layer windows blink
  when they grow, focus grabs die when an exclusive layer takes the
  keyboard …) are in the plugin's AGENTS.md.

## Environment variables

| variable | read by | what |
|---|---|---|
| `EWE_COMPANION_SOCK` | daemon, CLI, relay, island | the socket path instead of `$XDG_RUNTIME_DIR/ewe-companion.sock` (tests) |
| `EWE_COMPANION_DEBUG=1` | daemon | allows the `debug.*` verbs (stand-ins for clicks); never set by the unit or the plugin |
| `EWE_COMPANION_WAIT_MS` | daemon (debug only) | how long a hook waits for a human, clamped 500–108000 (the timeout test) |
| `EWE_COMPANION_LOG` | daemon | the tracing filter, e.g. `debug` (default `info`) |
| `EWE_COMPANION_KNOWLEDGE` | daemon | a folder of `.md` files to use instead of the built-in pack |
| `EWE_COMPANION_HOOK_LOG` | relay | append every raw hook payload to this file (recording fixtures) |
| `EWE_COMPANION_INTERNAL=1` | relay | stay quiet: set on the daemon's own `claude -p` runs |
| `EWE_COMPANION_SHARE` | CLI | where `agents install` finds `claude-code/` (the marketplace); else the source tree a dev build sits in, else `/usr/share/ewe-companion/claude-code` |
| `EWE_COMPANIOND` | island | the daemon to start in dev when the unit is not installed |
| `EWE_COMPANION_SAFE` | daemon | the `ewe-safe` to run instead of the one on PATH (tests: `tests/fakes/ewe-safe`) |
| `EWE_COMPANION_BROWSER` | daemon | the `ewe-browser` to run instead of the one on PATH (tests: `tests/fakes/ewe-browser`) |
| `EWE_FAKE_DIR`, `FAKE_SAFE_ITEMS`, `FAKE_SAFE_LOCKED` | the fakes | their state and log dir; the fake Safe's items (a JSON file); start it locked |
| `FAKE_BROWSER_MARK` | the browser and ewe-bt fakes | added to every title, name and file name they hold (the canary) |
| `XDG_STATE_HOME` | daemon | the store goes in `$XDG_STATE_HOME/ewe/companion/` |
| `EWE_COMPANION_NOTES` | daemon | the user's notes folder instead of `~/Documents/Shaun` (tests, the harness) |
| `EWE_COMPANION_EWE_VERSION` | daemon | the ewe version `whats_new` reads instead of `/usr/share/ewe/VERSION` (tests) |
| `EWE_MUSIC_DIR`, `XDG_CACHE_HOME` | daemon | the music library (as Player reads them: its index in `$XDG_CACHE_HOME/ewe-player/music-index.json`, else the folder) |
| `ISLAND_WORK`, `EWE_DIR`, `PLUGIN_DIR` | `tests/island.sh` | the harness's work dir and the sibling checkouts |
| `FAKE_ASSISTANT_DIR`, `FAKE_CONNECTORS` | `tests/fakes/claude` | the scripts an Assistant run plays; the connectors `claude mcp list` prints |
| `EWE_HOME` | daemon | the deployed ewe (ewe-setup's DEST): its `VERSION` is what the setup ideas compare (default `~/.local/share/ewe`) |
| `EWE_COMPANION_ROOT` | daemon | a prefix for the /sys, /dev, /proc and /usr/lib/modules the setup ideas read (tests: a fake tree) |
| `EWE_COMPANION_ADVISE_DELAY_MS` | daemon (debug only) | how long after start the first look at the setup waits (default 2 minutes) |
| `EWE_COMPANION_RUN_WAIT_MS` | daemon (debug only) | how long the Assistant's run tool waits for a command before "still running" (default 2 minutes) |
| `FAKE_FWUPD_UPDATES` | `tests/fakes/fwupdmgr` | how many devices have a firmware update |
| `FAKE_TERM_TYPE`, `FAKE_TERM_TYPE_AHEAD` | `tests/fake-island.py` | what "the user types" into a watched terminal, at the prompt or ahead of it |

## Open questions for the owner

- **C8 and decision 9 vs P2.8's `run:` lines.** `knowledge/howto.md`
  "Update the system" offers `sudo pacman -Syu` with Run (in a terminal),
  and `fix.md` "The disk is full" offers `sudo paccache -rk1`. C8 says
  packages go through Komble, and decision 9 says cache cleaning becomes a
  Komble verb (P5). Both are the user's own click in their own terminal and
  rule 10 holds, but neither went through the owner as an exception. Ask
  before adding more package commands; when P5's Komble verb lands, the
  cache topic should use it. (Also in the vault's `10-Roadmap/Open
  Questions.md` → *Companion*.)

## Keeping things true (update discipline)

A change is not done until what describes it says so, in the same change:

| changed | update |
|---|---|
| what a user can do | `README.md` (and the plugin's README for the island) |
| a protocol message, field, CLI verb or `do` action | `docs/PROTOCOL.md` |
| a phase task done or added | `docs/PLAN.md` §20 (tick it, say what was checked) |
| something building taught you | `docs/PLAN.md` §25, and *Traps* above |
| a way to extend or test | `docs/EXTENDING.md`, `docs/TESTING.md` |
| ewe itself (a page, a label, a shortcut) | `knowledge/*.md`; the pack must follow ewe |
| a new Settings page, `ewe-*` tool, app or built-in plugin | `scripts/coverage.py` (rewrites `knowledge/coverage.json`), then a topic until `cargo test` is green |
| an ewe release | a topic in `knowledge/news.md` (`scripts/news.sh` says which are owed) |
| status, a contract, a gotcha | the vault: `10-Roadmap/Roadmap — ewe-companion.md`, `Troubleshooting Knowledge.md`, `Contracts and Public API.md`, `ewe-facts.json`; then `project-map/.vault/vault-check.sh --diagrams` |

## Git

Commit or push only when the owner asks. `main` is the default branch:
branch off it first (`feat/…`, `fix/…`). Features that touch several repos
(this one, the plugin, `ewe`, the vault, the website) merge as one wave:
one PR per repo, merge commits, branches kept. The plugin repo has no CI;
this one runs `ci.yml`. Releasing (P7) follows the `ewe-release` skill
(`../.opencode/skills/ewe-release/SKILL.md`): a `v*` tag runs
`.github/workflows/release.yml` (makepkg in `packaging/`, the package on the
GitHub release), then ewe-repo's publish carries it; the plugin reaches
users through ewe's payload (`scripts/vendor-plugins.sh`, an ewe release).
