# Mods

Mods add widgets, keys or pages to Graphite apps. Compatible apps share the same mods folder and format.

| Here | What it is |
| --- | --- |
| [host](host) | Finds, downloads and runs mods, and handles communication. Available as a Rust crate or `graphite_mods.dll` for other languages |
| [bindings](bindings) | The DLL from C# |
| [kit](kit) | What a mod in Rust needs |
| [cli](cli) | `graphite-mods`, the command that checks, tries and packs a mod |
| [examples](examples) | Two mods to start from |
| [agents](agents) | A mod that shows the coding agents on your PC |
| [catalogue.json](catalogue.json) | The list of mods that apps offer |
| [docs/standard.md](docs/standard.md) | Every field, message, request and limit |

A mod that runs a program has all your account permissions. Install only mods from authors you trust. Enable each mod separately in each app.

## Write a mod

You need `graphite-mods` to try it. It is in the [releases](https://github.com/Project-Graphite/modules/releases) of `mods`, as `graphite-mods.exe`. You can also build it here with `cargo build --release`, and it is then in `target\release`.

Create a folder with a short lowercase name. The folder name is the mod id. Add a `mod.json` file like this.

```json
{
  "name": "Dice",
  "about": "Throws a die and shows the result",
  "version": "1.0.0",
  "icon": "sparkle",
  "run": "dice.py",
  "with": "python",
  "keys": [{ "id": "throw", "title": "Throw", "icon": "bolt" }],
  "widgets": [{ "id": "last", "name": "Last throw" }]
}
```

`run` names the program. Use `with` to specify an interpreter. Omit `with` for a standalone executable such as an `.exe`.

The app starts the program and talks to it over standard input and output, one line of JSON at a time. When somebody presses the key, your program reads this:

```json
{"t": "ask", "id": 7, "what": "key", "key": "throw", "on": "pc"}
```

It changes the widget and answers:

```json
{"t": "show", "widget": "last", "view": {"rows": [{"title": "4"}]}}
{"t": "answer", "id": 7, "value": "You threw a 4"}
```

That is all there is to it. [dice.py](examples/dice/dice.py) is the whole mod, with a setting and a button. Some things to keep in mind:

- Answer every `ask`, with `error` for what you don't know. The app waits 15 seconds.
- Send each line at once. In Python that is `flush=True`.
- Standard output is only for messages. Write anything else to standard error, and it ends up in the app's log.
- `shown` lists the visible items. Pause work while it is empty.
- `off` means that the mod is switched off. Put back what you changed on the PC. When standard input ends, end too.

### In Rust

The kit does the talking:

```toml
[dependencies]
graphite-mod-kit = { git = "https://github.com/Project-Graphite/modules" }
serde_json = "1"
```

```rust
use graphite_mod_kit::{App, Mod, run};
use serde_json::{Value, json};
use std::sync::Arc;

struct Dice(Arc<App>);

impl Mod for Dice {
    fn asked(&self, what: &str, _: &Value) -> Result<Value, String> {
        match what {
            "check" => Ok("Ready".into()),
            "key" => {
                self.0.show("last", json!({"rows": [{"title": "4"}]}));
                Ok("You threw a 4".into())
            }
            _ => Err(format!("Dice cannot do {what}")),
        }
    }
}

fn main() {
    run(|app| Arc::new(Dice(app)));
}
```

### For an app that is already there

For a local HTTP app, the mod needs only `mod.json`. The host starts no program. In the [lamp](examples/lamp) example, `lamp.py` acts as the local app.

### Try it

```powershell
graphite-mods check .\dice
graphite-mods run .\dice
```

`check` validates the mod. `run` uses a test app to display messages and let you try the keys. Both leave your installed mods unchanged.

Copy the folder to `%LOCALAPPDATA%\Graphite\mods` on Windows or `~/.local/share/graphite/mods` on Linux. Apps with the host list the mod immediately, disabled by default.

## Publish a mod

1. Pack it. `--address` is where the zip will be:

   ```powershell
   graphite-mods pack .\dice --into .\out --address https://github.com/you/dice/releases/download/v1.0.0/dice.zip
   ```

2. Upload `dice.zip` unchanged, for example to a GitHub release. Apps reject modified files. To release an update, increase `version` and pack the mod again.
3. Add what is in `dice.json` to `mods` in [catalogue.json](catalogue.json) and open a pull request. If your mod raises notices, add `"notices"` to `shows`.

Apps can also download a mod directly from GitHub if the latest release includes its zip file.

## Put the host into an app

The app gives the host a description of itself and gets events back. Everything else is the same in each language.

In Rust:

```toml
graphite-mods = { git = "https://github.com/Project-Graphite/modules" }
```

```rust
use graphite_mods::{App, Host, Request};

let app = App {
    id: "desk".to_owned(),
    name: "Desk".to_owned(),
    version: "1.0.0".to_owned(),
    shows: vec!["keys".to_owned(), "widgets".to_owned()],
    ..App::default()
};
let host = Host::open(app, move |event| {
    let _ = to_my_thread.send(event);
})?;
host.send(Request::Start);
```

In C#, add [GraphiteMods.cs](bindings/GraphiteMods.cs) to the project and put `graphite_mods.dll`, from the [releases](https://github.com/Project-Graphite/modules/releases) of `mods`, beside the program. Requests and events are JSON:

```csharp
var mods = new Graphite.Mods(
    "{\"id\":\"desk\",\"name\":\"Desk\",\"version\":\"1.0.0\",\"shows\":[\"keys\",\"widgets\"]}",
    text => window.BeginInvoke(new Action(() => Heard(text))));
mods.Send("{\"do\":\"start\"}");
```

Any other language can use the [five functions](docs/standard.md#the-library) of the DLL.

What is left for the app:

1. **Draw a Mods page** from the `mods` event. It has everything, and comes again after every change.
2. **Ask before a mod is switched on.** Show what `asks` says, and in your own words what the mod wants from `for` and `more`. Then send `turn` with the `fingerprint` the person was shown.
3. **Say what is shown** with `shown`, each time that changes. Draw each `view` that comes.
4. **Answer** each `do` and `read` event with `done`. Every app does `open`, which opens a link, and `notify`. One with terminals of its own also names `terminal.run` in `acts`.
5. **Say what is new** with `topic`, but only for the topics in `wants`.
6. **Close** the host when the app closes. When the app is uninstalled, run `graphite-mods leave <app>` or send `leave`.

Events come on a thread of the host. Hand them to your own thread and don't wait for it there.

## Work on it

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo bench -p graphite-mods
```

The tests use a temporary folder, a local test server and a mock mod. They run offline, never touch your installed mods, and clean up any entries they write to Windows Credential Manager.

On Linux, secrets need `secret-tool`.

## Where it comes from

The format, the messages and much of the code grew in [Slate](https://github.com/Project-Graphite/slate), which had mods first. A `mod.json` for Slate 2.0 is valid here. The errors that name the field, and the fingerprint, come from [Lattice](https://github.com/Project-Graphite/lattice).

## Licence

[MIT](LICENSE)
