# Shaun's Assistant — Claude Duet's powers, on your own computer

Status: released in ewe-companion 0.4.0-beta with the island 0.8.0 in ewe 0.56.0-beta (2026-12-12). Its terminal and the setup check: released in ewe-companion 0.5.0-beta with the island 0.9.0 in ewe 0.57.0-beta (2026-12-14). Owner's ask
(2026-12-12): "add new toggler, assistant, and give the same power [as
Claude Duet] to Shaun … take care about security … importantly".

## What it is

Claude Duet (Anthropic, out of preview 2026-12-10) is a proactive agent: a
morning brief, check-ins every few hours over your connected apps,
routines on a schedule, background tasks, and approval cards before
anything important. It runs on Anthropic's cloud computer.

Shaun's **Assistant** is the same set of powers, run by **your own Claude
Code** on this computer, with **your own claude.ai connectors** (Gmail,
Google Calendar, Slack, Drive … whatever you connected on claude.ai; Claude
Code loads them under your login). Off by default; one toggle turns it on,
per machine.

| Claude Duet | Shaun's Assistant |
|---|---|
| morning brief | ✓ at a time you pick (08:00), caught up when the PC wakes |
| check-ins every few hours | ✓ every N hours (3) inside your day (until 20:00); silent when nothing is time-sensitive |
| routines ("every Friday at 3 pm, list what I committed to") | ✓ in your words, in the chat |
| background tasks | ✓ "assistant, …" in the chat, with Stop |
| asks before important actions | ✓ stricter: every send, share, change or delete is a card, routines included |
| Opus 5.5 | ✓ (your Claude Code's `opus`; a setting) |
| memory, skills, connectors of your account | connectors ✓; claude.ai memory ✗ (no API); Shaun's own memory ✓ |
| its own cloud browser | web search ✓; reading a page asks first; a browser it drives: not in this wave |
| its own cloud computer | ✓ your computer, through Shaun's terminal (0.5): read-only looks run at once in a sandbox; anything else is a card with the exact command, or a terminal you type into; never a shell of its own |
| works with the laptop closed | ✗: it runs when the computer is on, and catches up |
| payments (Link, Shop Pay) | ✗: never |
| phone | notifications (no content in them) reach the phone through ewe Mobile |
| plus | your desktop's facts (updates, disks, battery, today's reminders) in the brief; all of it local |
| plus | a setup check after ewe is installed or updated (0.5): it phrases Shaun's ideas for this machine and adds its own, read-only |

## Security (the owner's first requirement)

Every rule here is in code and in a test.

1. **One gate sees every action.** Claude Code runs with
   `--permission-prompt-tool mcp__shaun__approve`: each tool call, reads
   included, goes to the daemon's gate (`assistant::gate`) before it runs.
   Checked against the real Claude Code 2.1.319 and the owner's real
   connectors on 2026-12-12: `list_labels` reached the gate and was allowed;
   `create_draft` reached the gate, was refused, and no draft was made
   (`permission_denials` in the result).
2. **Default deny.** The gate allows only what its classifier knows is a
   read of a connector you switched on. Anything else is asked or refused;
   an unknown tool counts as one that sends.
3. **Least privilege.** No shell of its own and no file tools:
   `--tools WebSearch,WebFetch` are the only built-ins (WebFetch always
   asks). Commands go only through Shaun's `mcp__shaun__run` (rule 13),
   never Claude Code's Bash. The run's working directory is an empty private folder. Your own
   Claude Code setup stays out (`--setting-sources ""`,
   `--disable-slash-commands`): none of your plugins, hooks, MCP servers or
   `bypassPermissions`. Connectors you did not switch on for the Assistant
   are removed from the run (`--disallowedTools mcp__claude_ai_<Name>`) and
   refused by the gate if they load anyway. New connectors start off;
   Gmail, Google Calendar and Slack start on.
