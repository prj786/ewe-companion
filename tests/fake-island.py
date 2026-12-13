#!/usr/bin/env python3
"""A scripted island for the relay tests (stdlib only).

Connects to the companion socket as `island`, prints one line per message
it receives (`<type> <id-or-key> <extra>`), and for every card:

  --ack            sends card.shown (without it the daemon must give up
                   after 800 ms)
  --answer A       then answers with action A (allow, deny, always:0,
                   terminal, later …)
  --answers JSON   the question answers to send with --answer answer
  --delay S        seconds between the ack and the answer (default 0.1)
  --env JSON       an env message to send after the welcome
  --do             answer the daemon's `do` requests as the shell would:
                   `browser` and `safe_unlock` run the binary the daemon
                   names (the tests point those at tests/fakes/), the rest
                   are answered ok without doing anything. Each prints
                   `do <action> <args>`; chat replies print
                   `chat.reply <kind> <text>`
  --caps LIST      what the island says it draws, comma-separated
                   (`partial`: a streaming answer)
  --warm           send chat.warm (the chat field got focus)
  --say TEXT       type TEXT into the chat (chat.send), and wait for its
                   answer before the next --say (repeatable)

A watched `term` (plugin 0.9: args.watch = {log, exit, pid, in}, args.dir) runs the same
wrapper Service.qml gives kitty (`script -qfec` into the log, the exit code
at the end), without kitty, in its own session, and answers
`data: {watched: true}`. $FAKE_TERM_TYPE is what "the user types" into it:
one second after it starts (at the prompt), or at once with
$FAKE_TERM_TYPE_AHEAD=1 (typed before the prompt, so the terminal echoes it).

Socket: $EWE_COMPANION_SOCK, else $XDG_RUNTIME_DIR/ewe-companion.sock.
"""
import argparse
import json
import os
import socket
import subprocess
import sys
import threading
import time

ap = argparse.ArgumentParser()
ap.add_argument("--ack", action="store_true")
ap.add_argument("--answer")
ap.add_argument("--answers")
ap.add_argument("--delay", type=float, default=0.1)
ap.add_argument("--env")
ap.add_argument("--do", action="store_true")
ap.add_argument("--caps", default="")
ap.add_argument("--warm", action="store_true")
ap.add_argument("--say", action="append", default=[])
a = ap.parse_args()
answered = threading.Event()

path = os.environ.get("EWE_COMPANION_SOCK") or os.path.join(os.environ["XDG_RUNTIME_DIR"], "ewe-companion.sock")
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
for _ in range(50):
    try:
        s.connect(path)
        break
    except OSError:
        time.sleep(0.05)
else:
    print("connect-failed", flush=True)
    sys.exit(1)

lock = threading.Lock()


def send(obj):
    obj = {"v": 1, **obj}
    with lock:
        s.sendall((json.dumps(obj) + "\n").encode())


hello = {"type": "hello", "client": "island", "pid": os.getpid()}
if a.caps:
    hello["caps"] = [c for c in a.caps.split(",") if c]
send(hello)
if a.env:
    send({"type": "env", **json.loads(a.env)})
if a.warm:
    send({"type": "chat.warm"})


def say_all():
    for text in a.say:
        answered.clear()
        send({"type": "chat.send", "text": text})
        answered.wait(30)
    print("said-all", flush=True)


if a.say:
    threading.Thread(target=say_all, daemon=True).start()


def answer(cid):
    time.sleep(a.delay)
    msg = {"type": "card.answer", "id": cid, "action": a.answer}
    if a.answers:
        msg["answers"] = json.loads(a.answers)
    send(msg)


