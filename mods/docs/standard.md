# The mods standard, version 1

What a mod, an app and the host between them say to each other, as this folder has it built. To write a mod or to put the host into an app, start with the [README](../README.md).

- A **mod** is a folder with a `mod.json`.
- The **app** is the program it is plugged into.
- The **host** is the library `graphite-mods` inside the app.
- The **person** uses the app.

A mod is one of two things: **a program** the host starts (`run`), or **an app that is already there** and answers over HTTP on this PC (`address`). It cannot be both. A mod with neither may only have `for`.

The library names no app and no mod. What it does not know it hands on: a field, a message, a request or a question that an app and a mod agreed on works without a new library.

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
| `version` | `1.2.3`. Needed for a mod that is got from a catalogue or GitHub |
| `author`, `help` | `help` is a sentence above the settings |
| `homepage`, `get` | Start with `https://`. `get` is where the app the mod talks to comes from |
| `icon` | The name of an icon. The app draws it |
| `platforms` | `windows`, `linux` or both. `["windows"]` when left out |
| `run`, `arguments` | The program: a file in the folder itself, without a path, and what it gets |
| `with` | A program from the PATH that runs the file, such as `python`. Not found: the state is `absent` with the words "Needs python" |
| `starts` | `on`, also when left out: it runs while the mod is on. `shown`: see [A program](#a-program) |
| `once` | `true` when it may run in one app at a time. The next app says "On in Desk. Switch it off there first" |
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
| `id` | Small letters, digits and hyphens |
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
| `.got\<id>\<version>\` | A mod that was got. A new version goes beside the old one |
| `.got\<id>\got.json` | Which version counts, its source and its SHA-256 |
| `.data\<source>\<id>\` | What the mod keeps. An update does not touch it |
| `.settings\<source>\<id>.json` | Its settings, the same in every app |
| `.apps\<app>.json` | Which mods are on in that app, and what the person agreed to |
| `.apps\<app>.sent` | The names of [kept texts](#kept-texts) |
| `.catalogues\<source>.json` | The last catalogue that was read |
| `.parts\` | What is being downloaded |

A `secret` is in the Windows Credential Manager, or in the Linux keyring through `secret-tool`. The settings file only has a number that says which one, and the same number is kept with the secret, so a mod never gets an older one. When it is no longer there, the mod does not start and asks for it again.

The **source** says whose mod it is: `personal`, the `id` of a catalogue, or `github.<owner>.<repo>`. Settings, secrets, data and consent belong to source and id together, so a mod from elsewhere with a known name gets nothing of the first one.

An `id` has small letters, digits and hyphens. A personal mod wins over a got one with the same id. An app may name one older folder of its own. The mods in it count as personal, and one in the shared folder wins over them.

**Several apps at once.** Each change reads the file again under a lock, changes only its own fields and puts a new file in its place. Every host watches the folder and takes over what another one changed. A new setting reaches a running mod at once.

**An update.** The new version lies beside the old one, and `got.json` then points to it. Each host ends its old program by closing its standard input, without `off`, and starts the new one when the agreement still holds. A version is deleted when no program of any app runs from it. What a crash left is deleted at the next start.

## On, off and consent

A mod is off until the person switches it on, in each app apart.

The `mods` event has `asks`: what the mod runs, reads and does, in words. The app shows it, together with what it makes of `for` and `more` itself, and sends the `fingerprint` back with `turn`. A fingerprint that is no longer the present one is refused.

| Kind | What the fingerprint is taken from |
| --- | --- |
| Personal | Every file in the folder. A folder called `.git` is left out |
| Got | Source, `run`, `arguments`, `with`, `address`, `reads`, `does`, the names of its secrets, `more` and its `for` this app |

When it changes, the mod is off until the person agrees again. The files of a personal mod are read beside the start. Of a link to a file, that file is read, when the app starts and when something in the folder changes. Of a link to a folder, only where it leads counts. The mod is listed at once, with an empty `fingerprint`, and it does not run before they are read.

While a mod is off it costs nothing: no process, no request and no timer.

Switching off asks the mod `off` first. When the program is not running just then, it is started for that. An error or no answer is shown with `said`, and the mod is off all the same.

**Remove** switches the mod off in this app. An error from `off` stops it once, and a second `remove` goes through. A got mod is deleted when no other app has it on. A personal mod stays where it is, and the answer names its folder. Data, settings and secrets go only with `data`, and only when no other app has the mod on.

**Leaving.** When an app is uninstalled, `leave` or `graphite-mods leave <app>` switches its mods off, removes what the shared folder knows of the app and deletes got mods that no other app has on.

## A program

The host starts it in its own folder and talks to it over standard input and output: one JSON object a line, in UTF-8. What it writes to standard error goes to the app's log.

It is ended with everything it started, when the mod is switched off or the app closes. It ends itself when its standard input ends, and is stopped when it takes too long. After a crash it is started again, after 1, 2, 4 and up to 60 seconds.

With `"starts": "shown"` it runs only while a widget, a key or an opened view of it is shown, while somebody asks it something and while another mod watches one of its topics. It ends 10 seconds after that.

**What may go on.** A person may go on using something a mod opened, such as a terminal window. The mod starts that outside on purpose: on Windows with `CREATE_BREAKAWAY_FROM_JOB`, which the host's job object allows, on Linux in a session of its own. Everything else ends with the mod.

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

`hello` has `app` (`id`, `name`, `version`), `folder` (where the mod may keep its data), `settings`, `topics` and `acts` (what this app has and the mod asked for), `shows` (some of `keys`, `widgets`, `pages` and `notices`), `language`, `limits` (`view`: the largest view in bytes), and `carried` for [a mod that replaces something built in](#when-something-built-in-becomes-a-mod). An app can add fields of its own.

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

A mod that offers the topic `last` says `{"t": "topic", "topic": "last", …}`. A mod called `dice` that reads it from there watches `dice/last` and hears it under that name. An act is `{"act": "dice/throw", …}`. It reaches the other mod as an `ask` with `what: "do"`, `act: "throw"` and `from`, the asking mod's id, which the host writes itself. So the fields `id`, `t`, `what` and `from` are refused in such an act. A mod cannot ask itself.

## An app over HTTP

| Field | Meaning |
| --- | --- |
| `address` | `http://localhost:` or `http://127.0.0.1:` and a port |
| `state` | A path. `GET` returns an object with what `on` in `keys` names |
| `press` | A path. `POST` gets the key's `id` as plain text and returns `{"Say": "…"}` or `{"Error": "…"}` |

The state is read once a second while a key of the mod is shown, after a press, after `check`, and once when the mod is switched on or the app starts. Otherwise the app is asked nothing. When it does not answer, the state is `absent`. An app that answers `404` is said to need an update.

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

- `at`: when it happened, in milliseconds since 1970. The app writes how long ago that is and counts on by itself.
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

A notice with the `id` of one that is there is the same one. The app changes it without a sound, and does not raise it again when the person closed it.

`graphite-mods run` names every field that is not in these tables. The library itself reads none of them: it compares a view with the last one, holds back all but the newest and hands it on.

**Too long.** A view above the limit `view` is not cut. The app gets `{"problem": "Too long to show here"}`, and the mod hears `refused`. This also holds for a view in the answer to `open` or `press`. A mod gives long things in parts, with `earlier`.

**Too many.** An app gets a view of one place at most 30 times a second, and always the newest. A view of a widget that is not in `mod.json`, and one for a `with` that is not open, is left out.

## Kept texts

A `press` can have `once`, a random name the device gives a text. Such a text is never sent twice by itself:

- The host writes the name down before it asks the mod, and the answer after it.
- The same name again gets the same answer, or waits for the one that is under way.
- When the name is there without an answer, because the PC or the app stopped in between, or when the answer is too old to know, the answer is `{"unsure": true}` and nothing is sent. The person decides.
- When the mod could not be reached at all, the answer is an error, and the name is free again.

A mod that cannot take the text now answers `{"later": "Desk isn't running on your PC."}`. The host forgets the name, and the app sends the text again with the same name after the next view of the mod, but not sooner than 5 seconds after the last try. Only a `press` with `once` may be answered like that, because without it nobody keeps the text.

The names belong to one app. Two running copies of the same app do not see each other's.

## The library

In Rust, `Host::open(App, impl Fn(Event) + Send + Sync)`, `host.send(Request)` and `host.ask(id, Request)`. `host.send_json(text)` takes a request as the JSON below. `any_on(&root()?, "desk")` says whether any mod is on in the app, without making a folder or starting anything, so an app can leave the host closed until then. Everything else goes through the C interface, which turns the same types into JSON:

```c
typedef void (*graphite_mods_heard)(const char *event, void *with);
void *graphite_mods_open(const char *app, graphite_mods_heard heard, void *with);
uint8_t graphite_mods_send(void *host, const char *request);
void graphite_mods_close(void *host);
uint32_t graphite_mods_api(void);
```

- `cdecl`, UTF-8 ended by a zero. `uint8_t` is 0 or 1. `graphite_mods_api` returns 1.
- `open` returns null when the app's description is not right or the folder cannot be used.
- `event` is valid only during the call. `heard` and `with` stay alive until `close` returned.
- No event comes before the request `start`.
- Events come from one thread of the host, in order. An app that is slow gets only the newest `mods`, `notices`, `wants`, `lights` and `view`, but what came before an answer stays before it. `send` puts the request in a queue and returns. It may be called from any thread and from inside `heard`. It returns 0 for what is no request and after `close` began.
- `close` ends every program, waits for them at most 5 seconds and for a running `heard`, and frees the handle. Call it once, not from inside `heard`, and only when no `send` is running on another thread any more. The C# binding takes care of that. An app that hands events to its own thread must not wait for that thread inside `heard`.
- On Windows the program of a mod inherits every handle of the app that is marked as inheritable. The sockets of .NET Framework are, and a mod would keep their ports in use after the app closed them. Such an app takes the mark off each socket with `SetHandleInformation(socket, HANDLE_FLAG_INHERIT, 0)`.

### The app

| Field | Meaning |
| --- | --- |
| `id` | Needed. Small letters, digits and hyphens |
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

They come as `do` events like the others, except `terminal.run`: it comes only to an app that names it in `acts`, because it has terminals of its own. For any other app the host opens a terminal window. The program is one from the PATH, or a path, also from `folder`. There is no shell in between. What runs goes on when the mod or the app ends, and the window closes when the program ends. On Linux the window is that of `xdg-terminal-exec` or `x-terminal-emulator`.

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
| `newer` | A version that can be got, or `null` |
| `for`, `more` | The part for this app, and the fields the host does not know |

| `state` | Meaning |
| --- | --- |
| `off` | Switched off, or changed since the person agreed |
| `starting` | On its way |
| `ready` | It works |
| `setup` | A setting is missing, or its `check` says what is wrong |
| `absent` | Something it needs is not there: a program, an app or another mod |
| `trouble` | It crashed, runs in another app or its `mod.json` is wrong |
| `unfit` | It does not work with this app or this system |

One of `offers` has the fields of its catalogue entry, `source`, `here` (the version that is there, or `null`), `getting` (from 0 to 1, or `null`), `fits`, and `why` (why not, or what it would replace).

## The catalogue

`https://raw.githubusercontent.com/Project-Graphite/modules/main/mods/catalogue.json`, with the id `graphite`. An app can name others.

```json
{ "format": 1, "mods": [{
  "id": "dice", "name": "Dice", "about": "Throws a die and shows what fell", "icon": "sparkle",
  "version": "1.0.0", "author": "Project Graphite", "homepage": "https://…", "platforms": ["windows", "linux"],
  "address": "https://…/dice.zip", "sha256": "…", "size": 1163,
  "asks": { "runs": true, "reads": [], "does": [], "secrets": [] }, "needs": [], "shows": ["keys", "widgets"]
}] }
```

It is read when the app sends `look`, when a mod that replaces something built in is awaited, and once a day while a mod from it is on. The last one is kept and shown at once.

A mod is got like this:

1. The file is loaded over HTTPS, also after a redirect. When the connection breaks, it goes on where it stopped.
2. Its size and its SHA-256 have to be those of the entry.
3. It is unpacked into a new folder. Refused are a path outside the folder, a link, two names Windows takes for one, the characters and names Windows does not allow, a name that ends in a dot or a space, a name with its folders of more than 260 letters, and more files or bytes than the limits. The bytes are counted while they are written.
4. `mod.json` has to be valid, with the version of the entry, and may not ask for more than `asks` says.
5. The folder takes its place. The mod is off.

A file that changed without a new version goes into a folder `<version>-2`.

Nothing is updated by itself. `newer` says that there is something.

**From GitHub.** `find` looks at the newest release of a repository and takes its zip `<id>.zip`. With several, it takes the one named like the repository. The SHA-256 is the one GitHub gives. The `ticket` stands for exactly that file. After `get`, the repository counts as a catalogue with one mod, so `newer` and `update` work.

Only one got mod can have an id. Getting it from another source is refused without `replace`. When a personal mod has the id, it is refused in any case.

## When something built in becomes a mod

The app names in `had` what the person had on: `[{"mod": "dice", "name": "Dice", "settings": {…}, "carried": {…}}]`. The host

- writes it down and names it in `taken`, in every `mods` event. The app then forgets its old setting,
- gets the mod from the first catalogue of the app and switches it on without a question,
- fills in `settings` before that, except what the mod already has. Until then they are kept as plain text, so never put a secret in them,
- lists it until then with the state `starting` and the words "Dice is now a mod. Getting it",
- gives it `carried` in `hello` until it has answered or shown something. The person's own mod with that id gets it too, once the person has switched it on.

Without internet it tries again. When a mod with that id from elsewhere is there, nothing is switched on. It happens once: a mod the person removes does not come back.

`{"mod": "lamp", "personal": true}` keeps a mod on that was on before. That works only for an app over HTTP in the app's older folder, without `for`. Any other has to be switched on again.

## The command line

| Command | Does |
| --- | --- |
| `graphite-mods check <folder>` | Says what is wrong with a mod |
| `graphite-mods run <folder>` | Starts it with a made-up app in a folder of its own, prints what it says and takes answers from the keyboard |
| `graphite-mods pack <folder> --into <folder>` | Writes `<id>.zip` and `<id>.json`, its entry for the catalogue. `--address <https://…>` fills in where the zip will be. Files and folders whose name starts with a dot are left out |
| `graphite-mods leave <app>` | Takes an app out of the shared folder |

## Limits

An app changes one with `limits`, such as `{"limits": {"view": 200000}}`. Times are in milliseconds. A test compares this table with the code.

| Name | Limit | Default |
| --- | --- | --- |
| `line` | A line between the host and a mod | 8388608 bytes (8 MB) |
| `view` | A view. Set it to what the app can really pass on | 1048576 bytes (1 MB) |
| `answer` | Waiting for an answer of a mod | 15000 ms (15 s) |
| `off` | Waiting for a mod that is switched off to put things back, and then to end | 5000 ms (5 s) |
| `start` | Waiting for a program to start before a press on it fails | 3000 ms (3 s) |
| `close` | Waiting for the programs to end when the app closes the host | 5000 ms (5 s) |
| `pause_first` | The first pause before something that failed is tried again. Each next one is twice as long | 1000 ms (1 s) |
| `pause_longest` | The longest of these pauses | 60000 ms (60 s) |
| `pause_reset` | A program that ran this long starts again after the first pause | 60000 ms (60 s) |
| `unread` | Lines a mod has not read before topics wait, and lines the host has not read before mods wait | 256 |
| `deaf` | Lines a mod has not read before it is ended, because it asks and does not read the answers | 4096 |
| `views` | Views of one widget in a second. The newest always comes | 30 |
| `linger` | A mod with `starts: shown` ends this long after nothing of it is shown | 10000 ms (10 s) |
| `away` | No input for this long means that nobody uses the PC. The app uses it for notices with `away` | 120000 ms (120 s) |
| `files` | Files in a zip | 2000 |
| `bytes` | All files of a zip together, unpacked | 4294967296 bytes (4 GB) |
| `kept` | Answers kept for texts with a `once` | 200 |
| `kept_for` | How long such an answer is kept | 86400000 ms (1 day) |
| `names` | Names of such texts that are remembered after their answer is gone | 5000 |
| `catalogue_again` | A catalogue is read again after this long while a mod from it is on | 86400000 ms (1 day) |
| `page` | A catalogue, an answer of GitHub or an answer of an app over HTTP | 8388608 bytes (8 MB) |
| `state` | Waiting for the state of an app over HTTP | 1000 ms (1 s) |
| `state_every` | How often that state is read while one of its keys is shown | 1000 ms (1 s) |
| `idle` | A download that brings nothing for this long is tried again | 30000 ms (30 s) |
| `redirects` | How often an address may lead to another one | 5 |
| `tries` | Tries of a download in a row that bring nothing | 10 |
| `progress` | Pause between two reports of how far a download is | 250 ms |
| `settle` | Changes in the mods folder are read together after this long | 100 ms |
| `busy` | How long a folder that another program holds is tried again | 6000 ms (6 s) |
| `log` | Letters of a line of a mod in the log | 400 |

## Speed

`cargo bench -p graphite-mods` measures these and fails at three times the limit, so that a slow machine is no failure.

| What | At most |
| --- | --- |
| `open` and `start` with 20 mods, until the first `mods` event. The files of personal mods are read after that | 30 ms |
| A `press` to a mod that answers at once, and back, 95 of 100 | 5 ms |
| Processor time in 60 quiet seconds, with one mod on and nothing shown | 10 ms |
| 10,000 views a second from a mod | 30 a second reach the app, the newest last, and memory stays level |
| Memory the library adds with no mod on | 10 MB |

Nothing is polled. The folder is watched, a pipe is read when there is something in it, and an app over HTTP is asked only while one of its keys is shown.
