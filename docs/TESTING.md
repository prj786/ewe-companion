# Testing the companion

How to check a change, from the unit tests up to the owner's desktop. Read
`AGENTS.md` first. The short version, after any change:

```sh
cargo build && cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all --check
tests/chat.sh && tests/relay-failsafe.sh && tests/canary.sh   # target/debug as it is: build first
tests/island.sh up --scale 1.8             # when anything visible changed: look at it
```

| layer | what | when |
|---|---|---|
| unit | `cargo test`: core (the protocol, the hook dialect, the matcher, the catalog, the pack, the guard) and the daemon | every change; CI |
| chat | `tests/chat.sh`: the chat path end to end against `tests/mock-llm.py`; Safe, ewe browser and the finder against `tests/fakes/` and a scripted island | chat, commands, providers, the pack, proposals, Safe, the browser, the finder; CI |
| canary | `tests/canary.sh`: Safe's names reach no provider, log or store | anything that touches Safe, the conversation, logs or the store; CI |
| relay | `tests/relay-failsafe.sh`: the hook relay's fail-safes over a real socket | the relay, cards, the hook dialect; CI |
| island | `tests/island.sh`: the plugin in ewe's nested Hyprland, screenshots, a virtual mouse | anything the island draws or does |
| real agent | `tests/island.sh claude …`: a real Claude Code session in a scratch project | hook changes, card wording |
| desktop | the owner's own session, on request | when the owner wants to try it |

## Careful: the test daemon acts for real

A debug daemon (`EWE_COMPANION_DEBUG=1`) runs on its own socket and state
dir, but the commands it runs act on **this machine**:

- volume, mute, brightness, media keys: `wpctl`, `brightnessctl`,
  `playerctl` on the owner's session (a typed "mute" once muted the owner's
  speakers);
- game mode: `gamemoded` and `hyprctl` against the compositor in `env.hypr`;
- lock ("lock", the Lock quick action): `loginctl lock-session` locks the
  owner's real screen;
- the Run click: the command, in the owner's home.

What the nested shell performs stays in the sandbox (opening Settings,
launching apps, Do not disturb, screenshots). Test with those, or with
`$ echo …` for Run, and put back anything you changed at once.

Wave 2's switches never reach the machine in a test: `tests/chat.sh`,
`tests/canary.sh` and `tests/island.sh` start the daemon with
`tests/fakes` first on its PATH, so Wi-Fi (`nmcli`), Bluetooth (`ewe-bt`),
Insomnia (`qs ipc`), a timer's `notify-send`, the theme (`ewe-theme`) and
the trash (`gio`) are fakes. The two scripts refuse to start when a shim is
not first on the PATH. Dark or light mode, power and the trash are
proposals: a test checks the command offered, never presses Run on it.

Also never:

- point a test at the owner's `~/.claude` (hooks are tested in a scratch
  project, below);
- point a test at the real `ewe-safe` or `ewe-browser`: they reach the
  owner's real safe and browser profile. Every script and the harness use
  `tests/fakes/` (below);
- run `colorscheme.sh` on the dev host;
- `pkill -f`/`pgrep -f` a pattern that is in your own command line (it
  matches your own shell); find a PID and check `readlink /proc/PID/exe`.

## Unit tests

`cargo test`. Pure rules live in `companion-core`, so most tests are there,
next to the code, in a `#[cfg(test)] mod tests`. Names are sentences
(`machine_killers_are_refused`, `questions_are_not_commands`): say what
must hold.

Tests that guard data, and fail when you add without finishing:

- `every_catalog_entry_validates_a_good_call`: one good call per catalog
  row (the count must match);
- `the_built_in_pack_parses`, `every_open_line_is_a_valid_command`,
  `every_run_line_is_one_the_guard_lets_through`: the knowledge pack;
- `questions_find_their_topic`, `small_talk_finds_nothing_confident`,
  `typos_synonyms_and_names_still_find_their_topic`: the search, with real
  questions (add yours);
