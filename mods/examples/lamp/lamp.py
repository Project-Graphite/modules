import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

state = {"Lamp": False, "Night": False}
keys = {"lamp": ("Lamp", "The lamp is {}"), "night": ("Night", "The night light is {}")}


class Lamp(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def reply(self, code, answer):
        body = json.dumps(answer).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        self.reply(200, state) if self.path == "/state" else self.reply(404, {})

    def do_POST(self):
        key = self.rfile.read(int(self.headers["Content-Length"])).decode()
        if self.path != "/press":
            self.reply(404, {})
        elif key not in keys:
            self.reply(200, {"Error": f"The lamp has no key {key}"})
        else:
            name, words = keys[key]
            state[name] = not state[name]
            self.reply(200, {"Say": words.format("on" if state[name] else "off")})

    def log_message(self, *_):
        pass


print("The lamp listens on http://localhost:5055. Press Ctrl+C to end it")
ThreadingHTTPServer(("127.0.0.1", 5055), Lamp).serve_forever()
