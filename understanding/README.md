# Understanding

Small models that tell any program what a sentence or a picture means. They run on an Android device, and an old tablet is enough. Nothing leaves it.

You write a few examples of what people say, and it learns your commands from them on the device in under a minute. “This one is boring, move on” is then your command `next`, although nobody wrote that sentence down. When a program can do hundreds of things, describe them as [skills](#skills): a small language model then follows a conversation, such as “make that two hours”, and does two things at once. For pictures it knows 80 everyday things from the start, and answers questions that you describe in words or show it.

It has two parts:

- **app**, an Android app that answers over HTTP on the device, so another app, a script or a server can use it. Its own screen only shows what it knows and lets you try a sentence.
- **core**, the same as a Kotlin library, for an Android app or a program on a PC that wants it inside.

## What it does not do

It hears nothing and opens no camera. You give it text and pictures, and it gives back what they mean. Doing something about it stays with you. It does not write or talk either: it chooses between what you taught it.

## Use the app

There is no release yet, so [build it](#build-it) first.

It listens on `http://127.0.0.1:47890`. Another app on the device starts it with an intent when it does not run yet:

```kotlin
startForegroundService(Intent().setClassName("com.projectgraphite.understanding", "com.projectgraphite.understanding.app.Understanding"))
```

That app needs `<package android:name="com.projectgraphite.understanding" />` under `<queries>` in its manifest. From a PC, `adb forward tcp:47890 tcp:47890` brings the same address to you.

### Sentences

Teach it once. The name is yours, so several programs can each have their own commands.

```http
PUT /commands/player
Content-Type: application/json

{
  "commands": {
    "next": ["next song", "skip this", "i don't like this one"],
    "open": ["open {app}", "could you start {app}"]
  },
  "values": {"app": ["spotify", "google chrome"]},
  "nothing": ["i have heard that song before"]
}
```

A word in braces is a value to pick out of the sentence. `values` holds a few examples of each and is only for learning: other apps are found too. `number`, `time`, `clock` and `text` need none. `nothing` holds sentences that must start no command; 210 everyday ones are always there.

The answer is `{"stamp": "…", "ready": false}`, and learning goes on in the background. Sending the same again costs nothing, so a program can do it at every start.

```http
POST /commands/player
Content-Type: application/json

{"text": "could you get spotify going for me"}
```

```json
{"nothing": 0.01, "guesses": [{"command": "open", "sure": 0.97, "values": {"app": "spotify"}}]}
```

There are three guesses at most, and `values` is only there when the sentence has some. Act on the first from about 0.7, and ask below that. While it learns for the first time the answer is 409.

Twenty or thirty examples for each command are worth writing. With five it works, with thirty it works well.

### Skills

For a program that can do and tell a lot, up to several hundred things. Say what each one is for, which values it takes, and a few ways to ask for it.

```http
PUT /skills/home
Content-Type: application/json

{
  "skills": [
    {
      "id": "dim",
      "means": "Turn a light down",
      "values": [
        {"key": "light", "is": "name", "kind": "light", "shape": "light: light", "about": "Which light", "needed": true},
        {"key": "level", "is": "number", "shape": "level: number", "about": "How bright"}
      ],
      "say": ["dim the [light:lamp]", "[light:bedroom] to [level:thirty] percent"]
    },
    {"id": "?level", "means": "How loud the music is", "say": ["how loud is it"]}
  ]
}
```

`is` says what a value may be: `text`, `name`, `number`, `length` (“half an hour”), `clock` (“ten past six”), or `choice` with its `choices`. `shape` is what the language model reads; a value without one is filled in from the known names. An example marks its values as `[key:words]`.

```http
POST /skills/home
Content-Type: application/json

{
  "text": "and the bedroom to twenty",
  "known": {"bedroom": ["light", "room"]},
  "before": {"said": "dim the lamp", "steps": [{"id": "dim", "with": {"light": "lamp"}}]}
}
```

```json
{"steps": [{"id": "dim", "with": {"light": "bedroom", "level": "20"}}], "near": ["dim", "?level"], "sure": 0.96}
```

- `known` holds the names you recognised in the sentence and what each can be, because only you know what your lights are called.
- `before` is the last thing that was done, for “and the bedroom”, “a bit more” and “undo that”, which comes back as `"undo": true`. When you asked for a missing value, name its key in `asked`.
- `steps` is empty when nothing is wanted. `near` has the likeliest skills, to offer when it was wrong. With `"only": ["dim"]` it just reads the values of that skill.
- A value is always taken from the words of the sentence, or a number that was said. It cannot make one up.

The language model needs about a second to start and rests after five minutes. `POST /wake` starts it when someone begins to speak. Teaching thousands of examples takes minutes the first time, and only what is new after that.

### Pictures

```http
POST /look
Content-Type: image/jpeg

<the picture>
```

```json
{"things": [{"name": "cat", "sure": 0.9, "left": 0.02, "top": 0.11, "right": 0.49, "bottom": 0.98}], "answers": {}}
```

The edges are shares of the picture's width and height. For more than the [80 things](core/src/main/kotlin/com/projectgraphite/understanding/Things.kt), ask questions. Describe every answer in a sentence or two:

```http
PUT /questions/desk
Content-Type: application/json

{"doing": {"reading": ["a person reading a book"], "nothing": ["a person at a desk", "an empty room"]}}
```

`POST /look?for=desk` then also has `"answers": {"doing": {"answer": "reading", "sure": 0.93}}`. Where words are not enough, show it: `POST /questions/desk/doing/reading` with a picture. It keeps numbers made from the picture, not the picture.

### All of it

| Request | Does |
| --- | --- |
| `GET /` | What it knows, and what is still being learned |
| `PUT`, `GET`, `POST`, `DELETE /commands/{name}` | Teach, look at the state, ask, forget |
| `PUT`, `GET`, `POST`, `DELETE /skills/{name}` | The same for skills |
| `POST /wake` | Start the language model ahead of a request for a skill |
| `PUT`, `GET`, `DELETE /questions/{name}` | Set, read, forget questions about pictures |
| `POST`, `DELETE /questions/{name}/{question}/{answer}` | Show an example of an answer, forget the examples |
| `POST /look`, `POST /look?for={name}` | Find things in a picture, and answer those questions |

### Who may ask

Only programs on the same device, and no web page: a request with an `Origin` is refused. Any app on the device can ask, so do not teach it secrets. **Answer other devices on this network** in the app lets others in with a key, sent as `Authorization: Bearer <key>`. That way is not encrypted, so use it only in a network you trust.

## How good it is

Measured with the 57 voice commands of [Slate](https://github.com/Project-Graphite/slate), each with about 26 examples. The test is 228 commands and 80 other sentences, written by an AI agent that had seen only the list of commands, none of the examples.

| | |
| --- | --- |
| The first guess is right | 214 of 228 |
| The right one is among the three guesses | 225 of 228 |
| Started from 0.7 up | 189 right, 3 wrong |
| Of the 80 other sentences, started from 0.7 up | 5 |
| Values picked out exactly | 44 of 51 |

Skills were measured with the 950 of Slate, about 660 things to do and 290 to tell. The test is 450 requests that agents wrote from a description of each skill, without having seen its examples: single wishes, questions, two things at once, follow-ups such as “a bit more”, and sentences that want nothing.

| | |
| --- | --- |
| The right skill | 392 of 450 |
| With every value right too | 384 of 450 |
| Acted on from 0.6 up | 334 right, 39 wrong in a skill or a value |

Follow-ups are the hardest, 40 of 60, and a sentence that wants nothing still starts something in 8 of 50. So show what was understood, and offer a way back.

It is weak at “don't”: “actually don't turn off the computer” looks much like its opposite. Ask before anything that cannot be undone.

The things it finds are the usual everyday ones, and it misses small or half hidden ones. Questions work for clear scenes. For hand signs, words alone gave 54 to 58 % right with five answers, and ten pictures of each gave about 73 %.

On a Galaxy Tab A7 with a Snapdragon 662 and 3 GB of memory, while another app used its camera:

| | |
| --- | --- |
| A sentence, asked over HTTP | 12 to 22 ms in a row, 18 to 40 ms now and then |
| A picture, only things | 0.25 to 0.3 s |
| A picture with questions | 0.35 to 0.4 s |
| The first picture after a while | 1.3 s, with questions 1.8 s |
| Learning 57 commands | 56 s |
| A request for one of 950 skills | 0.1 s when it is clear, otherwise 1.5 s, and 2.1 s for one in ten |
| The first such request after a while | about 1 s more |
| Memory | 65 MB, with 950 skills 115 MB, up to 325 MB with the picture models |
| Memory of the language model while it is awake | 530 MB, of which 219 MB is the model's file |

## How it works

- **Sentences:** all-MiniLM-L6-v2 turns a sentence into numbers. A small layer on top, together with the words themselves, chooses the command, and another one marks the words of a value. Only these small layers are learned, which is why a tablet can do it.
- **Skills:** the sentence model finds the few likeliest skills. When one is far ahead and needs no value, that is the answer. Otherwise LFM2.5-350M, trained further for this, picks from them and fills in the values. A grammar leaves it no other answer than a number of the list and words that were said. It runs in a process of its own, so its memory is free again when it rests.
- **Things:** D-FINE nano, at 416 pixels.
- **Questions:** TinyCLIP compares the picture with your sentences and with the pictures you showed.

The picture models load with the first picture and close after five minutes without one. Android then keeps about 115 MB of what they used for the app, and moves it out of the way when other apps need the room.

## Build it

```powershell
.\gradlew.bat :core:test :app:testDebugUnitTest
.\gradlew.bat :app:assembleRelease -PdebugKey
```

The first run downloads the models named in [models.txt](models.txt), 345 MB, and the parts of llama.cpp named in [engine.txt](engine.txt), and checks each against its hash. They are not in this repository. The same release has the sentence model for llama.cpp too, `words.gguf`, which the Assistant mod of [Slate](https://github.com/Project-Graphite/slate) uses on a PC. `-PdebugKey` signs with your own debug key; without it the build takes the key from `ANDROID_KEYSTORE_PATH`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` and `ANDROID_KEY_PASSWORD`.

To see how well your own commands work, write sentences you did not teach, one per line, as `next|skip that one` or `open|start paint for me=app:paint`, and `-|a sentence that means nothing`:

```powershell
.\gradlew.bat -q :core:measure "-Pcommands=commands.json" "-Psentences=sentences.txt"
```

## Made by others

| Part | From | Licence |
| --- | --- | --- |
| Sentence model | [all-MiniLM-L6-v2](https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2) by the Sentence Transformers team, [converted by Xenova](https://huggingface.co/Xenova/all-MiniLM-L6-v2), trained further here | Apache 2.0 |
| Language model | [LFM2.5-350M](https://huggingface.co/LiquidAI/LFM2.5-350M) by Liquid AI, trained further here | [LFM Open License 1.0](app/src/main/assets/licences/language-model.txt): companies with a yearly revenue of 10 million dollars or more need their own licence |
| Runs the language model | [llama.cpp](https://github.com/ggml-org/llama.cpp) by Georgi Gerganov and others | [MIT](app/src/main/assets/licences/llama.cpp.txt) |
| Things | [D-FINE](https://github.com/Peterande/D-FINE) by Yansong Peng and others, [converted by the ONNX Community](https://huggingface.co/onnx-community/dfine-nano-coco-ONNX) | Apache 2.0 |
| Questions | [TinyCLIP](https://github.com/wkcn/TinyCLIP) by Microsoft, [converted by the ONNX Community](https://huggingface.co/onnx-community/TinyCLIP-ViT-40M-32-Text-19M-LAION400M-ONNX) | MIT |
| Runs the models | [ONNX Runtime](https://github.com/microsoft/onnxruntime) by Microsoft | MIT |
| JSON | [kotlinx.serialization](https://github.com/Kotlin/kotlinx.serialization) by JetBrains | Apache 2.0 |

## Licence

[MIT](LICENSE)