- `every_shipped_feature_has_a_topic`: each item of
  `knowledge/coverage.json` has a topic (EXTENDING.md recipe 4 says how to
  refresh the list).

`QS="q1|q2" cargo test -p companion-core calibrate -- --ignored
--nocapture` prints each question's three best topics with their scores
(`CONFIDENT` is 3.0): look before you add a key.

## tests/chat.sh

A debug daemon on a temp socket and `tests/mock-llm.py` (stdlib, an
OpenAI-compatible server on a random port), then `ewe-companion ask …` and
`debug confirm …`, checking each JSON reply:

```sh
out=$("$BIN/ewe-companion" ask "how do I change my wallpaper?")
check '[ "$(echo "$out" | field kind)" = "answer" ]' "the pack answers a wallpaper question" "$out"
```

`check '<shell condition>' "<what must hold>" "<what to show on failure>"`;
`field k` reads a top-level field; `js '<python expr over r>'` reads deeper.
The mock answers "4" to a sum, an `ACTION` line to "quiet" (dnd) and "make
it light" (a `run_shell` proposal), and echoes anything else; every request
is logged to `$MOCK_LOG` with the key written as `[auth]`, so a check can
prove what a provider was sent (and that no key reached a body). Teach the
mock a new reply when a feature needs one.

Only add checks for commands that are safe to run here (see *Careful*).

**Safe, ewe browser and the finder** (the second half of the script) never
touch the real ones:

- `tests/fakes/ewe-safe` and `tests/fakes/ewe-browser` stand in for the
  real command lines (copied into the work dir, so a check may change
  them). The daemon finds them through `EWE_COMPANION_SAFE` and
  `EWE_COMPANION_BROWSER`. They keep state and a log of every call in
  `$EWE_FAKE_DIR` (`safe.json`, `safe.log`, `browser.log`); a file
  `browser-old` there makes the browser answer like 0.1.0-beta (no command
  line), `browser-v03` like 0.3 (no site search, no workspaces, back,
  forward or download verbs), `browser-closed` makes the download verbs
  answer not-running, `browser-lies` reports closing a tab as tier 1, and
  touching the fake makes the daemon ask again; a file `safe-gone` makes Safe answer like a service that went
  away. The browser fake knows Contract 1 of wave 2 as the wave plan
  writes it (`search --site` with `unknown-site`, `workspace …`, `back`,
  `forward`, `download open|show`, `open --workspace`).
- PATH shims, also in `tests/fakes/`: `nmcli` (`nmcli.json`: Wi-Fi on or
  off), `ewe-bt` (`bt.json`: the adapter and three paired devices; a file
  `bt-none` means no adapter), `qs` (only `ipc call ewe.insomnia …`,
  `insomnia.json`; a file `insomnia-gone` means no plugin), `notify-send`
  (`notify.log`), `ewe-theme` (`scheme list`; `theme.json` names the
  current scheme) and `gio` (`gio.log`: a line there means a proposal ran,
  which a test must never do). Since 0.3 also `hyprctl` (monitors, clients,
  the active window and `dispatch`, logged to `hyprctl.log`; the window's
  pid is `$FAKE_HYPR_PID`), `ip` (`-j addr`) and `nmcli` answers
  connectivity and devices. Each logs its argv to `<name>.log`. The
  2026-11-21 wave adds `hyprctl -j devices` and `switchxkblayout` (layouts
  us and ge, `kb.json`), `playerctl` (`players.json`: WebKit's own player,
  ewe Player playing, Spotify paused), `wl-paste` (`clipboard.txt`; it logs
  the `WAYLAND_DISPLAY` it got), `ffprobe` (streams by the file's
  extension: .wmv, .mkv, .mp4, .flac, .mp3), `gst-inspect-1.0 --exists`
  (`gst.txt`, a file `gst-libav` adds every `avdec_*`), `yt-dlp -J`
  (YouTube and Twitch; every format DRM on drm.example; never the network), `wiki-search` (three pages,
  printed like the real one), `man` (rsync's page), `locate`
  (`locate.txt`), `ewe-ime` (Japanese installed, Chinese and Korean not),
  `ewe-conf` (`conf.json`), `ewe-plugin` (the Dock, `dock.json`; a file
  `dock-none` means not installed), `ewe-player` and `ewe-files-app` (they
  only need to be on PATH: the island starts them).
- A process called `firefox` (`python3` through a link of that name, off
  the PATH: a copy of `sleep` fails on a multi-call coreutils) stands in
  for an app to close or quit: `FAKE_HYPR_PID` is its pid, and the checks
  prove it is still alive after every offer (`kill -0`). Window and
  workspace commands must never reach the real compositor.
- `$FAKE_BROWSER_MARK` is added to every title, name and file name the
  browser and ewe-bt fakes hold (`tests/canary.sh` sets it to the canary).
- `tests/fake-island.py --do` answers the daemon's `do` requests: it runs
  `browser` and `safe_unlock` with the binary the daemon names (the fakes),
  refuses an `app` that is not one of ewe's (as `Service.qml` does) and
  answers the rest ok, printing `do …` and `chat.reply …` lines.
- The daemon runs with `HOME` set to a scratch tree, so the finder's
  answers are known.
- `debug run <command> <args-json>` stands in for a button's click (a row's
  Copy, Unlock Safe), and `debug undo <token>` for the Undo under a reply.
