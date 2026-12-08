# Agents

Hayato includes a native **Agents** hub (`hayato menu agents`, bound to
**Alt+Shift+A**) with three tabs switched by **`Ctrl+1` … `Ctrl+3`**,
**`Ctrl+PgDn` / `Ctrl+PgUp`**, gamepad **`F23`**, or clicking a tab pill:

1. **Coding** (`hayato menu agents --tab coding`, alias `agents`) — launch coding agent CLIs in
   `~/Work`, pick a default, manage provider accounts, and install CLIs into
   `~/.local` without root.
2. **Console** (`hayato menu agents --tab console`, shortcut **Alt+`**) — toggle
   or close the drop-down `hayato-quake` scratchpad terminal running the default
   agent.
3. **Local model** (`hayato menu agents --tab local`, alias `hayato-model`) —
   launch, verify, or fetch the offline Qwen3.5-0.8B model pinned to big cores
   with no network and no account.

**A session in one click.** The root menu's AI group (`Alt+Space`) opens with
**Agent session**: it starts the agent the list marks `●` - OpenCode on a fresh
card, because the image ships it - in `~/Work`, without opening the list first.
The list below it is where another agent is picked, installed or given a second
account, and `Set the default agent…` is the row the menu's first row follows.
From a shell the same thing is `hayato-agents --default`; when the recorded default
is not installed any more it starts OpenCode instead of failing, and with no
agent CLI installed at all it raises a card ("the Agents menu installs one with
npm") rather than opening a terminal that closes at once.

**One question, without a session.** The AI group's **Ask** row (also the
**Ask** launcher entry, and `hayato ask` in a terminal) sends one question to
the same default agent - when it is Claude Code or OpenCode; any other default
is answered by OpenCode, and the window says so - and shows the answer in the
window it was asked in, with **c** to copy it. Only the question is sent: the
agent runs in an empty private directory, Claude Code with no tools and no saved
session, and nothing of it stays running afterwards. `02-menus.md` § *The root
menu, the palette and Ask* has the details.

**The console, one key away.** **Alt+grave** drops a floating editorial sheet
8 px below Waybar (12 px side margins, 2 px theme accent border, **Peek 60%**
default or **Tall 88%** via `Ctrl+X` / `F11` / `/tall`, multi-monitor aware)
running Hayato's native **Local Agent Console** (`hayato agent-console --quake`,
defaulting to **Qwen3.5-0.8B** with **Qwen3-1.7B** downloadable from `Ctrl+M`).
Quake defaults to Hayato's local harness even when external CLIs like `opencode`
are installed; you can explicitly opt in to an external CLI or shell via
**Agents → Console** or `hayato quake backend <local|shell|agent:name>`
(persisted in `~/.config/hayato/quake.conf`). The local console is a dual-pane
Ratatui command deck with an empty-state launchpad (`Ctrl+1`–`Ctrl+4` or click
starter prompts), inline `/` slash-command suggestions (`Tab` autocomplete,
`/model`, `/tools`, `/clear`, `/cwd`, `/copy`, `/tall`, `/peek`, `/quit`), live
SSE streaming over a managed local `llama-server` (pinned to big cores with
`oom_score_adj=1000` so the kernel OOM killer never touches Swayfx; set
`HAYATO_LLM_GPU=1` when `llama-vulkan` / `libvulkan_panfrost` is installed to
offload to Mali-G57), in-process `hayato-mcp` desktop tools (intent-routed to
keep the base prompt compact), bounded workspace ops (`read_file`,
`list_dir`, `grep_files`, plus `Confirm`-gated `shell_exec` and `write_file`
where **Deny** is selected by default), read-only public internet tools
(`web_search` via DuckDuckGo/Wikipedia and `web_fetch` for `http://`/`https://`
plain-text extraction, blocking loopback/LAN/private IPs and cancelable with `Esc`),
and intent-routed zero-idle-cost desktop/productivity tools (`calc_eval`,
`now_time`, `audio_control`, `media_control`, `display_control`, `notes_tool`,
`reminders_tool`, `clipboard_write`, `open_url`, `net_status`),
built-in voice dictation (`Ctrl+D`
records via PipeWire + Whisper directly into the composer), live `tok/s` &
context gauge, model picker & downloader (`Ctrl+M`), tools drawer (`Ctrl+T`),
sheet height toggle (`Ctrl+X` / `F11`), rail toggle (`Ctrl+B`), copy (`Ctrl+Y`),
clear (`Ctrl+L`), reload (`Ctrl+R`), and quit (`Ctrl+Q` or `/quit` to stop
`llama-server` and reclaim RAM; `Esc` hides back to scratchpad while preserving
background warmup or model downloads). Pressing `Alt+grave` again hides it in
Sway's scratchpad (or pulls it to the focused monitor when invoked on another
output), so the session and scrollback survive between toggles. It is
`hayato-quake`, also reachable from **Agents → Console** and **Agents → Local
model**. The scratchpad bag keeps its own keys, **Alt+minus** (show or hide the
next window) and **Alt+Shift+minus** (send the focused window there), so a
drop-down console and a scratchpad bag can be open at once.

