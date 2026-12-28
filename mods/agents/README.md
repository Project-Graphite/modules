# Agents

View coding agents running on your PC in apps that support mods, including [Duet](https://github.com/Project-Graphite/duet) on your phone.

Check progress, answer requests, read conversations and send follow-up messages.

## What you need

[Beacon](https://github.com/Project-Graphite/beacon), [Lattice](https://github.com/Project-Graphite/lattice) or both, on the same PC.

| With | You get |
| --- | --- |
| Beacon | Requests to answer, conversations, and messages to Claude Code |
| Lattice | Messages to every agent that runs in it, a button to stop it, and your plan limits |

In Lattice, enable **Slate** or **Duet** under **Customise > Mods** to allow access.

## What it shows

- **Agents** lists sessions that need your input first, followed by working, finished and earlier sessions. Check plan limits at the bottom or start an agent in a recent project. The last agent and project are preselected.
- **A request** shows Beacon's summary without passwords. If the summary omits details, a message directs you to the full request in Beacon on your PC.
- **Waiting agents** shows the first request, its response buttons and the number of working agents.
- **A conversation** opens when you select a session. Tap the summary between messages to expand the steps. Agent reasoning and tool results stay on your PC.
- **A notice** for every request, while you are away from the PC.

**Tell me when an agent finishes** also alerts you when an agent fails or gets stuck. It is off by default.

## What it does on your PC

It sends your answers and messages to Beacon or Lattice. An agent that finished outside Lattice goes on in a new window, and so does a new one when Lattice is closed.

If Beacon or Lattice is closed, the app queues your message until the relevant program starts again.

You can start agents only in folders they have used before. Messages starting with `!` are blocked because agents treat them as commands.

## For other mods

| Name | What |
| --- | --- |
| Topic `agents/sessions` | A list with `id`, `title`, `agent`, `folder`, `state` and `waiting` for each session |
| Act `agents/message` | Sends `text` to `session`, the `id` from the list |

## Work on it

```powershell
cargo test
```

The tests use mock Beacon, Lattice and agent processes, so they never affect your real sessions.

## Licence

[MIT](LICENSE)
