<p align="center"><img src=".images/icon.png" width="96" alt="modules"></p>

<h1 align="center">modules</h1>

<p align="center">Parts that several Graphite apps share, so I only have to get each one right once.</p>

<p align="center">
  <img src="notifications/.images/cards.png" width="560" alt="Three notification cards from three apps: a finished recording, a permission request with Allow and Deny, and an incoming call">
</p>

Beacon, Duet, Lattice and Slate all need to get my attention now and then. I didn't want to use Windows' own
notifications for that, and I didn't want to build the same card four times either. So they share one, and it lives
here. So does the code that reads how much of my plan each coding agent has left, because Lattice and Slate both wanted
to know.

Each folder is one module with its own README and version, so an app takes only the module it needs. `notifications` and `mods` also have releases to download.

| Module | What it is | Used by |
| --- | --- | --- |
| [notifications](notifications) | The notification cards every Graphite app shows on Windows, instead of Windows' own | Beacon, Duet, Lattice, Slate |
| [usage-limits](usage-limits) | Reads the plan limits that Claude Code, Codex and Antigravity report, in one form | Lattice, Slate |
| [mods](mods) | One way for every Graphite app to take mods: the library that runs them, a kit to write them and the list to get them from | Duet, Lattice |
| [understanding](understanding) | An Android app that tells other programs what a sentence or a picture means, without a server | Slate |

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
