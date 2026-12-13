# The companion socket protocol, v1

This is the contract between `ewe-companiond` and its clients: the island
(plugin `ewe.companion`), the CLI, and the agent hook relay. Message types are
public API between our own repos. Fields may be added; nothing is renamed or
removed (the rule-4 spirit). The types live in `crates/core/src/proto.rs`.

## Transport

- **Socket.** `$XDG_RUNTIME_DIR/ewe-companion.sock`, mode `0600`. Tests may set
  `EWE_COMPANION_SOCK` instead.
  - The directory must be a real directory owned by the user and writable by
    nobody else, or no client connects and the daemon refuses to bind.
  - A Unix socket path is limited to 108 bytes (`SUN_LEN`), so keep test
    sockets short.
- **Peers.** Both ends check `SO_PEERCRED`: the same uid, or the connection
  is dropped.
- **Framing.** UTF-8 JSON, one object per line, `\n`-terminated, at most
  1 MiB per line. A longer line drops the connection.
- **Envelope.** `{"v":1,"type":"…", …}`.
  - A missing `v` reads as 1.
  - A newer major is refused with `{"type":"error","error":"newer-protocol"}`.
  - An unknown `type` is ignored, so a newer client still talks to an older
    daemon.

The first line of a connection says what it is: `hello`, `agent` or `cli`.

## The island (`hello`)

```json
{"v":1,"type":"hello","client":"island","pid":0,"caps":["partial"]}
```

The daemon replies `welcome`, then a full `state`, and keeps the connection.

`caps` (0.3, optional) says what the island draws beyond v1: `partial`, a
`chat.reply` whose text grows while the answer streams in. The daemon
streams only while **every** connected island says `partial` (an older one
would show each piece as a message of its own). The daemon's own `caps`
come in `welcome`: `cards`, `peeks`, `sessions`, `jump`, and since 0.3
`stream` (it sends `partial`) and `warm` (it understands `chat.warm`).

### Daemon → island

| type | fields | notes |
|---|---|---|
| `welcome` | `daemon` (version), `caps` | once, first |
| `state` | `presence`, `pending: [Card]`, `sessions: [Session]`, `quiet: {locked, dnd}` | after every change; the island redraws from it |
| `peek` | `key`, `line`, `level` (`info` · `success` · `warning` · `danger`), `actions: [Action]`, `ttl_ms` (0 = the island's own `peek_seconds`) | one line; the same `key` replaces the line |
| `card` | a `Card` | followed at once by a `state` that includes it |
| `card.close` | `id`, `reason` | `answered` · `answered-elsewhere` · `no-ack` · `timeout` · `locked` · `island-gone` · `agent-gone` · `daemon-stopping` |
| `chat.reply` | `id`, `kind` (`thinking` · `partial` · `answer` · `done` · `error` · `info`), `text`, `undo?` (a token), `command?`, `action?` (`{label, command, args}`), `confirm?` (`{token, command, about, risk, reason, terminal}`), `output?`, `rows?`, `job?` (0.5: the watched command it is about) | `thinking` first, then (0.3, only to islands whose `hello` said `partial`) any number of `partial` replies whose `text` is the answer so far, never an ACTION line, at most one every 80 ms, then the answer under the same `id`. A `partial` is not a message: the island draws it in place and shows no peek for it (a reply that comes later by itself, such as the copy that waited for Safe's unlock, has its own `id` and no `thinking`). `action` is a button under the answer ("Open Settings", "Unlock Safe", a tainted turn's "Do it"); a click sends it back as `command.run`. `confirm` is a proposed shell command: the island shows it exactly, with Run and In terminal (only In terminal when `terminal`), and `reason` in warning ink when `risk` is `danger`; a click sends `confirm.run`. `output` is the last lines a command printed. `rows` is what a command found (see *Rows*) |
| `do` | `id`, `action`, `args` | what only the shell does: `dnd {on}` · `open {what, page}` · `launch {app, path?, dir?}` · `term {command, watch?, dir?}` (kitty runs it in the user's shell and stays open; 0.5: with `watch: {log, exit, pid, in}`, four paths in the daemon's jobs folder, the island runs it through `script -qfec … -O log -I in` (the output, and what the user types: the daemon takes every typed line out of what it shows, then deletes `in`), with `SUDO_PROMPT` fixed, writes its pid to `pid` and the exit code to `exit` at the end, and answers `data: {watched: true}`; `dir`, an absolute folder the daemon resolved, is where kitty starts (else home); an older island ignores `watch` and answers no data, and the daemon then does not watch) · `screenshot {mode}` · `browse {url}` (ewe-browser when installed, else the default browser) · `browser {bin, args}` (ewe browser's command line: the island runs `bin` + `args` as argv, `bin`'s name must be `ewe-browser`, and answers `data: {reply}`, the last line it printed, parsed; the daemon waits 20 s, since it may start the browser) · `safe_unlock {bin}` (runs `bin unlock --ask`, Safe's own prompt, detached; `bin`'s name must be `ewe-safe`) · `app {bin, args}` (plugin 0.7: one of ewe's own apps with arguments, detached: `bin`'s name must be `ewe-player`, `ewe-files-app` or `ewe-viewer`, `args` is argv: songs or a link for ewe Player, `--select=<path>` or `--open-with=<path>` for ewe Files; an older island answers "The island cannot do app.", and the daemon falls back to `launch` with one argument). The island answers `do.result` within 3 s (`browser`: 20 s). `launch` finds `app` (a desktop id, a name, a program) in the shell's desktop-entry index and answers `data: {name}`, or `ok:false` with `error:"not-found"` |

`presence` is one of `idle`, `working`, `waiting` or `error`. The `state`
snapshot also carries:

- `chat`: `{provider, label, ready, needs_key, hint, model}`;
- `glance`: `{disks: [{path, used_pct, free_gb}], updates: {repo, aur, total}}`;
- `usage`: `{five_hour: {pct, resets_at}, seven_day: {…}}`, or null;
- `game_mode`: true while game mode is on;
- `assistant`: Shaun's Assistant (0.4, `docs/ASSISTANT.md` § Protocol has
  every field): `on`, `paused`, `ready`, `reason`, `brief_at`,
  `checkin_hours`, `day_end`, `model`, `next`, `running`, `brief`,
  `checkin`, `suggestions`, `recent` (`status`: `done` · `failed` ·
  `stopped`), `routines`, `connectors` (`{name, on}`, the display name),
  `rules`. An older daemon sends none: the island then shows no Assistant.