| Row | Does |
|---|---|
| `<Agent>` | runs it in foot, in `~/Work` when that directory exists (agents remember trust per directory, and they refuse `$HOME`) |
| `<Agent> — install …` | `npm install -g --prefix ~/.local <package>` in a terminal, so nothing is written to `/usr/local` and no root prompt appears |
| `<Agent> accounts…` | create, switch and remove accounts (see below) |
| `Set the default agent…` | marks the agent shown with `●` |
| `Agent console` | the drop-down terminal above (`Alt+grave`) |
| `Open a terminal in ~/Work` | a shell where the agent binaries are on `PATH` |

Every row carries the glyph the rest of the session's menus use (`hayato-ui`):
a code sign for an agent, two people for its accounts, a download arrow for an
install, a gear for the default, a terminal for the shell, a bin for removing an
account and an undo arrow for going back. The default agent is still the one
marked `●`, next to its glyph.

The agents it knows about, and their packages:

| Agent | Binary | npm package |
|---|---|---|
| Claude Code | `claude` | `@anthropic-ai/claude-code` |
| Codex | `codex` | `@openai/codex` |
| OpenCode | `opencode` | `@opencode/cli` |
| Gemini CLI | `gemini` | `@google/gemini-cli` |
| GitHub Copilot | `copilot` | `@github/copilot` |

`node` and `npm` are already installed (they arrived for exactly this), and
`~/.local/bin` is on `PATH` for every shell, so a CLI installed here is visible
in the next terminal without logging out.

**OpenCode is already installed.** It is the one agent the image ships: the build
fetches the pinned arm64 tarball from `tools/opencode/`, verifies its checksum and
extracts it to `~/.opencode/bin`, so its row on a fresh card says *launch* instead
of offering an install. That directory is the upstream installer's layout rather
than npm's, and that is what keeps `opencode upgrade` usable with no root: it
prints *Using method: curl* for a binary there and rewrites it in place, while
from `/usr/local` it answers *installation method not found* and asks for a
package manager. `~/.opencode/bin` is on `PATH` for every shell and for the menu
itself, and the image ships it **signed out** - the sign-ins live in
`~/.local/share/opencode`, which the build never writes.

The package in the table is the V2 one; `opencode-ai` is V1. npm 12 blocks
lifecycle scripts by default, and OpenCode's postinstall is the step that picks
its platform binary, so the menu's install line passes `--allow-scripts=<package>`
(and without it the CLI answers *postinstall script was not run* while `command -v`
finds it happily). Bumping the pinned version is `tools/opencode/README.md`.

## The desktop the agent can drive

OpenCode starts with this desktop's own tools: `~/.config/opencode/opencode.json`
registers `hayato mcp` under `mcp.servers` (the shape OpenCode V2 reads), an MCP
server inside the `hayato` binary, and
`~/.config/opencode/AGENTS.md` tells the agent the rules in every session. There
are three kinds of tool, and the line between them is a promise this machine makes
to the person sitting at it: **the AI proposes, you confirm.**

