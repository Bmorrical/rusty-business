# Roadmap

What is planned for Rusty Business™, and in what order. There are no dates
here: a thing ships when its tests are green.

## Pinned

Decided, and parked until it is picked up again. A pin keeps its number.

1. **Signed installers.** The installers ship unsigned at first, so macOS
   and Windows both warn before they open one. Signing and notarizing
   the macOS app with an Apple Developer ID, then signing the Windows
   installer, takes the warnings away. Each system's signing goes behind a
   switch of its own, off to start: the Mac's is being built first, and
   Windows's follows. Until its switch is on, a download ships as it does
   today, unsigned.

## Next

- **The orchestrator, run by your rulesheet.** Rusty Business™ becomes the
  orchestrator for the work on your boards, and a rulesheet you write and
  amend says how it works. It listens to you first. It reads the work
  from the Workflow view and hands each story to a model on this
  computer, on your private network, or at an outside service, as the
  rulesheet says. Each step has a label on a label workflow that says
  who holds the ball, and when that party is done, the orchestrator
  moves the label and hands the ball to the next one. Watching those
  labels and moving them is the orchestrator's job. It sets a drift
  threshold on its runners, the models it hands stories to, as the
  rulesheet says. A runner that runs past it has its build rejected, and
  the orchestrator is told to split the story into more shards. Every
  rule you set is checked by code, not left to a runner to remember, and
  work that does not pass a rule goes no further. When the work comes
  back as a pull request,
  Copilot
  takes over on GitHub: it keeps the stacks of pull requests in order and
  reviews a stack once it is ready. The orchestrator sends each review
  point back to whoever did the work, the fix comes back up, the points
  are answered and resolved, and Copilot reviews again, until it is
  green. Then the backend and end-to-end tests pass on this computer, and
  only then does the pull request get its merge labels. The orchestrator
  merges nothing, and only you merge into main. The rulesheet grows as
  you amend it.
- **Many models at once, on your own network.** A computer on your private
  network runs models on its GPUs, from one hardware slice of a card to
  four whole cards. You split that compute the way you would partition a
  drive: the app shows each card as a pie, and a slider gives each model
  its share of what is free. A share can be part of one card, or span
  several: a model that needs two and a half cards gets them. Run a model
  rich or lean, with more of the compute or less, to get the results you
  want. Each model runs in a container of its own, and the app reaches
  them only with the LAN gate on. Then One question, many models asks each
  model at the same time: each answers on its own, and none waits for
  another. The models on this computer still take turns, since the engine
  here holds one at a time. The app sets the shares, and the computer that
  runs the models carries them out: it starts, places, and stops the
  containers.
- **Newer models, and where each maker is from.** More models install in
  one click: Inkling 2 Mini from Thinking Machines Lab, Gemma 4 31B,
  Nemotron 3.5 Super VL, Qwen, DeepSeek, Mistral, Kimi, GLM, and the other
  top open models, each added once it is checked. The project picks which
  models are on the list, and you pick which to install. No model comes
  with the app, as now: each one is downloaded only when you click to get
  it. Each maker shows its country of origin, and you can filter the list
  by country, so you can see at a glance which models are made in the
  United States and which are not.
- **One Rusty Business™ to another, on your own network.** Two installs of
  Rusty Business™ on your private network talk to each other, once each
  has said yes to the other in a handshake of their own. You drive one,
  and it passes what you ask over the wire to the other, which does the
  work there. Everything that comes of it bubbles back the same way: to
  the first install, and then to you. The second install works with its
  own models, so the whole path runs with nothing but Rusty Business™ at
  each end. Each install also opens an API on your private network, so you
  can bring your own courier app to carry work to it and back. The API is
  an MCP server that any courier app can connect to. It starts with what
  the first courier app needs, and grows with the apps that use it. The link and the API have a circuit breaker of their own:
  a switch, off until you turn it on, that stops both at once. Each
  install reaches the other, and a courier app reaches an install, only
  with that switch and the LAN gate on, and nothing passes past your
  private network.