- `advice` (0.5): "What you can do", the setup ideas (see *Setup ideas*
  below), or absent from an older daemon;
- `jobs` (0.5): the commands Shaun watches (see *Jobs* below), `[]` when
  none.

### Setup ideas (`state.advice`, 0.5)

```json
{"items": [{"id": "game-level-quiet", "title": "A quieter game mode",
            "why": "Game mode is set to Ultra, which puts this laptop on the Performance power profile: its fans run loud while you play.",
            "action": {"kind": "conf", "label": "Set it to Auto", "key": "desktop.game.level", "value": "auto"},
            "source": "rule"}],
 "checking": false, "checked_ms": 1797186530651, "version": "0.57.0-beta", "hidden": 0}
```

- When: a couple of minutes after the daemon first runs with an ewe it has
  not looked at (the deployed `$EWE_HOME/VERSION`, else
  `~/.local/share/ewe/VERSION`, against `advised_version` in companion.db),
  so after an install and after each update; then a look at the version
  every ten minutes; and on demand. An install's or an update's look ends in
  a notification with a count only ("Shaun has 4 ideas for this computer").
- `action.kind`: `conf` (`key`, `value`: `ewe-conf set`, only the keys in
  `companion_core::advisor::ADVICE_KEYS`; the reply carries Undo to the old
  value, or `ewe-conf unset`), `settings` (`page`: ewe Settings through the
  island's `open`), `command` (`command`, `terminal`, `undo?`: a proposal,
  `chat.reply` `confirm`, run only on Run), `call` (`command`, `args`: one
  of `ADVICE_CALLS`: `open`, `launch_app`, `disk_usage`, `system_info`).
- `source`: `rule` (Shaun's) or `assistant` (the Assistant's setup check
  added it). The Assistant may change a rule's `title` and `why`, never its
  `action`; such an idea carries `reworded: true` (the island stars it).
- `hidden`: how many the user said not to suggest again.
- The rules (`companion_core::advisor::ideas`, every fact optional):
  `game-level-quiet`, `game-fps-cap`, `game-fullscreen`, `game-auto`,
  `power-limits`, `mangohud`, `ntsync`, `charge-limit`,
  `display-refresh:<connector>`, `disk-full`, `updates`, `firmware`,
  `safe-setup`, `sync-setup`.

### Jobs (`state.jobs`, 0.5)

