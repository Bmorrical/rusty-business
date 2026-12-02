# apps/desktop/src-tauri/src

The desktop app's Rust code.

| File          | What it is                                                           |
| ------------- | -------------------------------------------------------------------- |
| `main.rs`     | The program's entry. `rusty-business board` does its work in the terminal and leaves, and anything else calls `run` |
| `lib.rs`      | Builds the Tauri app and lists every command the page may call       |
| `gate.rs`     | The outbound gate: the switch, off until the person turns it on, and every client that reaches past this computer |
| `engine.rs`   | The engine adapter: finds the model engine on this computer, filters its models to the allowed list, names the models on the disk that the engine does not list, says whether this window started the engine that answers, streams a chat, and separates thinking from the answer |
| `models.rs`   | The models already on this computer: reads the folder the engine reads, the Hugging Face cache on a Mac or the app's own models folder on Windows and Linux, and reports the app's models that are whole there |
| `starter.rs`  | The engine's start: when no engine answers, finds the engine's program on this computer and starts it, `mlx_lm.server` on a Mac and llama.cpp's `llama-server` on Windows and Linux |
| `engine_install.rs` | The engine's install, on Windows: one click brings llama.cpp's `llama-server` from its releases on GitHub into the app's own data folder, for a copy of the app that carries no engine. Uninstall moves it to the Recycle Bin |
| `vision.rs`   | The picture engine: `mlx_vlm.server` on a Mac, on its own loopback port, for a model that reads pictures. A picture is refused for an outside engine and for a model that cannot read it |
| `downloads.rs` | The models' download: on a first run, brings the model picked from Hugging Face into the models folder the engine reads |
| `makers.rs`   | The model makers picked: Microsoft until the person picks others, and always one |
| `nextsteps.rs` | The next-step models: ten bigger models, makers in the United States first, each with what this computer is missing to run it, its memory, its free disk space, a copy for its engine, or a newer engine, and an Install only when nothing is |
| `deactivated.rs` | The models switched off: left out of questions, grading, and comparisons, with their files kept |
| `uninstall.rs` | Uninstall: moves a model's folder or file to the Trash, never deletes |
| `outside.rs`  | The engines outside this computer, Grok, GPT, Claude, and Gemini: keeps the path to each of the person's keys, never a key, and asks xAI's, OpenAI's, Anthropic's, or Google's API through the gate |
| `web.rs`      | Web search: while Settings allows it and the gate is on, a model's search goes to Brave Search's API with the person's key, kept as a path, or to DuckDuckGo's plain results page without one |
| `stack.rs`    | The stack's start: when its front door does not answer, opens Docker Desktop if it is not running, then starts the stack in `../stack-compose.yaml` |
| `sessions.rs` | Saved chats: one JSON file each, a grade kept apart from the answers. Trash moves a file; nothing deletes |
| `board.rs`    | Boards for the Workflow view: a copy of each board, your notes on it apart from the copy, and the made-up sample board, kept in `store.rs`'s encrypted database, or as JSON files when the system has no key store. It also does every read and write for a board in step with a file. It asks nothing of the network, and nothing deletes |
| `store.rs`    | The boards' database: one SQLite file, `boards.db`, encrypted whole by SQLCipher, its key 32 random bytes kept in the system's key store, the Keychain, the Credential Manager, or the Secret Service. Boards already kept as files are copied in and left where they are |
| `sync.rs`     | What two copies of a board come to: what each side changed since the last sync, and the conflicts. It only compares, and touches no file |
| `cli.rs`      | The `board` command: `import`, `export`, `pull`, `push`, `sync`, and `list`, run in a terminal. The one place a path comes in, typed by the person |
| `courier.rs`  | The courier door: an MCP server on the private network, for a courier app the person brings and pairs. It listens on port 4710 only while its own breaker and the LAN gate are on, and asks only the chat engine's models |
| `rig.rs`      | The rig: many models at once on servers on the private network. Keeps the plan of its cards and each model's share of them, draws no key into it, and asks a rig model only while the LAN gate is on, without waiting for the turn here |
| `rules.rs`    | The orchestrator's rules: the checks the Workflow applies to every move of a slice, coded here, each with its toggle, and the runner's time limit, kept for this account alone. It also moves a slice on a board, as you, once the rules allow it |
| `runners.rs`  | The runners: a slice handed to a model on this computer, the network, or the rig, with the rules checked before and after, the clock that stops it at its time limit, one runner a slice, and its work kept beside the board |
| `update.rs`   | The notice of a new version: asks GitHub for the newest release, opens this system's file in the browser, and installs it when its signature matches |
| `picker.rs`   | The system's own picker, on Windows: Windows' own dialog for the files that go with a message, a project's folder, and a picture to check. A Mac's picker is AppleScript's, asked beside each command |

