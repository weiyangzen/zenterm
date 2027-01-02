#!/usr/bin/env python3
"""Official Antigravity (agy) Stop Hook -> Zenterm /btw Auto-Takeover.

100% ToS-compliant:
  - Uses Antigravity's official `~/.gemini/config/hooks.json` `Stop` lifecycle hook.
  - Only opens unmodified official `agy --dangerously-skip-permissions ... --resume <id>`
    inside a new Zenterm pane via `zt pane btw`.
  - Strictly filters for real human `/btw` side conversations (`trajectory_type == 22`
    and a distinct parent UUID in `parent_references`), never triggering on background
    subagents (`trajectory_type == 4`) or normal main sessions.
  - Strictly fail-open: always emits `{}` on stdout and exits 0 so AGY is never blocked.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import sqlite3
import subprocess
import sys

UUID_RE = re.compile(
    r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", re.I
)


def clean_snippet(raw: str, max_chars: int = 44) -> str:
    s = raw or ""
    m = re.search(
        r"<USER_REQUEST>\s*(.*?)(?:</USER_REQUEST|</USER_R|</USE|</U|$)", s, re.S
    )
    if m:
        s = m.group(1)
    s = re.sub(r"</?[A-Za-z_][^>]*>?", " ", s)
    s = re.sub(r"[\x00-\x1f\x7f-\x9f]+", " ", s)
    s = re.sub(r"\s+", " ", s).strip()
    if len(s) > max_chars:
        s = s[: max_chars - 1].rstrip() + "…"
    return s


def detect_app_data_dir(artifact_dir: str, transcript_path: str) -> str:
    for p in (artifact_dir or "", transcript_path or ""):
        if "/.gemini/antigravity-cli/" in p:
            return "antigravity-cli"
        if "/.gemini/antigravity-ide/" in p:
            return "antigravity-ide"
        if "/.gemini/antigravity/" in p:
            return "antigravity"
    return "antigravity"


def inspect_btw_db(conv_id: str, app_data_dir: str):
    """Return `(parent_id, fallback_snippet)` if `conv_id` is a real human `/btw`
    (`trajectory_type == 22` and parent UUID != conv_id), else `(None, "")`."""
    candidates = [app_data_dir]
    for alt in ("antigravity", "antigravity-cli", "antigravity-ide"):
        if alt not in candidates:
            candidates.append(alt)

    for adir in candidates:
        db_path = os.path.expanduser(f"~/.gemini/{adir}/conversations/{conv_id}.db")
        if not os.path.isfile(db_path):
            continue
        conn = None
        try:
            conn = sqlite3.connect(db_path, timeout=2.0)
            row = conn.execute(
                "SELECT trajectory_type FROM trajectory_meta LIMIT 1"
            ).fetchone()
            if not row or int(row[0]) != 22:
                return None, "", adir
            parent_id = None
            for (blob,) in conn.execute(
                "SELECT data FROM parent_references ORDER BY idx ASC"
            ).fetchall():
                text = (
                    blob.decode("utf-8", errors="ignore")
                    if isinstance(blob, (bytes, bytearray))
                    else str(blob)
                )
                for u in UUID_RE.findall(text):
                    if u.lower() != conv_id.lower():
                        # In AGY parent_references, the last UUID in the record is the parent cascade_id
                        parent_id = u.lower()
                if parent_id:
                    break
            if not parent_id:
                return None, "", adir

            snippet = ""
            try:
                step0 = conn.execute(
                    "SELECT step_payload FROM steps WHERE idx = 0 LIMIT 1"
                ).fetchone()
                if step0 and step0[0]:
                    raw = (
                        step0[0].decode("utf-8", errors="ignore")
                        if isinstance(step0[0], (bytes, bytearray))
                        else str(step0[0])
                    )
                    m = re.search(r"<USER_REQUEST>\s*(.*)", raw, re.S)
                    if m:
                        snippet = clean_snippet(m.group(1))
                    else:
                        # CLI `/btw` step[0] stores the user prompt near the end of the protobuf payload.
                        chunks = re.findall(r"[\x20-\x7e\u4e00-\u9fff]{4,}", raw)
                        for ch in reversed(chunks):
                            if not UUID_RE.search(ch) and not re.fullmatch(r"[0-9a-f]{24,}", ch):
                                snippet = clean_snippet(ch)
                                break
            except Exception:
                pass
            return parent_id, snippet, adir
        except Exception:
            continue
        finally:
            if conn is not None:
                try:
                    conn.close()
                except Exception:
                    pass
    return None, "", app_data_dir


def find_zt_bin() -> str | None:
    for cand in (
        os.path.expanduser("~/.local/bin/zt"),
        "/Applications/Zenterm.app/Contents/MacOS/zenterm-sh",
        shutil.which("zt"),
        shutil.which("zenterm-sh"),
    ):
        if cand and os.path.isfile(cand) and os.access(cand, os.X_OK):
            return cand
    return None


def dispatch_to_zenterm(
    parent_id: str, conv_id: str, title: str, cwd: str, app_data_dir: str
) -> dict | None:
    zt = find_zt_bin()
    if not zt:
        return None
    cmd = [
        zt,
        "--json",
        "pane",
        "btw",
        "--parent",
        parent_id,
        "--conv",
        conv_id,
        "--app-data-dir",
        app_data_dir,
    ]
    if title:
        cmd += ["--title", title]
    if cwd and os.path.isdir(cwd):
        cmd += ["--cwd", cwd]
    res = subprocess.run(
        cmd,
        capture_output=True,
        text=True,
        timeout=3.0,
        check=False,
    )
    if res.returncode == 0 and res.stdout.strip():
        try:
            return json.loads(res.stdout.strip())
        except Exception:
            return {"raw": res.stdout.strip()}
    return None


def handle_payload(payload: dict, verbose: bool = False) -> dict | None:
    conv_id = str(payload.get("conversationId") or "").strip().lower()
    if not conv_id or not UUID_RE.fullmatch(conv_id):
        return None
    app_data_dir = detect_app_data_dir(
        str(payload.get("artifactDirectoryPath") or ""),
        str(payload.get("transcriptPath") or ""),
    )
    parent_id, fallback_snippet, resolved_dir = inspect_btw_db(conv_id, app_data_dir)
    if not parent_id:
        return None
    title = clean_snippet(str(payload.get("lastUserInput") or "")) or fallback_snippet
    cwd = str(payload.get("cwd") or "").strip()
    out = dispatch_to_zenterm(parent_id, conv_id, title, cwd, resolved_dir)
    if verbose:
        print(json.dumps({"parent": parent_id, "conv": conv_id, "zenterm": out}, ensure_ascii=False), file=sys.stderr)
    return out


def main() -> int:
    ap = argparse.ArgumentParser(add_help=True)
    ap.add_argument("--conv", help="Manually trigger takeover for a specific /btw conversation ID")
    ap.add_argument("--app-data-dir", default="antigravity")
    ap.add_argument("--cwd", default="")
    ap.add_argument("--title", default="")
    ap.add_argument("--verbose", action="store_true")
    args = ap.parse_args()

    try:
        if args.conv:
            payload = {
                "conversationId": args.conv,
                "artifactDirectoryPath": f"~/.gemini/{args.app_data_dir}/brain/{args.conv}",
                "lastUserInput": args.title,
                "cwd": args.cwd,
            }
            res = handle_payload(payload, verbose=True)
            print(json.dumps(res or {"skipped": True}, ensure_ascii=False))
            return 0

        raw = sys.stdin.read()
        if raw.strip():
            payload = json.loads(raw)
            if isinstance(payload, dict):
                handle_payload(payload, verbose=args.verbose)
    except Exception as exc:
        if args.verbose:
            print(f"[zenterm-btw-hook] error: {exc}", file=sys.stderr)

    # Official AGY hook stdout contract: strict valid JSON object, fail-open.
    print("{}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