```json
[{"id": "j1a2…", "command": "sudo pacman -Syu", "about": "Update the system", "mode": "terminal",
  "owner": "you", "handed": false, "status": "running", "code": null, "started_ms": 0, "ended_ms": null,
  "lines": "(a password prompt)\n:: Synchronizing package databases..."}]
```

- A proposal's Run that has not ended within 8 s carries on as a job (the
  reply to `confirm.run` is `kind: info` with `job`); one that ends sooner
  answers in place, as before, and is no job. A Run job stops after 30
  minutes.
- In terminal (`confirm.run` `mode: terminal`) is watched when the island
  says so (`do term` below): `mode: terminal`, Shaun reads the log the
  terminal writes and sees the exit code; `status: lost` when the window
  closed first.
- `owner`: `you`, or `assistant` (a command its run was allowed: see
  `docs/ASSISTANT.md` rule 13). `handed`: the Assistant's run ended and the
  command runs on as yours (its end is told like yours; only Off, Pause or
  Stop end it).
- `status`: `running` · `done` · `failed` · `stopped` · `timed-out` ·
  `lost`. `lines`: the last 8, cleaned by the daemon (no colours, `script`'s
  header gone, a password prompt said as "(a password prompt)" and the line
  before it left out, anything that looks like a secret dotted out:
  `companion_core::redact`). A finished job stays listed for half an hour or
  until dismissed.
- When a job of the user's ends: a notification with no output and no
  command ("A command finished"), then a `chat.reply` (`done` or `error`,
  `output`, `job`, Undo when the proposal had one); a failure, with a
  model configured, is followed by the model's explanation (the output as
  `<untrusted source="command output">`), whose ACTION `run_shell` is a
  proposal and any other ACTION a button.
- Output is kept in `<socket dir>/ewe-companion/jobs/` (tmpfs, 0700): the
  cleaned text, for three hours; a terminal's raw log is deleted when it
  ends. Never in companion.db, never in a log.

Each session has `steps`, its last four actions.

`open` (`companion_core::commands`) takes `what` (`settings` · `komble` ·
`quicksettings` · `overview` · `sync` · `terminal` · `files`: ewe Files,
else Nemo) and an optional `page`: a Settings page id (`displays`,
`wallpaper`, `input`, `language` …; ewe Settings opens it since 0.24),
a Komble page (`updates` · `plugins` · `settings` · `search=<words>` ·
`options=<plugin id>`), or a Quick settings tab (`home` · `wifi` · `bt` ·
`audio` · `cal` · `notifs`, plus plugin tabs).

### Rows

What a command found, under its line: Safe's logins, files and folders,
ewe browser's history and tabs.

```json
"rows": [{"title": "ewe-safe", "detail": "~/Projects/ewe", "icon": "folder",
          "actions": [{"label": "Open", "command": "open_folder", "args": {"path": "/home/you/Projects/ewe/ewe-safe"}},
                      {"label": "Copy path", "copy": "/home/you/Projects/ewe/ewe-safe"}]}]
```