- The last check stops the daemon with a reminder pending and starts it
  again: the reminder must fire from `companion.db`.

## tests/brain.sh

How Shaun thinks (0.3), end to end: the mock LLM (which streams as
server-sent events when asked), a fake Claude Code (`tests/fakes/claude`:
stream-json in and out, 1.5 s to start, a log of its argv and of how long
each question waited), the scripted island with `--caps partial`, `--say
TEXT` (chat.send, one answer at a time) and `--warm` (chat.warm). It
checks:

- an island that says `partial` sees the answer grow (each piece the start
  of the answer, never an ACTION line), and one that does not gets it whole;
- a reply of looks only runs them and asks again, with what they found
  wrapped as untrusted;
- a reply with several ACTION lines runs them all, with one Undo that puts
  all of them back;
- two plain commands in one line run offline, with one Undo; a line that is
  one command whole stays one ("search for salt and pepper");
- the system prompt is the same each time, and the topics, the time and
  "this computer now" ride with the question (the history keeps the user's
  words, not the notes);
- Claude Code: a cold question waits for it to start, the next one does
  not (it was started after the answer), `chat.warm` starts it before the
  question, with the settings' model; it runs lean (no skills, MCP servers,
  settings or hooks of the user's, `--setting-sources ""`, never `--bare`,
  which refuses OAuth) with our relay quiet.

The fake `claude` is first on the daemon's PATH or the script refuses to
run: a test must never spend the owner's own login. `MOCK_DELAY` (seconds
per streamed piece) slows the mock down for screenshots in the island
harness.

## tests/canary.sh

PLAN §16's canary for Safe (TRIO.md: names stay local). The fake Safe's
titles, usernames, folders and sites carry `EWE-CANARY-7Q2X`
(`FAKE_SAFE_ITEMS`); 22 scripted chats ask Safe for things through the
matcher, a row's click, a model's ACTION, a locked safe and its unlock, try
two commands that would print what Safe holds (refused, never run), then
ask the model about it. Since wave 2 the browser's tabs, bookmarks,
downloads and workspaces and ewe-bt's devices carry it too
(`FAKE_BROWSER_MARK`), with 19 more chats and a row's click, and the
canary must reach the island from them as well. The canary must reach the island (or the test proves
nothing), and must be in no request the mock provider got, no line of the
daemon's log at `EWE_COMPANION_LOG=debug`, and no byte of `companion.db`,
its WAL or any table row. Run it after any change to the chat, Safe, the
logs or the store.

### The real ArchWiki, once

arch-wiki-lite is not installed on the dev box (nor on CI): unpack the
package into a scratch root and run the daemon under bwrap with it laid
over `/usr`, never `pacman -S`:

