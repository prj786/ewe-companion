# Shaun's Assistant — Claude Duet's powers, on your own computer

Status: released in ewe-companion 0.4.0-beta with the island 0.8.0 in ewe 0.56.0-beta (2026-12-12). Owner's ask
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
| works with the laptop closed | ✗: it runs when the computer is on, and catches up |
| payments (Link, Shop Pay) | ✗: never |
| phone | notifications (no content in them) reach the phone through ewe Mobile |
| plus | your desktop's facts (updates, disks, battery, today's reminders) in the brief; all of it local |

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
3. **Least privilege.** No shell, no file tools, no local files at all:
   `--tools WebSearch,WebFetch` are the only built-ins (WebFetch always
   asks). The run's working directory is an empty private folder. Your own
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
  (the permission prompt tool), `facts`, `suggest`. Each call is one socket
  request with the run's token.
- Store migration `004_assistant.sql`: `assistant_kv`, `assistant_routines`,
  `assistant_runs`, `assistant_items`, `assistant_rules`, `assistant_audit`.

## Protocol (additions; PROTOCOL.md is the contract)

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
  "suggestions": [{"id": "i1", "title": "Reply to Ana about Friday", "detail": "…", "prompt": "Draft a reply to …"}],
  "recent": [{"id": "r4", "kind": "task", "title": "…", "status": "done", "ended_ms": 0, "summary": "…"}],
  "routines": [{"id": "o1", "title": "List what I committed to", "when": "Fridays at 15:00", "enabled": true, "next_ms": 0}],
  "connectors": [{"name": "Gmail", "on": true}, {"name": "Miro", "on": false}],
  "rules": [{"tool": "mcp__claude_ai_Gmail__create_draft", "label": "Gmail: save a draft"}]
}
```

`reason` says why it is not ready ("Claude Code is not installed").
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

`always` is offered only when `private` is true. A card stays until a
click, the run's stop, or 30 minutes (then Deny); the lock screen does not
refuse it (it is hidden under the lock), and a missing island does not
either (the next island gets it in `state.pending`). The answer is the
usual `card.answer {id, action}`.

### CLI

`ewe-companion assistant [status|on|off|pause|resume|brief|checkin|task <words>|stop <id>|routines|log|discover|forget]`
— JSON, exit 0. `ewe-companion mcp --token <t>` is the MCP server Claude
Code starts (stdio JSON-RPC, like `hook`, the other exception to JSON-out).

Daemon verbs: `assistant` (`{act, …}` as above, plus `log`, `status`),
`assistant.gate` / `assistant.facts` / `assistant.suggest` (each needs a
live run's `token`).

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
