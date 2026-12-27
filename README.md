<p align="center"><img src=".images/icon.png" width="96" alt="modules"></p>

<h1 align="center">modules</h1>

<p align="center">Shared libraries and tools for Project Graphite apps.</p>

<p align="center">
  <img src="notifications/.images/cards.png" width="560" alt="Three notification cards from three apps: a finished recording, a permission request with Allow and Deny, and an incoming call">
</p>

Beacon, Duet, Lattice and Slate share the same Windows notification cards. Lattice and Slate also use the same code to display coding agents' plan usage.

Each folder is one module with its own README and version, so an app takes only the module it needs. `notifications` and `mods` also have releases to download.

| Module | What it is | Used by |
| --- | --- | --- |
| [notifications](notifications) | Custom Windows overlay notification cards shared by Graphite apps | Beacon, Duet, Lattice, Slate |
| [usage-limits](usage-limits) | Parses plan usage limits from Claude Code, Codex and Antigravity into one format | Lattice, Slate |
| [mods](mods) | Shared mod runtime, Rust SDK, CLI and mod catalogue for Graphite apps | Duet, Lattice |
| [understanding](understanding) | On-device Android service for matching voice commands, skills and images | Slate |

## Add a module

1. Put it in a folder of its own, with a README, a LICENSE and everything it needs to build. A module does not reach into another one's folder.
2. Give it a job in [quality.yml](.github/workflows/quality.yml) and, when it has files to download, one in [release.yml](.github/workflows/release.yml).
3. Add it to the table above.

## Release a module

Set the version in the module and push an annotated tag named `<module>/v<version>`. The tag's message becomes the release notes.

```powershell
git tag -a notifications/v0.1.0 --cleanup=whitespace -F notes.md; git push origin notifications/v0.1.0
```

## Licence

[MIT](LICENSE)
