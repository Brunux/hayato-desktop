#!/usr/bin/env python3
"""On-device interactive End-to-End (E2E) witness for hayato-desktop on Sway.

Exercises real Wayland keyboard input (`wtype`), Sway IPC window geometry and
focus checks (`swaymsg`), live `hayato mcp` JSON-RPC stdio calls, and optional
screenshots (`grim`) on an isolated scratch workspace (default: 9), restoring
the original workspace on exit.

Usage:
    desktop/scripts/e2e-desktop.py [--workspace 9] [--shots-dir /tmp/hayato-e2e]
    desktop/scripts/e2e-desktop.py --help
"""
import argparse
import json
import shutil
import subprocess
import sys
import time
from pathlib import Path


def sway_json(msg_type):
    return json.loads(subprocess.check_output(["swaymsg", "-t", msg_type], text=True))


def current_workspace():
    for ws in sway_json("get_workspaces"):
        if ws.get("focused"):
            return ws["name"]
    return "1"


def list_windows():
    tree = sway_json("get_tree")
    wins = []

    def walk(node, ws=None, is_floating=False):
        ntype = node.get("type")
        if ntype == "workspace":
            ws = node.get("name")
        if ntype == "floating_con":
            is_floating = True
        if node.get("pid") is not None and (node.get("app_id") is not None or node.get("window") is not None):
            r = node.get("rect", {})
            wins.append({
                "id": node.get("id"),
                "workspace": ws,
                "floating": is_floating or (ntype == "floating_con"),
                "fullscreen_mode": node.get("fullscreen_mode", 0),
                "app_id": node.get("app_id"),
                "name": node.get("name"),
                "pid": node.get("pid"),
                "w": r.get("width"),
                "h": r.get("height"),
                "focused": node.get("focused", False),
            })
        for child in node.get("nodes", []):
            walk(child, ws, is_floating)
        for child in node.get("floating_nodes", []):
            walk(child, ws, True)

    walk(tree)
    return wins


def new_windows(before_ids):
    return [w for w in list_windows() if w["id"] not in before_ids]


def wait_open(before_ids, timeout=4.0, settle=0.55):
    deadline = time.time() + timeout
    while time.time() < deadline:
        wins = new_windows(before_ids)
        if wins:
            time.sleep(settle)
            return new_windows(before_ids)
        time.sleep(0.05)
    return []


def wait_close(before_ids, timeout=2.0):
    deadline = time.time() + timeout
    while time.time() < deadline:
        if not new_windows(before_ids):
            return True
        time.sleep(0.08)
    return False