def perform(m):
    act, args = m.get("action"), m.get("args") or {}
    print("do", act, json.dumps(args), flush=True)
    res = {"type": "do.result", "id": m["id"], "ok": True}
    if act == "browser":
        # what Service.qml does: run ewe-browser's command line, hand back
        # its last line
        try:
            p = subprocess.run([args["bin"], *args["args"]], capture_output=True, text=True, timeout=15)
            lines = [l for l in p.stdout.splitlines() if l.strip()]
            res["data"] = {"reply": json.loads(lines[-1])}
        except Exception as e:  # noqa: BLE001
            res.update(ok=False, error=f"ewe Browser did not answer ({e})")
    elif act == "safe_unlock":
        threading.Thread(target=subprocess.run, args=([args["bin"], "unlock", "--ask"],),
                         kwargs={"capture_output": True}, daemon=True).start()
    elif act == "browse":
        res["data"] = {"via": "ewe-browser"}
    elif act == "launch":
        res["data"] = {"name": args.get("app", "")}
    elif act == "term":
        term(args, res)
    elif act == "app":
        # what Service.qml checks: only ewe's own apps, as argv
        if os.path.basename(args.get("bin", "")) not in ("ewe-player", "ewe-files-app", "ewe-viewer"):
            res.update(ok=False, error="Not one of ewe's apps.")
    send(res)


# Service.qml's `term` wrapper, word for word ($1 command, $2 output log,
# $3 exit file, $4 pid file, $5 input log: what was typed, so its echo is
# taken out)
TERM_WRAPPER = (
    'printf "\\033[2m$ %s\\033[0m\\n" "$1"; echo $$ > "$4"; '
    'export SUDO_PROMPT="[sudo] password for %p: "; '
    'if command -v script >/dev/null 2>&1; then SHELL=/bin/bash script -qfec "$1" -O "$2" -I "$5"; else bash -c "$1"; fi; '
    's=$?; printf "%s\\n" "$s" > "$3.part" && mv -f "$3.part" "$3"; '
    'printf "\\n\\033[2m[exit %s: Shaun saw how it ended; close this window when you are done]\\033[0m\\n" "$s"'
)


def term(args, res):
    w = args.get("watch")
    if not w:
        return
    p = subprocess.Popen(["bash", "-c", TERM_WRAPPER, "ewe-companion", args.get("command", ""),
                          w["log"], w["exit"], w["pid"], w["in"]],
                         stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                         start_new_session=True, cwd=args.get("dir") or None)
    typed = os.environ.get("FAKE_TERM_TYPE")

    def type_into():
        if typed:
            if os.environ.get("FAKE_TERM_TYPE_AHEAD") != "1":
                time.sleep(1.0)
            try:
                p.stdin.write((typed + "\n").encode())
                p.stdin.flush()
            except OSError:
                pass

    threading.Thread(target=type_into, daemon=True).start()
    res["data"] = {"watched": True}


buf = b""
while True:
    chunk = s.recv(65536)
    if not chunk:
        print("closed", flush=True)
        break
    buf += chunk
    while b"\n" in buf:
        line, buf = buf.split(b"\n", 1)
        m = json.loads(line)
        t = m.get("type")
        if t == "card":
            print("card", m["id"], m.get("kind"), m.get("title"), flush=True)
            if a.ack:
                send({"type": "card.shown", "id": m["id"]})
                if a.answer:
                    threading.Thread(target=answer, args=(m["id"],), daemon=True).start()
        elif t == "card.close":
            print("card.close", m["id"], m.get("reason"), flush=True)
        elif t == "peek":
            print("peek", m.get("key"), m.get("line"), flush=True)
        elif t == "do" and a.do:
            threading.Thread(target=perform, args=(m,), daemon=True).start()
        elif t == "chat.reply":
            print("chat.reply", m.get("kind"), json.dumps(m.get("text")) if m.get("kind") == "partial"
                  else m.get("text"), flush=True)
            if m.get("kind") not in ("thinking", "partial"):
                answered.set()
        elif t == "state":
            print("state", m.get("presence"), len(m.get("pending", [])), len(m.get("sessions", [])), flush=True)
        else:
            print(t, flush=True)
