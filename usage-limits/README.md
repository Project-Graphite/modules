# graphite-usage-limits

Converts plan usage from Claude Code, Codex and Antigravity into a common format so Lattice and Slate show consistent names and numbers.

The module converts JSON into usage windows. Your app reads the file, runs the command or queries the server.

## What it reads

| Function | Takes | Where an app gets it |
| --- | --- | --- |
| `claude` | `cachedUsageUtilization.utilization` | `.claude.json` of the account |
| `codex` | `payload.rate_limits` | the newest line in `.codex/sessions` that has it |
| `antigravity` | the whole reply | `agy usage --output-format json` |

[samples](samples) contains anonymized example payloads for each agent. The tests read them, so an agent that changes its form needs a new sample and a change in one place.

The module returns an empty list if no limits are available. It skips windows missing a duration or usage share and ignores disabled Antigravity limits.

## What it gives

| Field of `Window` | Meaning |
| --- | --- |
| `minutes` | How long the window is |
| `used_percent` | How much is used, from 0 to 100 |
| `resets_ms` | Reset time in milliseconds since 1970, if reported |
| `scope` | Models covered, such as `Fable` or `Gemini`. Empty means all models |

`label` names a window, such as `5 hours` or `Week, Fable`. `used_at` gives what is used at a moment, which is 0 once the window has reset. A `Window` can be stored with serde.

`span` and `iso_ms` are the parts that name a length and read a time, for an app that has either from another source.

## Use it from Rust

```toml
graphite-usage-limits = { git = "https://github.com/Project-Graphite/modules" }
```

```rust
let config: serde_json::Value = serde_json::from_slice(&std::fs::read(".claude.json")?)?;
for window in graphite_usage_limits::claude(&config["cachedUsageUtilization"]["utilization"]) {
    println!("{}: {}%", window.label(), window.used_percent);
}
```

## Licence

[MIT](LICENSE)