Three rules live in `gate.rs`, each with tests:

- The gate is off until the person turns it on, and it stays as they left
  it. Anything but a kept "on" reads as off.
- Every connection past this computer is made there, and only while the gate
  is on, over https, with no proxy. The one other client in the app speaks
  to the model engine on this computer.
- Turning the gate off stops what is under way: the check for a new version,
  a model download, a start of the stack, and an outside engine's answer.

Three more live in `engine.rs`, each with tests:

- Prompts never leave the computer. Only loopback addresses are accepted,
  with no proxy and no redirects.
- Only models on the list in that file are offered or accepted.
- A model's thinking never reaches the window as raw markers.

It also reports, and only reports: the models on the disk that the engine
answering does not list, and whether this window started that engine. It
stops and restarts nothing.

Three more live in `models.rs`, each with tests:

- It only reads. Nothing in the models folder is written, moved, or removed.
  Uninstall, in `uninstall.rs`, is the one way a model leaves it.
- The app keeps no list of its own. The disk is asked every time.
- Only models on the list are reported, and only when whole: a download that
  stopped part way, or a GGUF model missing one of its parts, is not counted.
  A projector or a draft model alone is not a model.

Six more live in `starter.rs`, each with tests:

- The whole plan is checked before anything starts: the program, a model for
  it to serve, the port, and a place for its log.
- Only what is missing is started. An engine that answers is left alone, and
  so is anything else that holds the engine's port.
- Asking twice changes nothing. There is one engine at most.
- The app stops only an engine it started, and only when the app quits. It
  asks the engine to stop first, and stops whatever the engine started with it.
- On Windows, an engine the app started ends when the app's process ends,
  however it ends: a quit, a crash, Task Manager, or an installer that closes
  the app. The engine runs in a job that only the app holds, and the system
  ends the engine, and whatever it started, when the app is gone. So no
  engine is left to hold its own files open, or its port. Where Windows will
  not make the job, the engine still starts, and stops when the app quits.
- `llama-server` is started on 127.0.0.1, offline, one model at a time, with
  the app's models folder, no chat page of its own, and none of its settings
  taken from the app's own.

Six more live in `engine_install.rs`, each with tests:

- The engine is downloaded only when the person asks, through the WAN gate,
  from llama.cpp's own releases on GitHub, at the one release pinned there:
  the file the Windows installer carries. A redirect is followed only to
  GitHub's own file hosts, and no proxy, account, token, or cookie is used.
- Its size and SHA-256 are checked as it arrives, and a mismatch throws the
  whole download away.
- Only plain files with plain names leave the archive, up to a size, so
  nothing is written outside the engine's folder.
- It is put together in the app's own downloads folder and moves into the
  app's own data folder whole, only where nothing is there yet.
- One download at a time: it takes the turn a model's download takes, the
  same Cancel stops it, and so does turning the gate off.
- Uninstall moves its folder to the Recycle Bin, after stopping an engine
  this window started. Nothing is deleted, and only Windows is offered any
  of it.

Six more live in `downloads.rs`, each with tests:

- Only a model on the list is downloaded, at the revision pinned in
  `../pinned-models.json` on a Mac, or in `../pinned-gguf-models.json` on
  Windows and Linux, and only the files listed there.
- Only from Hugging Face, over https. A redirect anywhere else is refused,
  and no proxy, account, token, or cookie is used.
- Every file's size and SHA-256 are checked as it arrives, and a mismatch
  throws the whole download away.
- The models folder is only added to: a finished model moves in whole, and
  only where there is no folder for it yet.
- One download at a time, and Cancel stops it and leaves nothing behind.
- Once a model is whole on Windows or Linux, `llama-server` is asked to read
  its models folder again, so the new model is listed without a restart.