- **Kits.** A kit is a small file, kept outside the app, that names what a
  board needs before work on it can start, such as a folder on this
  computer or a repository to fetch. The app reads a kit and says what is
  missing.
- **A source for boards.** The `board` command keeps a board in step with
  a file on this computer. This adds a source a kit names: a file or a
  folder on this computer, which can be one that something else shares or
  syncs, pulled from the Workflow view. A pull leaves your notes. A source
  that is an address on a network is refused for now: `BOARD.md` has the
  rule.
- **Boards kept in an encrypted database.** The copy of a board on this
  computer is kept in SQLite, a database that is one file the app opens
  itself, with no server to run. The file is encrypted, and its key stays
  in the operating system's own key store, such as the Mac's Keychain. A
  board that a courier app hands the install over the MCP server goes
  there, and goes back out as a board file, exported as now. The database
  is the app's own copy, not a board's backend, so the rule in `BOARD.md`
  stands.
- **Slices you can write.** Add and edit a story's slices in the Workflow
  view, each with a brief small enough for a local model, a meter that
  says whether the brief fits the model's window, and a way to copy your
  slices out as text.
- **Reading images.** Phi-3.5 Vision reads pictures on a Mac. Next:
  mlx-vlm carried in the Mac download, Phi-4-multimodal and Molmo-7B-O on
  the Pictures tab, pictures on Windows and Linux, and scanned PDFs.
- **Making images.** Ask for a picture and it appears in the chat, made on
  this computer: mflux in the engine and a FLUX model of 6 to 12 GB.

## Later

- **A router over specialist models.** A small, fast classifier picks the
  best model for each message: one base model with an adapter per task,
  such as web coding, UI design, or project planning, so switching costs
  next to nothing. It ships first with the general model alone, noting what
  it would have picked, so real use shows which specialists to train.
- **Grok through xAI's newer API.** The app asks Grok through the chat API
  that xAI now calls legacy. Its Responses API is the one to move to, with
  the same key and the same rules.
- **A look at the desktop.** Select text, or point at the screen, and ask
  about what is there.
- **Skills.** Tell the app how you like its answers, such as short unless
  you ask for more, and it keeps that.
- **Learning on this computer.** The app learns from how you use it, here,
  and reaches outside sparingly, only when you say so.

## Done

- **The chat window.** Saved chats, a model picker, and a token meter, in
  front of a model engine on the same computer.
- **One repository for everything.** A Rust API and worker, a Docker stack,
  and a README in every folder. The two services are stubs.
- **Open source.** The MIT license, and a page on how the name may be used.
- **The test gate.** Every test runs on GitHub on each push to `main`.
  Nothing is released or deployed unless that run is green.
- **The app finds its models.** It names the models already on the computer,
  and it starts the model engine by itself when the engine's program is
  installed, with nothing to type in a terminal first. MLX on Apple silicon.
- **A first-run picker.** On a computer with none of its models, the app
  lists them with their download sizes and points to the quickest to start.
  Download brings the one you pick from Hugging Face, each file checked
  against its pinned size and checksum.
- **The app starts the stack.** When Docker is on the computer, the app
  starts the Docker stack too, opening Docker Desktop when it is not running.
  The API and the worker come from GitHub's container registry, pinned by
  digest. When the app quits, it stops the stack it started.
- **One command for the Mac app.** `make app` builds the app with the model
  engine inside and opens it, from a fresh copy of this repository, with
  nothing to install first but Apple's command line tools. `make dmg` packs
  the same app as a `.dmg`.
- **A download for the Mac.** The README links the newest `.dmg`, with the
  model engine inside: download, open, and go. The Release workflow builds
  it on a Mac with `make dmg`, after a green gate, and a release that is out
  is never changed. Unsigned for now; see pin 1.
