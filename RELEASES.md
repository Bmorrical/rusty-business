# Release notes

What changed in each version of Rusty Business™, newest first.

Each version gets one note, written here before that version is built. The
gate fails without it, and the release run stops before it asks GitHub for
anything. A merge into `main` gets no note of its own: what it changed is in
the note of the version it goes out in.

From 0.8.3 on, a version's note is also at the top of its page under
[Releases](https://github.com/Bmorrical/rusty-business/releases), above the
steps to install it. The pages of the versions before 0.8.3 hold those steps
alone. A release that is out is never changed, so their notes are here.

No version went out as 0.1.0, 0.4.0, or 0.8.2.

## 0.8.10

**Fixed**

- **A second release run stops at once.** The Release run now asks first whether its version is already out, and stops there, in its first seconds. Before, a second run for a version that was out passed every test and built all three apps again before its last step said so. Nothing was published twice either way: a release that is out is never changed.
- **A newer file lock in the Mac app's engine.** The engine's `filelock` library moves from 4.2.4 to 4.3.2, which clears the 30 advisories GitHub lists against the older one, 5 moderate and 25 low. Nothing else in the engine changed.

## 0.8.9

Released 2026-12-05.

**New**

- **Check the door.** In Settings, Installs, type another computer's address and select Check the door. The app says whether that computer's door is open, is closed, or does not answer, and what to check, before you pair. The check opens one connection and sends nothing.

## 0.8.8

Released 2026-12-03.

**New**

- **Two computers behind one door.** Settings, Couriers asks how many computers run Rusty Business™. With one, nothing changes. With two, you set one to serve the courier door and the other to stand by, and pair the first into the second under Installs. The door then offers a courier app both computers' models, and passes a question for the standby's models on to it. The standby turns courier apps away and tells them to ask the computer that serves the door.
- **Copy the connection.** In Settings, Couriers, name an MCP client such as Claude, then copy a `claude mcp add` command or the MCP JSON to paste into it. The copy holds a new key, made for that client, which goes straight to the clipboard and is shown nowhere else. The client shows under Paired, where Unpair takes the key away. With two computers, copy it on the one that serves the door.

**Fixed**

- **Two copies of the app open at once.** A second copy, opened while the first was downloading a model or the engine, cleared that download's files as it started, and the download failed. Now one download runs at a time across every copy open on the computer: a second copy says another download is running, and it never clears files a download is using.

## 0.8.7

Released 2026-12-02.

**New**

- **An engine for Windows.** The Windows installer now carries its model engine, llama.cpp's `llama-server`, so there is nothing else to install. It uses a graphics card through Vulkan where the computer has one that can, and the processor alone where it has none, and it runs on older processors too. The three Microsoft C++ libraries it needs come with it.
- **Install the engine in one click.** A copy on Windows that carries no engine, such as one run from source, offers Install the engine at the foot of the side and on the Installers page under Engine. With the WAN gate on, one click downloads the same pinned file from llama.cpp's releases on GitHub, checks it, and unpacks it for the app to start. Uninstall moves it to the Recycle Bin.
- **Choose files and folders on Windows.** The paperclip, a project's Choose..., and the picture check's Choose a picture now open Windows' own picker, as they open the Mac's on a Mac. Before, Windows was told to drop the files or type the folder's path. Dropping and typing still work.

**Fixed**

- **Folder paths on Windows.** A project's folder tools now show a path with forward slashes on Windows too, so a model can hand it back as it was shown.
- **The engine ends with the app on Windows.** Before, the engine stopped only on a clean quit. Ended any other way, by Task Manager, a crash, or an installer, the app left the engine running, holding its files and port 8080. Now Windows ends the engine when the app ends, however it ends.
- **The key path message on Windows.** When an outside engine's key path is not whole, Windows is now told to start it with a drive such as C:\ or with ~\, not with / or ~/.

## 0.8.6

Released 2026-12-01.

**New**

- **HEIC to JPEG says what it saved, and where.** Each copy is read back from its folder before the list calls it saved. Once nothing is left to convert, a box says how many JPEGs were saved and found, in which folder, and whether where each picture was taken was kept or left out. Each folder has its own Show in the Finder button, and a picture that failed is named, with why.
- **Boards kept encrypted.** The app keeps its own copy of each board, your notes on it, and the file it syncs with in one database, `boards.db`, which SQLCipher encrypts whole. Its key is made the first time, kept in the system's key store (the Keychain on a Mac, the Credential Manager on Windows, and the Secret Service on Linux), and never written to a file. A board file put in the `boards` folder is copied in and left where it is, and `rusty-business board export` takes a board out as a file.
- **Courier apps.** A program of your own, on another computer on your private network, can ask a model here a question. The app is its MCP server, with two tools: `models`, the chat models you turned on, and `ask`, which streams the answer back as it comes. It listens only while the LAN gate and the Courier breaker are both on. Pair a courier app from Settings, Couriers, with a six-digit code, and Unpair takes its key away. A request from a web page, or from outside your private network, is turned away.
- **The rig.** Settings, Rig, adds a computer on your private network with cards of its own, and the models its servers hold. A slider sets each model's share of one card or more, each card shows as a pie of the models that share it, and the app works out each model's split across the cards. The rig's models join the ones you can pick in the chat, and they answer at once, beside each other, while the models on this computer still take their turns. A picture never goes to the rig.
- **The rig starts its own servers.** Each card on the rig is split in shares, where its models share the card through MPS, or in slices, where each model gets a MIG slice of its own, and each model names its file on the rig. Send the split hands it, signed, to the rig helper, a small server that runs on the rig with Node alone and starts one llama-server per model with Docker Compose, and stops any no longer on the split. The helper turns away a split that is not signed with its key, and the app shows its answer only once it proves it came from the helper. No key crosses the network.
- **Rules for the Workflow.** Every move of a slice is checked against four rules coded into the app, with tests: lanes in order, each lane by its own party, only you take a slice into main, and a runner keeps to its time. Settings, Rules, turns the first, second, and fourth on or off, and sets the time limit: 30 minutes to start, from 5 to 480. The main rule has no switch, and the app never merges.
- **Move slices in the Workflow view.** Each slice offers its next lane and a way back to each lane it has been through. A move the rules allow is written into the board on this computer, with whose move is next. A refused move writes nothing, and the view says which rule refused it and why. A move from the page is made as you.
- **Hand a slice to a model.** A slice whose next lane is written can go to a runner: a model you turned on, on this computer, on your network, or on your rig. A model outside this computer is never one, because direct API connections are refused. The rules are checked before the model is asked and again once it is done. A clock shows how long it has taken, beside the limit, and at the limit the runner is stopped, nothing it wrote is kept, and the slice comes back to you. Stop stops it sooner. What a runner wrote is kept beside the board, cut to 64 KB, and never in the board's file.
- **One install asks another.** Settings, Installs, pairs this Rusty Business™ with another on your private network, with the six-digit code that one's Couriers tab shows. Its models then join the ones you can pick in the chat, and a slice can go to one of them too. Each question is signed, and each answer proves it came from the install you paired, so a question copied off the network can't be sent again or changed. The key crosses once, when you pair, and both installs keep only its SHA-256. Nothing goes unless the Courier breaker and the LAN gate are on, on both installs. A picture never goes to another install, and the other install never asks a third.
- **Four more models, and where each maker is based.** Gemma 4 31B from Google, Qwen3.8 27B from Alibaba, GLM-4.7 Flash from Z.ai, and Ministral 3 14B from Mistral AI join the list, each one download of 20 GB or less, and each installs with one click once the outbound gate is on. Each maker shows where it is based, and a filter on the first run and in Settings shows every maker, only those in the United States, only those outside it, or one country. The filter changes what shows, never what is picked, and no model downloads until you press its button.
- **Ten next-step models.** Settings, Models, lists ten bigger models under Next-step models, makers in the United States first: gpt-oss 120B, Llama 4 Scout, Nemotron 3.5 Bolt 74B, Nemotron 3.5 Super VL 120B, Inkling 2 Mini, Hermes 4 70B, Qwen3.8 Flash Next, GLM-4.5 Air, Devstral 2 123B, and Falcon-H1 34B. Each one checks this computer, and under "You are missing the following capabilities to run this:" says what it lacks: more memory than this computer can give a model, more free disk space, a copy made for this computer's engine, or a newer engine than the one the app is checked with. When nothing is missing, Install downloads it, pinned by its SHA-256, once the outbound gate is on. The first run never offers one.

**Good to know**

- On a computer with no key store, the boards stay as files, and the app says so when it starts. Once `boards.db` is in the folder, the files are never used in its place: when it does not open, the boards stay closed, and the app and `rusty-business board` say why and change nothing.
- The rig helper needs Docker with the NVIDIA container toolkit on the rig, and MIG slices made with `nvidia-smi` before a card in slices is sent.
- What crosses between two installs is signed but not sealed, so pair them only on a network you trust.
- A next-step model reads how much memory this computer has and how much space is free beside the models folder. Both are read here, and nothing about them leaves. A Mac gives a model three quarters of its memory.
- Building the Windows installer from source takes Strawberry Perl, in `C:\Strawberry`, which sets up the build of the OpenSSL that encrypts the boards there.

## 0.8.5

Released 2026-11-25.

**Fixed**

- **No false warning about a picture model.** With Phi-3.5 Vision installed, the app no longer says the engine does not list it. Picture models run on the picture engine, so the chat engine leaves them out on purpose.

**Changed**

- **A tidier side bar.** The WAN and LAN gate switches stay at the foot of the side, and each gate's line moves into an ⓘ tip. Workflow, Settings, and Check for updates sit under one gear.
- **One Settings page.** Installers and Utilities are now tabs of Settings. Settings, Models installs, shows, turns on or off, and uninstalls each chat model, so the Installers' Chat tab is gone and Installers opens on Pictures.
- **Status dots.** The engine and the stack each show a green or red dot, with their line in a tip. A button tries the stack again. The engine's footer shows only what you can act on.

## 0.8.4

Released 2026-11-22.

**Fixed**

- **You keep your place while models answer.** Scroll up to read an earlier answer and the chat stays where you put it, even while another model is still answering. Scroll back to the end and it follows the answers again.

**New**

- **The Utilities page.** Small tools that run on this computer alone, so they work with both gates off. Opened from the side, next to Installers.
- **HEIC to JPEG.** The first utility, on a Mac for now. Drop pictures or a folder, or choose them, and each one gets a JPEG copy saved beside it. The original is never changed and a file already there is never replaced: a taken name gets `-1`, `-2`, and so on. Where a picture was taken is left out of its copy unless you keep it with the switch. Quality starts at 90, and Show opens the copy in Finder.
- **Picture check, if you want it.** An optional small model, nsfw-image-detection-384 by Marqo, installed in one click from Installers and uninstalled to the Trash the same way. Once installed, drop a JPEG, PNG, or WebP on Utilities and it shows a score on screen, with the caution that the model can make mistakes. It is a score, never a verdict. The picture is read on this computer and never copied or saved, and the score is never kept, logged, or put in a chat. Nothing installs it but you, and checking works with both gates off.
- **Open one answer wide.** When several models answer one question, a button on each answer opens it across the whole width, at the top of that question, to read more of it, and the same button puts it back side by side. Opening another answer in that question closes the first.
- **Votes on answers.** Rate any answer up or down, and when several models answer one question, vote one of them the best. The Votes tab in Settings keeps a tally per model, with the questions each one won, and each question opens its chat. Votes stay with their chats on this computer and are never sent to a model. They start on, and the same tab turns them off, which hides the buttons and keeps the votes already given.
- **Models that read pictures, on a Mac.** The Installers page groups its models by type in tabs: Chat, Pictures, Picture check, and Outside engines, and a model can sit on more than one. Phi-3.5 Vision by Microsoft (MIT, 2.3 GB) installs in one click, and uninstalls to the Trash. Attach or paste up to four pictures with a question and it reads them on this computer, through mlx-vlm, which you install with `pip install mlx-vlm`. A picture never goes to an outside engine, and a model that cannot read one is told only that it was left out. Phi-4-multimodal and Molmo-7B-O are listed as coming.

## 0.8.3

Released 2026-11-21.

One release for everything merged since 0.8.1.

**New**

- **The Workflow view.** Opened from the side, it shows a board kept on this computer: its releases, the stories and bugs under each, the slices each story is cut into, and whose move each one is. A slice goes through five lanes: Sliced, Written, Checked, Reviewed, and Main. A made-up sample board comes inside the app. Notes of your own on a story are kept apart from the board. It reads only this computer, so it works with both gates off.
- **The `board` command.** `rusty-business board list | import | export | pull | push | sync` keeps a board in step with one file kept somewhere else, both ways. When the same thing changed on both sides, it lists the conflict and writes nothing until you pick a side with `--mine` or `--theirs`.
- **A ruleset for the board file.** `BOARD.md`, at the root of the repository, says what the file holds, each rule, and why, so any program that reads and writes one can be the other side. The file has a `meta` block and a `data` block, and a version: within a line a file only gains, and the app keeps a key it does not know and writes it back. A board's statuses are its own, listed in the file, each with an id that never changes.
- **No direct API connection to a board's backend, for now.** The app holds no address, no token, and no key for one, and a change that adds one is refused. A board moves as a file: exported on one side, and imported on the other. That keeps the app offline first, and at most LAN.
- **Web search.** In Settings, Web lets a model search the web while it answers. It is off to start, and it works with one model asked at a time, while the WAN gate is on. Only the model's search words go out: to DuckDuckGo, or to Brave Search with your own key.
- **Linux carries its engine.** The `.deb`, the `.rpm`, and the `.tar.gz` now have llama.cpp's `llama-server` inside, the Vulkan build, pinned by checksum.
- **A model the engine leaves out is named.** When an engine that was already running lists fewer models than this computer holds, the app names the missing ones, says whether this window started that engine, and says what to do. It still never stops an engine it did not start.
- **AGENTS.md.** One page at the root sets every rule of the project, for people and for the AI models that work for them: how to behave here, how to send a change, what a good slice of work looks like, and what is refused. The README, `CONTRIBUTING.md`, `SECURITY.md`, and `BOARD.md` point to it.
- **Release notes.** Every version has its note in `RELEASES.md`, back to 0.2.0, and from this version on at the top of its release page, which is what the What changed button opens.

**Fixed**

- "Open the sample board" never writes over a board of your own.
- One board file that cannot be read no longer hides the others. The view opens the next one and names the one it passed over.
- Notes on a board are held to the size the app can read back.
- A board's file is on the disk before it is moved into place.

**Good to know**

- The Workflow view only reads for now. A board changes when a file is pulled.
- A board v1 file, the format before this one, is still read, and a copy that came from one is written back as one.
- Windows still carries no engine: the app starts `llama-server` when it finds it on the computer.
- A copy of 0.8.0 or later offers Install and restart.

## 0.8.1

Released 2026-11-20.

- **A llama.cpp server on your own network.** The app can chat with a `llama-server` you configure on a private network, and Install can ask that server to fetch a model from the app's list.
- **Two gates in place of one.** The outbound gate is now a LAN gate, for that server, and a WAN gate, for everything past your network. Each is off until you turn it on.

## 0.8.0

Released 2026-11-20.

- **Install and restart.** Where a copy came from the `.dmg`, the `.exe`, the `.deb`, or the `.rpm`, the notice of a new version offers Install and restart, with Download beside it. The app installs the new file only when its signature matches the key built into the app, then opens the new version. A copy unpacked from the `.tar.gz` still updates by download.
- **Signed update files.** The release run signs each file Install and restart puts in place, and publishes `latest.json`, the list the app reads to find them.
- **A `.dmg` that does not pack says why**, and the build tries again.

## 0.7.0

Released 2026-11-20.

- **A switch for each model.** In Settings, under Models, every model has a switch, the outside engines' too. A model switched off is left out of questions, grading, and comparisons, and its files stay.
- **Uninstall.** It asks first, then moves a model's files to the Trash, or the Recycle Bin on Windows. Nothing is deleted.
- **A release waits on every test.** The gate now runs all of them.
- The README gives the Terminal command that opens the Mac app.
- Three of the app's libraries moved to newer versions: KaTeX, zip, and calamine.

## 0.6.1

Released 2026-11-19.

- **Projects, memory, and search.** Chats group into projects, each with its own instructions and memory. A global memory goes with every chat. Chats can be pinned and searched.
- **Projects that work in a folder.** A project can point at a folder on this computer. The model lists, reads, and searches its files, and edits or writes them only after you press Apply.
- **Attached files.** PDF, Word, PowerPoint, spreadsheets, CSV, and text or code files are read into text on this computer and go with the message.
- **Formatted replies.** Replies show their Markdown, tables, code, and math, and every message has a Copy button.
- **A Models page.** Settings lists every model the app can download, and marks the ones already on this computer.
- **A new look** for the window.
- `CONTRIBUTING.md`: the rules every change follows, and the gate on every pull request.

## 0.6.0

Released 2026-11-19.

- **The app starts llama.cpp on Windows and Linux.** MLX runs on Apple silicon only, so on Windows and Linux the app starts llama.cpp's `llama-server` by itself when it is installed.
- **GGUF models for Windows and Linux**, kept in the app's own models folder, each file checked against its pinned size and checksum.
- **Signing for the Mac app, behind a switch.** The release run can sign the Mac app and have Apple notarize it. The switch starts off, so the Mac app still went out unsigned.
- The README opens with three ways to install the app.

## 0.5.0

Released 2026-11-19.

- **A notice of each new version.** The window says when a newer version is out. Download opens this system's file in the browser, What changed opens the release's page, and Later hides the notice for that version. A Check for updates button asks now.
- **The outbound gate.** A switch at the foot of the window, off until you turn it on. While it is off, nothing leaves the computer.
- **Model makers you choose.** Pick them on a first run, and add or remove them in Settings.
- **One question, many models.** Pick several at the top of the window, and each answers the same question, side by side.
- **Grading and a summary.** Once every answer is in, a model you pick grades each from A to F and sums them up.
- **An installers page.** Every model on the list, from every maker, is one Install away.
- **Four engines outside this computer.** Grok, GPT, Claude, and Gemini, each with the path to a file that holds your own key, and only while the outbound gate is on.

## 0.3.0

Released 2026-11-17.

- **Downloads for Linux.** A `.deb`, an `.rpm`, and a `.tar.gz`, built after a green gate.
- The README lists every download at the top, with an index of the page.

## 0.2.0

Released 2026-11-17. The first release.

- **The chat window.** Saved chats, a model picker, and a token meter, in front of a model engine on the same computer.
- **The app finds its models.** It names the models already on the computer, and it starts the model engine by itself. MLX on Apple silicon.
- **A first-run picker.** On a computer with none of its models, the app lists them with their download sizes, and Download brings the one you pick.
- **The app starts the stack.** When Docker is on the computer, the app starts the Docker stack, and stops it when the app quits.
- **A download for the Mac.** A `.dmg` with the model engine inside. `make app` builds the same app from a fresh copy of the repository.
- **An installer for Windows.** An `.exe`, with no model engine yet.
- **The test gate.** Every test runs on each push to `main`, and nothing is released or deployed unless that run is green.
- **Open source.** The MIT license, a page on how the name may be used, a security policy, and a roadmap.
