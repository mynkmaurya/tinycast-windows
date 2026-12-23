#!/usr/bin/env python3
"""Migrate macOS Tinycast settings.json or Raycast JSON exports to Windows Tinycast format."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re


def translate_shortcut(mac_shortcut: str) -> str:
    if not mac_shortcut:
        return "Alt+Space"
    s = mac_shortcut.strip()
    replacements = [
        ("⌘", "Ctrl+"),
        ("⌃", "Ctrl+"),
        ("⌥", "Alt+"),
        ("⇧", "Shift+"),
        ("Command+", "Ctrl+"),
        ("Cmd+", "Ctrl+"),
        ("Option+", "Alt+"),
        ("Opt+", "Alt+"),
        ("Control+", "Ctrl+"),
        ("Return", "Enter"),
    ]
    for old, new in replacements:
        s = s.replace(old, new)
    parts = [p.strip() for p in s.split("+") if p.strip()]
    seen: list[str] = []
    for p in parts:
        if p not in seen:
            seen.append(p)
    return "+".join(seen) if seen else "Alt+Space"


def rewrite_raycast_placeholders(link: str) -> str:
    def repl(match: re.Match[str]) -> str:
        body = match.group(1).strip()
        head = re.split(r"[\s=|]", body, maxsplit=1)[0]
        if head.lower() == "query":
            return "{argument" + body[len(head) :] + "}"
        return "{" + match.group(1) + "}"

    return re.sub(r"\{([^{}]+)\}", repl, link)


def translate_macos_settings(mac: dict) -> dict:
    general = mac.get("general", {})
    appearance = mac.get("appearance", {})
    hyper = mac.get("hyperKey", {})
    clipboard = mac.get("clipboard", {})
    wm = mac.get("windowManagement", {})
    fs = mac.get("fileSearch", {})
    ai = mac.get("ai", {})

    win_home = os.environ.get("USERPROFILE", r"C:\Users\Default")

    def map_scope(p: str) -> str:
        if p == "~":
            return win_home
        if p.startswith("~/"):
            return str(Path(win_home) / p[2:])
        return p

    return {
        "general": {
            "launcher_shortcut": translate_shortcut(general.get("launcherShortcut", "Alt+Space")),
            "launch_at_login": False,
            "show_in_tray": bool(general.get("showInMenuBar", True)),
            "pop_to_root_seconds": int(general.get("popToRootSeconds", 90)),
        },
        "appearance": {
            "theme": appearance.get("theme", "system"),
            "animations": bool(appearance.get("animations", True)),
            "interface_size": appearance.get("interfaceSize", "standard"),
            "compact_mode": bool(appearance.get("compactMode", False)),
            "show_widgets_in_compact_mode": bool(appearance.get("showWidgetsInCompactMode", False)),
        },
        "hyper_key": {
            "enabled": bool(hyper.get("key")),
            "key": "CapsLock",
            "includes_shift": bool(hyper.get("includesShift", True)),
            "quick_press_action": hyper.get("quickPress", "Escape"),
        },
        "clipboard": {
            "enabled": bool(clipboard.get("enabled", True)),
            "retention_days": int(clipboard.get("retentionDays", 90)),
            "disabled_apps": ["1Password.exe", "Bitwarden.exe", "KeePassXC.exe"],
        },
        "window_management": {
            "enabled": bool(wm.get("enabled", True)),
            "gap": float(wm.get("gap", 8.0)),
            "cycle": wm.get("cycle", "halvesThirds"),
            "wrap_displays": bool(wm.get("wrapDisplays", True)),
        },
        "file_search": {
            "enabled": bool(fs.get("enabled", True)),
            "include_hidden_files": bool(fs.get("includesHiddenFiles", False)),
            "scopes": [map_scope(s) for s in fs.get("scopes", []) if isinstance(s, str)],
            "ignore_patterns": fs.get(
                "ignorePatterns", ["node_modules", "target", ".git", "__pycache__"]
            ),
        },
        "ai": {
            "enabled": bool(ai.get("enabled", False)),
            "default_endpoint": "http://127.0.0.1:11434/v1",
            "default_model": "llama3.2",
        },
    }


def migrate_raycast_items(raw: object) -> dict:
    snippets = []
    quicklinks = []
    if isinstance(raw, list):
        for entry in raw:
            if isinstance(entry, dict) and "text" in entry and "title" in entry:
                snippets.append(
                    {
                        "name": entry["title"],
                        "text": entry["text"],
                        "keyword": entry.get("keyword") or None,
                    }
                )
            elif isinstance(entry, dict) and "link" in entry and "name" in entry:
                quicklinks.append(
                    {
                        "name": entry["name"],
                        "link": rewrite_raycast_placeholders(entry["link"]),
                    }
                )
    elif isinstance(raw, dict):
        for entry in raw.get("quicklinks", []):
            if isinstance(entry, dict) and "link" in entry and "name" in entry:
                quicklinks.append(
                    {
                        "name": entry["name"],
                        "link": rewrite_raycast_placeholders(entry["link"]),
                    }
                )
    return {"snippets": snippets, "quicklinks": quicklinks}


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Convert macOS Tinycast settings.json or Raycast exports to Windows Tinycast format"
    )
    parser.add_argument("--input", required=True, help="Path to macOS settings.json or Raycast JSON")
    parser.add_argument("--output", required=True, help="Destination Windows JSON path")
    parser.add_argument(
        "--kind",
        choices=["settings", "raycast"],
        default="settings",
        help="Input export format",
    )
    args = parser.parse_args()

    src = json.loads(Path(args.input).read_text(encoding="utf-8"))
    out = translate_macos_settings(src) if args.kind == "settings" else migrate_raycast_items(src)
    dest = Path(args.output)
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(json.dumps(out, indent=2) + "\n", encoding="utf-8")
    print(f"Migrated {args.kind} -> {dest}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