- **An installer for Windows.** The README links the newest `.exe`, beside
  the Mac's `.dmg`: download, open, and go. The Release workflow builds it
  on Windows with `scripts/windows-app.sh`, after a green gate. Until Windows
  has an engine, the window opens and says so. Unsigned for now; see pin 1.
- **Downloads for Linux.** A `.deb`, an `.rpm`, and a `.tar.gz`, linked
  from the README beside the Mac's `.dmg` and the Windows `.exe`: download,
  install, and go. The Release workflow builds them on Ubuntu with
  `scripts/linux-app.sh`, after a green gate.
- **A notice of each new version.** When a new version is released, the
  window says so, and Download opens this system's file in the browser: the
  `.dmg`, the `.exe`, or the Linux file this copy came from. The app asks
  GitHub when the window opens, once a day, and when you click Check for
  updates. The check itself downloads nothing.
- **The outbound gate.** A switch at the foot of the window, off until you
  turn it on. While it is off, nothing leaves the computer: no check for a
  new version, no download, and no start of the stack. Turning it off stops
  what is under way. A chat with a model here works either way.
- **Model makers you choose.** On a first run, you tick one maker or more,
  with Microsoft ticked to start. Settings adds or removes a maker with one
  click, and Install or Show on the Installers page adds one. The list now
  holds five models, Google's Gemma 4 26B and Meta's Llama 3.1 8B among
  them. Removing a maker hides its models and deletes nothing, and saved
  chats still name them.
- **One question, many models.** Pick one model or several at the top of
  the window, and each answers the same question, side by side. The models
  on this computer take turns, since the engine holds one at a time, and
  Stop asks no more of them.
- **Grok, the first engine outside this computer.** On the Installers page,
  you give the path to a file that holds your own xAI key. The app reads
  the key there when it asks Grok, never shows it to the page, and sends it
  over https only to xAI's API, and only while the outbound gate is on.
  Grok answers alone or as one of several, and a chip at the top says it is
  asked online.
- **GPT, by OpenAI, beside Grok.** GPT is added on the Installers page the
  same way, with the path to your own OpenAI key, which goes only to
  OpenAI's API. Each engine keeps its own key path and models, and removing
  one leaves the other as it was.
- **Claude, by Anthropic, beside them.** Claude is added on the Installers
  page the same way, with the path to your own Anthropic key, which goes
  only to Anthropic's API. Claude answers alone or among several, and can
  grade.
- **Gemini, by Google, beside them.** Gemini is added on the Installers
  page the same way, with the path to your own Google key, which goes only
  to Google's API, in a header and never in an address. Gemini answers
  alone or among several, and can grade.
- **Grading and a summary.** Once every answer is in, one model grades each
  from A to F and sums them up, reading the question and the answers,
  numbered and without the models' names. An outside engine grades, Grok
  first, then GPT, then Claude, then Gemini, until another model is picked
  in Settings, where No grading turns it off. A round not graded yet has a
  button to grade it.
- **An installers page.** Every model on the list, from every maker, is one
  Install away, with its license and download size. Install downloads it,
  with the outbound gate on, then adds its maker, so it shows at the top of
  the window. A model already here whose maker is not added has a Show
  button instead. Grok, GPT, Claude, and Gemini are added there too.
- **The app starts llama.cpp on Windows and Linux.** MLX runs on Apple
  silicon only, so on Windows and Linux the app starts llama.cpp's
  `llama-server` by itself when it is installed, the way the Mac's engine
  starts: on 127.0.0.1, offline, one model at a time. The five models come
  as GGUF files, from the maker's own copy first, then ggml-org's, each file
  checked against its pinned size and checksum.
- **An engine for Linux.** The `.deb`, the `.rpm`, and the `.tar.gz` carry
  llama.cpp's `llama-server` inside them, the Vulkan build from llama.cpp's
  own releases, pinned to one release and checked by its SHA-256. The
  packages ask for the Vulkan loader, so there is nothing to install first.