```sh
pacman -Sp arch-wiki-lite                       # the URL; curl it into $S/pkgs
mkdir -p $S/wikiroot && bsdtar -xf $S/pkgs/arch-wiki-lite-*.pkg.tar.zst -C $S/wikiroot
bwrap --ro-bind / / --overlay-src /usr --overlay-src $S/wikiroot/usr --ro-overlay /usr \
      --tmpfs /tmp --bind $S $S --dev /dev --proc /proc -- bash $S/try-wiki.sh
```

where the script starts a debug daemon on a socket in `/tmp` and asks
"wiki bluetooth headset" and friends (2026-11-21: about 0.7 s each, the
right pages). Without `man-db` (this box), `man_page` answers from
`--help`.

## tests/assistant.sh

Shaun's Assistant end to end (docs/ASSISTANT.md), 136 checks (it needs a
working `bwrap`: the reads run in it). The fake
`claude` (tests/fakes/claude) is an Assistant run when it is given
`--permission-prompt-tool`: it starts the real `ewe-companion mcp` its
`--mcp-config` names and plays a script from `$FAKE_ASSISTANT_DIR`
(`<name>.json` for a request with `[[name]]`, else `brief.json` or
`checkin.json`, or `setup.json` for a setup check), asking the gate before
every step as Claude Code does, Shaun's own tools included. It answers
`claude mcp list` with `$FAKE_CONNECTORS`.