- `icon`: `folder` · `file` · `web` · `key`; since wave 2 also `download`
  (ewe browser's downloads) · `workspace` (its workspaces) · `timer` ·
  `bluetooth`; since 0.3 (plugin 0.6) `battery` · `cpu` · `memory` · `disk`
  · `network` · `trash` · `remember`; since plugin 0.7 `music` (a song) ·
  `note` (one of the user's notes) · `book` (an ArchWiki page) · `news` (a
  release's notes). An island that does not know an icon draws a chevron.
- A click on the row does its first action; the others are small buttons.
- An action with `command` is sent back as `command.run` (a catalog
  command, validated like any other). An action with `copy` never leaves
  the island: it puts that text on the clipboard (`wl-copy`).
- A Safe row's action is `safe_copy {id, field, title, username}`: an item
  id and the words to show, never a value.

### The catalog's newer commands

`find_files {query, kind?}` · `open_file {path}` · `browser_history
{query}` · `browser_tabs {}` · `browser_tab {words | id}` · `safe_copy
{query | id, field: password|username|otp}` · `safe_login {query}` ·
`safe_lock {}` · `safe_unlock {then?}` (`then`: the Safe command that
waited for the unlock) · `safe_status {}`. `web_search`, `play_music` and
`open_url` use ewe browser's command line (`search`, `play`, `open`) when it
has one. What these find is shown on the island; the conversation, and so a
model, keeps a line without names ("done", a count).

Wave 2 (added, nothing renamed; a quick action may use any of them):

| command | args | tier | what |
|---|---|---|---|
| `web_search` | `query`, `site?` | 1 | with `site` (a name or a domain, one short argument): ewe browser's `search --site`; `unknown-site` or a browser without it → a plain search of "`query` on `site`" |
| `open_url` | `url`, `workspace?` | 1 | `open … --workspace` (JSON `workspace`); an unknown name says so |
| `browser_bookmark` | — | 1 | `bookmark_add` of the page in front (`page`); Undo is the browser's `bookmark remove <url>` |
| `browser_bookmarks` | `query?` | 0 | rows with Open |
| `browser_nav` | `action`: `back` · `forward` · `reload` · `reopen` | 1 | `back` / `forward` (0.4), `tab_reload` of the tab in front, `tab_reopen` |
| `browser_tab_do` | `action`: `mute` · `unmute` · `pin` · `unpin` · `close`, `words?` \| `id?` | 1 (close: the browser's 2, a proposal) | the tab these words fit, else the one in front; several → rows |
| `browser_workspace` | `action`: `list` · `switch` · `next` · `prev` · `new`, `name?` | 0 / 1 | `workspaces`, `workspace activate|next|prev|create` (0.4); the words for switching need "browser" |
| `browser_downloads` | — | 0 | rows: Open and Show in folder (finished), Show in folder (others) |
| `browser_download` | `id`, `action`: `open` · `show`, `path?` | 1 | `download open|show <id>` (0.4) while the browser runs, else the file ewe browser's own list names for the id (`path` is never opened) |
| `browser_page` | `page`: `home` · `history` · `settings` · `files` · `music` | 1 | `home`, or `open app://<page>/` |
| `wifi` | `on` | 1 | `nmcli radio wifi on|off` |
| `bluetooth` | `on` | 1 | `ewe-bt power on|off` |
| `bluetooth_device` | `name` \| `mac`, `connect` | 1 | `ewe-bt status` finds the paired device, then `connect|disconnect <MAC>`; several → rows |
| `airplane_mode` | `on`, `wifi?`, `bluetooth?` | 1 | Wi-Fi and Bluetooth off; off puts back what was on (the Undo carries it in `wifi`/`bluetooth`) |
| `keep_awake` | `on` | 1 | `qs ipc call ewe.insomnia on|off` (read first with `status`) |
| `calc` | `expr` | 0 | arithmetic and percentages, offline (`companion_core::calc`) |
| `timer` | `seconds` \| `at` ("17:30"), `text?`, `reminder?` | 1 | kept in `companion.db` (`timers`, 50 at most); `notify-send` as Shaun when due (several due at once: one notification); Undo cancels |
| `timers` | — | 0 | rows with Cancel |
| `timer_cancel` | `id?` | 1 | that one; no id: the only one, or rows |
| `theme_mode` | `mode`: `dark` · `light` | 2 | a proposal: `ewe-theme scheme apply ewe-dark|ewe-light` (or "already on") |
| `power` | `action`: `suspend` · `restart` · `shutdown` · `logout` | 3 | a proposal: `~/.config/hypr/scripts/power.sh suspend|reboot|poweroff|logout` |
| `empty_trash` | — | 3 | a proposal: `gio trash --empty` (or "already empty") |

The desktop's first commands and 0.3's (added, nothing renamed; each is a
catalog `Call`, run by `commands::run`, T1 with Undo where there is a way
back, T0 for reads):

| command | args | tier | what |
|---|---|---|---|
| `volume_set` | `percent` 0–150 | 1 | the default sink's volume; Undo puts the old level back |
| `volume_change` | `delta` −100…100 | 1 | up or down by that many points |
| `brightness_set` | `percent` 1–100 | 1 | the screen's brightness |
| `brightness_change` | `delta` −100…100 | 1 | brighter or dimmer by that many points |
| `media` | `action`: `play_pause` · `next` · `previous` | 1 | the player that is playing (playerctl) |
| `lock` | — | 1 | lock the screen |
| `clock` | `place?` (a city, a country or a zone) | 0 | the time and date here or there, offline (`/usr/share/zoneinfo`, `date` with TZ in the child only) |
| `date_math` | `op`: `until` · `since` · `weekday`, `date`; or `op`: `offset`, `days` | 0 | days until or since a date, its weekday, a date some days away (offline) |
| `convert` | `value`, `from`, `to` | 0 | units, offline (length, mass, temperature, volume, speed, data, time; no currencies) |
| `system_info` | `what`: `battery` · `memory` · `cpu` · `uptime` · `network` · `disk` · `overview`, `apps?` | 0, look | this computer now; program rows with Quit (a `force_quit` proposal; never for the desktop's own processes) |
| `disk_usage` | — | 0, look | what takes the disk's space: the package cache, ~/.cache, the trash, Downloads, the journal, crash dumps |
| `memories` | `query?` | 0 | what the user asked Shaun to remember, rows with Forget |
| `forget` | `words` \| `id` \| `all` | 1 | forget one (Undo puts it back); `all` only offers a button |

`remember {text}` (1, secrets refused, Undo forgets it), `workspace`,
`window` and `force_quit` are described with the windows and memory of
0.3 in `docs/PLAN.md` §20; their argument shapes are in `CATALOG`.

Knowledge 2.0 and new powers (0.3, the 2026-11-21 wave; added, nothing
renamed). A *look* is a read a model may ask for and get the result of
(`persona::LOOKS`, wrapped as untrusted):

| command | args | tier | what |
|---|---|---|---|
| `whats_new` | `version?` (`0.45`) | 0, look | the release notes (`knowledge/news.md`) of the ewe installed (`/usr/share/ewe/VERSION`) or the one asked; earlier releases as rows (icon `news`, Read) |
| `learn` | `text` | 1 | a new note in `~/Documents/Shaun` (`$EWE_COMPANION_NOTES`), named from its first words; secrets refused; Undo deletes it while it holds what was written |
| `notes` | `query?` | 0 | the notes (or the ones the words fit), rows with Open and Show in folder |
| `wiki` | `query` | 0, look | `wiki-search` (arch-wiki-lite): the best page by title, the section that fits (700 characters shown, 1800 to a model), Open the page (the local HTML with arch-wiki-docs, else wiki.archlinux.org), other pages as rows (Read). Not installed → Find arch-wiki-lite in Komble |
| `man_page` | `name`, `query?` | 0, look | `man` (MANPAGER=cat), else `name --help` when the program names `--help` and is not on `lookup::NO_HELP`: NAME, usage and the part that fits; the whole manual as a proposal (`man rsync`, a terminal) |
| `play_local` | `query` \| `path` | 1 | the music library (ewe Player's index in `$XDG_CACHE_HOME/ewe-player/music-index.json`, else `$EWE_MUSIC_DIR` or ~/Music by name): every word in title, artist, album, genre or path; up to 200 songs in ewe Player (`do app`); rows (icon `music`, Play, Show in folder). Names stay on the island |
| `play_link` | `url?` | 1 | ewe Player plays the link (ewe 0.46 plays web pages through yt-dlp: YouTube, Twitch, the BBC …); no `url`: the copied one (`wl-paste` on the island's display). A Vimeo or Netflix link is never handed over: the reply says it is locked (DRM or a sign-in), with Open it in the browser |
| `now_playing` | — | 0, look | playerctl's players (WebKit's own `org.webkit.*` skipped): what plays and where, with Pause/Play; a model hears only the app |
| `why_no_play` | `path?` \| `url?` | 0, look | ffprobe's streams in words, `gst-inspect-1.0 --exists` for each codec's decoders: the fix (Get gst-libav in Komble) or Open with another app; a web page link: `yt-dlp -J`, then Play in ewe Player, or "locked" when every video format is DRM (`has_drm`) or the site is Vimeo. Nothing named: the copied path or link, else ewe Player's MPRIS url. A model hears the codecs, never the file's name |
| `keyboard_layout` | `layout` (a language, a code, `next`, `previous`), `index?` (the Undo) | 1 | `hyprctl -j devices` (the main keyboard's layouts), `switchxkblayout all N`; a layout not there → where to add it; a language typed with an input method → Add … typing |
| `typing_add` | `language` | 1 / 2 | with `ewe-ime` and nothing missing for the language (its `ewe-ime catalog` entry: `installed`, `core`, `packages` empty): a proposal `ewe-ime add <id>` (Undo `ewe-ime remove <id>`); else opens ewe Settings → Keyboard and mouse (Typing in other languages → Add a language… installs it); no `ewe-ime` (before ewe 0.46): Open Updates |
| `show_file` | `path` | 1 | ewe Files with the file selected (`--select=`), else its folder in the file manager |
| `open_with` | `path` | 1 | ewe Files' Open with list (`--open-with=`), else mpv |
| `dock_display` | `on`: `primary` · `all` · `none` | 2 | a proposal: `ewe-plugin set ewe.dock display <on>` (or "already"); after Run, Undo puts the old value back. No Dock → Open Plugins |
| `bar_fold` | `on` | 2 | a proposal: `ewe-conf set desktop.bar.collapse true|false` (or "already"); after Run, Undo |

`theme_mode` gains the same Undo after its Run click (the scheme that was
on). A proposal's Undo is `chat.reply` `undo` on the reply to
`confirm.run`, like a command's.

`theme_mode`, `power`, `empty_trash`, `force_quit`, `dock_display` and
`bar_fold` never run from a call (`commands::PROPOSALS`): their reply carries `confirm`, like `run_shell`,
and only the Run click runs them. Names stay local here too: a tab's,
bookmark's, download's, workspace's or device's name is on the island only.

`launch_app` takes `app` (a name: "nemo", "zed", "the browser", "terminal")
and an optional `path` (words or a path: "documents", "~/Projects/ewe",
"ewe-companion"); `open_folder` takes `path`. The daemon finds the folder
(`daemon::places`) and the default app behind "the browser" (`xdg-mime`);
the island finds the app. Words that name neither come back as a *miss*,
and the chat treats them as a question.

### Island → daemon

| type | fields | notes |
|---|---|---|
| `card.shown` | `id` | **the ack**. Without it within 800 ms, the daemon answers the agent "no opinion" |
| `card.answer` | `id`, `action`, `answers?` | a click; see *Actions* |
| `env` | `locked`, `dnd`, `fullscreen`, `casting`, `idle`, `hypr`, `wayland` | sent on connect and on every change. `hypr` is the shell's `HYPRLAND_INSTANCE_SIGNATURE`, for jump-to-terminal; `wayland` its `WAYLAND_DISPLAY`, for what Safe copies (a user unit may have none) |
| `session.jump` | `id` | bring that session's terminal forward |
| `settings` | `provider`, `model`, `base_url` | who answers questions (the plugin's options). **Never a key** |
| `chat.send` | `text` | a question or a command in plain words |
| `chat.warm` | — | (0.3) the user started typing a question: the daemon gets whoever answers ready (starts Claude Code, which takes seconds, and reads "this computer now"). Nothing else happens and nothing comes back; cheap to repeat (one `claude` waits at most, dropped after 3 idle minutes). An older daemon ignores it |
| `key.set` | `provider`, `key` | an API key typed into the island; the daemon puts it in the keyring (`secret-tool`, on stdin) |
| `undo` | `token` | run the Undo a reply offered |
| `command.run` | `command`, `args` | a quick-action button: one catalog command (`companion_core::commands`), validated like any other |
| `glance.refresh` | — | the home panel opened: read disk and updates again |
| `confirm.run` | `token`, `mode` (`run` · `terminal`) | the Run / In terminal click on a proposed command; a token works once, for 15 minutes. Since 0.5 a Run that goes on past 8 s becomes a job, and In terminal is watched (see *Jobs*) |
| `do.result` | `id`, `ok`, `error?`, `data?` | the answer to a `do` |
| `advice` | `act`, `id?` | (0.5) the setup ideas: `check` (look now) · `do {id}` (its action; the answer is a `chat.reply`, with Undo or a proposal) · `later {id}` (Not now: until the next check) · `never {id}` (Don't suggest again, kept per id) · `reset` (bring the hidden ones back). A row's button `advice.do` / `advice.later` / `advice.never` (`args: {id}`) in a chat answer is the same act from a click: not a catalog command, so a model's ACTION never sends it |
| `job` | `act`, `id` | (0.5) a watched command: `stop` (a Run's process group; a terminal's wrapper) · `dismiss` (a finished one off the list) |
| `assistant` | `act`, `id?`, `text?`, `name?`, `tool?`, `do?`, `on?` | (0.4) Shaun's Assistant: `on` · `off` · `pause` · `resume` · `brief` · `checkin` · `task {text}` · `stop {id}` · `item {id, do: run·dismiss}` · `routine {id, do: delete·pause·resume·run}` · `connector {name, on}` · `rule {tool, do: forget}` · `discover` · `forget`. The answer is the next `state`, and a `peek` with the line (or why not). `docs/ASSISTANT.md` § Protocol |

A row's button whose `command` starts with `assistant.` (the Assistant's
routines list: `assistant.routine {id, do}`) is that act, from a click on
the island; it is not a catalog command, so a model's ACTION can never
send it.

### Card

```json
{"id":"c19a…","kind":"permission","source":"agent:claude","title":"Claude wants to run",
 "body":"npm install","project":"ewe-browser","session":"<session id>",
 "actions":[{"id":"allow","label":"Allow","style":"primary"},
            {"id":"deny","label":"Deny","style":"secondary"},
            {"id":"always:0","label":"Always for npm install","style":"ghost",
             "hint":"Saved for ewe-browser/, just for you"},
            {"id":"terminal","label":"Answer in terminal","style":"ghost"}],
 "deadline_ms":1791950871234,"created_ms":1791950763234,
 "payload":{"tool":"Bash","detail":{"kind":"command","text":"npm install","description":"…"}}}
```

`kind` is one of `permission`, `question`, `note`, `confirm` or `digest`.
`payload.detail.kind` says how the card previews its tool call:

| kind | what it carries |
|---|---|
| `command` | `text` (the command) and `description` |
| `diff` | `file` and `edits: [{old, new}]` |
| `text` | `text` |
| `json` | `text`, pretty-printed |

A question card's `payload` is
`{"questions":[{question, header, multiSelect, options:[{label, description}]}]}`.


**Kind `assistant`** (0.4): a card a run of Shaun's Assistant waits on
before it sends, shares, changes or deletes something. `title` is the
action ("Send an email"), `body` the run ("Task: …"), `payload` `{app,
action, danger, private, fields: [{label, value}], run: {id, kind,
title}}`. Actions: `allow` ("Allow once"), `deny`, and `always` only when
`private` (a draft, a label: nobody else sees it). No ack is needed and
nothing answers it but a click, the run's end (`run-ended`), the Assistant
going off (`assistant-off`) or 30 minutes (`timeout`, counted as Deny):
locking the screen or the island going does not.

### Actions

The `action` field of a `card.answer` takes one of these values:

| action | the agent gets |
|---|---|
| `allow` | allow |
| `always:<n>` | allow, plus Claude's own `permission_suggestions[n]` echoed back. An index Claude did not offer is "no opinion" |
| `deny` | deny, with *Denied from the ewe companion* |
| `answer` + `answers` | for a question: allow, with `{question: label}` (an array of labels for multi-select). Every question must be answered, and every label must be one of its options; otherwise "no opinion" |
| `terminal` | "no opinion", and the daemon brings the terminal forward |
| anything else (`later`, Esc) | "no opinion" |

## A hook relay (`agent`)

The relay opens one connection per hook call:

```json
{"v":1,"type":"agent","agent":"claude","event":"PermissionRequest","wait":true,
 "term":{"kitty_window_id":"1","kitty_listen_on":"unix:/run/user/1000/kitty-4242.sock",
         "kitty_pid":"4242","tmux":null,"tmux_pane":null,"term_program":null,
         "wezterm_pane":null,"ppid_chain":[51234,51200,4242]},
 "payload":{ …the hook's stdin JSON, trimmed… }}
```

- **Trimming.** The relay drops `tool_response` and `transcript_path`, and
  cuts every string to 2 KiB. Diff fields keep up to 256 KiB each, 512 KiB in
  total.
- **`wait:false`.** The daemon folds the event into its session and closes.
- **`wait:true`.** Only `PermissionRequest`, and `PreToolUse` for
  `AskUserQuestion`. The daemon replies exactly one line:

  ```json
  {"decision":"allow"|"deny"|"none","always":0,"answers":{…},"message":"…"}
  ```

  `always`, `answers` and `message` appear only when they apply.

The relay then renders the reply into Claude Code's own JSON
(`crates/core/src/claude.rs`). `none` prints nothing.

### Timing

| step | budget | then |
|---|---|---|
| the relay connects | 300 ms | nothing printed, exit 0 |
| the island acks the card | 800 ms | `none`, and `card.close` with `no-ack` |
| a human answers | 108 s (the relay waits 110 s; the hook times out at 120 s) | `none`, and `card.close` with `timeout` |
| the relay hangs up (answered in the terminal) | — | `card.close` with `answered-elsewhere` |
| the screen locks, or the last island leaves | — | `none` at once |

## The CLI (`cli`)

```json
{"v":1,"type":"cli","verb":"say","args":{"text":"Updates done","level":"success"}}
```

The daemon replies one JSON object and closes. The CLI prints the reply and
exits 0. It prints `{"ok":false,"running":false,"error":"not-running"}` when
there is no daemon.

| verb | args | reply |
|---|---|---|
| `status` | — | `ok`, `version`, `island`, `islands`, `pending`, `sessions`, `presence`, `events`, `debug` |
| `say` | `text`, `level`, `key`, `source`, `ttl_s` | `ok`, `shown` (whether an island got it) |
| `history` | `limit` | `ok`, `events` |
| `sessions` | — | `ok`, `sessions` |
| `jump` | `session` | `ok`, `window`, `tab` |
| `ask` | `text` | a chat reply (`kind`, `text`, `undo`, `command`, `action`, `rows`) and `ok` |
| `find` | `query`, `kind` (`any` · `folder`), `limit` | `ok`, `results: [{path, kind, modified}]` (best first, then newest; `modified` in seconds), `partial` (the 1.5 s budget ran out) |
| `settings` | `provider`, `model`, `base_url` | `ok`, `chat` |
| `key.set` / `key.clear` | `provider` (+ `key`) | `ok` |
| `usage` | `agent`, `rate_limits` | `ok`. Only the status-line relay sends it |
| `debug.card` | `kind` | `ok`, `id`. Only for a daemon started with `EWE_COMPANION_DEBUG=1` |
| `debug.answer` | `id`, `action`, `answers` | `ok`. Same condition: a stand-in for a click, so tests can run without a pointer |
| `debug.confirm` | `token`, `mode` | a chat reply with `output`. Same condition: a stand-in for the Run click |
| `debug.run` | `command`, `args` | a chat reply. Same condition: a stand-in for a button's `command.run` (a row's Copy, Unlock Safe) |
| `debug.undo` | `token` | a chat reply. Same condition: a stand-in for the Undo click (`ewe-companion debug undo <token>`) |
| `debug.pending` | — | `ok`, `pending: [Card]`. Same condition: the cards waiting, for `debug.answer` |
| `assistant` | `act` and its fields (as the island's `assistant`), plus `act`: `status` · `state` · `routines` · `log` | `ok`, `text` (the line), `assistant` (the state's object); `log`: `log: [{title, detail}]`, the gate's decisions (never content). `ewe-companion assistant …` |
| `assistant.gate` | `token`, `tool_name`, `input`, `tool_use_id` | `ok`, `decision`: `{behavior: "allow", updatedInput}` (the input unchanged) or `{behavior: "deny", message}`. Only from a run's `ewe-companion mcp` (its `approve` tool is Claude Code's `--permission-prompt-tool`); a token no live run holds is denied. May wait 30 minutes for a click |
| `assistant.facts` | `token` | `ok`, `text`: this computer's own news (nothing secret) |
| `assistant.suggest` | `token`, `title`, `detail`, `request?`, `command?` (0.5), `page?` (0.5), `advice?` (0.5, setup runs) | `ok`, `text`, or `error` (it looks like a secret; a refused command; five a run at most) |
| `assistant.run` | `token`, `command`, `why`, `folder?` | (0.5) `ok`, `text` (the exit code and the last 8 KB of output, cleaned, or "Not run: …", or "Still running as job …"), or `error` (refused, denied, a folder that is not there, a secret in it, over budget). A read runs at once in the sandbox; anything else waits on the user's card or becomes a suggestion (docs/ASSISTANT.md rule 13). May wait 30 minutes for a click and two more for the command |
| `assistant.job` | `token`, `id` | (0.5) `ok`, `text`: a job of this run, its state and last output (waits up to a minute while it runs) |
| `advice` | `act` (`state` · `check` · `do` · `later` · `never` · `reset`), `id?` | (0.5) a chat reply's fields (`kind`, `text`, `undo`, `confirm` …), `ok`, and `advice` (the state's object). `ewe-companion advice …` |
| `jobs` | — | (0.5) `ok`, `jobs` (as `state.jobs`) |
| `job` | `act` (`stop` · `dismiss`), `id` | (0.5) `ok`, `text`, `jobs`. `ewe-companion job stop <id>` |

`ewe-companion mcp --token-file <path>` is not a verb: it is the MCP
server (stdio JSON-RPC: `initialize`, `tools/list`, `tools/call`, `ping`) a
run of the Assistant starts, with the tools `approve`, `facts` and
`suggest`, and since 0.5 `run` and `job`, each one of the verbs above. With
no daemon, `approve` answers deny and `run` runs nothing. The run's token
comes from that file (0600, in `$XDG_RUNTIME_DIR/ewe-companion/runs/`,
written by the daemon and removed at the run's end), so it is on no command
line; Claude Code's `--mcp-config` is a file there too. `--token <t>` (the
token itself) still works, for a test by hand.
