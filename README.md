# modules

Parts that several Project Graphite apps share. Each folder is one module with its own README, version and releases, so an app takes only the module it needs.

| Module | What it is | Used by |
| --- | --- | --- |
| [notifications](notifications) | The notification cards every Graphite app shows on Windows, instead of Windows' own | Beacon, Duet, Lattice, Slate |
| [usage-limits](usage-limits) | Reads the plan limits that Claude Code, Codex and Antigravity report, in one form | Lattice, Slate |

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
