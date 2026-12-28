# The mods standard, version 1

This standard defines how mods, apps and the host communicate. Start with the [README](../README.md) to write a mod or integrate the host.

- A **mod** is a folder with a `mod.json`.
- The **app** is the program it is plugged into.
- The **host** is the library `graphite-mods` inside the app.
- The **person** uses the app.

A mod can run **a program** through the host (`run`) or connect to **a local app** over HTTP (`address`). Choose one. A mod with neither can use only `for`.

The library forwards unfamiliar fields, messages, requests and questions. Apps and mods can agree on extensions without updating the library.

1. [mod.json](#modjson)
2. [Where things are](#where-things-are)
3. [On, off and consent](#on-off-and-consent)
4. [A program](#a-program)
5. [An app over HTTP](#an-app-over-http)
6. [Views and notices](#views-and-notices)
7. [Kept texts](#kept-texts)
8. [The library](#the-library)
9. [The catalogue](#the-catalogue)
10. [When something built in becomes a mod](#when-something-built-in-becomes-a-mod)
11. [The command line](#the-command-line)
12. [Limits](#limits)
13. [Speed](#speed)

## mod.json

| Field | Meaning |
| --- | --- |
| `name`, `about` | Needed. `about` is one plain sentence |
| `version` | `1.2.3`. Required for mods downloaded from a catalogue or GitHub |
| `author`, `help` | `help` is a sentence above the settings |
| `homepage`, `get` | Start with `https://`. `get` is where the app the mod talks to comes from |
| `icon` | The name of an icon. The app draws it |
| `platforms` | `windows`, `linux` or both. `["windows"]` when left out |
| `run`, `arguments` | The program: a file in the folder itself, without a path, and what it gets |
| `with` | A program from the PATH that runs the file, such as `python`. Not found: the state is `absent` with the words "Needs python" |
| `starts` | `on`, also when left out: it runs while the mod is on. `shown`: see [A program](#a-program) |
| `once` | `true` when it may run in one app at a time. The next app says "Already enabled in Desk. Disable it there first" |
| `address`, `state`, `press` | See [An app over HTTP](#an-app-over-http) |
| `keys` | What can be pressed, see below |
| `widgets` | What can be shown. Only with `run` |
| `settings` | What the app asks for. Only with `run` |
| `reads`, `does` | Topics it reads and acts it does. `"*"` is everything of the app. Those of another mod are written `other/topic` |
| `needs` | Those of `reads` and `does` without which it is useless. When the app does not have one, the state is `unfit` |
| `offers` | `{"topics": [{"id", "about"}], "acts": [{"id", "about"}]}`: what other mods may read and do |
| `for` | `{"<app>": {…}}`: extras for one app. Each app gets its own part, unread |

Every other field at the top goes to the app unread, as `more`. It is no error, so a newer mod runs in an older app. `graphite-mods check` names it, because it may be a typing mistake.

A name in `reads` and `does` covers its family: `session` allows `session.say` and `session.show`, and the person is shown both. `"*"` does not cover other mods.

| `keys` | Meaning |
| --- | --- |
| `id` | Lowercase letters, digits and hyphens |
| `title`, `icon` | What is on the key |
| `on` | The name in the state that is `true` while the key is on |
| `title_on`, `say` | Another title while it is on, and what a person calls it. Both need `on` |
| `tile` | `true` for the one key that may be a widget action or a quick settings tile |

| `widgets` | Meaning |
| --- | --- |
| `id`, `name` | Needed |
| `about`, `icon`, `width`, `height` | For the place where the person picks it |
| `filters` | A list of `key`, `title`, `all` (the name of no choice) and `choices`, pairs of value and name. The app hides rows whose `of` says something else |
| `page` | `true` when it wants a page of its own: a tab in an app that has tabs. Where there is room, what a line opens is beside the list |

| `settings` | Meaning |
| --- | --- |
| `key`, `title` | Needed |
| `ask` | `text`, also when left out, `secret`, `switch` or `lines` |
| `hint` | An example |
| `needed` | The mod is not started before it is filled in |

## Where things are

`%LOCALAPPDATA%\Graphite\mods`, on Linux `$XDG_DATA_HOME/graphite/mods` or `~/.local/share/graphite/mods`. The variable `GRAPHITE_MODS` moves it.

| Place | What |
| --- | --- |
| `<id>\mod.json` | A mod the person put there: a personal mod |
| `.got\<id>\<version>\` | Downloaded mod. Each version has a separate folder |
| `.got\<id>\got.json` | Which version counts, its source and its SHA-256 |
| `.data\<source>\<id>\` | What the mod keeps. An update does not touch it |
| `.settings\<source>\<id>.json` | Its settings, the same in every app |
| `.apps\<app>.json` | Which mods are on in that app, and what the person agreed to |
| `.apps\<app>.sent` | The names of [kept texts](#kept-texts) |
| `.catalogues\<source>.json` | The last catalogue that was read |
| `.parts\` | What is being downloaded |

A `secret` is stored in Windows Credential Manager or the Linux keyring through `secret-tool`. The settings file stores only a number that must match the one saved with the secret.

This prevents reuse of older secrets. If the secret is missing, the mod asks for it before starting.

The **source** is `personal`, a catalogue `id` or `github.<owner>.<repo>`. The host keeps settings, secrets, data and consent separate for each source and id, even when two mods share a name.

Use lowercase letters, digits and hyphens for an `id`. For duplicate ids, personal mods take precedence over downloaded mods.

An app can also specify one legacy folder. Its mods count as personal, but personal mods in the shared folder take precedence.

**Several apps at once.** Each writer locks the file, reads it again, updates its own fields and replaces the file. Hosts watch the folder and apply changes to running mods immediately.

**An update.** The host installs the new version alongside the old one and updates `got.json`. Each host closes the old program's standard input without sending `off`, then starts the new version if consent still applies.

The host deletes unused versions once no app runs them. It cleans up files left by a crash at the next start.

## On, off and consent

Enable each mod separately in each app. Mods are off by default.

The `mods` event includes `asks`, a description of what the mod runs, reads and does. The app displays it with its interpretation of `for` and `more`, then returns the `fingerprint` with `turn`. The host rejects outdated fingerprints.

| Kind | What the fingerprint is taken from |
| --- | --- |
| Personal | Every file in the folder. A folder called `.git` is left out |
| Downloaded | Source, `run`, `arguments`, `with`, `address`, `reads`, `does`, secret names, `more` and the app's `for` entry |

If the fingerprint changes, the mod stays off until the user approves it again. Personal mods appear immediately with an empty `fingerprint` and cannot run until the host finishes reading their files.

At startup and after folder changes, the host reads the contents of linked files. For linked folders, only the target path counts.

A disabled mod has no running process, requests or timers.

When you disable a mod, the host sends `off`, starting the program if necessary. The host reports errors and timeouts through `said` and disables the mod either way.

**Remove** disables the mod in this app. If `off` fails, removal pauses. Send `remove` again to proceed anyway.

- Downloaded mods are deleted only when no other app has them enabled.
- Personal mods stay in place. The response includes the folder path.
- Data, settings and secrets are deleted only with `data` and only when no other app has the mod enabled.

**Leaving.** On uninstall, `leave` or `graphite-mods leave <app>` disables the app's mods and removes its records from the shared folder. It deletes downloaded mods only if no other app has them enabled.

## A program

The host starts the program in the mod's folder. Standard input and output carry one UTF-8 JSON object per line. Standard error goes to the app's log.

When the app closes or the mod is disabled, the host stops the program and its child processes. The program should exit when standard input closes. The host stops it if it takes too long.

After a crash, the host retries automatically. The delay starts at 1 second and doubles up to 60 seconds.

With `"starts": "shown"`, the program runs while a widget, key or view is visible, a request is active or another mod watches a topic. It stops 10 seconds after all three conditions end.

**Processes that stay open.** To keep a terminal or another program running after a mod exits, launch it separately. On Windows, the host's job object allows `CREATE_BREAKAWAY_FROM_JOB`. On Linux, start a separate session. Other child processes exit with the mod.

The host sets `PYTHONDONTWRITEBYTECODE`, so that Python writes no files into the mod's folder and the fingerprint stays the same.

### The host says

| Message | When |
| --- | --- |
| `{"t": "hello", "api": 1, …}` | First, see below |
| `{"t": "settings", "settings": {…}}` | They changed |
| `{"t": "shown", "widgets", "keys", "banners", "open", "topics"}` | What is shown now, again after each change |
| `{"t": "topic", "topic", "value"}` | A topic it watches |
| `{"t": "ask", "id", "what", …}` | Something that wants an answer |
| `{"t": "answer", "id", "value"}` or `"error"` | To what the mod asked for |
| `{"t": "refused", "why", "widget" or "with"}` | A view was too long and is not shown |

The `hello` message includes these fields.

- `app` contains `id`, `name` and `version`. The mod can store data in `folder`.
- `settings` and `language` describe the configuration.
- `topics` and `acts` list what the mod requested and the app provides.
- `shows` lists supported interfaces from `keys`, `widgets`, `pages` and `notices`.
- `limits` includes `view`, the maximum view size in bytes.
- `carried` applies to [a mod that replaces something built in](#when-something-built-in-becomes-a-mod).

Apps can add their own fields.

In `shown`, `widgets` and `keys` are the mod's own ids, and `banners` is `true` while a notice would reach the person. `open` has the `with` of each view that is open. `topics` are those of the mod's own topics that another mod watches now, so it need not keep the others fresh.

### The mod says

| Message | Meaning |
| --- | --- |
| `{"t": "answer", "id", "value"}` or `"error"` | To an `ask`. An error is shown to the person as it is |
| `{"t": "show", "widget", "view"}` | What a widget shows |
| `{"t": "show", "with", "view"}` | The new content of a view that is open |
| `{"t": "asking", "asking": [notice, …]}` | Every notice that waits now |
| `{"t": "state", "state": {"Lamp": true}}` | What `on` in `keys` names |
| `{"t": "watch", "topics": {"notes": 1000}}` | Every topic to hear about, with how often in milliseconds. The last value comes at once when it is known |
| `{"t": "read", "id", "topics", "fresh"}` | Read topics once. The answer is `{"values", "off"}`. `off` says why a topic is not there |
| `{"t": "do", "id", "do": {"act", …}}` | Do something in the app, or in another mod |
| `{"t": "topic", "topic", "value"}` | News on a topic it offers |

Any other message goes to the app: as a `do` event when it has an `id`, and the app's answer comes back, otherwise as an `other` event.

### What it is asked

| `what` | With | Answer |
| --- | --- | --- |
| `check` | | How it stands, in a sentence, or what is wrong |
| `key` | `key`, `on` | A sentence for the person, or `null` |
| `open` | `with`, `on` | The view of a sheet |
| `press` | `with`, `on`, `text` from a `write` row, `chosen` from a `choose` row | A sentence, `null` or `{"say", "view", "close"}` |
| `do` | `act`, `from` and the rest | What the other mod asked for |
| `off` | | The mod is switched off or removed. It puts back what it changed on this PC |

`on` is `pc` or `device`, for where the person is. An app can ask for more, and a mod answers an error to a `what` it does not know. The host asks `check` after the mod is switched on and after its settings change. An error gives the state `setup`.

### Between mods

A mod named `dice` publishes `last` with `{"t": "topic", "topic": "last", …}`. Other mods subscribe to `dice/last` and receive updates under that name.

An action such as `{"act": "dice/throw", …}` reaches the target as an `ask` with `what: "do"`, `act: "throw"` and `from` set to the caller's id. The host reserves `id`, `t`, `what` and `from`. A mod cannot call itself.

## An app over HTTP

| Field | Meaning |
| --- | --- |
| `address` | `http://localhost:` or `http://127.0.0.1:` and a port |
| `state` | A path. `GET` returns an object with what `on` in `keys` names |
| `press` | A path. `POST` gets the key's `id` as plain text and returns `{"Say": "…"}` or `{"Error": "…"}` |

The host reads state once a second while a mod key is visible, after each press or `check`, when the mod is enabled and at app startup. It sends no other state requests.

No response sets the state to `absent`. A `404` response indicates that the app needs an update.

## Views and notices

A view is JSON. The app draws every row it knows and leaves out the others. There is no HTML and there are no pictures, only names of icons.

| A view | Meaning |
| --- | --- |
| `title`, `note` | Above the rows |
| `rows`, `buttons` | The content |
| `empty`, `problem` | Shown when there are no rows, and instead of the rows |
| `now` | `true` while something is going on |
| `again` | Ask for this sheet again after so many milliseconds |
| `earlier` | The `with` that opens the rows before these. The app puts them above and keeps the place |
| `about` | A name of what it is about, such as `session/4f2c`. An app raises no notice about what is open |

| A row | Fields |
| --- | --- |
| Heading | `head`, `note` |
| Line | `title`, `sub`, `note`, `value`, `icon`, `tone` (`good`, `accent`, `danger`, `muted`), `bar` from 0 to 1 with a `mark`, `open`, `press`, `buttons` |
| Text | `text`, `as` (`plain`, `quiet`, `markdown`, `code`, `diff`), and `from` (`person` or `other`) for one side of a conversation |
| Numbers | `numbers`: a list of `name` and `value` |
| Bars | `bars`: a list of `name`, `value`, `said` and `open` |
| Something to write | `write`: `hint`, `lines`, `send`, `press`. On the row beside it `most`, the most characters, and `keep`, see [Kept texts](#kept-texts), with `about` |
| Something to choose | `choose`: `id`, `many`, `from` (a list of `id`, `title`, `sub`) and `own`. On the row beside it `chosen`, the ids chosen at first |

Any row can have `id`, its name in this view, so that an app can keep its place and send a device only what changed, and `of`, what a filter compares. A line can have two more:

- `at` gives the event time in milliseconds since 1970. The app displays the elapsed time and updates it automatically.
- `here`: `true` when what its `open` shows unfolds below the line, or the `id` of another row, whose place it takes while it is unfolded.

`open` and `press` are any JSON. It comes back as `with`.

| A button | Meaning |
| --- | --- |
| `title`, `icon` | What is on it |
| `press` or `open` | What it does |
| `strong`, `danger` | How it looks |
| `hold`, `confirm` | It has to be held, or asks this question first |
| `guarded` | The device has to be unlocked first |
| `write` | Only in a notice: `{"hint", "send"}`. The answer is typed in the notice and comes back as `text` |

| A notice | Meaning |
| --- | --- |
| `id`, `title`, `text`, `icon`, `open`, `buttons` | The content |
| `until` | It goes away then, in milliseconds since 1970 |
| `quiet` | No sound |
| `about` | As in a view |
| `away` | Only while nobody uses this PC |
| `at` | When it happened. With `away`, an app leaves it out when the person used the PC after that |

Use the same `id` to update a notice silently. If the user dismissed it, the app keeps it closed.

`graphite-mods run` names every field that is not in these tables. The library itself reads none of them: it compares a view with the last one, holds back all but the newest and hands it on.

**Oversized views.** When a view exceeds `view`, the app receives `{"problem": "Too long to show here"}` and the mod receives `refused`. This includes responses to `open` and `press`. Use `earlier` to split long content into parts.

**View updates.** The app receives the latest view for each location up to 30 times per second. The host skips widgets missing from `mod.json` and views whose `with` is no longer open.

## Kept texts

A `press` can include `once`, a random message id generated by the device. The host uses it to prevent duplicate delivery.

- The host records the id before contacting the mod, then saves the response.
- A repeated id returns the saved response or waits for the pending one.
- If the id remains but the response is missing or expired, the host returns `{"unsure": true}` without resending. The user decides whether to retry.
- If the host cannot reach the mod, it returns an error and releases the id for reuse.

A mod that cannot accept a message yet can reply with `{"later": "Desk isn't running on your PC."}`. Only a `press` with `once` supports this because the app needs to retain the message.

The host forgets the id. The app retries with the same id after the next view, at least 5 seconds after the last attempt.

The names belong to one app. Two running copies of the same app do not see each other's.

## The library

In Rust, use `Host::open(App, impl Fn(Event) + Send + Sync)`, `host.send(Request)` and `host.ask(id, Request)`. For JSON requests, use `host.send_json(text)`.

Use `any_on(&root()?, "desk")` to check for enabled mods without creating a folder or starting the host. Other languages use the C interface, which represents the same types as JSON.

```c
typedef void (*graphite_mods_heard)(const char *event, void *with);
void *graphite_mods_open(const char *app, graphite_mods_heard heard, void *with);
uint8_t graphite_mods_send(void *host, const char *request);
void graphite_mods_close(void *host);
uint32_t graphite_mods_api(void);
```

- `cdecl`, UTF-8 ended by a zero. `uint8_t` is 0 or 1. `graphite_mods_api` returns 1.
- `open` returns null if the app description is invalid or the folder is inaccessible.
- `event` is valid only during the call. `heard` and `with` stay alive until `close` returned.
- No event comes before the request `start`.
- The host delivers events in order on one thread. Slow apps receive only the latest `mods`, `notices`, `wants`, `lights` and `view` events. Events before a response stay before it.
- `send` queues the request and returns immediately. Call it from any thread, including inside `heard`. It returns 0 for invalid requests or after `close` begins.
- Call `close` once, outside `heard`, after all other threads finish calling `send`. The C# binding handles this.
- `close` stops the programs, waits up to 5 seconds for them, waits for any active `heard` callback and frees the handle. If you forward events to another thread, never wait for that thread inside `heard`.
- On Windows, mods inherit app handles marked as inheritable, including .NET Framework sockets. Clear the flag on each socket with `SetHandleInformation(socket, HANDLE_FLAG_INHERIT, 0)` so a mod cannot keep a port open after the app closes the socket.

### The app

| Field | Meaning |
| --- | --- |
| `id` | Required. Lowercase letters, digits and hyphens |
| `name`, `version` | For the person and for the mods |
| `shows` | Some of `keys`, `widgets`, `pages`, `notices` |
| `topics`, `acts` | What it has for mods: lists of `{"id", "about"}`. `about` is shown when the person is asked |
| `older_folder` | A folder with mods from before |
| `catalogues` | A list of `{"id", "name", "address"}`. The one of [the catalogue](#the-catalogue) when left out |
| `github` | Where GitHub's interface is. `https://api.github.com` when left out |
| `had` | See [When something built in becomes a mod](#when-something-built-in-becomes-a-mod) |
| `limits` | Changes to [the limits](#limits) |
| `hello` | Fields of its own for the `hello` of every mod |
| `language` | `en` when left out |

Every app has three acts without naming them:

| Act | With | What happens |
| --- | --- | --- |
| `open` | `link`: `https://`, or a page of a program on this PC, `http://localhost:` or `http://127.0.0.1:` and a port | The page opens in the app, or in the browser |
| `notify` | `title`, `text` | A notification |
| `terminal.run` | `folder`, a whole path, `run`, a list with the program and its arguments, and `title`, the name of the tab | The program runs in a terminal the person sees and can type in |

The host sends `do` events for these actions. It forwards `terminal.run` only if the app lists it in `acts`. Otherwise the host opens a terminal window, using `xdg-terminal-exec` or `x-terminal-emulator` on Linux.

The host runs the program directly without a shell. Specify a name on PATH or a path, which can be relative to `folder`. The program keeps running if the mod or app exits. Its window closes when the program exits.

### Requests

Each has `do`. With an `id` it gets an `answer` event with `value` or `error`.

| `do` | With | Answer |
| --- | --- | --- |
| `start` | Once, first | `null` |
| `turn` | `mod`, `on`, `agreed` (the fingerprint the person was shown) | `null` |
| `settings` | `mod`, `values`. `null` clears one | `null` |
| `check` | `mod` | A sentence |
| `remove` | `mod`, `data` | `{"gone", "on_in"}`, for a personal mod `{"gone": false, "folder"}` |
| `look` | `fresh` | `null`, at once. With `fresh` when the catalogues are read |
| `find` | `link`: a GitHub address or `owner/repo` | A catalogue entry with `source` and a `ticket` |
| `get` | `mod` and `source`, or `ticket`, and `replace` | `null` when it is there, off |
| `update` | `mod` | `null` when the new version is there |
| `cancel` | `mod` | `null`. Stops a `get` or an `update`, unless its last step has begun. The next `mods` event tells |
| `shown` | `widgets` and `keys` (`["dice/last"]`), `notices`, `open` (`[{"mod", "with"}]`) | `null` |
| `key`, `open`, `press` | `mod`, `key` or `with`, and `text`, `chosen`, `on`, `once` | What the mod answers |
| `ask` | `mod`, `what` and the rest | What the mod answers |
| `tell` | `mod`, `path`, `text`: a text to an app over HTTP, on a path its `mod.json` names. Without `text` the path is read | What the app answers |
| `topic` | `topic`, `value` | `null` |
| `done` | The `id` of a `do` or `read` event, with `value` or `error`. For `read` the value is `{"values", "off"}` | None |
| `leave` | | `null` when it is done |

A request the host does not know goes to the `mod` it names, as an `ask` with that name.

### Events

| `e` | With |
| --- | --- |
| `answer` | `id`, `value` or `error` |
| `mods` | `mods`, `offers` and `taken`: everything, whole, after every change |
| `view` | `mod`, `view` and `widget` or `with` |
| `notices` | `notices`: all that wait, each with `mod` |
| `lights` | `mod`, `keys` (which are on) and `state` (as the mod said it) |
| `wants` | `topics`: what mods watch now, with how often in milliseconds. Empty means the app can stop reading |
| `do` | `id`, `mod`, `act` and the rest, or `t` and the rest for a message the host does not know. Answer with `done`. In this JSON the rest cannot have a field called `e`, `id`, `mod` or `act`, so an app that uses the DLL names the fields of its own acts something else |
| `read` | `id`, `mod`, `topics`, `fresh`. Answer with `done` |
| `said` | `mod`, `text`, `bad`: something for the person outside an answer |
| `log` | `text` |
| `other` | `mod` and the message, when the host does not know it and it wants no answer |

The host has checked `do` and `read` against `mod.json` before they come.

One of `mods`:

| Field | Meaning |
| --- | --- |
| `id`, `name`, `about`, `version`, `author`, `icon`, `homepage`, `get`, `help`, `keys`, `widgets` | From `mod.json` |
| `kind`, `source`, `folder` | `personal` or `got`, whose it is, and where |
| `on`, `agreed`, `fingerprint` | See [On, off and consent](#on-off-and-consent) |
| `state`, `words` | How it stands, and that in one sentence |
| `settings` | From `mod.json`, each with its `value`. A secret has `set` instead |
| `asks` | `runs`, `reads` and `does`, in words |
| `newer` | Available version or `null` |
| `for`, `more` | The part for this app, and the fields the host does not know |

| `state` | Meaning |
| --- | --- |
| `off` | Switched off, or changed since the person agreed |
| `starting` | The mod is starting |
| `ready` | It works |
| `setup` | A setting is missing, or its `check` says what is wrong |
| `absent` | Something it needs is not there: a program, an app or another mod |
| `trouble` | It crashed, runs in another app or its `mod.json` is wrong |
| `unfit` | It does not work with this app or this system |

Each entry in `offers` includes its catalogue fields plus `source`, `here` (installed version or `null`), `getting` (download progress from 0 to 1 or `null`), `fits` and `why` (incompatibility or replacement details).

## The catalogue

`https://raw.githubusercontent.com/Project-Graphite/modules/main/mods/catalogue.json`, with the id `graphite`. An app can name others.

```json
{ "format": 1, "mods": [{
  "id": "dice", "name": "Dice", "about": "Throws a die and shows the result", "icon": "sparkle",
  "version": "1.0.0", "author": "Project Graphite", "homepage": "https://…", "platforms": ["windows", "linux"],
  "address": "https://…/dice.zip", "sha256": "…", "size": 1163,
  "asks": { "runs": true, "reads": [], "does": [], "secrets": [] }, "needs": [], "shows": ["keys", "widgets"]
}] }
```

It is read when the app sends `look`, when a mod that replaces something built in is awaited, and once a day while a mod from it is on. The last one is kept and shown at once.

The host downloads and installs a mod in these steps.

1. Downloads use HTTPS, including after redirects. Interrupted downloads resume where they stopped.
2. The file size and SHA-256 must match the catalogue entry.
3. The host extracts the zip into a new folder and counts bytes as it writes. It rejects paths outside the folder, links, names that conflict on Windows, invalid Windows names or characters, names ending in a dot or space, paths over 260 characters and archives over the file or byte limits.
4. `mod.json` must be valid, match the listed version and request only permissions listed in `asks`.
5. The host installs the mod and leaves it disabled.

A file that changed without a new version goes into a folder `<version>-2`.

Updates are manual. Check `newer` for an available version.

**From GitHub.** `find` checks the latest release for `<id>.zip`. If several zip files exist, it selects the one named after the repository. The host uses GitHub's SHA-256 checksum and issues a `ticket` for that exact file.

After `get`, the repository acts as a single-mod catalogue supporting `newer` and `update`.

Only one downloaded mod can use a given id. Switching sources requires `replace`. A download can never replace a personal mod with the same id.

## When something built in becomes a mod

The app names in `had` what the person had on: `[{"mod": "dice", "name": "Dice", "settings": {…}, "carried": {…}}]`. The host

- writes it down and names it in `taken`, in every `mods` event. The app then forgets its old setting,
- gets the mod from the first catalogue of the app and switches it on without a question,
- fills in `settings` before that, except what the mod already has. Until then they are kept as plain text, so never put a secret in them,
- lists it until then with the state `starting` and the words "Dice is now a mod. Installing...",
- gives it `carried` in `hello` until it has answered or shown something. The person's own mod with that id gets it too, once the person has switched it on.

The host retries when offline. If a different source already supplies that id, the host leaves the mod disabled. This migration runs once, so removing the mod is permanent until you reinstall it.

`{"mod": "lamp", "personal": true}` keeps a mod on that was on before. That works only for an app over HTTP in the app's older folder, without `for`. Any other has to be switched on again.

## The command line

| Command | Does |
| --- | --- |
| `graphite-mods check <folder>` | Validates a mod folder and `mod.json` |
| `graphite-mods run <folder>` | Runs the mod in an isolated interactive test harness, printing events and accepting commands from stdin |
| `graphite-mods pack <folder> --into <folder>` | Writes `<id>.zip` and `<id>.json` for the catalogue. `--address <https://…>` sets the download URL. Dotfiles and dot-folders are excluded |
| `graphite-mods leave <app>` | Removes an app's registration from the shared mods folder |

## Limits

An app changes one with `limits`, such as `{"limits": {"view": 200000}}`. Times are in milliseconds. A test compares this table with the code.

| Name | Limit | Default |
| --- | --- | --- |
| `line` | A line between the host and a mod | 8388608 bytes (8 MB) |
| `view` | Maximum view size. Set this to the size the app can forward | 1048576 bytes (1 MB) |
| `answer` | Time to wait for a mod to respond | 15000 ms (15 s) |
| `off` | Time allowed for a disabled mod to undo its changes and exit | 5000 ms (5 s) |
| `start` | Startup timeout before a key press fails | 3000 ms (3 s) |
| `close` | Time to wait for programs to exit when the host closes | 5000 ms (5 s) |
| `pause_first` | Initial retry delay. The delay doubles after each failure | 1000 ms (1 s) |
| `pause_longest` | Maximum retry delay | 60000 ms (60 s) |
| `pause_reset` | Runtime needed to reset the retry delay to its initial value | 60000 ms (60 s) |
| `unread` | Unread lines before the host pauses topic delivery or mods wait for the host | 256 |
| `deaf` | Unread lines before the host stops a mod that keeps requesting data without reading replies | 4096 |
| `views` | Views per widget per second. The latest view is always delivered | 30 |
| `linger` | Delay before stopping a mod with `starts: shown` after its last visible item disappears | 10000 ms (10 s) |
| `away` | Inactivity period before the app treats the user as away for notices with `away` | 120000 ms (120 s) |
| `files` | Maximum files per zip | 2000 |
| `bytes` | Maximum total uncompressed size of a zip | 4294967296 bytes (4 GB) |
| `kept` | Responses saved for messages with `once` | 200 |
| `kept_for` | How long the host keeps each response | 86400000 ms (1 day) |
| `names` | Message ids retained after the corresponding responses expire | 5000 |
| `catalogue_again` | Catalogue refresh interval while a mod from that catalogue is enabled | 86400000 ms (1 day) |
| `page` | Maximum size of a catalogue, GitHub response or local app HTTP response | 8388608 bytes (8 MB) |
| `state` | Timeout for an HTTP state request | 1000 ms (1 s) |
| `state_every` | State polling interval while a key is visible | 1000 ms (1 s) |
| `idle` | Time without download progress before retrying | 30000 ms (30 s) |
| `redirects` | Maximum redirects per request | 5 |
| `tries` | Consecutive download attempts without progress | 10 |
| `progress` | Interval between download progress reports | 250 ms |
| `settle` | Delay before processing a batch of changes in the mods folder | 100 ms |
| `busy` | How long to retry access to a folder held by another program | 6000 ms (6 s) |
| `log` | Maximum characters per mod log line | 400 |

## Speed

`cargo bench -p graphite-mods` measures these and fails at three times the limit, so that a slow machine is no failure.

| What | At most |
| --- | --- |
| `open` and `start` with 20 mods, until the first `mods` event. The files of personal mods are read after that | 30 ms |
| A `press` to a mod that answers at once, and back, 95 of 100 | 5 ms |
| Processor time in 60 quiet seconds, with one mod on and nothing shown | 10 ms |
| 10,000 views a second from a mod | 30 a second reach the app, the newest last, and memory stays level |
| Memory the library adds with no mod on | 10 MB |

The host watches the folder and reads the pipe when data arrives. It polls HTTP state only while a key is visible.
