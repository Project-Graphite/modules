# Understanding

Understanding analyses text and pictures locally on an Android device. It can run on an older tablet.

Teach commands with a few examples. In under a minute, the device can learn to match new phrases like “This one is boring, move on” to `next`.

- For larger command sets, [skills](#skills) support follow-ups like “make that two hours” and two requests at once.
- For pictures, the app recognises 80 common objects and accepts questions defined with words or examples.

It has two parts:

- **app** provides an HTTP interface on Android for apps, scripts and servers. Its screen lists what it has learned and lets you try a sentence.
- **core** is a Kotlin library for embedding the same functionality in an Android app or a PC program.

## What it does not do

You supply text or pictures. Understanding selects from the options you taught it and leaves the action to your app. It does not use the microphone or camera, generate replies or speak.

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

Words in braces mark values to extract. Use `values` for training examples. The model can recognise other app names too.

- `number`, `time`, `clock` and `text` need no examples.
- `nothing` lists sentences that should trigger no command. It already includes 210 everyday examples.

The response is `{"stamp": "…", "ready": false}` while training continues in the background. You can send the same examples at startup without retraining.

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

By default, any app on this device can send requests. Never teach it secrets. Requests with an `Origin` header, including requests from web pages that send one, are rejected.

**Answer other devices on this network** allows access with a key sent as `Authorization: Bearer <key>`. The connection is unencrypted. Enable it only on a trusted network.

## Benchmarks

Measured with the 57 voice commands of [Slate](https://github.com/Project-Graphite/slate), each with about 26 examples. The test is 228 commands and 80 other sentences, written by an AI agent that had seen only the list of commands, none of the examples.

| | |
| --- | --- |
| The first guess is right | 214 of 228 |
| The right one is among the three guesses | 225 of 228 |
| Started from 0.7 up | 189 right, 3 wrong |
| Of the 80 other sentences, started from 0.7 up | 5 |
| Values picked out exactly | 44 of 51 |

The test covered Slate's 950 skills, about 660 actions and 290 queries. Agents wrote 450 requests from skill descriptions without seeing the examples. These included single and paired requests, questions, follow-ups like “a bit more” and sentences requiring no action.

| | |
| --- | --- |
| The right skill | 392 of 450 |
| With every value right too | 384 of 450 |
| Acted on from 0.6 up | 334 right, 39 wrong in a skill or a value |

Show the recognised request and offer an undo option. The model handled 40 of 60 follow-ups correctly and triggered an action for 8 of 50 requests that needed none.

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

- **Sentences:** all-MiniLM-L6-v2 converts text to numbers. One small layer uses those numbers and the words to select a command. Another identifies values. The tablet trains only these layers.
- **Skills:** the sentence model shortlists skills. It returns a clear winner directly if no values are needed. Otherwise, a fine-tuned LFM2.5-350M selects a skill and extracts values. A grammar limits the output to listed numbers and words from the request. A separate process releases memory when idle.
- **Things:** D-FINE nano, at 416 pixels.
- **Questions:** TinyCLIP compares the picture with your sentences and with the pictures you showed.

The picture models load with the first picture and close after five minutes without one. Android then keeps about 115 MB of what they used for the app, and moves it out of the way when other apps need the room.

## Build it

```powershell
.\gradlew.bat :core:test :app:testDebugUnitTest
.\gradlew.bat :app:assembleRelease -PdebugKey
```

The first run downloads the models in [models.txt](models.txt) (345 MB) and llama.cpp components in [engine.txt](engine.txt), then verifies each hash. The release also includes `words.gguf`, the llama.cpp sentence model used by the [Slate](https://github.com/Project-Graphite/slate) Assistant mod on PC.

Use `-PdebugKey` to sign with your debug key. Otherwise, the build uses `ANDROID_KEYSTORE_PATH`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` and `ANDROID_KEY_PASSWORD`.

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
