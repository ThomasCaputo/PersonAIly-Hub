# Changelog

All notable changes to PersonAIly Hub. Versions follow [Semantic Versioning](https://semver.org).
The section of each version is also used as the release notes shown by the in-app updater.

## [Unreleased]

### Added

- **Companion on the desktop** (first part): a character that lives on the desktop, in a transparent window always on top, out of the taskbar and out of screen captures. Clicks pass through to the windows below, except on the character. It walks along the bottom edge of the screen, sits down, gets bored, falls asleep when the PC is idle and wakes up happy when you come back. Drag it anywhere and it stays there, also after a restart; drop it near the bottom edge and it walks again. Right-click for its menu, double-click to open the app; it can also be shown or hidden from the notification area. Configure it in the new **Companion** page.
- **Talk to the companion**: click it to write in its speech bubble, or hold its shortcut and speak, from any app (its own key, F10 by default, or the chat's F9 when PersonAIly Hub is not in the foreground). It answers with the chosen model (local or cloud) in one conversation that goes on over time, is summarized when it gets too long and also shows in the Chat (where the character answers too, whatever the chat's system prompt), with the chat's tools and confirmations (asked right in the bubble). Replies are read aloud with the character's voice, and the mouth follows the sound; the model can show an emotion (`[happy]`, `[sad]`, `[surprised]` or the character's own), which the app removes from the text and shows on the character. Configure model, voice and shortcut in the Companion page.
- **Characters you can make your own**: every character is a package with `companion.json` and an image (PNG, GIF, WebP, SVG or JPEG, animated too) for each state, plus extra emotions and, for later, a voice. Import one from a folder or a `.zip`, duplicate **Pino** (the built-in frosty little pine) to start from him, change name, personality and every image from the app, export it to share it. The author's terms of use are shown, and the personality of an imported character is shown before using it. Characters are included in backups.
- **The companion can look at the screen** when you ask: with “Look” in its bubble, from its menu or in words (“look here”). When it looks by itself it sees the whole screen it is on; when you ask with “Look”, you drag a rectangle to choose the area it sees (a click or Enter: the whole screen); the capture stays in memory, never on disk, and only the latest ones (2 by default) stay in the context, the older ones become a line of text. “Don't look” for 15 minutes, an hour or until you say so, from the bubble, its menu, the notification area or by asking it: the app enforces the pause, and resuming from the model always asks for your confirmation. Programs and words in window titles where it never looks (password managers by default). If its model can't see images, an “eyes” model can describe the screen in words. Only local models see the screen, unless you allow cloud models.
- **3D companions (VRM)**: import a `.vrm` model (VRM 0.x or 1.0, for example made with VRoid Studio) and it becomes a 3D character on the desktop. It breathes, blinks, follows the mouse with its head and eyes, turns toward where it walks, sits, falls asleep and dangles when dragged; hair and clothes move with the model's physics, also when the window moves. Its mouth follows the voice, and emotions show with the model's expressions (happy, sad and surprised on their own, plus extra emotions tied to any expression of the model, chosen in the Companion page). The terms of use written by the author in the model are shown in its card. Change the model of a character without losing the rest; VRM characters are exported, imported and backed up like the others. three.js is loaded only with a VRM character.
- **Long-term memory** for all models: what they remember from one conversation to the next (your name, your projects, how you like answers). Models save and remove short memories with the new “Memory” tool, with no confirmation but always visible in the conversation; you can read, search, edit, add and delete them in **Settings → Memory**. Models read and write it on their own when they notice something worth keeping, or when you ask (“remember that…”, “what do you remember about me?”, “forget…”). On by default for every model, in the Chat, agents and schedules; switch it off per conversation in the tools bar or per agent. The “Memory” MCP server is no longer among the suggested MCP servers: the memory is built in. When a long conversation is summarized, the important things are saved as memories. Everything stays on your PC and is included in backups.
- **Each companion character has its own memory**, separate from the general one: it reads both, normal models read only the general one. See and edit it on the Companion page. An exported character doesn't carry its memory unless you choose to include it.
- **The companion speaks on its own**: a greeting when you come back after a long break (VRM characters and Pino wave), a few words now and then, an announcement before a schedule and when a scheduled agent has finished, a suggestion to take a break after an hour or two of continuous use, comments on the screen every N minutes (off by default, with the screen view rules). Frequency (never, rarely, normal, often), a daily limit, quiet hours (23:00–8:00 by default) and **do not disturb** with full-screen programs, presentations and video calls, or by hand for 30 minutes to 2 hours. It never loads a model by itself, and when it has nothing to say nothing appears. Under each spontaneous message: “Less often” and “Not now”. In the Chat these messages are marked “On its own initiative”. Optionally it knows the name of the program in the foreground (never the title).
- **Reminders**: ask the companion “remind me in 20 minutes to…” or “at 18:30”: it reminds you itself, or with a Windows notification if it is hidden or in do not disturb. The Companion page lists and deletes them.
- **Character sheet**: describe a character field by field (who it is, temperament and traits, how it talks, example lines, its relationship with you, its own limits, how chatty it is); the app turns it into the system prompt, and the free-text personality, now under the sheet as "More about the character", adds what doesn't fit the fields. See the resulting prompt, **try** it with a question without touching the conversation, or **fill it in from a description** written by the companion's model. An imported sheet is shown before use, like the personality.
- **Update llama.cpp from the app**: Models → Engine checks for the latest stable llama.cpp version on GitHub (when you open it, unless update checks are off in Settings, and with "Check for updates") and installs it with one click, next to the current one, which stays so you can go back by deleting the new one. Files are checked with the SHA-256 published by GitHub before being extracted.
- **Faster local models with multi-token prediction (MTP)**: when a model has an MTP head next to it (like the `mtp-….gguf` of Gemma 4), it is loaded with the model and proposes the next tokens, which the model checks all at once: same answers, almost twice as fast (Gemma 4 12B on an RTX 3060: from 37 to about 70 tokens per second), for about 0.3 GB more. On by default; switch it off in the model's card under "Speed-ups and add-ons". Downloading a model from Hugging Face also downloads its MTP head.
- **Draft models and LoRA adapters**: a model without an MTP head can use a smaller model with the same vocabulary as a draft, and LoRA adapters next to a model can be switched on with their strength, in the model's card. The memory estimate includes them.
- **Support files are recognized from their metadata**: vision components, MTP heads and LoRA adapters are attached to the model they belong to, whatever their name, and the ones that go with no model are listed at the bottom of Models → Local models, so you know what takes up disk space.
- **Text to speech into files**: the new **Text to speech** page reads a text (pasted, or opened from a `.txt` or `.md` file, up to 200,000 characters) with the app's voices and saves it as **MP3** (128 kbps, with the encoder built into Windows) or **WAV**. Choose language, voice and speed, listen to the beginning first, and follow the progress sentence by sentence; stopping deletes the half-written file. The page shows the license of the chosen voice and whether it forbids commercial use. Long files never make the chat reading or the companion wait. Models can create audio files too, with the new **create_audio** tool (inside the granted folders, with the same approval as writing a file), and so can other programs, with **`POST /v1/audio/speech`** in the local API (compatible with OpenAI's) and **`GET /api/voices`**.
- **Create images on your PC**: the new **Images and video** page creates images with [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp), installed from the page like llama.cpp (CUDA, Vulkan for NVIDIA, AMD and Intel GPUs, or processor only) and updated with the same button. Write a description (and what to avoid, for the models that use it), choose a format or your own size, how many images, a random or fixed seed, steps and guidance (prefilled with the model's recommended values), and optionally a starting image with how much to change it. Progress goes step by step with a preview, and jobs wait in a queue, one at a time. The catalog has Z-Image Turbo (Q4, Q8, BF16), FLUX.1 schnell, Qwen-Image and SDXL, each with its license and whether commercial use is forbidden; the page proposes the one that fits your PC's memory and shows the memory of every model. When a model doesn't fit in the free VRAM, the page asks: free the GPU (chat models are unloaded and come back afterwards), move parts to RAM (slower), or cancel; the page warns when even moving parts to RAM won't fit. Large images decode in tiles on their own, so 2048×2048 works on a 12 GB card. If the engine closes in the middle of a job (for example when memory runs out), the error says so and offers the same choices. Nothing is unloaded on its own. Time estimates come from measurements on your PC. The engine starts only when needed and closes after 5 minutes without work.
- **Image gallery**: every image with its description, model and settings. **Redo** puts them back in the form, **Use as starting image**, **Show in folder** and **Delete**. Images are PNGs in the `media` folder (or a folder of your choice), with description and settings inside the file (can be switched off). The Video tab arrives with a later version.
- **Edit images on your PC**: Images and video → **Edit** changes an image of yours or one from the gallery (**Edit** in its card). **With words** (“make it night”, “remove the person on the right”) with Qwen-Image-Edit 2511 or FLUX.1 Kontext; **On an area**: paint the area to redo with a brush and say what to put there, with how much to change it; **Extend** the canvas on any side (or make it square), and the model invents the new part; **Upscale** ×2 or ×4 with Real-ESRGAN. Areas and extensions are worked at the model's size and put back into the image at its own size, with soft edges: the rest of the image stays exactly as it was. Every model that creates images can also redo an area; FLUX.1 Fill is made for it. The Models section is now grouped by use, with the model recommended for this PC for each one.
- **Your own image models and LoRA**: **Add a model…** takes a `.safetensors` or `.gguf` file you downloaded: a single-file Stable Diffusion 1.x or SDXL model, or a variant of a catalog model (which lends it encoders and VAE). **Add a LoRA…** does the same for LoRA, which you then pick with their weight in Create and Edit. Files enter the models folder through a link, taking no extra space (a copy if they are on another drive); removing them deletes only that.
- **Ghost mode**: a shortcut (and an item in the notification area menu) makes the character click-through and almost invisible, to work under it. The size is now a slider from 0.5 to 2. VRM characters wave, stretch when bored and react when you pat their head.

### Fixed

- **Memory estimate of Gemma 4 12B** (and other models that write the KV heads layer by layer): the KV cache was counted 16 times too large in the global layers (15 GB instead of about 1.2 GB at 112k tokens), so the model seemed not to fit.
- **Support files are no longer listed as models**: vision components named like `….mmproj-Q8_0.gguf` (mradermacher) are now recognized and attached to their model, and the multi-token prediction heads of Gemma 4 (`mtp-….gguf`) are no longer shown as models.
- With several llama.cpp builds installed, the newest one is chosen by build number, not alphabetically.
- **Cloud provider address**: an address with a space inside is refused with a clear message, and a pasted endpoint (`…/v1/chat/completions`, `…/v1/models`, `…/v1/messages`) is trimmed to the base address. Before, such a provider was saved but found no models.
- Local API: renaming, deleting or reading the messages of a conversation that doesn't exist now answers 404 instead of a silent success.
- `create_audio` asked for MP3 with a `.wav` name now creates `name.mp3`, not `name.wav.mp3`.
- VS Code: inline completion warns once when the loaded model doesn't look like a code model (it would answer, but with useless suggestions).
- `pin-project-lite` updated from the yanked 0.2.17 to 0.2.19.

## [1.5.0] — 2026-11-30

### Added

- **Longer context with YaRN**: models whose file allows it can be loaded with up to twice their native context (Models → "Extend the context with YaRN"). The new maximum is shown, and the loaded model's panel shows the YaRN factor.
- **Audio transcription on this PC** with whisper.cpp, in a new **Transcription** page: install whisper.cpp (NVIDIA GPU or processor only), download a Whisper model (large-v3-turbo recommended, a compressed version, or large-v3) or add one you already have, choose the spoken language or let it detect it, and optionally translate into English. Pick one or more MP3, M4A/AAC, FLAC, OGG Vorbis or WAV files: they are transcribed one at a time, with progress, and saved as `.txt` or as `.srt` subtitles with timings. Long recordings are split at pauses into ten-minute parts. Audio never leaves the computer and no ffmpeg is needed. On the GPU the model must fit in the free VRAM next to the loaded chat models; if it does not, the app offers the processor.
- **More transcription models, one per use**: a catalog with Parakeet TDT 0.6B v3 (NVIDIA, 25 European languages, the fastest: about 5 to 11 times real time on the processor), large-v3-turbo (also q8_0 and q5_0), large-v3, medium and small (also compressed). Each model shows its languages, whether it translates and its memory, and the one recommended for the PC is marked. Choose a model for files, one for chat attachments and one for translation (turbo and Parakeet cannot translate, so translation uses a model that can). A **VAD filter**, on by default, skips the parts without speech: no more made-up sentences on silence and music, and faster files with long pauses.
- **Voice in chat**: hold the microphone button (or **F9**, configurable) and speak; when you let go, Whisper transcribes on this PC and the text lands in the message box, to review and send (or sent straight away, if you choose so). The microphone is on only while you hold the button, and the audio is not kept: it stays in memory (with Parakeet, in a temporary file deleted as soon as the text is ready). Replies to spoken messages are **read aloud** sentence by sentence while they arrive, and every reply has a **Read aloud** button. Code blocks, tables and formulas are announced instead of read. Reading uses the Windows voices (no download) or more natural **Piper voices** run on the processor by sherpa-onnx, downloaded from Settings → Voice after showing their license. Settings → Voice also chooses a voice per language, the speed, the microphone and the speaker.
- **Audio files as chat attachments**: an attached (or dropped) audio file is transcribed straight away, with its progress on the attachment; "Send" waits for it, and the model receives the transcript as a text attachment, so it works with any local or cloud model.
- **What to do when the context is full**, chosen per chat (local models): forget the oldest messages, summarize them, or stop and warn. The app measures each request with llama.cpp before sending it, instead of failing with a raw error.
- A transcription part that fails (for example an occasional "CUDA error: device not ready" on the GPU) is tried again, and then on the processor if it was on the GPU, instead of losing the whole job.
- The transcript `.txt` reads as text: a line per sentence (or after a pause of 3 seconds or more), instead of a line per subtitle, which on difficult recordings broke sentences into lines of one or two words. Parakeet's `<unk>` marks for sounds it cannot write are removed.
- **Faster dictation that never waits**: Settings → Voice → Dictation can download **Parakeet in memory** (about 490 MB), run on the processor by sherpa-onnx. It loads while you hold the microphone and stays loaded while you use the voice, so dictation no longer reloads a model for every sentence, works even while a file is being transcribed, and the audio never touches the disk. Without it, dictation works as before.
- Audio attached in the chat goes ahead of the files queued on the Transcription page, since it holds back sending the message.
- Transcribed text is never written to the transcription engine's log, so it does not end up in the diagnostics report. A transcription part that hangs is stopped after 30 minutes and tried again.

### Fixed
- **Piper voices produced no audio**: sherpa-onnx 2.x no longer reads the espeak-ng data the voices need, so the app goes back to sherpa-onnx 1.13.8. If you had already downloaded a Piper voice, press "Download" again in Settings → Voice: only the library is downloaded, and the old version is removed.
- **Confirmation dialogs never appeared and the action ran at once** (deleting servers, providers, skills, plugins, agents, schedules, presets and models, restoring a backup or an agent's folders, a new API token, clearing the action log, opening links in replies). They now show a real window and "Cancel" stops the action.
- Attachments and the text being written in the chat are kept when you switch to another page and back, and an attached audio file keeps transcribing meanwhile.
- Attachments and the text being written belong to their conversation: switching chat (or starting a new one) no longer carries them along, and they are back when you return. A branch from one of your messages puts its attachments, images included, back in the message box.
- Single line breaks in replies are kept: a poem or a list written line by line no longer ends up on one line.
- "Redo the changes" in an agent session switches the button back to "Undo the changes".
- With the English interface, tool results are translated too (written files, terminal output, MCP resources and their descriptions), and so is the MCP 401/403 error with the OAuth hint.
- Embedding models (local BERT-like ones, and cloud embedding, speech, image, video and music models) are no longer offered for chat, agents and schedules.
- Compare starts the right column on a second loaded local model, or the last cloud model used in chat, instead of the first cloud model in the list.
- A cloud model that answers "not found" suggests "Refresh models".
- The command palette unloads one model at a time when several are loaded, or says it unloads them all; in Italian the status bar uses the singular "+1 altro".
- A reply stopped halfway is marked "reply interrupted" in the chat and in the Markdown export.
- A scheduled run with refused actions ends as "Partly finished" and notifies with "only if something goes wrong".
- Agent cards and schedules show the model name used elsewhere ("Qwen2.5 7B Instruct") instead of the file name.
- The local API answers a malformed JSON body with the usual `{"error": {...}}` object.
- The diagnostics report says "automatica" instead of "None" when no engine variant is chosen; MCP form placeholders are in English with the English interface.

## [1.4.2] — 2026-11-27

### Changed
- **New look:** the interface takes the colours of the app icon (pine green and glacier blue)
  in both the light and the dark theme, instead of the old indigo. Pages are centred in the
  window instead of sticking to the left, each section is its own panel, models and providers
  have an icon, the sidebar shows the real logo with a row of pines at the bottom, and an empty
  chat greets you with the logo.
- The window opens larger: 1320 × 800 instead of 1100 × 720.
- **The system prompt belongs to the conversation:** each chat keeps its own and a new chat
  starts without one; before, it was saved per model, so it stayed the same in every chat with
  that model and came back after being changed. Prompts saved with a model are no longer used
  (Compare sends none; the local API uses the conversation's one when the request has none).

### Fixed
- Each conversation remembers its model: reopening it brings back the model it was using,
  instead of whatever was chosen last. With several local models loaded, the parameters panel
  and the context meter now follow the chosen model, not the primary one.
- Emptying the Hugging Face search box also clears the results of the previous search.

## [1.4.1] — 2026-11-27

First published version with the changes of 1.4.0, whose build stopped before release.

### Fixed
- The interface and the VS Code extension did not build because of an English translation
  written twice; 1.4.0 was never published for this reason.
- The checks run before a release now also build the interface and test the VS Code extension,
  like the automatic checks on GitHub, and the GitHub workflows use the current versions of
  `actions/checkout` and `actions/setup-node` (Node.js 24).

### Added
- **Several local models together:** with "Several local models together" on (Models → Engine,
  off by default), "Load" adds a model next to the ones already loaded, each with its own
  `llama-server`, as long as it fits in this PC's memory: there is no fixed number, the app keeps
  a margin free for the system (5% of VRAM, at least 512 MB; 10% of RAM, at least 2 GB) and an
  optional "At most" cap. "Loaded models" shows each model with its memory, "Make primary" and
  "Unload"; a model that does not fit offers "Unload the others and load". The primary model is
  used wherever none is chosen (existing chats and agents, `local` in the API, VS Code); chats,
  model comparison and agents can pick any loaded model by name, and the local API accepts
  `local/<file name>`.
- **Agents working together:** an agent can have its own local model, which it loads by itself
  when it starts if it fits next to the others. When a coordinator hands out several tasks in the
  same turn, the helper agents now work in parallel and their reports come back together.
- **Scheduled agents:** in Agents → Schedules (or with "Schedule" on an agent's card) an agent
  can run a task by itself once, every day (also only on chosen days) or every few hours. If the
  agent uses a local model, the chosen model is loaded at the set time and unloaded when the
  work is done, if the schedule loaded it and nobody else used it meanwhile; when another model
  is loaded the schedule waits for it to be unloaded, or replaces it as soon as nobody is using
  it. Nobody is there to approve anything, so whatever would ask for approval is refused (the
  form lists what will be refused with the agent's permissions). Every run is a normal session
  marked "scheduled", with a Windows notification of the result; "Run now" tries it straight
  away. A run missed while the app was closed or the PC off is done once when the app is back,
  or skipped. New "Start with Windows" option: the app starts in the notification area when you
  sign in. Local API: `/api/schedules`.
- **Schedules and several local models:** schedules due together now run at the same time when
  they use different models (or a cloud model); only those on the same local model still take
  turns. A model loaded by a schedule is unloaded at the end unless someone used *that* model
  meanwhile: chatting with another model no longer keeps it loaded. "Replace it" frees room only
  among the models nobody is using at that moment.

## [1.4.0] — 2026-11-27

Not published: the build stopped on a translation written twice. Its changes are listed under
1.4.1.

## [1.3.2] — 2026-11-26

### Added
- **Fallback models:** a queue of cloud models to try, in order, when the chosen one returns an
  error (busy, too many requests, credit used up…). Settings → Fallback models holds the default
  queue; each chat (the "Fallback" menu above the messages) and each agent with a cloud model
  follows it or gets its own, starting as a copy of the default one. The reply starts again with
  the first model in the queue that answers, and stays with it until the end; any text the
  failing model had already written is discarded. A note above the reply says which model
  answered instead of which, and every message shows the name of its model. Model comparison
  keeps using exactly the models you picked.

### Security
- Updated the `cookie` library used by Tauri to 0.18.3, which fixes RUSTSEC-2026-0594 (private
  cookie nonces could repeat in processes that fork).

## [1.3.0] — 2026-11-26

### Added
- **MCP servers in chat:** the tools bar above the messages has an "MCP servers" menu to pick,
  for each conversation, the servers its model can use (also among the defaults for new
  conversations). The servers stay running between messages and close after 10 idle minutes.
  In chat every MCP tool asks for confirmation, even with "Allow everything in the folders",
  until you choose "Always allow" for that tool.
- **Skills:** ready-made instructions for certain tasks in the open `SKILL.md` format, created in
  the app or imported from a folder or a `.zip` (Settings → Skills). With the new "Skills" tool
  on, in chats and agents, the model sees only their names and descriptions and loads the
  instructions and files it needs when a request matches. Skills are included in backups.
- **Browser sign-in (OAuth) for remote MCP servers:** services such as Notion or Linear connect
  with "Sign in" instead of a pasted token. The app discovers the service's authorization
  server, registers itself when the service allows it, signs in with PKCE through your browser
  and renews the token by itself. Tokens are stored in Windows Credential Manager. Notion and
  Linear are in the list of known servers.
- **`/` commands from MCP prompts:** typing `/` in a chat lists the prompts offered by the
  conversation's MCP servers; after filling in their arguments, the prompt's text lands in the
  message box, to review and send. Servers that can suggest values for an argument
  (`completion/complete`) show them in a list under its box as you type.
- **Plugins:** packages with skills, MCP servers, agents and `/` commands, in the Claude Code
  plugin format, installed from a folder or a `.zip` (Settings → Plugins). Installing starts
  nothing; uninstalling removes everything the plugin created, secrets included. Plugin commands
  appear in the `/` menu of every conversation. Plugins are included in backups.

### Security
- **VS Code extension:** the `personailyHub.serverPath` and `personailyHub.dataDir` settings are
  now read only from your user settings, never from a project's `.vscode/settings.json`. A
  cloned repository could otherwise make the extension start a program of its own, or point it
  at a fake core.
- **"Always allow" on a delegation to another agent** now covers only further delegations. It
  used to raise the whole conversation to "Allow everything", which also ran terminal commands
  without asking.
- **Cloud provider addresses:** `http://` is accepted only when the host really is this
  computer (`localhost`, `127.0.0.1`, `[::1]`). Addresses such as `http://localhost.example.com`
  passed the old check, and the API key would have travelled unencrypted.
- **Plugins:** remote (HTTP) MCP servers of a plugin no longer take `${VARIABLES}` from your
  environment, which could have sent a token of yours to a site chosen by the plugin. Their
  missing values are listed after the installation, to fill in Settings. Local servers are
  unchanged.
- **Limits:** a message from an MCP server can be at most 16 MB, and a backup to restore at most
  20 GB once extracted, so a broken server or a crafted file cannot fill memory or disk.
- Confirmation requests are now numbered: a late answer to an old request can no longer approve
  a different call that happens to have the same identifier.

### Fixed
- The "MCP servers" menu above the messages now shows servers added in Settings without
  reloading the app.
- Opening the desktop app while the headless core started by VS Code was working no longer marks
  that core's agent sessions as interrupted, and a pending backup restore is no longer skipped:
  the headless core now closes before the app opens its data.
- A backup restore that fails halfway puts everything back as it was and is retried at the next
  start, instead of leaving the app with an empty archive.
- Creating a backup no longer blocks chats and agents while the file is compressed (about 1.5
  seconds every 100 MB of data): the archive is locked only for its copy.
- Replacing a plugin with a version that cannot be installed (for example, because one of its
  skills has the name of one of yours) now leaves the installed version in place.
- A browser sign-in (OAuth) is no longer cancelled by a stray request to its return address; the
  app keeps waiting for the right one.
- While a reply is arriving, a code block opened with four backticks is no longer split at an
  inner line of three.

## [1.2.1] — 2026-11-22

### Added
- **Model comparison keeps its conversations temporary:** the two columns no longer land in the
  chat history on their own. "Save as conversation" (or "Save both") keeps the ones you want;
  the others are deleted with "New comparison" or when the app closes. The comparison also
  survives switching to another page and back.
- **Reasoning on or off at load time:** models that can think before answering (Qwen3, Gemma 4,
  DeepSeek R1…) get a "Reasoning (thinking)" option in their card; turned off, they answer
  right away.

### Fixed
- **"Conversation roles must alternate" error with Gemma 3** (and other models whose chat
  template has no tools or wants strictly alternating roles): tool calls and results already in
  the conversation are sent to these models as text, and consecutive messages from the same role
  are merged. When tools are enabled, a notice explains that the model cannot use them.
- **Searchable documents:** a folder revoked from the models, or removed from the searchable
  documents, leaves the index right away; before, its passages stayed searchable until the next
  indexing.
- **Searchable documents:** a file the embedding model rejects is skipped instead of stopping
  the whole indexing, and passages are sized to the embedding model's context (512 tokens for
  `multilingual-e5`).
- **Searchable documents:** searches keep the index vectors in memory (normalized) instead of
  reading them all from the database at every question; the copy is dropped when the index
  changes or the embedding model goes idle.
- **Reasoning option:** detected from precise template markers only; for gpt-oss, which cannot
  turn reasoning off, "off" means the lowest reasoning effort.
- **Memory estimate of split models:** tensors are read from every part, not just the first.
- **Searchable documents:** the `query:`/`passage:` prefixes are chosen from the embedding
  model's file name only, so a folder name containing "e5" or "nomic" no longer changes them.
- **False "spilling into RAM" warning** with models whose input embeddings are large, such as
  Gemma 4 / Gemma 3n "E" models: llama.cpp always keeps those tables in RAM, and the warning
  mistook them for the driver spilling VRAM.
- **Memory estimate:** it now counts the embeddings that stay in RAM separately, and sizes the
  KV cache of sliding-window and shared-KV layers as llama.cpp does (Gemma 4 E4B at 32K context:
  about 6 GB of VRAM instead of 9.6).
- With a model already loaded, the check before reloading counts its memory as free, instead of
  saying the same model no longer fits.
- **Quantization label** taken from the file name when it has one: mixed quantizations such as
  Unsloth's `UD-Q6_K_XL` were shown as `Q8_0`.

### Security
- Updated the `url` dependency to 2.5.9 (RUSTSEC-2026-0592: stack overflow on nested `blob:`
  URLs).

## [1.0.0] — 2026-11-20

### Added
- **Guided first start:** detects the GPU, installs the right llama.cpp build and suggests a
  model that fits your memory, or connects a cloud provider.
- **MCP over HTTP** ("streamable HTTP") for remote servers, with headers such as
  `Authorization` stored in the Credential Manager; **MCP resources** the agents can list and
  read; a list of **well-known MCP servers** to add with one click.
- **Prompt caching with Anthropic**, with cache reads and writes counted in the cost estimate.
- **Agents are sturdier with small local models:** short paths relative to the working folder,
  and a per-step token limit after which the agent is asked to try again more briefly instead
  of stopping.
- **Accessibility:** skip link, screen-reader announcements for replies, errors and permission
  requests, labels on every field, keyboard renaming (`F2`), reduced motion, checked contrast in
  both themes.
- **User guide** in English and Italian (`docs/user-guide.md`, `docs/guida-utente.md`).
- **Automatic updates.** The app checks GitHub for a new version at startup (can be turned off in
  Settings → Updates), downloads it, verifies its signature and installs it. The portable exe
  points to the releases page instead.
- **Data backup and restore** (Settings → Data backup): conversations, agents, settings and presets
  in one `.zip`. Before every database upgrade a copy is also kept automatically in `backups/`.
- **Diagnostic log** (`logs/core.log` in the data folder) and a "Copy diagnostic information"
  button for bug reports, with user name and profile path removed.
- **Conversation branches:** editing or regenerating no longer deletes anything; switch between
  versions with the ‹ › arrows. Export as JSON with all branches.
- **Model comparison:** two models side by side on the same message.
- **Hybrid GPU + CPU placement** for models that do not fit in VRAM, as an explicit advanced choice.
- **Searchable documents (local RAG)** with a local embedding model.
- **Restore points for agents:** undo everything an agent changed with one click.
- **Agents that delegate** parts of a task to other agents.
- **Inline code completion** in VS Code with a local code model (off by default).
- **Cloud spending limits**, per month and per conversation.
- **Command palette** (`Ctrl+K`) and drag-and-drop of files into the chat.
- The app keeps running in the notification area when the window is closed, and can unload the
  model after some idle minutes.

### Changed
- 1.0 is for Windows only; Linux and macOS come later.
- VRAM is read through the NVIDIA driver library instead of starting `nvidia-smi`.
- Release builds can be signed with Authenticode (SignPath or a local certificate) once a
  certificate is available.
- Faster streaming of long Markdown replies; smaller interface (KaTeX fonts in woff2 only).

### Fixed
- A lock file left by a crashed core no longer blocks the local API when Windows reuses its
  process id.
- Error messages shown in Italian while the interface was in English.
- A path like `\src\file.txt` written by a model pointed at the root of the drive and was
  refused; it is now relative to the agent's working folder.

## [0.1.0] — 2026-11-14

First public version: local GGUF models through llama.cpp, Anthropic and OpenAI-compatible cloud
providers, chat with tools and permissions, agents with terminal and MCP, local OpenAI-compatible
API and VS Code extension, Italian and English interface.

[1.5.0]: https://github.com/ThomasCaputo/personaily-hub/compare/v1.4.2...v1.5.0
[1.4.2]: https://github.com/ThomasCaputo/personaily-hub/compare/v1.4.1...v1.4.2
[1.4.1]: https://github.com/ThomasCaputo/personaily-hub/compare/v1.3.2...v1.4.1
[1.4.0]: https://github.com/ThomasCaputo/personaily-hub/compare/v1.3.2...v1.4.0
[1.3.2]: https://github.com/ThomasCaputo/personaily-hub/compare/v1.2.1...v1.3.2
[1.3.0]: https://github.com/ThomasCaputo/personaily-hub/compare/v1.2.1...ed79438
[1.2.1]: https://github.com/ThomasCaputo/personaily-hub/compare/v1.0.0...v1.2.1
[1.0.0]: https://github.com/ThomasCaputo/personaily-hub/compare/v0.1.0...v1.0.0
[0.1.0]: https://github.com/ThomasCaputo/personaily-hub/releases/tag/v0.1.0
