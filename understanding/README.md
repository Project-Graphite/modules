# Understanding

Small models that tell any program what a sentence or a picture means. They run on an Android device, and an old tablet is enough. Nothing leaves it.

You write a few examples of what people say, and it learns your commands from them on the device in under a minute. “This one is boring, move on” is then your command `next`, although nobody wrote that sentence down. For pictures it knows 80 everyday things from the start, and answers questions that you describe in words or show it.

It has two parts:

- **app**, an Android app that answers over HTTP on the device, so another app, a script or a server can use it. Its own screen only shows what it knows and lets you try a sentence.
- **core**, the same as a Kotlin library, for an Android app or a program on a PC that wants it inside.

## What it does not do

It hears nothing and opens no camera. You give it text and pictures, and it gives back what they mean. Doing something about it stays with you. It does not write or talk either: it chooses between the answers you gave it.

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
| Memory | 65 MB, up to 325 MB with the picture models |

## How it works

- **Sentences:** all-MiniLM-L6-v2 turns a sentence into numbers. A small layer on top, together with the words themselves, chooses the command, and another one marks the words of a value. Only these small layers are learned, which is why a tablet can do it.
- **Things:** D-FINE nano, at 416 pixels.
- **Questions:** TinyCLIP compares the picture with your sentences and with the pictures you showed.

The picture models load with the first picture and close after five minutes without one. Android then keeps about 115 MB of what they used for the app, and moves it out of the way when other apps need the room.

## Build it

```powershell
.\gradlew.bat :core:test :app:testDebugUnitTest
.\gradlew.bat :app:assembleRelease -PdebugKey
```

The first run downloads the models named in [models.txt](models.txt), 125 MB, and checks each against its hash. They are not in this repository. `-PdebugKey` signs with your own debug key; without it the build takes the key from `ANDROID_KEYSTORE_PATH`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` and `ANDROID_KEY_PASSWORD`.

To see how well your own commands work, write sentences you did not teach, one per line, as `next|skip that one` or `open|start paint for me=app:paint`, and `-|a sentence that means nothing`:

```powershell
.\gradlew.bat -q :core:measure "-Pcommands=commands.json" "-Psentences=sentences.txt"
```

## Made by others

| Part | From | Licence |
| --- | --- | --- |
| Sentence model | [all-MiniLM-L6-v2](https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2) by the Sentence Transformers team, [converted by Xenova](https://huggingface.co/Xenova/all-MiniLM-L6-v2) | Apache 2.0 |
| Things | [D-FINE](https://github.com/Peterande/D-FINE) by Yansong Peng and others, [converted by the ONNX Community](https://huggingface.co/onnx-community/dfine-nano-coco-ONNX) | Apache 2.0 |
| Questions | [TinyCLIP](https://github.com/wkcn/TinyCLIP) by Microsoft, [converted by the ONNX Community](https://huggingface.co/onnx-community/TinyCLIP-ViT-40M-32-Text-19M-LAION400M-ONNX) | MIT |
| Runs the models | [ONNX Runtime](https://github.com/microsoft/onnxruntime) by Microsoft | MIT |
| JSON | [kotlinx.serialization](https://github.com/Kotlin/kotlinx.serialization) by JetBrains | Apache 2.0 |

## Licence

[MIT](LICENSE)
