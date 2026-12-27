# Agents

Shows the coding agents on your PC in any app that takes mods, such as [Duet](https://github.com/Project-Graphite/duet) on your phone.

You see what each agent is doing, answer when one asks, read what it said and send it the next message.

## What you need

[Beacon](https://github.com/Project-Graphite/beacon), [Lattice](https://github.com/Project-Graphite/lattice) or both, on the same PC.

| With | You get |
| --- | --- |
| Beacon | Requests to answer, conversations, and messages to Claude Code |
| Lattice | Messages to every agent that runs in it, a button to stop it, and your plan limits |

Lattice only lets the mod in while **Slate** or **Duet** is on there, under **Customise > Mods**.

## What it shows

- **Agents**, a page: what needs you, then what works, what finished and what is older. Your plan limits are at the bottom. From here you start a new agent, in a project your agents used lately. The agent and the project used last are already chosen.
- **A request**, with the short text Beacon makes of it, without passwords. When the agent wants more than that text says, a line tells you so. Beacon on your PC shows the rest.
- **Waiting agents**, a small widget: the first request with its buttons, and how many agents work.
- **A conversation**, when you open a session. The steps between two messages are folded into one line, and unfold when you tap it. The agent's thinking and what its tools returned stay on the PC.
- **A notice** for every request, while you are away from the PC.

One setting, off at first: **Tell me when an agent finishes**. It also tells you when one fails or gets stuck.

## What it does on your PC

It sends your answers and messages to Beacon or Lattice. An agent that finished outside Lattice goes on in a new window, and so does a new one when Lattice is closed.

A message you send while the program it goes to is closed waits in the app, and goes out when that program runs again.

It never starts an agent in a folder your agents have not used, and it refuses a message that starts with `!`, because agents run that as a command.

## For other mods

| Name | What |
| --- | --- |
| Topic `agents/sessions` | A list with `id`, `title`, `agent`, `folder`, `state` and `waiting` for each session |
| Act `agents/message` | Sends `text` to `session`, the `id` from the list |

## Work on it

```powershell
cargo test
```

The tests bring their own Beacon, Lattice and agent, so they never touch yours.

## Licence

[MIT](LICENSE)
