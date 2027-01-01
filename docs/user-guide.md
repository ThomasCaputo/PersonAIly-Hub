# User guide

How to use PersonAIly Hub, from installation to your first agent.
The Italian version is in [guida-utente.md](guida-utente.md).

- [Installation](#installation)
- [First start](#first-start)
- [Local models](#local-models)
- [Cloud models](#cloud-models)
- [Chat](#chat)
- [Agents and permissions](#agents-and-permissions)
- [MCP servers](#mcp-servers)
- [Skills](#skills)
- [Plugins](#plugins)
- [Searchable documents](#searchable-documents)
- [Companion on the desktop](#companion-on-the-desktop)
- [VS Code](#vs-code)
- [Backup, updates and bug reports](#backup-updates-and-bug-reports)
- [Keyboard and accessibility](#keyboard-and-accessibility)
- [Troubleshooting](#troubleshooting)

## Installation

PersonAIly Hub 1.0 runs on **64-bit Windows 10 and 11**. From the
[Releases page](https://github.com/ThomasCaputo/personaily-hub/releases) download:

- `PersonAIly-Hub_<version>_x64-setup.exe`, the installer (recommended): it needs no
  administrator rights, adds a Start menu entry and receives updates;
- or `PersonAIly-Hub_<version>_x64-portable.exe`, a single file you can run from anywhere,
  with nothing to install (updates are downloaded by hand).

If Windows SmartScreen says the app is unknown, choose **More info → Run anyway**, or check
the file against `SHA256SUMS.txt` first.

## First start

The first time you open the app, a short guided setup:

1. shows your graphics card and RAM;
2. lets you choose between **a model on your computer** (free and private) and **a cloud
   service** (with your own API key);
3. for a local model, installs the right llama.cpp build (CUDA with an NVIDIA GPU, Vulkan
   with AMD and Intel) and suggests a model that fits your memory, downloaded with one click.

You can skip it and run it later: `Ctrl+K` → **First-run guided setup**.

## Local models

Everything is managed in the **Models & Engines** hub (split into 3 lazy-loaded tabs: *LLM*, *Audio & voices*, and *Images and video*). The collapsible sidebar groups all pages into **Converse** (*Chat*, *Compare*), **Assistants** (*Agents*, *Companion*), **Creative studio** (*Audio & Voice*, *Images and video*), and **System** (*Models & Engines*, *Knowledge & Extensions*, *Settings*), with detailed explanations tucked into `ⓘ` info icons.

- **Engine:** llama.cpp, the program that runs the models. The app downloads and updates it;
  you can keep several builds (CUDA, Vulkan, CPU only) and choose which one to use.
- **Folders:** where your `.gguf` files live. Models downloaded by the app go into one of them.
- **Download a model:** search Hugging Face, pick a quantization (Q4_K_M is a good trade-off)
  and download. Downloads can be stopped and resumed.
- **Loading a model:** open its card, choose the parameters and press **Load**.

**Where the model lives (placement).** The model and its working memory (KV cache) live
**either entirely in VRAM** (fast) **or entirely in RAM** (slower, but there is usually more of
it). Before loading, the app estimates how much memory is needed and warns you if it does not
fit. For models too big for your VRAM there is the **hybrid** placement: choose how many layers
go on the GPU and the rest stays in RAM.

**Context.** How much of the conversation the model can read. Longer context needs more
memory. A bar under the chat shows how full it is.

**Images.** Some models read images through an `mmproj` file: download it with the model and
tick the vision component when loading.

**Faster with MTP.** Some models (like Gemma 4) come with a small multi-token prediction "head"
(`mtp-….gguf`): it proposes the next tokens and the model checks them all at once, so it answers
almost twice as fast, with the same answers. The app recognizes it by itself, downloads it with
the model and uses it by default; switch it off in the model's card, under **Speed-ups and
add-ons**. There you also find the **draft model** (a smaller model with the same vocabulary,
for models without an MTP head) and the **LoRA adapters** next to the model. Support files that
go with no model are listed at the bottom of the local models.

**Updating llama.cpp.** In Models → Engine the app tells you when a newer stable version of
llama.cpp is out and installs it with **Update**, next to the previous one, which stays: if a
model no longer loads, delete the new version to go back.

**Automatic unload.** In Models → Engine the model can be unloaded after a few idle minutes to
free the memory.

**Several models together.** Turn on **Several local models together** in Models → Engine: from
then on **Load** adds the model next to the ones already loaded, as long as it fits in your PC's
memory. The app always keeps a margin free for the system (5% of VRAM and 10% of RAM, with a
minimum), so a PC with more memory holds more models. If you want a cap, write it in **At
most**. If a model does not fit, its card offers **Unload the others and load**.

**Loaded models** lists every model with its memory. One of them is the **primary** one: it is
used wherever you do not pick a model (chats set to “The primary one”, agents created before,
`local` in the API, VS Code); usually it is the last one you loaded, and **Make primary** changes
it. In chat, in model comparison and in agents the model picker lists every loaded model by
name.

## Cloud models

In **Models → Cloud providers** add a service: Anthropic, or any OpenAI-compatible one (OpenAI,
OpenRouter, Groq, Mistral, Google AI Studio…). Paste the API key and press **Refresh models**.

- The key is stored in the **Windows Credential Manager**, never in a file.
- For models with a known price the app estimates the cost of every reply. With Anthropic it
  uses the service's prompt caching, so long conversations and agents cost much less.
- In **Settings → Cloud spending** you can set a monthly and a per-conversation limit.
- **Fallback models:** a queue of cloud models to try, in order, when the chosen one returns an
  error (for example "model overloaded" or "too many requests" on free plans). The reply starts
  again with the first model in the queue that works; a note above the reply says who answered
  instead of whom, and every message carries the name of its model. In **Settings → Fallback
  models** you set up the default queue; every chat ("Fallback" menu above the messages) and
  every agent with a cloud model (in its form) follows it, or has its own, which starts as a
  copy of the default one. It does not apply to model comparison.

## Chat

- Pick the model at the top; you can switch mid-conversation.
- **Enter** sends, **Shift+Enter** starts a new line, **Stop** ends the reply.
- **Attachments:** 📎 or drag files into the window (text, PDF, images).
- **Edit** one of your messages or **Regenerate** the last reply: the old version is kept and
  you get it back with the ‹ › arrows.
- **Tools** (above the messages): files in the granted folders, web search, documents. The
  permission level decides what the model may do without asking.
- **Export** saves the conversation as Markdown (or JSON, with every branch).
- The right-hand panel holds the parameters (temperature, top-p, context…), saved per model,
  and the system prompt, which belongs to the conversation instead: each one has its own and a
  new one starts empty. The chosen model also stays with the conversation and comes back when
  you reopen it. Named presets (parameters and prompt) can be exported and imported. The
  companion's conversation is the exception: its character always answers, even when you write
  to it from the Chat, and its system prompt is changed from the Companion page.
- **Parameters for this chat only:** with the box at the top of the parameters on,
  temperature, top-p and the rest apply only to the open conversation (they start from the
  model's ones and you change them without touching other chats); a branch takes them along.
  Turned off, the model's ones apply again.
- **Compare:** the page of that name sends the same message to two models side by side. Both conversations are temporary: "Save as conversation" (or "Save both") keeps them in the chat, the others are deleted with "New comparison" or when you close the app.

## Agents and permissions

An **agent** is an assistant that works on a task by itself: it reads and writes the files in
its folders, uses the terminal (PowerShell) and the tools of MCP servers.

1. In **Agents → Agents** create one: name, model, instructions, working folders, tools and
   permission level.
2. In **Sessions → New task** pick the agent and write the task.
3. Follow every step: messages, tools used, files touched. You can **pause**, **stop** or reply
   to the agent to make it continue.

**Permissions.** Three levels:

| Level | Without asking | Asks first |
|---|---|---|
| Always ask | reading | writing, editing, commands |
| Allow file changes | reading, writing, editing | commands |
| Allow everything | everything | — |

When the agent asks, you see exactly what it would do: **Allow** (once), **Always allow in
this session** or **Deny**. No level lets it outside the granted folders.

**Restore point.** Before every session the app takes a snapshot of the agent's folders (git
must be installed): **Undo the changes** puts them back as they were.

**Limits.** *Maximum steps* stops the agent after a number of rounds; *maximum tokens per step*
cuts off a step that runs too long (it happens with small local models) and makes the agent try
again more briefly.

**Delegation.** An agent can hand parts of a task to other agents you choose; each works with
its own folders and permissions.

**Agents working together.** Each agent can have **its own local model**: pick it in the model
picker, also among the ones not loaded yet (“Loaded when it starts”). When the agent starts, the
app loads its model if it is missing, as long as it fits next to the others. So you can have,
for example, a coordinator on Qwen2.5 7B handing pieces of work to helpers on a smaller model.
If the coordinator hands out several pieces in the same turn, the helpers work **together** and
their reports come back together. Helpers need a model that can use tools (for example
Qwen2.5): the app warns you if a model does not support them.

### Scheduled agents

An agent can work by itself at a set time or at intervals: for example every morning at 8, or
every 6 hours. In **Agents → Schedules** (or with **Schedule** on the agent's card) pick the
agent, write the task out in full and choose when: once, every day (also only on some days) or
every few hours.

- **Local model.** If the agent uses a local model, choose which one: it is loaded at the set
  time and unloaded when the work is done, if the schedule loaded it and nobody else used it in
  the meantime. If another model is already loaded, the schedule **waits** for you to unload
  it, or **replaces** it as soon as nobody is using it, as you prefer. After an hour of waiting
  it skips the run.
- **Nobody to approve.** While it works on its own the agent cannot ask you anything: whatever
  would ask for approval is **refused**. The form tells you which actions will be refused with
  the agent's current permissions; to allow them, change the agent's permissions. If you reply
  to the agent in a scheduled session, approvals are asked again.
- **Result.** Every run is a normal session marked "scheduled": you find it in **Sessions** with
  its steps, touched files and restore point. A Windows notification tells you how it went
  (always, only if something goes wrong, or never). **Run now** tries the task straight away,
  with the same rules.
- **App closed or PC off.** Schedules run while the app is on, even only in the notification
  area. With **Start with Windows** the app starts by itself when you sign in, without a window.
  A missed run is done once as soon as the app is back on, or skipped, as you choose; the PC is
  not woken from sleep.

## MCP servers

[MCP](https://modelcontextprotocol.io) servers add tools to chats and agents (GitHub, a
browser, databases…). Set them up in **Settings → MCP servers**:

- **Known servers:** a list of popular servers to add with one click (some ask you to fill in a
  path or a token);
- **Program on this computer (stdio):** a command such as `npx -y @name/server`;
- **Server at an address (HTTP):** the `https://…` address of a remote server. To identify
  yourself choose:
  - **Headers**, with a token you write (usually `Authorization: Bearer <token>`);
  - **Sign in from the browser (OAuth)**, for services such as Notion or Linear: save, press
    **Sign in**, then **Open in browser** and complete the sign-in on the service's page. The app
    renews the token by itself; **Sign out** deletes it. Services that do not let the app
    register itself (for example GitHub) ask you to register your own OAuth app, with redirect
    address `http://127.0.0.1/callback`, and to enter its Client ID in the form.

Environment variables, headers and sign-in tokens are stored in the Credential Manager. **Test** starts the
server and lists its tools. Then tick the servers to use in the agent editor. If the server
offers resources (documents, files), the agent can list and read them. MCP tools always ask for
confirmation unless the agent has "Allow everything".

**In chat:** open the **MCP servers** menu in the tools bar above the messages and tick the
servers for that conversation. They start with the next message and stay running while you
chat; after 10 minutes without messages they close and start again when needed. In chat each
MCP tool asks for confirmation until you choose **Always allow in this conversation** for that
tool: "Allow everything in the folders" does not cover them.

**`/` commands:** if the conversation's servers offer prompts (ready-made texts, sometimes with
arguments), type `/` at the start of the message: the list appears and narrows as you type.
Choose with the arrows and Enter (or a click), fill in any arguments, and the prompt's text
lands in the message box, to review and send. If the server can suggest values for an argument,
a list appears under its box as you type: pick one with the arrows and Enter (or a click), or keep
typing.

## Skills

A skill is a set of ready-made instructions for a certain task (writing minutes, reviewing a
text with your rules…), in the open `SKILL.md` format, the same one Claude uses: skills
already written for other programs work here too. Manage them in **Settings → Skills**:

- **New skill:** write a name (lowercase letters, digits and hyphens), when to use it and the
  instructions;
- **Import a folder** or **Import a .zip:** a skill with its `SKILL.md` and any supporting files
  (templates, examples);
- the checkbox next to each skill turns it on or off; **Edit** changes its `SKILL.md`.

Then, in a chat or an agent, turn on the **Skills** tool: the model sees only the name and
description of the skills that are on and, when a request matches, loads the instructions and
the files it needs. Reading a skill asks for no confirmation; everything else (files, web,
terminal) follows the usual permissions. Import only skills you trust: the model follows their
instructions as if you had written them. Skills are included in backups.

## Plugins

A plugin is a package with skills, MCP servers, agents and `/` commands, in the Claude Code plugin
format: plugins already published install as they are. In **Settings → Plugins** choose **Import
a folder** or **Import a .zip**. The app copies the plugin, creates its parts and shows any notes,
for example server variables to fill in or parts it does not support (such as *hooks*).

- **Skills** appear among the skills, turned on.
- **MCP servers** appear among the servers: none starts until you choose it in a conversation or
  an agent.
- **Agents** appear on the Agents page, without folders: choose them before using the agents.
- **Commands** appear in the `/` menu of every conversation: pick one, write any arguments and the
  text lands in the message box.

A plugin's skills and servers carry a "plugin …" tag and are removed only with **Uninstall**, which
deletes everything the plugin created. Reinstalling a plugin that is already there replaces it:
changes made to its servers and agents are lost. Trust a plugin as you would a program: install
only the ones you trust. Plugins are included in backups.

## Searchable documents

In **Settings → Searchable documents** choose an embedding model (for example nomic-embed-text
or multilingual-e5, in GGUF format) and the folders to index (among the granted ones). Then, in
chat or in agents, turn on the **Documents** tool: the model searches for the passages closest
to the question. Everything stays on your computer.

## Transcription

The **Transcription** page (in the sidebar) transcribes audio files on your computer with
whisper.cpp: recordings are not sent to any service.

1. At the bottom of the page, under **Engine**, install whisper.cpp: the NVIDIA GPU version
   (about 700 MB, also works on the processor) or the processor-only one (about 20 MB).
   whisper.cpp publishes no Windows version for AMD and Intel GPUs: the processor is used.
2. Under **Models** download a model. The one **recommended for this PC** is marked:
   **Parakeet**, the fastest both on the GPU and on the processor. Each model says how
   many languages it knows, whether it translates and how much memory it uses:
   - **Parakeet TDT 0.6B v3** (NVIDIA): the fastest, 25 European languages (Italian
     included), detects the language by itself, does not translate;
   - **large-v3-turbo** (also compressed, q8_0 and q5_0): fast and accurate in 99 languages,
     does not translate;
   - **large-v3**, **medium** and **small** (also compressed): they translate into English;
     large-v3 is the most accurate but slow, small the lightest.

   **Add a file…** uses a `ggml-….bin` model you already have.
3. Press **Choose audio files…** and pick one or more MP3, M4A/AAC, FLAC, OGG Vorbis or WAV
   files. They are transcribed one at a time; when done, **Save .txt**, **Save .srt**
   (subtitles with timings) or **Copy the text**.

Under **What they are for** choose a model for each use: the files on this page, the audio
attached in chat (by default the same as for files) and translation into English (by default
the best downloaded one that can translate: turbo and Parakeet do not translate).

Under **Options** you can set the language (more reliable with short or noisy files; Parakeet
always detects it by itself), translate into English, keep the **VAD filter** on, which skips
the parts without speech (it avoids made-up sentences on music and long silences and speeds
up files with many pauses; it downloads by itself, 885 KB, with the first Whisper model) and,
with the NVIDIA version, choose the GPU or always the processor.
On the GPU the model sits next to the loaded chat models: if there is no room, the
transcription says so and offers **Transcribe on the processor**. Long recordings are split
into parts of about 10 minutes, cut at pauses. The model stays in memory while it works and
closes by itself after 5 minutes without transcriptions.

**In chat** you can also attach (or drop) an audio file: it is transcribed straight away, with
its progress on the attachment, and **Send** waits for it. The model receives the text, so it
works with any local or cloud model; the conversation keeps the text, not the audio.

## Voice

In the chat you can **speak** instead of typing and **hear** the replies. Everything stays on
your computer: Whisper transcribes your voice (the **Transcription** page must be ready, with
whisper.cpp and a model) and the audio is not saved.

- **Hold to talk**: hold the **microphone** button next to the message box (or the **F9**
  key) and speak; when you let go, the text lands in the box, to review and send. The
  microphone is on only while you hold it: the button turns red and the ring around it
  follows your voice. A recording lasts at most 5 minutes.
- **Replies read aloud**: if you spoke the message, the reply is read by itself, sentence by
  sentence as it arrives. Every reply has a **Read aloud** button; **Stop reading** stops it,
  and reading also stops when you press the microphone, send another message or switch
  conversation. Code blocks, tables and formulas are not read: they are announced.
- If Windows denies the microphone to the app, the error offers **Open the microphone
  settings**: in **Privacy & security → Microphone** allow access for desktop apps.

In **Settings → Voice** you choose:

- the **voice for Italian** and the one **for English** (the language of each reply is
  worked out from its text), with **Try** to hear it. By default the Windows voices are used,
  already installed; on an Italian Windows they are usually Italian only, so English replies
  need an English voice;
- the **Piper voices**, more natural, to download (25–64 MB each): Paola, Miro and Riccardo
  in Italian, Amy, Ryan and Lessac in English. They run on the processor, so they take no
  graphics memory from the models. The engine, sherpa-onnx (8 MB), is downloaded with the
  first voice. Before the download the app shows the voice's **license**: some forbid
  commercial use;
- the reading **speed**, the **microphone** and the **speaker**;
- the **shortcut** to hold down to talk (click the field and press the key or combination;
  **None** removes it);
- **Send right after speaking** (off by default) and **Read replies to spoken messages aloud
  automatically** (on by default).

**Dictation** (Settings → Voice): by default dictation uses **Parakeet in memory**, a model
you download once (about 490 MB, together with sherpa-onnx if it is missing) that runs on
the processor. It loads while you hold the microphone, stays in memory while you use the
voice and closes after 5 minutes without dictation. It also works while the Transcription
page is transcribing a file, and the audio never goes through the disk. It recognizes 25
European languages by itself.

Until you download it, if you choose "The same as audio attached in the chat", or if the
Transcription page has a fixed language that Parakeet does not know, dictation uses the model
of the audio attached in the chat, in the transcription language, without translating. In
that case dictation is not available while a file is being transcribed.

Audio attached in the chat goes ahead of the files queued on the Transcription page: it
starts as soon as the current job finishes.

## Text to speech

The **Text to speech** page (in the sidebar, after Transcription) reads a text with the
app's voices and saves it as an **MP3** or **WAV** file, to listen to elsewhere or share.
Everything happens on your computer.

1. **Paste** the text or **open a file** `.txt` or `.md` (UTF-8), up to 200,000
   characters (about 3-4 hours of speech). Markdown is read as in the chat: code blocks and
   tables are announced and skipped.
2. Choose the **language** (detected from the text by default), the **voice** (by default
   the one in Settings → Voice for that language) and the **speed**. Next to a Piper voice
   you see its **license**: Miro, Ryan and Lessac don't allow commercial use of the file.
3. **Listen to the beginning** plays the first sentences; **Create the file…** asks where to
   save it, as **MP3** (128 kbps, the default) or **WAV** (lossless, about 5 times larger).

Files are created one at a time, sentence by sentence, with progress and the time left;
**Stop** ends the job and deletes the half-written file. Reading in the chat and the
companion's voice never wait for long files. When a file is done, **Show in folder** opens
it in File Explorer.

MP3 uses the Windows encoder: on "N" editions of Windows you need the **Media Feature
Pack** (Settings → Apps → Optional features); without it you can save as WAV.

**From models**: with the file tools on and a granted folder, a model can create an audio
file with the **create_audio** tool ("read this summary to me as an MP3"), inside the
granted folders and with the same approval as writing a file.

**From the local API**: `POST /v1/audio/speech` works like OpenAI's (`input`, `voice`,
`response_format` `mp3` or `wav`, `speed`) and returns the file; `voice` is the name or id
of one of the app's voices (list with `GET /api/voices`), or `auto`.

## Companion on the desktop

A character that lives on the desktop, in a transparent window always on top. Turn it on
from the **Companion** page (or from the notification area icon menu); it comes back by
itself when the app starts.

- **What it does:** it walks along the bottom edge of the screen, sits down, gets bored and
  falls asleep when the PC is idle (you choose after how long, or never); when you come back
  it wakes up happy. Clicks pass through to the windows below, except on the character.
- **Moving it:** drag it anywhere and it stays there, also after a restart. Dropped near the
  bottom edge it walks again; "Walk around" can be turned off from the page or its menu.
- **Its menu:** right-click the character (open the app, walk around, change size, hide).
  Double-click opens PersonAIly Hub.
- **Change size:** from the right-click menu, two sliders for the character's height and
  width (from 50% to 300%); it changes while you move them and is saved with “Save”. Each
  character keeps its own size, multiplied by the Size on the page. With “Keep proportions”
  off the character gets taller or wider.
- **It sits in different ways:** sideways, turned toward the screen to watch what you do,
  cross-legged, on one side leaning on a hand, hugging its knees, or with its knees up; now
  and then it changes position. A character made of images needs the images of those states
  (if they are missing it uses the sitting one).
- **Gestures:** if your message starts with a greeting (“Hi”, “Good morning”, “Hey”…) it
  waves at you while it thinks of the reply; the model can also wave by itself with
  `[wave]`. When it comments on something it saw on the screen it can point at it with
  `[point]` or `[point:x,y]` (x and y as percentages of the screenshot): a VRM character
  raises its arm toward that spot and looks at it; an image character shows its “Pointing”
  image, if it has one.
- **It does not show in screen captures:** neither yours nor, later, the ones it will take
  to look at the screen.

### Characters

Each character is a package: a folder with `companion.json` and its images. Pino, the
built-in frosty pine, is always available.

- **Making one:** **Duplicate** Pino (or another one) and then **Edit**: name, description,
  author, terms of use, personality and an image for each state (idle, walking, sitting,
  bored, sleeping, dragged, listening, thinking, talking, mouth open and closed, happy, sad,
  surprised, not looking), plus emotions with any name you like. PNG, GIF, WebP, SVG and
  JPEG work, animated too, up to 20 MB each. Only "Idle" is required: missing states use a
  similar image.
- **Importing it:** from a folder or a `.zip`. The personality of a character made by others
  is a prompt the model will follow: the app shows it to you before using it. The author's
  terms of use can be read in its card.
- **Sharing it:** **Export** saves it in a `.zip` to give to anyone. Characters are included
  in backups.
- **The format** of `companion.json`:

```json
{
  "format": 1,
  "name": "Snow",
  "description": "…",
  "author": "…",
  "license": "terms of use",
  "personality": "You are Snow, …",
  "avatar": {
    "type": "images",
    "walkFacing": "right",
    "states": { "idle": "idle.png", "walk": "walk.gif", "happy": "happy.webp" },
    "emotions": { "angry": "red.png" }
  },
  "voice": { "type": "piper", "model": "voice/model.onnx", "tokens": "voice/tokens.txt", "rate": 1.0 }
}
```

`walkFacing` says which way the walking image faces (`left`, `right` or `front`): the app
mirrors it when walking the other way. The voice can be one of the app's voices
(`{"type": "app", "engine": "windows", "id": "…"}` or `"engine": "piper"` with the catalog
id) or a Piper/VITS voice **in the sherpa-onnx format** put in the package: the `.onnx`
model (with the sherpa-onnx metadata), `tokens.txt` and, if you like, the `espeak-ng-data`
folder (`"espeakData"`); without it, the app uses the one of a downloaded Piper voice. A
"raw" Piper voice (`.onnx` with `.onnx.json`) must first be converted with the sherpa-onnx
script.

### 3D characters (VRM)

A **VRM** model (the open format of 3D avatars; you can make one for free with VRoid
Studio) becomes a 3D character. **Import a VRM model** picks a `.vrm` file (VRM 0.x or 1.0,
up to 250 MB): the app wraps it in a package, with the name and author written in the
model; then add the personality and the voice as for any other character.

- **What it does:** it breathes and sways a little, blinks, follows the mouse with its head
  and eyes, turns toward where it walks (with real steps: knees, feet, hips and arms moving
  together, in time with the distance it covers), sits and falls asleep, dangles when you drag it,
  and its hair and clothes move with the model's physics (also when the window moves). While
  it speaks its mouth follows the voice; while it thinks it looks up; when it doesn't look at
  the screen it closes its eyes and turns its head.
- **Emotions:** happy, sad and surprised use the model's expressions with the same name, if
  it has them. In **Edit** you can choose another expression for each, or add emotions with
  the name you like tied to one of the model's expressions (the model will use them as
  `[angry]`). **Change the model…** replaces the `.vrm` and keeps the rest.
- **Terms of use:** the ones written by the author in the model are shown in the card
  (who may use it, commercial use, redistribution, and so on). The app doesn't check them:
  following them is up to you.
- In `companion.json` a VRM character has
  `"avatar": {"type": "vrm", "file": "model.vrm", "emotions": {"angry": "angry"}}`.
- The model is drawn with three.js, which is loaded only with a VRM character. A 3D
  character uses more memory and graphics card than an image one; its window is taller,
  because the character is standing.

### Talking to the companion

- **Writing:** click the character: the speech bubble opens with the message box.
- **By voice:** hold its shortcut, speak and let go (push to talk, as in the chat). By
  default it is **F10** and works with any app in the foreground; in the Companion page you
  can choose another one, or use the chat's (F9): then it works for the companion only when
  PersonAIly Hub is not in the foreground.
- **The model** is chosen in the Companion page (local or cloud). A local model must be
  loaded first: the companion does not load it by itself.
- **A single conversation** that goes on over time: it also shows in the Chat as
  “Companion · name”. Choose its tools there; confirmations appear in the bubble (“Allow” /
  “Deny”). When it gets too long, it is summarized.
- **The voice:** with “Reads replies aloud” on, it answers aloud with the character's voice
  (or the one chosen in Settings → Voice) and the mouth follows the sound. “Stop” in the
  bubble interrupts reply and reading.
- **Emotions:** the model can start the reply with `[happy]`, `[sad]`, `[surprised]` or one
  of the character's extra emotions: the app removes it from the bubble and shows it on the
  character. In the Chat the mark stays visible.

### Letting it see the screen

- **On request:** “Look” in the bubble (it also sends what you wrote) or “Look at the
  screen” in its menu: the screen dims and you **drag a rectangle** over the area to show
  it; a click or Enter sends the whole screen, Esc cancels.
- **In words** (“look here”): it looks by itself at **the whole screen** it is on.
- **It needs a model that sees images**, for example a local model loaded with its vision
  component (mmproj). If its model can't, choose an “eyes” model that describes the screen
  in words. By default only local models see the screen: a cloud model must be allowed on
  purpose, because the screenshot leaves the PC.
- **Captures are not saved:** they stay in memory and only the latest ones (2 by default)
  are in the context; the conversation keeps “[Screenshot taken at 14:32]”.
- **Don't look:** for 15 minutes, an hour or until you say so, from the bubble, its menu,
  the notification area or by asking it. While it lasts the app captures nothing; if you ask
  it to resume, the app asks you to confirm.
- **Excluded programs and titles:** if one of those windows is visible, no capture is made
  (the most common password managers by default). This lowers the risk but doesn't remove
  it: for sensitive things use the pause.

### When it speaks on its own

On the Companion page, **Initiative** section:

- **How often** (never, rarely, normal, often) and **how many times a day** at most. Under
  every spontaneous message there are **Less often** and **Not now** (quiet for an hour).
- **Quiet hours** (23:00 to 8:00 by default) and **do not disturb**: with a full-screen game,
  video, presentation or video call it stays quiet, doesn't look and doesn't read; you can
  also turn it on by hand for 30 minutes, one or two hours, from the bubble, its menu, the
  notification area or the page.
- **What it talks about:** it greets you when you come back after a long break, warns you
  before schedules and when a scheduled agent has finished, suggests a break after an hour or
  two of continuous use, comments on the screen now and then (off by default). With
  "Notices when something changes on the screen" (off by default) it takes a glance every
  minute, a grey thumbnail that never leaves the PC: if the screen changed a lot it really
  looks and comments only if there's something interesting (at most every 12 minutes). When
  the mouse stays still for a few seconds, a VRM character stops following it and looks
  around a little, or looks at you. If you allow
  it, it knows the **name** of the program in the foreground, never the title.
- **It never loads a model by itself:** if its local model isn't loaded, it waits. With a
  cloud model every message counts towards the spending limit. If it has nothing to say,
  nothing appears. In the Chat these messages are marked “On its own initiative”.
- **Reminders:** “remind me in 20 minutes to…”, “at 18:30…”. At the right time it tells you
  itself; if it's hidden or in “do not disturb”, a Windows notification arrives. The page lists
  and deletes them.

### Memory

- **General memory** (Settings → Memory): what every model remembers about you from one
  conversation to the next. They read and write it on their own when they notice something
  useful, or when you ask (“remember that…”, “what do you remember about me?”, “forget…”);
  every memory saved or removed shows in the conversation, and you can write and correct it
  too. It's on for every model, agents included: switch it off per conversation in the tools
  bar, or per agent.
- **Character memory** (Companion page): what that character remembers about its relationship
  with you. Each character has its own and also reads the general one. When you export a
  character, the memory stays with you unless you include it on purpose.

### Character sheet

When editing a character there is the **sheet**: who it is, temperament and traits, how it
talks (reply length, emoji, language, example lines), its relationship with you, its own
limits and how chatty it is. All optional: the app turns it into the system prompt. Below it,
**More about the character** takes in free text what doesn't fit the fields (or the whole
character, for those who prefer to write it their own way, as in imported characters): in the
prompt it comes before the sheet. **Show the resulting prompt**, **Try** (a question to the model
without touching its conversation) and **Fill in from a description** (the companion's model
writes it from a couple of lines; read it again before saving).

### Ghost mode and size

- A **shortcut** (on the Companion page) or the notification area item make the character
  click-through and almost invisible, to work under it.
- The **size** is a slider from 0.5 to 2.
- A tap on the head is a pat: a VRM character closes its eyes, happy.

## VS Code

Install `personaily-hub-vscode_<version>.vsix` (in VS Code: **Extensions → ⋯ → Install from
VSIX…**). The extension talks to the app or, when the app is closed, starts the headless core
(`app-server`) by itself.

- A chat panel with the app's conversations and the open file as context.
- `Ctrl+Alt+I` asks for a change to the selection: it arrives as a diff to accept or reject.
- Agents to start and follow, with confirmations as notifications.
- Inline code completion with a local code model (for example Qwen2.5-Coder), off by default.

The address and token of the local API are in **Settings → Local API**: other
OpenAI-compatible programs can use them too.

## Backup, updates and bug reports

- **Settings → Data backup:** saves conversations, agents, settings, presets, skills, plugins and companion characters in a `.zip`;
  **Restore from a backup** puts it back at the next start. API keys stay in the Credential
  Manager.
- **Settings → Updates:** at startup the app checks for a new version, downloads it, verifies
  its signature and installs it. The check can be turned off.
- **Settings → Reporting a problem:** **Copy diagnostic information** prepares a text to attach
  to a bug report, without keys, conversations or user name.
- Data lives in `%APPDATA%\dev.personaily.hub`.

## Keyboard and accessibility

- `Ctrl+K` opens the command palette: pages, new conversation, export, theme, conversation
  search.
- `Tab` right after opening reaches the **Skip to content** link.
- In the conversation list `F2` renames the selected one.
- In permission requests the buttons are reachable with `Tab`; `Esc` closes the palette and the
  guided setup.
- Screen readers announce the model's reply when it is complete, errors and permission
  requests. Both the light and the dark theme meet the WCAG AA contrast ratios.

## Troubleshooting

**The model does not fit in memory.** Reduce the context, use the `q8_0` KV cache (already the
default), a smaller quantization, or the RAM / hybrid placement.

**The model is slow.** In RAM that is expected; in VRAM, look for the "spilling into RAM"
warning: VRAM is not enough and the driver is using system memory.

**A local agent gets stuck.** Small models sometimes repeat the same path for minutes: the
per-step token limit stops them. Giving the agent a single folder and a precise task helps too.

**SmartScreen warns at every installation.** The executables are not yet signed with an
Authenticode certificate; update signatures, on the other hand, are always checked.