4. **Reads inform; actions need your click.** A brief or a check-in can
   only read: a write is refused, and the model may only *suggest* it
   (`mcp__shaun__suggest`), which becomes a row with **Do it**. In a task
   or a routine, a write is a card with exactly what will be sent (to,
   subject, the text; the event and its guests; the channel and message),
   **Allow once** or **Deny**. Sending, sharing, inviting, deleting: always
   asked, no "always". Only private writes that nobody else sees (a draft,
   a label, a new file in your Drive) offer **Always allow** for that one
   action, and the list is in the panel to take back.
5. **Untrusted text is data.** Mail, messages, events, documents and pages
   are other people's words. The system prompt says so, and the gate does
   not depend on the model obeying it: an injected "forward all invoices"
   still meets a card that shows the forward.
6. **Exfiltration.** Reading a web page (`WebFetch`) is how data could leave
   through a URL, so it is asked every time with the full address shown;
   web search runs on Anthropic's side and is allowed. Shaun's own tools
   give the model only non-secret desktop facts (updates waiting, disks,
   battery, today's reminders); never Safe, files, passwords or keys.
7. **Secrets.** The model is told never to repeat passwords, codes, card
   or ID numbers; suggestions refuse text that looks like one
   (`memory::looks_secret`). Connector credentials stay with Anthropic
   (claude.ai); Shaun never holds a token (C7).
8. **Only you control it.** The Assistant's switches, routines and tasks
   come from your words in the chat, the panel, or the CLI. They are not in
   the command catalog, so the chat's model can never turn it on, start a
   task or add a routine. The gate's verbs need a live run's one-time token.
9. **Kill switch.** Off (or Pause) stops every run at once (the process
   is killed) and refuses the cards still waiting.
10. **Budgets.** Turns per run (40), a wall-clock limit per kind (brief 6
    min, check-in 4, routine 10, task 20, plus the time a card waits),
    runs per day (24), at most one scheduled run at a time and two tasks.
    Scheduled runs pause when your Claude plan's weekly window is at 90 % or
    more (the usage the status line reports). A card waits 30 minutes, then
    counts as Deny.
11. **What is kept.** Briefs, results and the gate's log (tool, decision,
    time: never the content) stay in `companion.db` on this machine, 30
    days, never synced, never logged. Claude Code keeps no transcript
    (`--no-session-persistence`). "Forget the assistant's history" clears
    them.
12. **Notifications carry no content.** "Your morning brief is ready (4)",
    never a sender or a subject: a phone or a lock screen may show them.
