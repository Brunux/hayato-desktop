# Agents & Local AI

Run coding agent CLIs, launch the drop-down **Local Agent Console** with offline Qwen models, and let AI assistants inspect your desktop safely through `hayato-mcp`.

## At a glance

| Surface | Shortcut | CLI | What it does |
|---|---|---|---|
| **Agents Hub** | `Alt+Shift+A` | `hayato menu agents` | Unified 3-tab hub: **Coding**, **Console**, and **Local model** |
| **Quake Console** | `` Alt+` `` (`Alt+grave`) | `hayato-quake` | Drop-down editorial sheet running local Qwen + MCP tools (or an external CLI/shell) |
| **Default Agent** | `Alt+Space` → *Agent session* | `hayato-agents --default` | Starts the marked default agent (`●`, OpenCode out of the box) in `~/Work` |
| **Quick Ask** | `Alt+Space` → *Ask* | `hayato ask` | Sends one question in an empty private directory (`c` copies reply) |
| **Local Model** | `Ctrl+3` in Agents Hub | `hayato-model` | Manage, verify, or fetch offline Qwen GGUF models |
| **MCP Server** | — | `hayato mcp --tools` | Inspect the desktop tool table exposed to OpenCode and the local console |

For scratchpad window management alongside the console, see [Shortcuts](03-shortcuts.md): **`Alt+minus`** toggles the general scratchpad and **`Alt+Shift+minus`** sends the focused window there.

## The Agents hub (`Alt+Shift+A`)

Switch tabs with **`Ctrl+1`–`Ctrl+3`**, **`Ctrl+PgDn` / `Ctrl+PgUp`**, gamepad **`F23`**, or by clicking any tab pill:

1. **Coding** (`hayato menu agents --tab agents`) — launch installed CLIs in `~/Work`, pick a default (`●`), manage isolated accounts, and install CLIs into `~/.local` with no root required.
2. **Console** (`hayato menu agents --tab console`) — toggle or close the drop-down `hayato-quake` console and pick its backend (`local`, `shell`, or `agent:<name>`).
3. **Local model** (`hayato menu agents --tab local`) — launch, verify, or download offline Qwen models pinned to big ARM64 cores (no network or account required after download).

### Supported coding agents

| Agent | Binary | Install package | Notes |
|---|---|---|---|
| **OpenCode** | `opencode` | `@opencode/cli` (V2) | **Pre-installed** in `~/.opencode/bin` (signed out); `opencode upgrade` works without root |
| **Claude Code** | `claude` | `@anthropic-ai/claude-code` | Supports multi-account dirs (`CLAUDE_CONFIG_DIR`) |
| **Codex** | `codex` | `@openai/codex` | Supports multi-account dirs (`CODEX_HOME`) |
| **Gemini CLI** | `gemini` | `@google/gemini-cli` | Installed into `~/.local` via `npm` |
| **GitHub Copilot** | `copilot` | `@github/copilot` | Installed into `~/.local` via `npm` |

`node` and `npm` ship pre-installed, and both `~/.local/bin` and `~/.opencode/bin` are on `PATH` for every shell. Because npm 12 blocks lifecycle scripts by default, the menu passes `--allow-scripts=<package>` when installing OpenCode so its postinstall selects the platform binary.

> [!NOTE]
> Node-based agent CLIs typically use 150–400 MB resident RAM while active. On 4 GB machines, run one agent at a time and close it when finished. OpenCode ships as a single compiled binary (~236 MB on disk) with zero idle RAM cost.

### Accounts

Claude Code and Codex support isolated account directories under `~/.local/share/hayato/agents/<agent>/<account>/`, created empty so each subscription signs in independently:

```sh
eval "$(hayato-agents --env 'Claude Code' work)"   # exports CLAUDE_CONFIG_DIR=...
claude
```

OpenCode, Gemini CLI, and Copilot do not expose a single env var that isolates all credentials, so the hub declines to simulate separate accounts for them rather than silently sharing tokens.

## Drop-down Agent Console (`` Alt+` ``)

Pressing `` Alt+` `` (`Alt+grave`) slides a floating editorial sheet down 8 px below Waybar (12 px side margins, 2 px theme accent border) and preserves your session in Sway's scratchpad when hidden. Press `` Alt+` `` again to hide it or pull it to your currently focused monitor.

By default, Quake runs Hayato's native **`hayato-agent`** console (`hayato agent-console --quake`), even if `opencode` is installed. To opt into an external CLI or plain shell:

```sh
hayato quake backend local          # default: local Qwen + MCP tools
hayato quake backend shell          # plain shell
hayato quake backend agent:opencode # external coding agent CLI
```

The choice persists in `~/.config/hayato/quake.conf`.

### Local Qwen models & hardware tuning

`hayato-agent` manages a local `llama-server` strictly bound to `127.0.0.1` on an ephemeral port, pinned to big cores (`taskset -c 4-7` when available), and marked with `oom_score_adj=1000` so the kernel OOM killer never terminates Swayfx under memory pressure.