Two more live in `deactivated.rs`, each with tests:

- A model switched off stays off, the next time the app opens too, until
  the person switches it on. Its files stay where they are.
- Only a model the app could offer is kept off: one on the list, or one of
  an outside engine's. Anything else is passed over, and a switch that
  cannot be kept changes nothing.

Three more live in `uninstall.rs`, each with tests:

- Nothing deletes. A model's folder, or its one GGUF file, goes to the
  Trash (the Recycle Bin on Windows), where the person can take it back.
  On a Mac, the file manager moves it, so the app never asks to control
  Finder.
- Only a model on the list, only from the folder the engine reads, and only
  that model's own folder or file. A name that steps out of the folder is
  refused, and nothing else is touched.
- Nothing moves while a model downloads, and a move the Trash refuses leaves
  the model where it was. A model moved is switched back on, so it is not
  kept off if it comes back.

Four more live in `stack.rs`, each with tests:

- The whole plan is checked before anything starts: this system, the port,
  Docker, and a place for the settings and the log.
- Only what is missing is started. A front door that answers is left alone,
  and so is anything else that holds its port.
- Asking twice changes nothing. There is one start at a time.
- The app stops only a stack it started, and only when the app quits.
  Stopping keeps every container and its data. Nothing removes a volume or
  an image, and Docker Desktop is left running.

Seven more live in `update.rs`, each with tests:

- Only GitHub's API is asked, over https, and only for this repository's
  newest release. No redirect is followed, no proxy, account, token, or
  cookie is used, and the answer is read up to a size and no further.
- A release is a new version only when its tag is a plain version newer than
  the app's, it is neither a draft nor a pre-release, and it holds this
  system's file.
- Each system gets its own file: the `.dmg`, the `.exe`, or, on Linux, the
  `.deb`, the `.rpm`, or the `.tar.gz`, by where the program is installed.
- The page names only the download or the notes, never an address. Rust
  opens only this repository's releases on github.com, in the browser.
- A check that fails keeps what the last one found. Check for updates says
  why it failed; the checks at open and once a day show nothing.
- Install and restart downloads nothing until it is clicked, and only while
  the gate is on; turning the gate off stops its download. It fetches only
  the found release's `latest.json` and this system's file, follows a
  redirect only to GitHub's own file hosts, reads each up to a size, and
  runs one install at a time.
- A file is installed only when its signature matches the public key in
  `tauri.conf.json`, and `latest.json` names the version found and that
  file. It installs only over a copy put in place from the `.dmg`, the
  `.exe`, the `.deb`, or the `.rpm`; any other copy keeps Download. When it
  fails, it says why and that Download still works.

Five more live in `outside.rs`, each with tests, for Grok, GPT, Claude, and
Gemini alike:

- A key never leaves Rust. The app keeps only the path to its file, and
  the page, a log, an error, and a saved chat never hold a key. A key
  pasted where the path goes is refused and not kept.
- With the gate off, no outside engine is asked and no key is even read.
  Turning the gate off stops an engine part way through, whether it is
  finding models or answering.
- Each engine is asked only at its maker's API, xAI's for Grok, OpenAI's
  for GPT, Anthropic's for Claude, and Google's for Gemini, at an address
  fixed in the code,
  over https, with no proxy and no redirect, and an answer from anywhere
  else is refused.
- Only the models an engine's own list gave are asked of it, and a model
  off that list, or from another engine, is refused.
- Each engine keeps its own path and models. Remove forgets the path and
  keeps the models found, so saved chats still name them, and leaves the
  other engines as they were. The key file is the person's, and the app never
  changes or removes it.

Six more live in `board.rs`, each with tests:

- It asks nothing of the network, so it needs no gate: the Workflow view
  reads a board with both gates off.
- No command the page can call takes a path. A board is asked for by its
  id, which is letters, digits, and hyphens, and a file's name gives its
  board's id, whatever the file says inside.
- A new copy of a board replaces the copy alone. Your notes live in a
  second file that a new copy never touches, and a note on a story that
  has left the board is kept.
- Nothing deletes. A file is written beside itself, then moved into
  place, and notes that cannot be read are never written over.
- A file that is not a board is named with what is wrong and left as it
  is: one that breaks the format, is larger than 4 MB, or is a link.