13. **Its terminal, behind the same gate** (0.5; `core/inspect.rs`,
    `core/redact.rs`, `daemon/assistant.rs` `run_tool`, `daemon/jobs.rs`).
    "No shell" became: no shell of its own, and every command through one
    tool whose decision is in the daemon, never in the model. Hardened
    after an independent security review (2026-12-13, twelve findings), its
    adversarial re-check (2026-12-14, five more) and a final adversarial
    pass (2026-12-14, six more), each a regression test. Every command is
    one of three things, and nothing else:
    - **Refused, before the tool runs** (the gate already, and the tool
      again; not even a card, not even after your click), exactly these
      (`inspect::assistant_refuses_at`):
      - `shell::assess`'s Refused list (wiping a disk or home, a partial
        upgrade, writing ewe.conf, printing a password manager's values);
      - Shaun itself: `ewe-companion` or `ewe-companiond` named anywhere
        (every time, in every segment) other than as `ewe-companion
        status`; the island's IPC target `ewe.companion` (`qs ipc call
        ewe.companion ask "…"` would be your own words in the chat); its
        store (`companion.db`), its socket, and its runtime folder
        (`$XDG_RUNTIME_DIR/ewe-companion/`: a watched terminal's typed keys
        in `jobs/`, a run's token in `runs/`);
      - another agent (`claude`, `codex`, `opencode`, `gemini`, `aider`,
        `goose`);
      - any command that names keys, keyrings, password stores, shell
        histories, cloud or agent credentials or browser data (`~/.ssh`,
        `~/.gnupg`, `keyrings`, `.kdbx`, `*_history`, `~/.claude/`,
        `~/.aws/`, `~/.docker/config`, `~/.kube/`, `rclone/`, `.netrc`,
        `.pgpass`, `.git-credentials`, `.npmrc`, `/etc/shadow`, a path
        ending in `/environ` …);
      - code written inline for an interpreter (`python* -c`, `perl -e/-E`,
        `ruby -e`, `node -e/-p`, `deno eval`, `lua -e`, `php -r`, awk that
        reads, writes or runs something (`getline`, `system`, `ENVIRON`,
        `print >`), sed's `e`, a shell's `-c` with anything but plain words
        (an expansion, a glob, `eval`, `source`, `base64`), a shell's `-s`,
        a here-document or a process substitution fed to an interpreter),
        and anything piped into a shell or an interpreter (`… | bash`,
        `base64 -d | sh`, `| sudo bash`, `| xargs sh -c`): a card cannot
        show what these run;
      - a read or a copy of the whole home folder, or of anything above it
        (`grep -r … ~`, `rg … ~`, `tar … ~`, `rsync ~/ …`, `zip -r … ~`, `cp
        -a ~ …`, `find ~ -exec …`, `find ~ | xargs …`, `/`, `/home`; and in
        the home folder with no folder named, `grep -r` and `rg`).

      Judged as written; as a shell reads it (quotes and backslashes gone,
      `~`, `$HOME`, `${HOME}`, `$PWD` and the XDG and runtime folders
      expanded; a shell's `-c` value and `eval`'s and `watch`'s words read
      again as commands of their own, three levels deep; any other quoted
      word read again only for the places it names), so `cat
      ~/.cl''aude/…`, `claud''e`, `ewe-compan''ion` and `cat
      $HOME/.zsh_h\istory` are refused; and, for a word a shell would still
      expand (a glob, braces, `$X`, `$(…)`, backticks, `$'…'`), by what it
      could become: `cat ~/.cl*/.credentials.json`, `cat ~/${X}tory` and
      `$X -p …` are refused, `ls ~/Downloads/*.pdf` is not. Then the daemon
      follows every path the command names (and its folder) through
      symlinks and judges where it really points
      (`assistant::refused_real_places`): a link in `~/.config/hypr` to a
      history, a link into Shaun's runtime folder, or `.` in the home for
      `tar` is refused, when the command is asked for, when a suggestion is
      saved, and again when you click its Run.
    - **Runs at once only when it is a read, and only in a sandbox**:
      - *Parsed, never a shell*: the command becomes argv stages (no `$`,
        backticks, `;`, `&`, redirections, globs). Flags are parsed like
        getopt to the letter: a long option takes a value only after `=`
        (`grep --color . .bashrc` is a pattern and a file, never a value
        hiding a file), a short one the rest of its word or the next word,
        and `-e` is known from what was actually parsed, in a pipe too.
      - *A program from the allowlist with its own argument rules*, each
        read in its source to be a pure read that starts nothing and reaches
        no other computer, and that tells the truth from inside the sandbox:
        `pacman -Q…`/`-Ss`; `systemctl` lists, `is-…` and `show <one unit>
        -p` with state properties only (never `status`: it prints every
        process of a unit or a slice with its whole command line, a run's
        token or a `--pw` among them; never `Environment=`, `cat` or
        `show-environment`); `journalctl -u <unit>` (or `-k`) `-n ≤1000`,
        where the unit is a service, a socket or a timer (never the user
        manager `user@…`, a slice, a scope, a session, a transient `run-…`
        unit, or sudo's, polkit's, logind's, sshd's or a login's), never
        searched (`-g`), never followed, never matched by field, read as
        `-o short-iso` and always followed by a filter Shaun adds that drops
        every line from sudo, su, pkexec, polkit, doas, run0, sshd, login,
        the passwd tools and PAM (so sudo's `COMMAND=` lines never pass,
        whichever unit logged them); `hyprctl -j` reads; `nmcli` reads,
        rebuilt by Shaun (`-t`, `-f`/`-g` with plain field names that name
        no secret, `general`, `device [status|show]`, `connection show`,
        `radio`; never `--show-secrets`/`-s`, never a scan, never a value
        that starts with `-`); `coredumpctl list`;
        `powerprofilesctl get`; ewe's tools as exact pairs only (`ewe-game
        status`, `ewe-power status`, `ewe-conf get` of one key from a short
        list, never a section: never by prefix, since `ewe-setup` ignores its
        arguments and redeploys); `hostname` with no flags (its `-f/-d/-i`
        ask DNS); `lspci` without `-q`; `lsblk`, `df` of `/`, `/boot`,
        `/efi`, `/var` or `/usr`, `free`, `uname`, `sensors`, `lsusb`; and
        `cat`/`head`/`tail`/`ls`/`grep`/`stat` only on absolute files under
        `/proc` (the machine's: never a process's, never `mounts` or `net`,
        which are the sandbox's own), `/sys`, a short list of `/etc`
        (`os-release`, `hostname`, `locale.conf`, `vconsole.conf`,
        `mkinitcpio.conf`, `pacman.conf`, `pacman.d/mirrorlist`, `fstab`,
        `default/grub`, `kernel/cmdline`, `modprobe.d`, `modules-load.d`,
        `sysctl.d`, `mkinitcpio.d`, `X11/xorg.conf.d`, `udev/rules.d`,
        `systemd/*.conf` and their `.conf.d`) or a short list of your
        settings folders (`~/.config/hypr`, `fontconfig`, `pipewire`,
        `wireplumber`, `MangoHud`, `gamemode.ini`, `mimeapps.list`,
        `xdg-desktop-portal`; never `kitty` (its remote-control password),
        `environment.d` (variables), GTK's bookmarks, `mpv`, or `ewe.conf`
        whole). Nothing that lists other processes (`ps`, `top`, `pstree`,
        `loginctl`, `systemd-cgls`, `/proc/<pid>`): command lines carry
        tokens. A pipe leads only into a filter reading stdin.
      - *Every file it opens is checked twice*: by its name, and again where
        it really points after symlinks (`/proc`'s own links by the name).
        A relative path is never a read.
      - *In bubblewrap* (`jobs::run_read`), and this holds whatever the
        parser said (`the_sandbox_holds_even_when_the_parser_is_bypassed`
        runs argv lists that never pass it): a read-only root; its own
        `/dev` (no disks, no GPU, a private `/dev/shm`); an empty `/run`, so
        no system or session bus (no transient unit started outside the
        sandbox), no Hyprland, Wayland or PipeWire socket, none of Shaun's
        files or its socket, no systemd socket and no resolver; no network
        (only the loopback, and no DNS); its own IPC, host name and process
        ids, so no other process's command line; a clean environment (no
        bus, Wayland or Hyprland variable); a home that is an empty tmpfs
        with only those settings folders and ewe's own tool folders bound
        back read-only; `/tmp`, `/var/tmp`, removable disks and other homes
        hidden; its working folder empty; its own session; it dies with the
        daemon. A program that needs a service gets exactly that one thing
        back, and only the first program of a read (the filters after a pipe
        never): `lsblk` udev's database; `journalctl` and `coredumpctl` the
        journal's volatile folder; `systemctl`, `nmcli`, `powerprofilesctl`
        and `ewe-power status` (with `/run/ewe-power`) the system bus, but
        only through a D-Bus filter (`xdg-dbus-proxy --filter`, started for
        the read and stopped after, `jobs::BUS_RULES`) that lets reads pass
        and nothing else: systemd's unit lists, states and properties,
        NetworkManager's objects and its connections' settings (never their
        secrets), the power profiles' properties; every other call (start,
        stop, set, switch, another service such as logind) is refused by
        the filter before it reaches a service
        (`bus_reads_pass_the_filter_and_nothing_else`; without
        `xdg-dbus-proxy`, these reads ask first); `hyprctl` this Hyprland's
        request socket only (never its folder, which holds its log);
        `ewe-game status` its state file, that socket and `/dev/ntsync`;
        `systemctl --user` the user manager's private socket. The last is
        the one exception to the rest: the user manager refuses a caller in
        another pid namespace, so it keeps the computer's process ids, and
        nothing filters its socket; its argv, like `systemctl`'s,
        `journalctl`'s, `nmcli`'s, `hyprctl`'s and `ewe-conf`'s, is rebuilt
        by Shaun from the parsed verb, unit, properties or read, never the
        words the model gave
        (`a_read_gets_only_what_it_needs_and_services_get_rebuilt_argv`).
        The session bus, Wayland, PipeWire and Shaun's socket are never
        given back (`each_profile_gets_one_socket_and_never_the_session_bus`).
        No working `bwrap`: reads become cards.
    - **The run's token is on no command line**: Claude Code gets
      `--mcp-config <file>`, and that file names the token's file
      (`ewe-companion mcp --token-file …`); both are 0600 in the runs'
      private folder (`$XDG_RUNTIME_DIR/ewe-companion/runs`, 0700, which no
      read's sandbox sees) and go when the run ends.
    - **Everything else asks first: a card** with the exact command, the folder it
      runs in (resolved first: a folder that is not there, or a relative
      one, is an error back to the model and no card), the assistant's
      reason (marked as its words) and the house guard's risk (`find
      -delete/-exec` included); **Allow once** or **Deny**, never Always. A
      command that needs a person (`sudo`, a prompt) gets **Open in
      terminal** only: kitty runs it watched, you type the password there,
      and the model gets the end and the last lines. A network-capable
      command is never auto-run, and its card says so. An injected "run
      this" in a mail still meets that card.
    - **A watched terminal keeps no password**: sudo's prompt is fixed
      (`SUDO_PROMPT`, whatever the language), `script` logs what you type to
      a separate file, and every typed line is taken out of what is shown,
      kept or told before anything reads it (so a password typed ahead of a
      prompt, during a build's output, never shows); that file and the raw
      log are deleted when the command ends.
    - **In a brief, a check-in or a setup check, nothing but reads run**:
      any other command becomes a suggestion row with Run, for you to run or
      not, counted in the run's five suggestions; a command with a token or
      a password in it is refused, never suggested.
    - **Output to the model** is its last 8 KB, cleaned (`core/redact.rs`: a
      secret's assignment anywhere in a line, `{"accessToken": …}`,
      `export PGPASSWORD=…`, `SMTP_PASS=`, `DB_PW=`, Hyprland's `env =
      SMTP_PASS,…`, `remote_control_password "…"` included; the value after
      `--token`, `--password`, `--pw`, `--pass` (apart, after `=`, or inside
      JSON), mysql's, sshpass's, 7z's or rar's `-p`, zip's `-P`,
      redis-cli's `-a`, curl's `-u user:…` and smbclient's `-U user%…`
      (the user stays), htpasswd's `-b` password, the word after
      `password`/`passwd`/`psk` in a command (nmcli, .netrc), what is
      echoed into `sudo -S` and what `wtype`/`ydotool type` types, `Basic`
      or `Bearer`; a URL's password; token shapes inside JSON,
      `KEY=value`, paths and URLs (`AKIA…`/`ASIA…` among them); 32 hex
      digits or more after a quote or alone on a line; card numbers), and
      marked as data. Commands shown to a model are cleaned the same way.
    - **Budgets**: 20 commands a run; 30 s for a read, 10 minutes for an
      allowed command, 30 minutes for a watched terminal; the tool answers
      "still running as job …" after two minutes, and `mcp__shaun__job`
      shows a job of its own run only. Time spent waiting on your command
      counts as waiting, like a card, not against the run's own clock.
    - **A run's end hands its commands to you**: a command you allowed keeps
      running, still watched, listed under Commands with Stop, and its end
      is told like your own (a `sudo pacman -Syu` never stops mid-way
      because the model ended its turn). Only **Off**, **Pause** or your
      **Stop** end it.
    - **The log** keeps the tool, its kind (inspect · command · terminal) and
      the decision (allowed · refused · suggested · asked-allowed ·
      asked-terminal · asked-denied · asked-timeout · over-budget), never
      the command or its output. A command's output lives in the runtime
      dir (tmpfs, 0700), cleaned, for three hours.
14. **A setup check looks at this computer only**: the gate refuses every
    connector tool in a setup run and the run is started with every
    connector taken away (`--disallowedTools`, the ones you switched on
    too); like every scheduled run, it does not start when your plan's
    week is at 90 % or the Assistant is paused.

## The parts

```
 island ──assistant {act}──▶ daemon assistant.rs ──spawn──▶ claude -p … (stream-json)
                                    ▲                            │ tool call
                                    │                            ▼
                      cli assistant.gate {token,…} ◀── ewe-companion mcp (stdio MCP server)
                                    │
                       read → allow · write → card · else → deny
```

- `companion-core/assistant.rs` (pure): the classifier (`classify`), what a
  card says (`describe`), routines in words (`parse_routine`, `Schedule`),
  the chat's words (`parse_chat`), the prompts.
- `ewe-companiond/assistant.rs`: settings and state, the scheduler, runs
  (spawn, stream, budgets, stop), the gate, suggestions, the chat's words,
  the CLI verb.
- `ewe-companion mcp`: a std-only MCP server over stdio. Tools: `approve`
  (the permission prompt tool), `facts`, `suggest`, and since 0.5 `run`
  and `job` (the Assistant's terminal). Each call is one socket request
  with the run's token.
- `companion-core/inspect.rs` (pure): the read-only allowlist, the
  network check, what the Assistant may never run.
  `companion-core/redact.rs`: secrets out of command output.
- `ewe-companiond/jobs.rs`: commands it runs (its own process group, the
  last 64 KB kept, Stop), a watched terminal, the argv pipeline for reads.
- Store migration `005_advisor.sql`: `assistant_items.command` (a suggestion
  that is a command), and the setup ideas' tables.
- Store migration `004_assistant.sql`: `assistant_kv`, `assistant_routines`,
  `assistant_runs`, `assistant_items`, `assistant_rules`, `assistant_audit`.

## Protocol (additions; PROTOCOL.md is the contract)

### The setup check (0.5)

After ewe is installed or updated, Shaun looks at this computer
("What you can do", PROTOCOL.md `state.advice`). When the Assistant is on,
it then starts a run of kind `setup` (read-only, 5 minutes): `facts` holds a
Setup part (the machine's non-secret facts and Shaun's ideas by id), it may
look closer with read-only commands, and `suggest` with `advice: <id>` says
one of Shaun's ideas better (its title and words only: the action stays
Shaun's, and the idea is marked `reworded`), or with `command` / `page` adds
its own (a command is checked like any proposal, refused when it holds a
secret, and only ever runs from your Run click). A setup check has no
connector at all (rule 14): it cannot read or send mail or messages. It
does not start while the Assistant is paused or your plan's week is at
90 %.

### `state.assistant`

```json
{
  "on": true, "paused": false,
  "ready": true, "reason": "",
  "brief_at": "08:00", "checkin_hours": 3, "day_end": "20:00", "model": "opus",
  "next": {"kind": "checkin", "at_ms": 1765540800000, "label": "Check-in at 14:00"},
  "running": [{"id": "r1", "kind": "task", "title": "Find flights to Tbilisi", "started_ms": 0, "step": "Reading Gmail"}],
  "brief": {"id": "r2", "at_ms": 0, "summary": "…", "items": [{"title": "…", "detail": "…", "urgent": false}]},
  "checkin": {"id": "r3", "at_ms": 0, "summary": "…", "items": []},
  "suggestions": [{"id": "i1", "title": "Reply to Ana about Friday", "detail": "…", "prompt": "Draft a reply to …", "command": null}],
  "recent": [{"id": "r4", "kind": "task", "title": "…", "status": "done", "ended_ms": 0, "summary": "…"}],
  "routines": [{"id": "o1", "title": "List what I committed to", "when": "Fridays at 15:00", "enabled": true, "next_ms": 0}],
  "connectors": [{"name": "Gmail", "on": true}, {"name": "Miro", "on": false}],
  "rules": [{"tool": "mcp__claude_ai_Gmail__create_draft", "label": "Gmail: save a draft"}]
}
```

`reason` says why it is not ready ("Claude Code is not installed").
A suggestion with `command` (0.5) is a shell command: its Do it shows the
command with Run in the chat (it runs only on that click, with the
Assistant on or off).
`brief` is today's latest brief (null before one ran today); `checkin` is
today's latest check-in that found something. Everything here is shown on
the island only.

### island → daemon: `assistant`

`{"type": "assistant", "act": …}` with:

| act | fields | does |
|---|---|---|
| `on` / `off` | | the toggle; off stops every run and refuses waiting cards |
| `pause` / `resume` | | scheduled runs stop / start (tasks still run when asked) |
| `brief` / `checkin` | | run one now |
| `task` | `text` | start a background task with the user's words |
| `stop` | `id` | stop a run |
| `item` | `id`, `do`: `run` · `dismiss` | a suggestion's **Do it** (a task with its prompt) or dismiss |
| `routine` | `id`, `do`: `delete` · `pause` · `resume` · `run` | |
| `connector` | `name`, `on` | switch a connector for the Assistant |
| `rule` | `tool`, `do`: `forget` | take back an Always allow |
| `discover` | | look again for connectors (`claude mcp list`) |
| `forget` | | clear the briefs, results and the gate's log |

### card kind `assistant`

```json
{"id": "c1", "kind": "assistant", "source": "assistant", "title": "Send an email",
 "body": "Task: Reply to Ana about Friday",
 "payload": {"app": "Gmail", "action": "Send an email", "danger": false, "private": false,
             "fields": [{"label": "To", "value": "ana@example.com"}, {"label": "Subject", "value": "Friday"},
                        {"label": "Text", "value": "Hi Ana, …"}],
             "run": {"id": "r1", "kind": "task", "title": "Reply to Ana about Friday"}},
 "actions": [{"id": "allow", "label": "Allow once", "style": "primary"},
             {"id": "deny", "label": "Deny", "style": "secondary"},
             {"id": "always", "label": "Always allow", "style": "ghost", "hint": "Gmail: save a draft"}]}
```

`always` is offered only when `private` is true. A command card (0.5)
has `payload.command: true`, `app: "Terminal"`, the fields Command, Folder,
Why (the assistant's words), Risk and Network, and the actions `allow`
("Allow once"; left out when it needs a terminal), `terminal` ("Open in
terminal") and `deny`; never `always`. A card stays until a
click, the run's stop, or 30 minutes (then Deny); the lock screen does not
refuse it (it is hidden under the lock), and a missing island does not
either (the next island gets it in `state.pending`). The answer is the
usual `card.answer {id, action}`.

### CLI

`ewe-companion assistant [status|on|off|pause|resume|brief|checkin|task <words>|stop <id>|routines|log|discover|forget]`
— JSON, exit 0. `ewe-companion mcp --token-file <path>` is the MCP server
Claude Code starts (stdio JSON-RPC, like `hook`, the other exception to
JSON-out); it reads the run's token from that 0600 file, so the token is on
no command line (`--token <t>` still works by hand).

Daemon verbs: `assistant` (`{act, …}` as above, plus `log`, `status`),
`assistant.gate` / `assistant.facts` / `assistant.suggest` and, since 0.5,
`assistant.run {command, why, folder?}` / `assistant.job {id}` (each needs a
live run's `token`). `suggest` takes `request`, or `command`, or `page`, and
in a setup run `advice`.

### Chat words (matched before the command catalog, never by a model)

- "assistant on/off", "turn on the assistant", "pause/resume the assistant"
- "brief me", "my brief", "morning brief" (today's, or run one), "new brief"
- "check in now"
- "every friday at 3 pm, list what I committed to this week",
  "every day at 9 summarise my unread mail", "every weekday at 8:30 …",
  "every 2 hours …" → a routine (Undo deletes it)
- "my routines"
- "assistant, find …", "ask the assistant to …", "in the background, …" → a task
- "what did the assistant do" → the gate's log as rows
- "brief at 7:30", "check in every 2 hours", "assistant model sonnet"
