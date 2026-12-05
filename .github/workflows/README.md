# .github/workflows

What GitHub runs for this repository.

| File          | When it runs                                                        | What it does                                             |
| ------------- | ------------------------------------------------------------------- | -------------------------------------------------------- |
| `gate.yml`    | On every pull request, once on each push to `main`, on request, and when Deploy or Release calls it | Runs every test this repository has             |
| `deploy.yml`  | Only on request, only from `main`                                   | Runs the gate, then puts the API and worker images on GitHub's container registry |
| `release.yml` | Only on request, only from `main`                                   | Asks whether this version is already out, runs the gate, then builds the Mac app on a Mac, the Windows installer on Windows, and the Linux packages on Linux, and puts them all on a GitHub release, where the README's download links find them |

## The rule

**Nothing is released or deployed unless the gate is green.** A red gate is
fixed in its own pull request, and the gate runs again. There is no way
around it and no "just this once".

## What the gate runs

| Job        | Machine | What it runs                                                              |
| ---------- | ------- | ------------------------------------------------------------------------- |
| `services` | Linux   | `make test-services` (format, lint, unit tests) and `make test-repo`      |
| `desktop`  | macOS   | `make test-desktop` (page tests, page build, and format, lint, and tests for the app's Rust) |
| `desktop-windows` | Windows | The page build, then format, lint, and tests for the app's Rust: the commands of `make test-desktop`, without the page tests |
| `e2e`      | Linux   | `scripts/bootstrap.sh`, then `make test-live` and `make e2e` against the whole stack in Docker |
| `gate`     | Linux   | Green only when the four above are green. This is the one result to read |

Each job but `desktop-windows` runs the same `make` command a person runs,
so a red job can be reproduced on any computer with the same command.

`desktop-windows` is there because the app holds code for Windows alone,
which a Mac never compiles. Release builds the Windows installer from
`main`, so without this job a mistake in that code would show only at
release time. `make` is not a given on Windows, so the job runs the commands
of `make test-desktop` one by one, in Git Bash: `npm ci` and `npm run build`
in `apps/desktop`, then `cargo fmt --check`,
`cargo clippy --all-targets --locked -- -D warnings`, and
`cargo test --locked` in `apps/desktop/src-tauri`. It leaves out the page
tests, which are the same on every system. A red step can be reproduced on a
Windows computer with the same line.

Git on Windows can change a text file's line endings on checkout, and the
app's Rust tests read its sources as text. `.gitattributes` keeps every text
file as the repository holds it, so the Windows jobs, here and in Release,
read the same files the others do.

## What Deploy publishes

Deploy puts the two services on GitHub's container registry, as
`ghcr.io/bmorrical/rusty-business/api` and
`ghcr.io/bmorrical/rusty-business/worker`, for the desktop app to pull when
it starts the stack. They are built from the same recipe `make up` uses,
[infra/docker](../../infra/docker).

| Job       | Machine                  | What it does                                                   |
| --------- | ------------------------ | -------------------------------------------------------------- |
| `gate`    | as above                 | The whole gate. Nothing below starts until it is green         |
| `build`   | Linux, one Intel and one Arm | Builds both services for its own kind of computer and pushes them, tagged `sha-<commit>-amd64` or `sha-<commit>-arm64`. Nothing is emulated |
| `publish` | Linux                    | Joins each service's two images under `sha-<commit>`, checks that the result holds exactly those two, and writes each one's digest in the run's summary |

The digest is what the app pins. A tag can be moved; a digest cannot. No
image is tagged `latest`.

To run it: the Actions tab, then Deploy, then Run workflow, on `main`. The
first time, GitHub may list the two packages as private. Each one is made
public once, in its package settings, so the app can pull it without signing
in.

`scripts/publish-images.sh` does the building and the joining, and
`scripts/publish-images.test.mjs` checks what it asks Docker to do, with a
stand-in Docker, so nothing is built or pushed by a test.

## What Release publishes

Release puts the app on a GitHub release named for its version, such as
`v0.3.0`: `Rusty-Business-mac-arm64.dmg`, with the model engine inside,
`Rusty-Business-windows-x64-setup.exe`, and for Linux
`Rusty-Business-linux-x64.deb`, `Rusty-Business-linux-x64.rpm`, and
`Rusty-Business-linux-x64.tar.gz`, those four with no engine inside yet, and a
checksum for each. It is marked as the newest release, which is the one the README's
download links find. Install and restart reads two more:
`Rusty-Business-mac-arm64.app.tar.gz`, the same Mac app packed for the app to
put in place, with its checksum, and `latest.json`, which names each file a
copy installs over and holds its signature.

| Job       | Machine                  | What it does                                                   |
| --------- | ------------------------ | -------------------------------------------------------------- |
| `unreleased` | Linux                 | Runs `scripts/release.sh check`, which asks GitHub whether this version's tag is there, and stops the run when it is, in its first seconds. It stops too when the app's three version numbers differ or the version has no note. It builds nothing, can only read, and is the one job ahead of the gate |
| `gate`    | as above                 | The whole gate. Nothing below starts until it is green         |
| `mac`     | macOS, Apple silicon     | Runs `make dmg`, the command a person runs, and keeps the `.dmg`, the `.app.tar.gz`, and their checksums for the sign job. It is handed no secret |
| `sign`    | macOS, Apple silicon, a Mac of its own | Runs `scripts/mac-sign.sh` on the `.dmg` from `mac`. With the switch off, it leaves the `.dmg` as it is. With it on, it signs and notarizes the app and the `.dmg`, and packs the `.app.tar.gz` again around the signed app. Either way it keeps them for the next jobs and says which it did |
| `windows` | Windows, Intel or AMD    | Runs `scripts/windows-app.sh` in Git Bash, the command a person runs, and keeps the `.exe` and its checksum for the next job |
| `linux`   | Linux, Intel or AMD      | Works in Ubuntu 22.04's image, pinned by digest, so the packages start on Ubuntu 22.04 and Debian 12 too (a program built against a newer C library does not start on an older one). Installs WebKitGTK, OpenSSL, and a C compiler with `apt-get`, runs `scripts/linux-app.sh`, the command a person runs, and keeps the `.deb`, the `.rpm`, the `.tar.gz`, and their checksums for the next job |
| `updater` | Linux                    | Runs `scripts/updater.mjs`, which signs the `.app.tar.gz`, the `.exe`, the `.deb`, and the `.rpm` with the Tauri key and writes `latest.json`, naming each one with its signature. It builds nothing, and keeps only `latest.json` for the next job |
| `publish` | Linux                    | Checks each signature in `latest.json` against the public key in `tauri.conf.json`, all six checksums, and that the app's three version numbers agree, then makes the release and its tag at this commit, with the steps to open the Mac app as it went out, signed or not |

Each version's page opens with its note, from the version's section of
[RELEASES.md](../../RELEASES.md), above the steps to install it. A version
with no note there fails the gate, so nothing is built, and the release
script stops again before it asks GitHub anything.

A release that is out is never changed. When the version's tag is already
on GitHub, the run stops at its first job, before the gate and the builds,
and its page says that nothing was released. Publishing again means raising
the version in `apps/desktop/package.json`,
`apps/desktop/src-tauri/tauri.conf.json`, and
`apps/desktop/src-tauri/Cargo.toml`.

Runs take turns. A second run started while the first is still going waits
for it, then stops the same way. The `publish` job asks once more, last,
before it makes the release.

To run it: the Actions tab, then Release, then Run workflow, on `main`.

### Signing the Mac app

Signing is a switch, off to start: the `MAC_SIGNING` variable of the
repository's `release` environment, `on` or `off`. Unset counts as off, and
any other value stops the run. While it is off, the `.dmg` goes out as
`make dmg` makes it, signed for itself alone, and the release notes say how
to open it the first time.

To turn it on, the `release` environment, limited to `main`, holds five
secrets: `MAC_CERTIFICATE`, the Developer ID Application certificate with its
key, as a `.p12` in base64; `MAC_CERTIFICATE_PASSWORD`, its password;
`MAC_NOTARY_KEY`, the text of an App Store Connect API key, the `.p8`;
`MAC_NOTARY_KEY_ID`, that key's ID; and `MAC_NOTARY_ISSUER`, its issuer ID.
Then `MAC_SIGNING` is set to `on`. With it on, a missing or malformed secret
stops the run before anything is signed, so a release never goes out
unsigned by mistake.

`scripts/mac-sign.sh` takes the app out of the `.dmg`, signs every program
file in it, the engine's included, with the hardened runtime and a secure
timestamp, signs the app, and has Apple notarize it. Then it packs the
`.app.tar.gz` and the `.dmg` again the way `make dmg` does, and signs and
notarizes the `.dmg` too. The
certificate goes into a keychain made for the run, which is removed when
it ends. The script refuses to sign anywhere but in a GitHub run.
`scripts/mac-sign.test.mjs` checks it, with made-up secrets, so nothing is
signed by a test.

### Signing for Install and restart

Install and restart installs a file only when its signature matches the
public key built into the app, in `apps/desktop/src-tauri/tauri.conf.json`.
The private key and its password are two secrets of the `release`
environment: `TAURI_SIGNING_PRIVATE_KEY`, the text of the key file, and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. A missing secret, a wrong password, or a
key that does not match the public key stops the run before anything goes
out. `scripts/updater.mjs` signs in minisign's format with Node's own crypto,
and `scripts/updater.test.mjs` checks it with keys made for each run, so no
real key is used by a test.

`scripts/release.sh` makes the release, and `scripts/release.test.mjs`
checks what it asks GitHub to do, with a stand-in `gh`, so nothing is
released by a test.

## Pull requests

The gate runs on every pull request, and a pull request merges only when it
is green there. A pull request from a fork runs it with read access alone and
no secret. [CONTRIBUTING.md](../../CONTRIBUTING.md) has the rest of the
rules. Before you push, run:

```bash
make test
```

and, with the stack up (`make bootstrap`):

```bash
make e2e
```

The gate then judges what actually landed on `main`.

## How the workflows are kept safe

- Each workflow can only read the repository (`permissions: contents: read`).
  There are two exceptions. Deploy's `build` and `publish` jobs may also
  write packages, which is how they push the images. Release's `publish`
  job may write the repository's contents, which is how it makes the
  release and its tag. No job may write anything else.
- Every action is pinned to a full commit, with its version in a comment
  beside it. A tag can be moved; a commit cannot.
- No workflow uses `pull_request_target`.
- Every checkout keeps no credentials behind.
- No `${{ }}` expression is written into a command. A value reaches a
  command through `env:`, so it is never read as shell.
- The registry token reaches Docker only on its standard input, never on a
  command line. In Release, the token reaches `gh` only through two steps'
  own `env:`: the first job's check, where it can only read, and the release
  step.
- The Mac signing secrets, the switch, and the Tauri key live in the
  `release` environment, and only the `sign` and `updater` jobs name it.
  Each runs on a computer of its own and runs no package the build fetched.
  Only the `updater` job's one step is handed the Tauri key. No other secret
  is used.

`scripts/workflows.test.mjs` checks these rules, that the gate checks the
app's Rust on Windows with the commands `make test-desktop` runs, that
every text file checks out with plain line endings, that every job in
`deploy.yml` and `release.yml` waits for the gate, but Release's first,
which only asks whether the version is out, that Deploy builds each
kind of image on its own kind of computer before it joins them, and that
Release builds the Mac app on a Mac with `make dmg`, the Windows
installer on Windows with `scripts/windows-app.sh`, and the Linux packages
on Linux with `scripts/linux-app.sh`, signs the Mac app only in its
`sign` job, behind the switch, and signs the files Install and restart puts
in place only in its `updater` job. It runs with
`make test-repo`, so the gate checks its own rules.

There is no README directly in `.github`: GitHub would show it as the
repository's front page in place of the real one.
