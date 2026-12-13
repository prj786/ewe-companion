#!/usr/bin/env bash
# tests/advisor.sh: "What you can do" (the setup ideas) and watched commands
# end to end, against fakes only: ewe-game, ewe-power, ewe-conf, hyprctl,
# fwupdmgr, notify-send and ewe-safe from tests/fakes/, presence shims for
# Steam, MangoHud and ewe Sync, a fake /sys, /proc and /usr/lib/modules
# ($EWE_COMPANION_ROOT), a fake deployed ewe ($EWE_HOME/VERSION), and a
# scripted island (tests/fake-island.py --do) that runs a watched terminal
# the way Service.qml does, without kitty. What it proves:
#   - the first look comes by itself after start, with a count-only
#     notification; the ideas fit this (fake) machine; a restart with the
#     same ewe says nothing again, a new ewe looks again;
#   - Do it: a setting through ewe-conf with Undo to the old value; a
#     command is a proposal with Run (sudo: a terminal), never a run;
#     Not now comes back at the next check, Don't suggest again does not
#     (until "suggest everything again"); a row's click from the island; the
#     catalog (a model's way in) never reaches any of it;
#   - a Run that ends quickly answers in place; a long one is a job with
#     its lines, a notification with no content when it ends, and Stop; a
#     failure is explained by the model with its output as untrusted data,
#     secrets dotted out;
#   - In terminal is watched through `script`: Shaun sees the end and the
#     last lines; a password typed at the prompt, or typed ahead of it,
#     never reaches the job's lines, its file, the daemon's log or a model;
#     a terminal closed early is said so;
#   - no command, output or idea text in the daemon's log, the store or a
#     notification.
#   cargo build && tests/advisor.sh
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${BIN:-$ROOT/target/debug}"
W="$(mktemp -d)"; chmod 700 "$W"
mkdir -p "$W/bin" "$W/fakes" "$W/home" "$W/ewe" "$W/state/ewe" && cp "$ROOT"/tests/fakes/* "$W/bin/"
# installed, as far as the rules can tell (presence only: they never run)
for t in steam mangohud ewe-sync; do printf '#!/bin/sh\nexit 0\n' >"$W/bin/$t"; chmod +x "$W/bin/$t"; done
export EWE_COMPANION_SOCK="$W/c.sock" XDG_STATE_HOME="$W/state" EWE_FAKE_DIR="$W/fakes" EWE_HOME="$W/ewe" \
       EWE_COMPANION_ROOT="$W/root" EWE_COMPANION_SAFE="$W/bin/ewe-safe" EWE_COMPANION_BROWSER="$W/bin/ewe-browser" \
       FAKE_FWUPD_UPDATES=1 MOCK_LOG="$W/mock.jsonl"
DPATH="$W/bin:$PATH"
for t in ewe-game ewe-power ewe-conf hyprctl fwupdmgr notify-send steam mangohud ewe-sync; do
  if [ "$(PATH="$DPATH" command -v "$t")" != "$W/bin/$t" ]; then
    echo "FAIL  the fake $t is not first on the daemon's PATH: refusing to run"; exit 1
  fi
done
# the machine: a laptop battery charging to 100 %, a kernel with ntsync not
# loaded, an external display at 60 Hz that can do 100, two updates waiting
R="$W/root"
mkdir -p "$R/proc/sys/kernel" "$R/usr/lib/modules/6.18.0-test/kernel/drivers/misc" \
         "$R/sys/class/power_supply/BAT0" "$R/sys/class/power_supply/hidpp_battery_0" "$R/dev"
echo 6.18.0-test >"$R/proc/sys/kernel/osrelease"
: >"$R/usr/lib/modules/6.18.0-test/kernel/drivers/misc/ntsync.ko.zst"
echo Battery >"$R/sys/class/power_supply/BAT0/type"; echo System >"$R/sys/class/power_supply/BAT0/scope"
echo 100 >"$R/sys/class/power_supply/BAT0/charge_control_end_threshold"
echo Battery >"$R/sys/class/power_supply/hidpp_battery_0/type"; echo Device >"$R/sys/class/power_supply/hidpp_battery_0/scope"
echo '{"repo": 2, "aur": 0}' >"$W/state/ewe/updates.json"
cat >"$W/fakes/hypr.json" <<'JSON'
{"monitors": [
  {"id": 0, "name": "eDP-1", "description": "Samsung Display Corp. 0x419D", "width": 2880, "height": 1800,
   "refreshRate": 120.0, "focused": true, "activeWorkspace": {"id": 1, "name": "1"},
   "availableModes": ["2880x1800@120.00Hz", "2880x1800@60.00Hz"]},
  {"id": 1, "name": "DP-1", "description": "Samsung Electric Company LS27D60xU HNBXC00938", "width": 2560,
   "height": 1440, "refreshRate": 59.95, "focused": false, "activeWorkspace": {"id": 11, "name": "11"},
   "availableModes": ["2560x1440@59.95Hz", "2560x1440@99.95Hz", "1920x1080@60.00Hz"]}],
 "workspaces": [], "clients": [], "active": ""}
JSON
echo '{"desktop.game.level": "ultra"}' >"$W/fakes/conf.json"
echo 0.57.0-beta >"$W/ewe/VERSION"
PORT=$((20000 + RANDOM % 20000))
pass=0 fail=0
ok() { echo "ok    $*"; pass=$((pass + 1)); }
no() { echo "FAIL  $*"; fail=$((fail + 1)); }
check() { if eval "$1"; then ok "$2"; else no "$2  [$3]"; fi; }
cli() { "$BIN/ewe-companion" "$@"; }
js() { python3 -c 'import json,sys; r=json.load(sys.stdin); print(eval(sys.argv[1], {"r": r, "json": json}))' "$1"; }
advice() { cli advice state | js "$1"; }
ids() { advice '[a["id"] for a in r["advice"]["items"]]'; }
has() { [ "$(advice "\"$1\" in [a[\"id\"] for a in r[\"advice\"][\"items\"]]")" = True ]; }
jobs() { cli jobs | js "$1"; }
notes() { grep -c "ideas for this computer" "$W/fakes/notify.log" 2>/dev/null || echo 0; }
n_items() { advice 'len(r["advice"]["items"])'; }
job_status() { cli jobs | python3 -c 'import json,sys; r=json.load(sys.stdin); print(next((j["status"] for j in r["jobs"] if j["id"] == sys.argv[1]), ""))' "$1"; }
job_lines() { cli jobs | python3 -c 'import json,sys; r=json.load(sys.stdin); print(next((j["lines"] for j in r["jobs"] if j["id"] == sys.argv[1]), ""))' "$1"; }
DP="" IP=""
cleanup() { kill $DP $IP "$MP" 2>/dev/null; wait 2>/dev/null; rm -rf "$W"; }
trap cleanup EXIT
python3 "$ROOT/tests/mock-llm.py" "$PORT" & MP=$!
daemon() {
  env -u HYPRLAND_INSTANCE_SIGNATURE -u WAYLAND_DISPLAY HOME="$W/home" PATH="$DPATH" \
    EWE_COMPANION_DEBUG=1 EWE_COMPANION_ADVISE_DELAY_MS=300 "$BIN/ewe-companiond" >>"$W/daemon.log" 2>&1 & DP=$!
  for _ in $(seq 100); do [ -S "$EWE_COMPANION_SOCK" ] && break; sleep 0.02; done
  sleep 0.2
}
stop_daemon() { kill "$DP" 2>/dev/null; wait "$DP" 2>/dev/null; DP=""; }
island() {  # a scripted island that answers `do` (and runs a watched terminal)
  [ -n "$IP" ] && { kill $IP 2>/dev/null; wait $IP 2>/dev/null; }
  python3 "$ROOT/tests/fake-island.py" --do >>"$W/island.log" 2>&1 & IP=$!
  sleep 0.4
}
wait_for() {  # a shell condition, tenths of a second
  for _ in $(seq "$2"); do eval "$1" && return 0; sleep 0.1; done; return 1
}

daemon
# ── the first look: by itself, a count only ─────────────────────────────
wait_for '[ "$(n_items)" -gt 0 ]' 150
check '[ "$(n_items)" -gt 0 ]' "the first look comes by itself a moment after start" "$(cli advice state | head -c 300)"
for id in game-level-quiet game-fps-cap game-fullscreen power-limits ntsync charge-limit display-refresh:DP-1 updates firmware sync-setup; do
  check 'has "$id"' "an idea fits this machine: $id" "$(ids)"
done
for id in mangohud game-auto safe-setup; do
  check '! has "$id"' "no idea where there is nothing to say: $id" "$(ids)"
done
check '[ "$(advice "r[\"advice\"][\"version\"]")" = 0.57.0-beta ]' "it remembers the ewe it looked at" "$(cli advice state | head -c 300)"
N=$(advice 'len(r["advice"]["items"])')
check 'grep -q "Shaun has $N ideas for this computer" "$W/fakes/notify.log"' "a notification says how many, nothing more" "$(cat "$W/fakes/notify.log" 2>/dev/null)"
for s in LS27D60xU ntsync Ultra "Game mode" "100 %" fwupd; do
  check '! grep -qF "$s" "$W/fakes/notify.log"' "…no idea's words in a notification: $s" ""
done
check '[ "$(advice "[a for a in r[\"advice\"][\"items\"] if a[\"id\"] == \"power-limits\"][0][\"why\"]")" = "Your laptop runs at up to 37 W in every power mode. Quiet power limits hold Balanced at 17 W, like Windows." ]' \
      "the power idea reads ewe-power's mode and says it plainly" "$(advice '[a for a in r["advice"]["items"] if a["id"] == "power-limits"]')"
check '[ "$(advice "[a for a in r[\"advice\"][\"items\"] if a[\"id\"] == \"display-refresh:DP-1\"][0][\"why\"]")" = "LS27D60xU (DP-1) runs at 60 Hz, and it can do 100 Hz at 2560×1440." ]' \
      "…the refresh idea is about this display" "$(advice '[a for a in r["advice"]["items"] if a["id"].startswith("display")]')"

# ── Do it: a setting through ewe-conf, with Undo to the old value ───────
out=$(cli advice do game-level-quiet)
U=$(echo "$out" | js 'r.get("undo") or ""')
check '[ "$(echo "$out" | js "r[\"kind\"]")" = done ] && [ -n "$U" ] && grep -qF "[\"set\", \"desktop.game.level\", \"auto\"]" "$W/fakes/conf.log"' \
      "Do it sets desktop.game.level through ewe-conf, with Undo" "$out"
check '! has game-level-quiet' "…and the idea is done" "$(ids)"
cli debug undo "$U" >/dev/null
check 'tail -1 "$W/fakes/conf.log" | grep -qF "[\"set\", \"desktop.game.level\", \"ultra\"]"' "Undo puts the old value back" "$(tail -2 "$W/fakes/conf.log")"
out=$(cli advice do game-fullscreen)
U=$(echo "$out" | js 'r.get("undo") or ""')
cli debug undo "$U" >/dev/null
check 'grep -qF "[\"set\", \"desktop.game.fullscreen\", \"true\"]" "$W/fakes/conf.log" && tail -1 "$W/fakes/conf.log" | grep -qF "[\"unset\", \"desktop.game.fullscreen\"]"' \
      "…a key that was not set is unset again" "$(tail -3 "$W/fakes/conf.log")"

# ── a command is a proposal, never a run ────────────────────────────────
out=$(cli advice do power-limits)
T=$(echo "$out" | js '(r.get("confirm") or {}).get("token","")')
check '[ "$(echo "$out" | js "r[\"confirm\"][\"command\"]")" = "ewe-power set auto" ] && [ "$(python3 -c "import json;print(json.load(open(\"$W/fakes/power.json\")).get(\"on\") if __import__(\"os\").path.exists(\"$W/fakes/power.json\") else False)")" = False ]' \
      "Do it on a command offers it with Run, and runs nothing yet" "$out"
out=$(cli debug confirm "$T" run)
U=$(echo "$out" | js 'r.get("undo") or ""')
check '[ "$(python3 -c "import json;print(json.load(open(\"$W/fakes/power.json\"))[\"on\"])")" = True ] && [ -n "$U" ]' "…the Run click runs it, with Undo" "$out"
cli debug undo "$U" >/dev/null
check '[ "$(python3 -c "import json;print(json.load(open(\"$W/fakes/power.json\"))[\"on\"])")" = False ]' "…Undo turns the limits off again" ""
out=$(cli advice do ntsync)
check '[ "$(echo "$out" | js "r[\"confirm\"][\"terminal\"]")" = True ] && [ "$(echo "$out" | js "r[\"confirm\"][\"risk\"]")" = danger ]' \
      "a sudo command is offered for a terminal, in warning ink" "$out"

# ── Not now, Don't suggest again, and a check on demand ─────────────────
cli advice later charge-limit >/dev/null
check '! has charge-limit' "Not now takes it off the list" "$(ids)"
cli advice never sync-setup >/dev/null
check '! has sync-setup' "Don't suggest again takes it off the list" "$(ids)"
cli advice check >/dev/null
check 'has charge-limit && ! has sync-setup' "a check brings Not now back, never Don't suggest again" "$(ids)"
out=$(cli ask "suggest everything again")
cli advice check >/dev/null
check 'has sync-setup' "\"suggest everything again\" brings it back" "$out $(ids)"
out=$(cli ask "what can I do?")
check '[ "$(echo "$out" | js "len(r[\"rows\"]) > 3 and r[\"rows\"][0][\"actions\"][0][\"command\"] == \"advice.do\"")" = True ]' \
      "\"what can I do\" lists the ideas, each with Do it" "$(echo "$out" | head -c 400)"
# a row's click on the island (command.run advice.never), never a model's
python3 - <<'PY'
import json, os, socket, time
s = socket.socket(socket.AF_UNIX); s.connect(os.environ["EWE_COMPANION_SOCK"])
s.sendall(b'{"v":1,"type":"hello","client":"island","pid":0}\n')
s.sendall(b'{"v":1,"type":"command.run","command":"advice.never","args":{"id":"firmware"}}\n')
time.sleep(0.8)
PY
check '! has firmware' "an island row's Don't suggest again works" "$(ids)"
out=$(cli debug run advice.do '{"id":"updates"}')
check '[ "$(echo "$out" | js "r[\"kind\"]")" = error ] && has updates' "the catalog (a model's way in) never reaches an idea" "$out"

# ── the version: the same says nothing again; a new one looks again ─────
before=$(notes)
stop_daemon; daemon; sleep 1.5
check '[ "$(notes)" = "$before" ]' "a restart with the same ewe says nothing again" "$(notes) vs $before"
echo 0.57.1-beta >"$W/ewe/VERSION"
stop_daemon; daemon
wait_for '[ "$(notes)" -gt "$before" ]' 150
check '[ "$(notes)" -gt "$before" ]' "an ewe update looks again, and says so" "$(cat "$W/fakes/notify.log")"
check '[ "$(advice "r[\"advice\"][\"version\"]")" = 0.57.1-beta ]' "…and remembers the new version" ""

# ── a Run: quick answers in place; a long one is a job ──────────────────
island
out=$(cli ask '$ echo hello-job')
out=$(cli debug confirm "$(echo "$out" | js 'r["confirm"]["token"]')" run)
check '[ "$(echo "$out" | js "r[\"output\"]")" = hello-job ] && [ "$(jobs "len(r[\"jobs\"])")" = 0 ]' "a quick Run answers in place, and is no job" "$out $(cli jobs)"
out=$(cli ask '$ echo begun-job; sleep 11; echo finished-job')
out=$(cli debug confirm "$(echo "$out" | js 'r["confirm"]["token"]')" run)
J=$(echo "$out" | js 'r.get("job") or ""')
check '[ -n "$J" ] && [ "$(echo "$out" | js "r[\"kind\"]")" = info ]' "a long Run carries on as a job" "$out"
sleep 1.2
check '[ "$(job_status "$J")" = running ] && [ "$(job_lines "$J")" = begun-job ]' "…its last lines are in the state while it runs" "$(cli jobs)"
wait_for '[ "$(job_status "$J")" = done ]' 120
check '[ "$(job_status "$J")" = done ]' "…it ends, and the state says so" "$(cli jobs)"
check 'grep -q "A command finished" "$W/fakes/notify.log" && ! grep -qE "begun-job|finished-job|sleep" "$W/fakes/notify.log"' \
      "…a notification says it finished, with no output and no command" "$(tail -2 "$W/fakes/notify.log")"
check 'grep -q "chat.reply done Done" "$W/island.log"' "…and Shaun says how it went in the chat" "$(tail -5 "$W/island.log")"
out=$(cli ask '$ sleep 60')
out=$(cli debug confirm "$(echo "$out" | js 'r["confirm"]["token"]')" run)
J=$(echo "$out" | js 'r.get("job") or ""')
cli job stop "$J" >/dev/null
wait_for '[ "$(job_status "$J")" = stopped ]' 30
check '[ "$(job_status "$J")" = stopped ]' "Stop stops a job" "$(cli jobs)"

# ── a failure, explained by the model: its output as data, secrets out ──
python3 - <<PY
import json, socket, os
s = socket.socket(socket.AF_UNIX); s.connect(os.environ["EWE_COMPANION_SOCK"])
s.sendall((json.dumps({"type": "cli", "verb": "settings", "args": {"provider": "custom", "model": "", "base_url": "http://127.0.0.1:$PORT/v1"}}) + "\n").encode())
s.recv(65536)
PY
out=$(cli ask '$ echo "error: target not found: nothing-zz"; echo "token: ghp_x8K2aZ9qL4mN7pR1sT3uV5wY"; exit 3')
out=$(cli debug confirm "$(echo "$out" | js 'r["confirm"]["token"]')" run)
check '[ "$(echo "$out" | js "r[\"kind\"]")" = error ] && echo "$out" | grep -q "exit 3"' "a failed Run says so, with its code" "$out"
wait_for 'grep -q "command output" "$W/mock.jsonl"' 50
check 'grep -q "<untrusted source=" "$W/mock.jsonl" && grep -q "command output" "$W/mock.jsonl" && grep -q "nothing-zz" "$W/mock.jsonl"' "…the model is asked what went wrong, the output as untrusted data" "$(tail -c 600 "$W/mock.jsonl")"
check '! grep -q "ghp_x8K2aZ9qL4mN7pR1sT3uV5wY" "$W/mock.jsonl"' "…and a token in the output never reaches it" ""
wait_for 'grep -q "chat.reply answer echo:" "$W/island.log"' 50
check 'grep -q "chat.reply answer echo:" "$W/island.log"' "…and its words come to the chat" "$(tail -3 "$W/island.log")"

# ── In terminal, watched: a password at the prompt never shows ──────────
JD="$W/ewe-companion/jobs"
export FAKE_TERM_TYPE=hunter2
island
out=$(cli ask '$ read -s -p "[sudo] password for you: " p; echo; echo got-${#p}-chars; echo all-done')
out=$(cli debug confirm "$(echo "$out" | js 'r["confirm"]["token"]')" terminal)
J=$(echo "$out" | js 'r.get("job") or ""')
check '[ -n "$J" ] && echo "$out" | grep -q "tell you how it ends"' "In terminal is watched" "$out"
wait_for '[ "$(job_status "$J")" = done ]' 100
check '[ "$(job_status "$J")" = done ]' "…Shaun sees how it ended" "$(cli jobs)"
L=$(job_lines "$J")
check 'echo "$L" | grep -q "got-7-chars" && echo "$L" | grep -q "(a password prompt)"' "…its last lines, the prompt said in words" "$L"
check '! echo "$L" | grep -q hunter2 && ! grep -rqs hunter2 "$JD" && [ ! -e "$JD/$J.log" ]' "…the password is in no line and no file; the raw log is gone" "$(ls -la "$JD" 2>&1)"
check 'grep -q "A command finished" "$W/fakes/notify.log"' "…and a notification says it finished" ""
# typed ahead of the prompt: the terminal echoes it, Shaun leaves it out
export FAKE_TERM_TYPE_AHEAD=1
island
out=$(cli ask '$ sleep 1; read -s -p "[sudo] password for you: " p; echo; echo got-${#p}-chars')
out=$(cli debug confirm "$(echo "$out" | js 'r["confirm"]["token"]')" terminal)
J=$(echo "$out" | js 'r.get("job") or ""')
wait_for '[ -n "$(job_status "$J")" ] && [ "$(job_status "$J")" != running ]' 100
check '[ "$(job_status "$J")" = done ]' "a password typed ahead: the job still ends" "$(cli jobs)"
L=$(job_lines "$J")
check '! echo "$L" | grep -q hunter2 && ! grep -rqs hunter2 "$JD"' "…and the echoed password is left out of its lines and its file" "$L"
# typed ahead during a build's output, long before a prompt in German: the
# input log takes every typed line out, whatever the prompt says
island
out=$(cli ask '$ echo building; sleep 1.5; echo more-output; sleep 1; read -s -p "[sudo] Passwort für you: " p; echo; echo got-${#p}-chars')
out=$(cli debug confirm "$(echo "$out" | js 'r["confirm"]["token"]')" terminal)
J=$(echo "$out" | js 'r.get("job") or ""')
wait_for '[ -n "$(job_status "$J")" ] && [ "$(job_status "$J")" != running ]' 120
L=$(job_lines "$J")
check '[ "$(job_status "$J")" = done ] && echo "$L" | grep -q more-output && echo "$L" | grep -q got-7-chars' "typed ahead mid-output before a German prompt: the job ends" "$L"
check '! echo "$L" | grep -q hunter2 && ! grep -rqs hunter2 "$JD"' "…and the password is in no line and no file" "$L"
check '[ ! -e "$JD/$J.in" ] && [ ! -e "$JD/$J.log" ]' "…the typed keys' log and the raw log are gone when it ends" "$(ls -la "$JD" 2>&1)"
unset FAKE_TERM_TYPE FAKE_TERM_TYPE_AHEAD
# the window closed before the end
island
out=$(cli ask '$ echo waiting-here; sleep 60')
out=$(cli debug confirm "$(echo "$out" | js 'r["confirm"]["token"]')" terminal)
J=$(echo "$out" | js 'r.get("job") or ""')
wait_for "[ -s \"$JD/$J.pid\" ]" 50
kill -TERM -- "-$(cat "$JD/$J.pid")" 2>/dev/null
wait_for '[ "$(job_status "$J")" = lost ]' 60
check '[ "$(job_status "$J")" = lost ]' "a terminal closed early is said so" "$(cli jobs)"

# ── nothing of it in the log, the store or a notification ───────────────
python3 - "$W/state/ewe/companion/companion.db" >"$W/db.txt" <<'PY'
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
for (t,) in db.execute("select name from sqlite_master where type='table'"):
    for row in db.execute(f"select * from {t}"):
        print(t, row)
PY
for s in hello-job begun-job finished-job hunter2 got-7-chars ghp_x8K2 waiting-here "sleep 60"; do
  check '! grep -qF "$s" "$W/daemon.log" && ! grep -qF "$s" "$W/db.txt" && ! grep -qF "$s" "$W/fakes/notify.log"' \
        "no \"$s\" in the daemon's log, the store or a notification" "$(grep -F "$s" "$W/daemon.log" "$W/db.txt" | head -2)"
done

echo
echo "$pass passed, $fail failed"
[ "$fail" -eq 0 ]