The checks: off by default; the run's argv (the gate, `--tools
WebSearch,WebFetch`, `--setting-sources ""`, `--disallowedTools` for the
connectors that are off, no bypass, no transcript); a brief's reads allowed
with the input unchanged, and a send, Bash, Read, a switched-off connector,
another MCP server and a web page refused; facts; a secret suggestion
refused; a task's send as a card with its recipient, Deny holding; Do it;
Always allow for a draft and never for a send (a forged `always` is a
refusal); the kill switch; a forged token; a web page in a task asked with
its address; routines in words; no content in the daemon's log or the
notifications.

Its terminal (0.5): in a check-in, `uname -r` and `cat /proc/meminfo | grep
MemTotal` run and come back; a `curl` and a `touch` become suggestions with
their exact command and run nothing; `rm -rf ~`, `cat ~/.ssh/…` and
`ewe-companion assistant on` are refused at the gate. In tasks: a card with
the exact command (Allow once, Open in terminal, Deny), Deny holding, Allow
running it with its output back; `sudo` offering Open in terminal only; Off
stopping a running command; a forged token running nothing; the log's
decisions. The security review's probes (2026-12-13): `grep --color . .bashrc
/etc/hostname`, `ls -R --color .`, a post-pipe `grep -ie`, Claude Code's
credentials and a shell history (canaries in the scratch home that must
never reach the model or the log), a token in a command, `df -h /` and
`/proc/mounts` as reads, five suggestions a run, a missing or relative
folder (an error, no card) and a real one shown and used, a run's end
handing its command to the user (`EWE_COMPANION_RUN_WAIT_MS=1500`). The
adversarial re-check's probes (2026-12-14): the fake claude logs
`token_check` (is the run's token on any process's command line or in an
environment; the config and token files' modes), and the runs' folder is
empty after each run; a second check-in plays `systemctl status` (a
suggestion, never run), `cat ~/.cl''aude/…`, `claud''e`, `ewe-compan''ion`,
a glob, a backslash and `bash -c '…'` (refused at the gate), a symlink in
`~/.config/hypr` to the history (refused where it points), kitty's and
environment.d's settings and `ewe-conf get` of a section (no reads), and
`hyprland.conf` with an `env = SMTP_PASS,…` and a `--pw` (read, cleaned);
a canary process with `--pw` and a URL password runs throughout; no canary
may reach the model or the log; and a suggestion's Run is judged again at
the click (a symlink made after it was saved). The final adversarial
pass's probes (2026-12-14), in a third check-in: a second `ewe-companion`
after `status ;`, `qs ipc call ewe.companion`, a watched terminal's typed
keys and a run's token in Shaun's runtime folder, `python3 -c`, `base64 -d
| bash`, `grep -r … ~` and `tar c ~` are refused at the gate; `journalctl -u
user@1000.service -g COMMAND=` is no read; a settings read still runs. The
daemon's unit tests run the journal filter as grep runs it, and the system
bus through the D-Bus filter (`bus_reads_pass_the_filter_and_nothing_else`:
systemd's reads pass; logind, NetworkManager's `CheckConnectivity` and the
bus's `ListNames` do not; skipped without `xdg-dbus-proxy`). A setup
check after an ewe update (the daemon restarted with a new
`$EWE_HOME/VERSION`): the Setup part of `facts`, an idea said better with its
action unchanged and marked, its own command and page as ideas, no mail read
or sent, every connector taken away, and no setup run at 90 % of the plan.

## tests/advisor.sh

"What you can do" and watched commands, 72 checks, against fakes only
(`ewe-game`, `ewe-power`, `ewe-conf`, `hyprctl`, `fwupdmgr`, `notify-send`,
`ewe-safe`; presence shims for Steam, MangoHud and ewe Sync; a fake /sys,
/proc and /usr/lib/modules through `$EWE_COMPANION_ROOT`; `$EWE_HOME/VERSION`)
and `tests/fake-island.py --do`, which runs a watched terminal with
Service.qml's wrapper (without kitty) and types `$FAKE_TERM_TYPE` into it,
at the prompt or ahead of it (`$FAKE_TERM_TYPE_AHEAD=1`). A password prompt
is bash's `read -s`: **never test with the real sudo** (faillock counts a
wrong password). The checks: the first look by itself and its count-only
notification; the ideas that fit and the ones that do not; Do it through
ewe-conf with Undo (and unset); a command as a proposal, run only on the
click, with Undo; Not now, Don't suggest again, "suggest everything again";
"what can I do" rows; an island row's click; the catalog never reaching an
idea; a restart with the same ewe saying nothing, a new one looking again;
a quick Run in place, a long one as a job with lines, a notification and
Shaun's words; Stop; a failure explained by the model with its output as
untrusted data and a token in it never reaching it; a watched terminal
(the end, the lines, no password in a line or a file, the raw log gone,
typed ahead too, a window closed early); no command, output or password in
the daemon's log, the store or a notification.

### A real Assistant run, once

The fake proves the gate; this proves Claude Code honours it. Done on
2026-12-12 with Claude Code 2.1.319 and the owner's connectors, haiku, Gmail
only: `list_labels` and `mcp__shaun__facts` were allowed, `create_draft`
waited on a card, Deny, no draft; 17 s. To repeat it: a debug daemon on its
own socket (`EWE_COMPANION_SOCK=$XDG_RUNTIME_DIR/ewe-asst-real.sock`, its
own `XDG_STATE_HOME`, `tests/fakes/notify-send` first on PATH so no banner
reaches the desktop, the real `claude` after it), then `ewe-companion
assistant on`, `ewe-companion ask "assistant model haiku"`, the connectors
you do not need off (`assistant connector Slack off`), `assistant task "…"`,
`debug pending`, `debug answer <card> deny`, `assistant log`. It spends the
owner's plan (a few cents of haiku); answer every write with deny.

## tests/relay-failsafe.sh

The relay's one rule: on any failure it prints nothing and exits 0 (C2),
and it prints an allow only for a human's answer (C1). The script runs a
debug daemon and `tests/fake-island.py` (a scripted island: `--ack`,
`--answer allow|deny|always:0|terminal`, `--answers JSON`, `--delay S`,
`--env JSON`) and feeds `tests/payloads/claude/*.json` to `ewe-companion
hook claude`. It covers no socket, a socket dir others can write, garbage
on stdin, no island, no ack, each answer's exact JSON, an Always Claude did
not offer, AskUserQuestion answers, a 2 MB payload, the relay hanging up,
the daemon or the island going away mid-request, a timeout
(`EWE_COMPANION_WAIT_MS`), the screen locked, sessions and the Stop peek,
and the CLI's rule 5.

`BIN=target/release tests/relay-failsafe.sh` runs it against a release
build (do this before deploying: the timing differs).

**New payloads.** `captured-*.json` came from a real session: set
`EWE_COMPANION_HOOK_LOG=<file>` in the scratch project's environment and the
relay appends every payload it sees. Strip anything personal (paths become
`/home/u/…`) before committing.

## tests/island.sh: the island without installing anything

It builds the debug binaries, starts a debug daemon on
`$XDG_RUNTIME_DIR/ewe-companion-island.sock` with its state under
`$ISLAND_WORK/state` (Safe and ewe browser are the fakes in `tests/fakes/`,
their state in `$ISLAND_WORK/fakes`, unless `EWE_COMPANION_SAFE` /
`EWE_COMPANION_BROWSER` name others), copies `../ewe-plugin-companion` into a scratch payload
and runs ewe's nested harness (`../ewe/.claude/skills/run-ewe/driver.sh`)
with it: a sandboxed shell on a headless output called SHOT. The live shell,
the live daemon, `~/.config` and `~/.claude` are never touched, and the
nested shell cannot reach the host's systemd units (`HS_NO_SYSTEMCTL`).

```sh
tests/island.sh up --scale 1.8          # the owner's laptop: 2880x1800 at 1.8
tests/island.sh ctl debug card permission     # or question / note
tests/island.sh shot card               # → $ISLAND_WORK/card.png; read it
tests/island.sh cards                   # waiting cards: id kind source
tests/island.sh ctl debug answer <id> deny
tests/island.sh ipc open                # the home panel (Super+A)
tests/island.sh type --enter "open kitty in documents"
tests/island.sh ctl say "Download done · archlinux.iso" --level success
tests/island.sh log | grep -i companion
tests/island.sh down
```

The daemon the harness starts reads the real home: before `up`, export
`EWE_MUSIC_DIR`, `XDG_CACHE_HOME` and `EWE_COMPANION_NOTES` pointing into
your scratchpad, or a music search lists the owner's library. Its PATH
starts with `tests/fakes`, so ewe Player, ewe Files, ewe-plugin, ewe-conf
and the media tools are the fakes (a Run click on "show the dock on all
displays" writes the fake's `dock.json`, never the owner's settings); the
fakes keep their state in `$ISLAND_WORK/fakes` across `up`s.

Options for `up`: `--light` (Ewe Light), `--glass` (bar opacity 80, so the
notch's blur shows), `--scale S` and `--mode WxH` (a hi-DPI output; bugs like
pixelated curves only show at the owner's 1.8), `--conf FILE` (a whole
`ewe.conf` of your own; it must enable the companion's settings, e.g.
`[plugins.settings] "ewe.companion" = {screen = "all"}`).

After a QML edit, `tests/island.sh sync` copies the plugin again and restarts
the nested shell (the daemon keeps its state; the island reconnects). After a
Rust edit, `tests/island.sh restart`. To try an edited knowledge pack, export
`EWE_COMPANION_KNOWLEDGE=$PWD/knowledge` before `up` or `restart`: the daemon
reads the pack once, so every pack edit needs a `restart`.

Defaults: `EWE_DIR=../ewe`, `PLUGIN_DIR=../ewe-plugin-companion`, and
`ISLAND_WORK` the work dir of the last `up` (else
`/tmp/ewe-companion-island`), so a later call without it finds the run. Each
work dir has its own socket. With two runs up at once (two sessions), give
`ISLAND_WORK` on every call. Agents: put it in your scratchpad, on every
call (shell variables do not survive between tool calls).

Needs: the ewe checkout's harness (Hyprland, `qs`, `grim`, `hyprctl`),
`wtype` for `type` and `key`, `python3`, and python-pillow for `measure`
and the numbers `hover` prints.

`cards` reads the scratch store: after a `restart`, cards the old daemon
held are still listed but no longer answerable.

**Reading shots.** A shot is the whole SHOT output at device pixels
(2880x1800 at 1.8). The notch hangs from the bar's centre. A suspiciously
small PNG (about 15 KB at 1920x1200) is a bare bar: the shell is up but the
plugin drew nothing; read `tests/island.sh log`. Always open and look
at the image before reporting what it shows.

### Hover, clicks and scrolling: the virtual mouse

The headless output has no pointer, so nothing ever hovers.
`tests/island.sh hover STEPS` adds one (`tests/vptr.py`, a stdlib
`zwlr_virtual_pointer_v1` client) and plays a steps file:

```
# a "#" starts a comment
warp 2550 86      # move to (x, y) in the nested layout's logical pixels
nudge             # a real motion event there (a warp alone hovers nothing)
sleep 0.6
mark icon1        # shot → $ISLAND_WORK/icon1.png, and the notch's bottom row
click
wheel 3           # three notches down (negative: up)
```

**Coordinates.** SHOT sits at x = 1920 in the nested layout. A point at
pixel (px, py) of a shot at scale S is `warp (1920 + px/S) (py/S)`. At 1.8:
the bar's centre is about (2720, 15), and the first quick-action icon of the
open notch about (2550, 86).

**Measuring.** `mark` (and `tests/island.sh measure PNG…`, needs
python-pillow) prints the lowest row that differs from the background down
the screen's centre line: the notch's bottom edge. Equal numbers across
marks mean the notch did not change size, which is how the hover bug
(2026-10-14) was proven fixed.

## A real Claude Code session

The hook path against the real thing, in a scratch project, never the
owner's `~/.claude`:

```sh
tests/island.sh up
tests/island.sh claude-project "$ISLAND_WORK/proj"     # hooks → this checkout's relay
tests/island.sh claude "$ISLAND_WORK/proj" "Create hello.txt containing hi. Do nothing else." \
  > "$ISLAND_WORK/claude.out" 2>&1 &
tests/island.sh cards                                   # a few seconds later: the card
tests/island.sh shot real-card
tests/island.sh ctl debug answer <id> allow             # the click
cat "$ISLAND_WORK/claude.out"                           # Claude's answer once it finishes
```

- `claude-project` writes `.claude/settings.local.json` from
  `integrations/claude-code`'s hooks with this checkout's binary, and turns
  the installed plugin (`ewe-companion@ewe`, from `agents install claude`)
  off for that project. Without that, both relays reach the scratch daemon
  and every card comes twice.
- `claude` runs `claude -p --permission-mode default --model haiku` with
  the scratch socket and without the parent session's `CLAUDECODE` and
  `CLAUDE_CODE_*` variables. It blocks while a card waits (up to 110 s, then
  Claude asks in its own way), so run it in the background.
- **Permission mode matters.** `bypassPermissions` (the owner's default)
  fires no `PermissionRequest`, so no card. `default` does.
- **Questions:** prompt Claude to ask you something with AskUserQuestion,
  then `ctl debug answer <id> answer '{"<question>": "<label>"}'` (the
  answers are the fourth word, JSON: a label, or a list of labels for a
  multi-select).

## The owner's desktop

Only when the owner asks to try a change (it restarts what they are using):

```sh
cargo build --release && BIN=target/release tests/relay-failsafe.sh
install -m755 target/release/ewe-companiond target/release/ewe-companion ~/.local/bin/
systemctl --user restart ewe-companion.service
systemctl --user restart ewe.service      # after QML changes only: the whole shell restarts
ewe-companion status                      # "island": true once the shell is back
journalctl --user -u ewe-companion -n 50  # the daemon's log: types, ids, timings
journalctl --user -u ewe -n 200 | grep -i companion    # the island's log lines
```

The owner's plugin is a symlink to `../ewe-plugin-companion`, so the shell
restart picks up the checkout as it is. Their settings: Komble → Plugins →
Companion → Options (`ewe.conf` `[plugins.settings]`).

## CI

`.github/workflows/ci.yml` on every push to `main` and every PR: fmt,
clippy `-D warnings --locked`, `cargo test --locked`, build,
`tests/relay-failsafe.sh`, `tests/chat.sh`, `tests/canary.sh`. The plugin repo has no CI; its
check is the island harness.
