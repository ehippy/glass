#!/usr/bin/env python3
"""Claude Code hook: leaves a note on the mirror when a Claude session needs you, and clears
it once the session is moving again.

  Notification      -> a note from "claude" (notice, with a chime, for permission prompts;
                       a quiet info note when it's just waiting for your next message)
  UserPromptSubmit,
  PostToolUse,
  SessionEnd        -> clears that session's note, if it left one

It only talks to glassd's /api/notify, with the token from glassd/notify.token.
It never raises and never waits more than a couple of seconds: a mirror
that's off must not slow a Claude session down.
"""
import json
import os
import sys
import tempfile
import urllib.request

GLASSD = os.environ.get("GLASSD_URL", "http://localhost:8000")
TOKEN_FILE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "glassd", "notify.token")


def call(method, body):
    try:
        with open(TOKEN_FILE) as f:
            token = f.read().strip()
        req = urllib.request.Request(
            f"{GLASSD}/api/notify",
            data=json.dumps(body).encode(),
            method=method,
            headers={"Content-Type": "application/json", "Authorization": f"Bearer {token}"},
        )
        urllib.request.urlopen(req, timeout=2).read()
        return True
    except Exception:
        return False  # no token, glassd down, whatever: never get in the session's way


def main():
    try:
        data = json.load(sys.stdin)
    except ValueError:
        data = {}
    event = data.get("hook_event_name", "")
    session = (data.get("session_id") or "session")[:8]
    key = f"claude-{session}"
    # remembers that this session has a note up, so the busy events don't call glassd every time
    marker = os.path.join(tempfile.gettempdir(), f"claude-mirror-{key}")

    if event == "Notification":
        message = (data.get("message") or "Claude needs you").strip()
        kind = data.get("notification_type", "")
        needs_you = kind == "permission_prompt" or "permission" in message.lower()
        project = os.path.basename((data.get("cwd") or "").rstrip("/"))
        note = {
            "from": "claude",
            "level": "notice" if needs_you else "info",
            "title": message,
            "body": f"in {project}" if project else "",
            "key": key,
            "ttl": 4 * 3600,
        }
        if call("POST", note):
            open(marker, "w").close()
    elif event in ("UserPromptSubmit", "PostToolUse", "SessionEnd") and os.path.exists(marker):
        os.remove(marker)
        call("DELETE", {"which": key})


if __name__ == "__main__":
    main()