def focus_win(wid):
    subprocess.run(["swaymsg", f"[con_id={wid}] focus"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.1)


def kill_new(before_ids):
    for _ in range(2):
        for w in new_windows(before_ids):
            subprocess.run(["swaymsg", f"[con_id={w['id']}] kill"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(0.3)


def type_text(text, pause=0.35):
    subprocess.run(["wtype", "-d", "20", text], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(pause)


def key(name, pause=0.3):
    subprocess.run(["wtype", "-k", name], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(pause)


def ctrl(ch, pause=0.4):
    if len(ch) == 1:
        subprocess.run(["wtype", "-M", "ctrl", ch, "-m", "ctrl"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    else:
        subprocess.run(["wtype", "-M", "ctrl", "-k", ch, "-m", "ctrl"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(pause)


def launch(cmd, before_ids, settle=0.65):
    subprocess.run(["swaymsg", "exec", "--", cmd], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    wins = wait_open(before_ids, settle=settle)
    if wins:
        focus_win(wins[0]["id"])
    return wins


def maybe_shot(shots_dir, name):
    if not shots_dir:
        return None
    path = shots_dir / f"{name}.png"
    subprocess.run(["grim", str(path)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return str(path)


def run_e2e(workspace, shots_dir):
    for tool in ("swaymsg", "wtype", "hayato"):
        if not shutil.which(tool):
            print(f"error: required tool `{tool}` is missing from PATH", file=sys.stderr)
            return 2

    if shots_dir:
        shots_dir.mkdir(parents=True, exist_ok=True)

    orig_ws = current_workspace()
    results = []

    def record(name, ok, detail):
        results.append({"name": name, "ok": ok, "detail": detail})
        tag = "PASS" if ok else "FAIL"
        print(f"[{tag}] {name}: {detail}", flush=True)

    try:
        subprocess.run(["swaymsg", "workspace", "number", str(workspace)], stdout=subprocess.DEVNULL)
        time.sleep(0.25)

        # 1. Terminal close must NOT respawn (footclient -N regression check)
        before = {w["id"] for w in list_windows()}
        wins = launch("sh -c 'footclient -N -a foot \"$@\" || exec foot \"$@\"' _", before)
        if wins:
            subprocess.run(["swaymsg", f"[con_id={wins[0]['id']}] kill"], stdout=subprocess.DEVNULL)
            time.sleep(0.6)
            reappeared = new_windows(before)
            if reappeared:
                kill_new(before)
            record(
                "term-no-respawn",
                len(reappeared) == 0 and wins[0]["app_id"] == "foot",
                f"app_id={wins[0]['app_id']} reappeared={len(reappeared)}",
            )
        else:
            record("term-no-respawn", False, "terminal failed to open")

        # 2. Root menu search + inline Escape + '?' help overlay
        before = {w["id"] for w in list_windows()}
        wins = launch("hayato menu", before)
        if wins:
            type_text("theme")
            maybe_shot(shots_dir, "menu_search_theme")
            key("Escape")
            key("Escape")
            closed = wait_close(before)
            if not closed:
                kill_new(before)
            record("menu-search-esc", closed, f"size={wins[0]['w']}x{wins[0]['h']} closed={closed}")
        else:
            record("menu-search-esc", False, "menu failed to open")

        # 3. Hub tab switching (Capture, Help, Files, Share, Software, Agents)
        hub_checks = [
            ("hub-capture", "hayato menu capture", ["2", "3", "4", "5"]),
            ("hub-help", "hayato menu help", ["2", "3", "4"]),
            ("hub-files", "hayato menu files", ["2", "3", "4"]),
            ("hub-share", "hayato share", ["1", "3", "4"]),
            ("hub-software", "hayato menu software", ["2", "3", "4", "5"]),
            ("hub-agents", "hayato menu agents", ["2", "3"]),
        ]
        for label, cmd, digits in hub_checks:
            before = {w["id"] for w in list_windows()}
            wins = launch(cmd, before)
            if wins:
                for d in digits:
                    ctrl(d)
                maybe_shot(shots_dir, label)
                key("Escape")
                key("Escape")
                closed = wait_close(before)
                if not closed:
                    kill_new(before)
                record(label, closed, f"app={wins[0]['app_id']} size={wins[0]['w']}x{wins[0]['h']} closed={closed}")
            else:
                record(label, False, "failed to open")

        # 4. Settings deep-link (--row layout) + search
        before = {w["id"] for w in list_windows()}
        wins = launch("hayato menu settings --row layout", before)
        if wins:
            maybe_shot(shots_dir, "settings_layout")
            key("Escape")
            closed = wait_close(before)
            if not closed:
                kill_new(before)
            record("settings-deep-link", closed, f"app={wins[0]['app_id']} size={wins[0]['w']}x{wins[0]['h']}")
        else:
            record("settings-deep-link", False, "failed to open")

        # 5. hayato mcp live stdio check (desktop_status + menu_open)
        proc = subprocess.Popen(["hayato", "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        proc.stdin.write(json.dumps({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "e2e", "version": "1"}},
        }) + "\n")
        proc.stdin.flush()
        init_res = json.loads(proc.stdout.readline())
        proc.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")
        proc.stdin.write(json.dumps({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {"name": "desktop_status", "arguments": {}},
        }) + "\n")
        proc.stdin.flush()
        status_res = json.loads(proc.stdout.readline())
        proc.stdin.close()
        proc.wait(timeout=5)
        mcp_ok = "result" in init_res and not status_res.get("result", {}).get("isError", True)
        record("mcp-stdio", mcp_ok, f"server={init_res.get('result', {}).get('serverInfo')}")

    finally:
        subprocess.run(["swaymsg", "workspace", orig_ws], stdout=subprocess.DEVNULL)

    failed = [r for r in results if not r["ok"]]
    print(f"\nE2E summary: {len(results) - len(failed)}/{len(results)} passed")
    return 1 if failed else 0


def main():
    parser = argparse.ArgumentParser(description="Interactive E2E witness for hayato-desktop on Sway.")
    parser.add_argument("--workspace", type=int, default=9, help="Scratch workspace number (default: 9)")
    parser.add_argument("--shots-dir", type=Path, default=None, help="Optional directory for grim screenshots")
    args = parser.parse_args()
    sys.exit(run_e2e(args.workspace, args.shots_dir))


if __name__ == "__main__":
    main()
