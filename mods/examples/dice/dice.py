import json
import random
import sys

sys.stdin.reconfigure(encoding="utf-8")
settings = {}


def say(message):
    print(json.dumps(message), flush=True)


def sides():
    text = settings.get("sides") or "6"
    if not text.isdigit() or int(text) < 2:
        raise ValueError(f"Sides has to be a number from 2 up, not {text}")
    return int(text)


def throw():
    fell = random.randint(1, sides())
    button = {"title": "Throw again", "icon": "bolt", "press": "throw"}
    row = {"title": str(fell), "note": f"of {sides()}"}
    say({"t": "show", "widget": "last", "view": {"rows": [row], "buttons": [button]}})
    say({"t": "topic", "topic": "last", "value": fell})
    return f"You threw a {fell}"


def answer(what):
    if what in ("key", "press"):
        return throw()
    if what == "check":
        return f"Ready to throw a die with {sides()} sides"
    if what == "off":
        return None
    raise ValueError(f"Dice cannot do {what}")


for line in sys.stdin:
    message = json.loads(line)
    if "settings" in message:
        settings = message["settings"]
    if message["t"] == "ask":
        reply = {"t": "answer", "id": message["id"]}
        try:
            reply["value"] = answer(message["what"])
        except ValueError as why:
            reply["error"] = str(why)
        say(reply)