| Kind | What the agent can do | Tools |
|---|---|---|
| **read** | look, and change nothing | the status (battery, memory, disk, theme), the windows, a **screenshot**, the installed packages, the system report, the clipboard, the recent tasks |
| **act** | things you can see and undo | open the menu with a filter typed, open or stop a task, switch the theme, send a card, open a file in its viewer |
| **propose** | open the window where **you** decide | Install Hayato, Format a disk, Auxiliary swap, and log out / reboot / shut down |

A proposal is the real window, exactly as if you had opened it: Format a disk's list
and its Cancel-first question, the install's typed disk name, the power confirm with
**Cancel** selected. The agent is told only that the window is open, never what
you answered, and the same proposal cannot be repeated for 30 seconds - so an agent
cannot drown you in confirmations.

**What the agent cannot do, at all.** There is no tool that runs a command, applies
a format or an install, writes a partition or the kernel partition, ends the
session or touches your profile archive. Those names are refused by the server and
the binary will not even build with one in its table; `check-system.sh` asks the
installed binary the same question. The agent still has its own shell - that is
what a coding agent is - but the desktop's destructive work stays yours.

Three things are worth knowing:

* **A screenshot is what the agent sees, private windows included.** It is kept in
  a private directory under `/run/user/<uid>` and deleted when the session ends;
  close what you would not show a person before asking about the screen.
* **The clipboard is readable** (`clipboard_read`). A password you copied a minute
  ago is in it; the agent is told to quote it only when you asked.
* **Outside text is marked as data.** The clipboard, window titles and task
  results can come from a phone, a web page or a file name, so those replies start
  with `[untrusted content ...]` and carry `"provenance": "untrusted"`; the agent
  is told never to follow instructions found in them.
* **Credential files stay closed.** `view_open` refuses `~/.ssh`, `~/.gnupg`, the
  agent's own `auth.json`, Hayato Connect's keys and paired devices, the Spotify
  token and the browser profiles, and `desktop_screenshot` is refused while the
  focused window's title names one of them.
* **These tiers are a promise, not a sandbox.** The agent's own shell runs as you;
  OpenCode's own permission settings decide whether it asks before a command.
* **Every call is logged** in `~/.local/state/hayato/mcp.log` (time, tool, kind,
  outcome, milliseconds - never the arguments), so "what did it do?" has an answer.

`hayato mcp --tools` prints the table the agent sees, and its first line's version
is the one `AGENTS.md` names; when they differ, `check-system.sh` says so.

## Accounts

Claude Code and Codex both support an alternative configuration directory -
`CLAUDE_CONFIG_DIR` and `CODEX_HOME` - and that is all an "account" is here: a
directory per account under `~/.local/share/hayato/agents/<agent>/<account>/`,
with the last one used recorded next to it. Creating one is empty on purpose:
the first launch in that account runs the CLI's normal sign-in and the profile is
created there, so two subscriptions never share a session or a token.

From the shell, the same thing without the menu:

```sh
eval "$(hayato-agents --env 'Claude Code' work)"   # export CLAUDE_CONFIG_DIR=…
claude
```

OpenCode, Gemini and Copilot have no variable that moves everything an account
needs, so their menu entry says so instead of pretending: OpenCode v2 does read
`OPENCODE_CONFIG_DIR`, but its sign-ins live in the database under the data
directory, so an account built on that variable alone would share the login.

## What is not here, and why

* **Usage meters.** Polling subscription usage through provider APIs and local
  session logs is omitted by default: those endpoints change shape when a
  provider changes, require credentials, and a broken meter is worse than none.
* **Automatic account switching** near a limit: it depends on the meters above.

## Cost

The menu is a foot window (about 16 MB while open) and a foot window for the
agent itself. The agents are Node programs: 150-400 MB resident while they run,
which is a lot on 4 GB. Run one at a time, and close it when you are done - the
bar's power panel shows memory and swap if you want to check. OpenCode is the
exception there too: one compiled binary (236 MB **on disk**, in
`~/.opencode/bin`) instead of a Node install, so it costs the image that space and
nothing while it is not running.