- **An engine for Windows.** The Windows installer carries llama.cpp's
  `llama-server` inside the download, so nothing else has to be installed
  first: the Vulkan build from llama.cpp's own releases, pinned to one
  release and checked by its SHA-256. It uses the Vulkan loader where the
  computer has one, and the processor alone where it has none, with a part
  for each kind of processor. The three Microsoft C++ libraries it needs go
  beside it, so nothing has to have installed them first.
- **The engine, one click from the app.** On Windows, a copy of the app
  that carries no engine installs llama.cpp's from the app: the file the
  installer carries, from llama.cpp's releases on GitHub, through the WAN
  gate, checked by its size and SHA-256. Uninstall moves it to the Recycle
  Bin.
- **Projects, memory, and search.** Chats group into projects, each with
  its own instructions and memory; a global memory goes with every chat and
  grows as you talk. Chats can be pinned and searched.
- **A Models page.** Settings lists every model the app can download, and
  marks the ones already on this computer.
- **Projects that work in a folder.** A project can point at a folder on
  this computer. The model lists, reads, and searches its files, and edits
  or writes them only after you press Apply.
- **Formatted replies.** Replies show their Markdown, tables, code, and math.
- **Attached files.** PDF, Word, PowerPoint, spreadsheets, CSV, and text or
  code files are read into text on this computer and go with the message.
- **Switching a model off, and uninstalling one.** In Settings, under
  Models, each model has a switch, the outside engines' too. A model
  switched off is left out of questions, grading, and comparisons, and its
  files stay. Uninstall asks first, then moves a model on this computer to
  the Trash, or the Recycle Bin on Windows. Nothing is deleted.
- **Install and restart.** Where this copy came from the `.dmg`, the
  `.exe`, the `.deb`, or the `.rpm`, the notice of a new version offers
  Install and restart, with Download beside it. Nothing downloads until you
  click it. Then the app fetches the release's `latest.json` and this
  system's file through the outbound gate, installs the file only when its
  signature matches the key built into the app, and opens the new version.
  The Release workflow signs each of those files and writes `latest.json`.
  A copy unpacked from the `.tar.gz` updates by download.
- **Web search.** A model asked alone can look something up on the web
  while it answers, once you switch it on in Settings, where it starts
  off. The model writes the search, and its words go out through the
  outbound gate, over https, to DuckDuckGo, or to Brave Search when you
  give the path to a file that holds your own key. The model reads at most
  8 results, as plain text.
- **The Workflow view.** A board is a road of releases, the stories and
  bugs under each, and the slices each story is cut into. The view shows
  one, with the five lanes a slice goes through, Sliced, Written, Checked,
  Reviewed, and Main, and whose move each slice and each story is. You
  move a slice into its next lane, or back to be done again, and the rules
  check each move first. It reads and moves only a copy kept on this
  computer, so it works with both gates off, and it keeps a note of your
  own on any story. A made-up sample
  board shows how one reads.
- **A board in step with a file.** One command in a terminal,
  `rusty-business board`, keeps a board on this computer in step with one
  file kept somewhere else: `pull`, `push`, or `sync` for both ways.
  Changes to different things are both kept. The same thing changed two
  ways is a conflict: it is listed, and nothing is written until you pick
  a side. The file is an open format with a version and a ruleset,
  `BOARD.md`, so any program that reads and writes one can be the other
  side. A board's statuses are the board's own, kept in the file. There is
  no direct API connection to a board's backend, for now: a board moves as
  a file.
- **A model the engine leaves out.** An engine that was already running
  can list fewer models than this computer holds. The app names each
  model that is on the disk and not on the engine's list, says whether
  this window started that engine, and says what to do. It still never
  stops an engine it did not start.
- **Release notes.** Every version has one note in
  [RELEASES.md](RELEASES.md), back to the first release, written before the
  version is built: the gate fails without it, and the release run puts it
  at the top of the version's page, above the steps to install.