- On a Mac and on Linux, the boards folder and its files are readable by
  this computer's user only.

Three more live in `store.rs`, each with tests:

- The database is encrypted whole: no board, note, or path in it reads as
  text without its key, and a build that cannot encrypt refuses to open it.
- The key is never written to a file, a log, or the page. A key is made
  only when there is no database yet, so a database whose key is missing is
  said and left as it is, never written over.
- The boards already kept as files are copied in, once, and the files are
  left where they are. A board file dropped in the folder later is taken in
  too. With no key store, the boards stay files, and the app says so.

Five more keep a board in step with a file, across `board.rs`, `sync.rs`,
and `cli.rs`, each with tests:

- The file's path comes from the person at the terminal, never from the
  page. `cli.rs` and `sync.rs` hold no Tauri command, and neither touches a
  file: every read and write is the store's, in `board.rs`.
- The file is read as any board file is: a plain file of at most 4 MB,
  never a link, checked against the board file's ruleset, `BOARD.md`.
- A pull never writes the file, and a push never writes the copy here. A
  push makes a new file or replaces a file of the same board, and leaves
  any other file as it is.
- With conflicts and no side picked, nothing is written. With nothing to
  compare against, nothing is taken away.
- The program leaves from `main.rs` alone, with what the command came to.

Five more live in `courier.rs`, each with tests:

- The door is closed until the person turns its breaker on, and while the
  LAN gate is off. Turning either off turns away what arrives and stops an
  answer part way.
- Only an address on a private network is answered, and no request that
  carries an Origin, so no web page reaches it.
- Only a paired courier app is served. A code lasts five minutes and five
  wrong tries void it. The key is given once and kept only as its SHA-256.
- No key, and no hash of one, reaches the page.
- A courier app can stop only its own questions.

Five more live in `rig.rs`, each with tests:

- A plan is checked before it is kept: at most four cards and sixteen
  models, no card shared past 100 percent, and only a model on the app's
  list, at a private address over plain http.
- The plan is kept for this account alone, and holds the path to a key,
  never the key. No key reaches the page.
- A rig model is asked only while the LAN gate is on, and turning the gate
  off stops its answer.
- Rig models wait for no turn here: two answer at once, and one that cannot
  be reached holds up no other.
- A picture never goes to the rig.

Five more live in `rules.rs`, each with tests:

- A slice goes through the lanes in order, and each lane is worked by its
  own party or by you; each has a toggle, and starts on.
- Only you take a slice into main, whatever else is off. That rule has no
  toggle, and nothing kept can turn it off.
- A runner past its time limit has drifted: its work is set aside, and the
  slice goes back to you to be cut smaller.
- The toggles are kept for this account alone. A move into a lane, or by a
  party, the app does not know is refused.
- A move from the Workflow view is made as you, from the lane the board
  says the slice is in. An allowed move writes its lane and whose move is
  next, a refused one writes nothing, and a drifted runner leaves the lane
  where it was and adds a note.

Five more live in `runners.rs`, each with tests:

- A slice goes only to a model on this computer, on the network, or on the
  rig, that writes words. A model outside this computer is refused before
  anything is asked: direct API connections are refused.
- The rules are checked before the model is asked, and again once it is
  done, and a runner moves a slice only into written, as a model.
- A runner is stopped at its time limit and a second more, and has drifted:
  nothing it wrote is kept. The clock starts once it holds its turn.
- A run you stop, or one that writes nothing, moves nothing, and only one
  runner writes a slice at a time.
- The work is kept beside the board, never in its file, cut to 64 KB, and
  readable by its owner only.

Four more live in `picker.rs`, each with tests:

- The picker only names what was chosen. It opens no file, reads none, and
  writes none: the command that asked does that, as it does for a file
  dropped on the window.
- Only a real file or folder comes back, by its full path.
- Cancel is an empty answer, never an error.
- Where no picker can be shown, the command that asked says what to do
  instead: drop the files, type the folder's path, or drop the picture.

An engine the app starts listens on this computer only, is told to stay
offline, and is never asked to log what is typed. A stack the app starts
has its front door on this computer only, and its passwords are made on its
first start and kept where only this computer's user can read them.

A new command is written here, added to the list in `lib.rs`, and called from
the page with `invoke`.
