#!/usr/bin/env python3
"""Echo: the smallest whole Aflos integration, in Python (standard library only).

A rail tile, a sign-in form asking for a name, and one chat that says back
what you send. Aflos starts this program and talks to it over stdin/stdout,
one JSON object per line. Start your own integration from here.
"""
import json
import sys
import time

PROTOCOL = 1
CHAT = "echo"
ICON = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="currentColor" d="M4 4h16v12H7l-3 3z"/></svg>'

name = None      # who signed in
messages = []    # the echo chat, oldest first


def send(event):
    """One line to Aflos. Flush every time: Aflos reads line by line."""
    sys.stdout.write(json.dumps(event) + "\n")
    sys.stdout.flush()


def reply(cid, ok=True, error=None):
    """Every command gets a reply with its id."""
    event = {"event": "reply", "id": cid, "ok": ok}
    if error:
        event["error"] = error
    send(event)


def now_ms():
    return int(time.time() * 1000)


def chats():
    """Every chat, in sections; sent whole whenever something changes."""
    last = messages[-1]["at_ms"] if messages else 0
    send({"event": "chats", "me": "me", "sections": [{
        "id": "direct", "name": "Direct", "home": True,
        "chats": [{"id": CHAT, "name": "Echo", "kind": "direct", "last_ms": last}],
    }]})


def show():
    send({"event": "messages", "chat": CHAT, "messages": messages})


def handle(cmd):
    """Handles one command; False to stop."""
    global name
    kind, cid = cmd.get("cmd"), cmd.get("id")
    if kind == "hello":
        send({"event": "hello", "protocol": PROTOCOL, "name": "Echo",
              "tile": {"icon_svg": ICON, "tag": "ec", "color": "#3fa7d6"},
              "supports": {"sign_in": ["form"], "actions": ["send", "react"]}})
        send({"event": "status", "state": "signed_out"})
        send({"event": "sign_in", "step": "form",
              "fields": [{"name": "name", "label": "Your name"}]})
    elif kind == "ping":
        reply(cid)
    elif kind == "quit":
        return False
    elif kind == "sign_in":
        given = (cmd.get("values") or {}).get("name", "").strip()
        if not given:
            reply(cid, False, "Enter a name.")
            send({"event": "sign_in", "step": "failed", "error": "Enter a name."})
        else:
            name = given
            reply(cid)
            send({"event": "status", "state": "online"})
            chats()
    elif kind == "sign_out":
        name = None
        messages.clear()
        reply(cid)
        send({"event": "status", "state": "signed_out"})
    elif kind == "open":
        reply(cid)
        if cmd.get("chat") == CHAT:
            show()
    elif kind == "send" and cmd.get("chat") == CHAT and name:
        reply(cid)
        text = cmd.get("text", "")
        n = len(messages)
        messages.append({"id": f"m{n}", "author_id": "me", "author": name,
                         "text": text, "mine": True, "at_ms": now_ms(), "ticks": 3})
        messages.append({"id": f"m{n + 1}", "author_id": "echo", "author": "Echo",
                         "text": text, "at_ms": now_ms()})
        show()
        chats()
    elif kind == "react":
        found = next((m for m in messages if m["id"] == cmd.get("message")), None)
        if not found:
            reply(cid, False, "No such message.")
        else:
            emoji = cmd.get("emoji", "")
            found["reactions"] = [{"emoji": emoji, "count": 1, "mine": True}] if emoji else []
            reply(cid)
            show()
    else:
        # Anything it doesn't do (or doesn't know yet) still gets an answer.
        reply(cid, False, "Echo doesn't do that.")
    return True


def main():
    for line in sys.stdin:
        try:
            cmd = json.loads(line)
        except ValueError:
            continue  # ignore what you don't understand
        if isinstance(cmd, dict) and not handle(cmd):
            break


if __name__ == "__main__":
    main()