| Model slug | Name | Quant | Approx. size | Role |
|---|---|---|---|---|
| Default pinned | `Qwen3.5-0.8B` | `Q4_K_M` | 517 MB | Default local model |
| `qwen3-1.7b-Q4_K_M` | `Qwen3-1.7B` | `Q4_K_M` | 1.1 GB | Downloadable via `Ctrl+M` |
| `qwen3-1.7b-Q4_0` | `Qwen3-1.7B` | `Q4_0` | 1.02 GB | Faster quantized variant |
| `qwen3.5-0.8b-wsp-Q8_0` | `Qwen3.5-0.8B` | `Q8_0` | 850 MB | Higher-precision 0.8B variant |

> [!TIP]
> When `llama-vulkan` / `libvulkan_panfrost` is installed, export `HAYATO_LLM_GPU=1` to offload inference to the Mali-G57 GPU.

### Console shortcuts & slash commands

| Key | Action |
|---|---|
| `Ctrl+1`–`Ctrl+4` | Launch starter prompts from the empty-state launchpad |
| `Ctrl+D` | Toggle built-in voice dictation (PipeWire + Whisper into composer) |
| `Ctrl+M` | Open model picker & downloader |
| `Ctrl+T` | Open tools drawer (inspect MCP, local, and web tools) |
| `Ctrl+X` / `F11` | Toggle sheet height (**Peek 60%** / **Tall 88%**) |
| `Ctrl+B` | Toggle side rail |
| `Ctrl+Y` | Copy last reply |
| `Ctrl+L` | Clear session |
| `Ctrl+R` | Reload console |
| `Ctrl+Q` | Quit and stop `llama-server` to reclaim RAM |
| `Esc` | Stop active stream/lookup, or hide sheet to scratchpad |

Slash commands support `Tab` autocomplete: `/model`, `/tools`, `/clear`, `/cwd`, `/copy`, `/tall`, `/peek`, and `/quit`.

When a confirmation card appears for a gated tool (`shell_exec` or `write_file`), **Deny** is selected by default: press **`n`** / **`Esc`** to deny, **`y`** to allow once, or **`a`** to allow for the session.

## Tools, MCP & safety guarantees

Both OpenCode (`~/.config/opencode/opencode.json` running `hayato mcp`) and the local `hayato-agent` console share the same unified tool catalog:

| Origin | Tier | Examples & behavior |
|---|---|---|
| **MCP (`hayato-mcp`)** | `read` | System status, windows, screenshot, installed packages, system report, clipboard, recent tasks |
| **MCP (`hayato-mcp`)** | `act` | Open menu with filter, open/stop task, switch theme, send notification, open file in viewer |
| **MCP (`hayato-mcp`)** | `propose` | Opens the real confirmation window for **Install Hayato**, **Format a disk**, **Auxiliary swap**, or power actions (30 s cooldown per proposal) |
| **Local workspace** | `read` | `read_file` (max 200 lines / 16 KiB), `list_dir` (max 100), `grep_files` (max 40 matches) |
| **Local workspace** | `confirm` | `shell_exec` (30 s timeout, 16 KiB output cap) and `write_file` — always require explicit approval |
| **Web (read-only)** | `read` | `web_search` and `web_fetch` (plain-text extraction, 256 KiB download cap, 15 s timeout, cancelable with `Esc`) |
| **Desktop helpers** | intent-routed | Extra desktop/productivity tools (calculator, time, audio, media, display, notes, reminders, clipboard write, open URL, network status) |

### Built-in safety boundaries

- **Refused MCP actions**: there is no MCP tool that executes arbitrary shell commands, formats disks, installs the OS, writes kernel partitions, ends the session, or touches profile archives.
- **Path & credential protection**: local workspace file tools refuse sensitive paths including `~/.ssh`, `~/.gnupg`, `~/.aws`, `~/.config/gh/`, `/etc/shadow`, `/etc/passwd`, `/etc/sudoers`, and `*.nmconnection` (checked both before and after symlink resolution via `canonicalize_best_effort`). MCP `view_open` also refuses agent `auth.json`, Hayato Connect keys/devices, Spotify tokens, and browser profiles; `desktop_screenshot` refuses to capture when a sensitive title is focused.
- **SSRF protection (`web_fetch`)**: only public `http://` and `https://` URLs are allowed. Localhost and private suffixes (`.localhost`, `.local`, `.internal`, `.home.arpa`), non-canonical IP literals (hex, octal, single-integer), loopback, RFC1918 private, link-local, CGNAT (`100.64.0.0/10`), multicast, unspecified, documentation, and IPv4-mapped IPv6 addresses are blocked — verified both syntactically and after DNS resolution.
- **Untrusted data tagging**: clipboard reads, window titles, and task outputs carry `[untrusted content ...]` and `"provenance": "untrusted"`.
- **Audit log**: every MCP call is appended to `~/.local/state/hayato/mcp.log` (timestamp, tool, tier, outcome, latency — never arguments).

> [!WARNING]
> MCP permission tiers govern Hayato's desktop tools, **not** an external coding agent's own shell. Configure permission prompts inside OpenCode/Claude Code if you want extra guardrails for shell commands.
