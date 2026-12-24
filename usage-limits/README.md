# graphite-usage-limits

Reads how much of a plan Claude Code, Codex and Antigravity say is used. Each reports it in a form of its own; this module turns all three into the same windows, so Lattice and Slate show the same names and numbers.

It takes JSON and gives back windows. Finding the file, running the command and asking a server stay with the app.

## What it reads

| Function | Takes | Where an app gets it |
| --- | --- | --- |
| `claude` | `cachedUsageUtilization.utilization` | `.claude.json` of the account |
| `codex` | `payload.rate_limits` | the newest line in `.codex/sessions` that has it |
| `antigravity` | the whole reply | `agy usage --output-format json` |

[samples](samples) holds one of each with made-up values. The tests read them, so an agent that changes its form needs a new sample and a change in one place.

A reading without limits gives an empty list. A window that lacks its length or its share is left out, and so is an Antigravity limit that is switched off.

## What it gives

| Field of `Window` | Meaning |
| --- | --- |
| `minutes` | How long the window is |
| `used_percent` | How much is used, from 0 to 100 |
| `resets_ms` | When it starts again, in milliseconds since 1970, if the agent says |
| `scope` | The models it counts, such as `Fable` or `Gemini`, or nothing for all of them |

`label` names a window, such as `5 hours` or `Week, Fable`. `used_at` gives what is used at a moment, which is 0 once the window has reset. A `Window` can be stored with serde.

`span` and `iso_ms` are the parts that name a length and read a time, for an app that has either from another source.

## Use it from Rust

```toml
graphite-usage-limits = { git = "https://github.com/Project-Graphite/modules", tag = "usage-limits/v0.1.0" }
```

```rust
let config: serde_json::Value = serde_json::from_slice(&std::fs::read(".claude.json")?)?;
for window in graphite_usage_limits::claude(&config["cachedUsageUtilization"]["utilization"]) {
    println!("{}: {}%", window.label(), window.used_percent);
}
```

## Licence

[MIT](LICENSE)
