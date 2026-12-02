// What scripts/windows-app.sh does to build the Windows installer, the one
// command for it, run in Git Bash the way the Release workflow runs it.
//
// Brad, 2026-11-16: "I should be able to just pull the .dmg or .exe from read
// me and install and go, one click ready."
//
// Brad, 2026-11-17: "this should be must easier for the user to boot up, run
// it in isolation, one command to rule it all, start a makefile"
//
// So these fail when the script reaches past its own folder: when it keeps a
// setting from the shell that changes the build, writes to the home folder or
// the system, removes anything outside target/windows, downloads anything not
// pinned by its checksum, or builds with another Rust or Node than the Mac's.
// They also fail when the scripts could check out with Windows line endings,
// which Git Bash cannot run.
//
// Most checks read the files as text. Three run the script on this computer,
// which stops it before it fetches or builds anything. The third stands in for
// Git Bash's uname, so the script gets as far as looking for Strawberry Perl.

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const REPO = fileURLToPath(new URL('..', import.meta.url));
const read = (file) => readFileSync(path.join(REPO, file), 'utf8');

const SCRIPT = read('scripts/windows-app.sh');
const MAC = read('scripts/mac-app.sh');

const HEX = /^[0-9a-f]{64}$/;

/** The script's commands, one per entry: comments and blank lines taken out, and a line that ends in a backslash joined to the next. */
function commandsOf(text) {
  const commands = [];
  let current = '';
  for (const line of text.split('\n')) {
    if (!line.trim() || line.trim().startsWith('#')) continue;
    current += `${line.trim()} `;
    if (line.endsWith('\\')) {
      current = current.replace(/\\ $/, '');
      continue;
    }
    commands.push(current.trim());
    current = '';
  }
  return commands;
}

const COMMANDS = commandsOf(SCRIPT);

/** The value a script gives a NAME=value line of its own, as written. */
function valueOf(name, commands = COMMANDS) {
  const line = commands.find((command) => command.startsWith(`${name}=`));
  assert.ok(line, `the script sets no ${name}`);
  return line.slice(name.length + 1);
}

const commandsWith = (pattern) => COMMANDS.filter((command) => pattern.test(command));
const firstAt = (pattern) => COMMANDS.findIndex((command) => pattern.test(command));

const run = (...args) => spawnSync('/bin/bash', [path.join(REPO, 'scripts/windows-app.sh'), ...args], { encoding: 'utf8' });

test('it builds only on 64-bit Windows, in Git Bash, and stops anywhere else before it fetches or builds anything', () => {
  assert.notEqual(process.platform, 'win32', 'these tests run on a Mac or Linux');
  const here = run();
  assert.equal(here.status, 1, 'scripts/windows-app.sh did not stop on this computer');
  assert.equal(here.stderr, 'The Windows installer is built on 64-bit Windows, in Git Bash.\n');
  assert.equal(here.stdout, '');
  // Git Bash names itself MINGW64 or MSYS, and only the 64-bit kind is let through.
  assert.ok(COMMANDS.includes('case "$(uname -s)/$(uname -m)" in'));
  assert.ok(COMMANDS.includes('MINGW64_NT-*/x86_64 | MSYS_NT-*/x86_64) ;;'));
});

test('it takes nothing after its name', () => {
  for (const args of [['app'], ['exe'], ['--help']]) {
    const asked = run(...args);
    assert.equal(asked.status, 1, `scripts/windows-app.sh ${args.join(' ')} did not stop`);
    assert.equal(asked.stderr, 'scripts/windows-app.sh takes nothing after its name.\n');
  }
});

test('nothing that fetches, builds, or writes comes before those checks', () => {
  assert.match(SCRIPT, /^set -euo pipefail\ncd "\$\(dirname "\$0"\)\/\.\."$/m, 'the script does not stop at the first error, or does not start at the root');
  const checked = firstAt(/^\*\) fail "The Windows installer is built on 64-bit Windows, in Git Bash\."/);
  assert.ok(checked > firstAt(/^\[ "\$#" -eq 0 \] \|\| fail /), 'the checks are out of order');
  for (const work of [/\bmkdir\b/, /\bcurl\b/, /\bfetch "/, /\brm\b/, /\bnpm\b/, /\bcargo\b/, /rustup/, /\bcp\b/, /\bmv\b/]) {
    const at = firstAt(work);
    assert.ok(at === -1 || at > checked, `${work} comes before the computer is checked`);
  }
});

test("it builds with the Mac's Rust and Node, each download over HTTPS and kept only when its checksum is the pinned one", () => {
  const mac = commandsOf(MAC);
  for (const name of ['RUST', 'RUSTUP', 'NODE']) {
    assert.match(valueOf(name), /^\d+\.\d+\.\d+$/, `${name} is not an exact version`);
    assert.equal(valueOf(name), valueOf(name, mac), `${name} differs from scripts/mac-app.sh`);
  }
  const calls = [...SCRIPT.matchAll(/^\s*fetch "([^"]+)"(?: \\\n\s*| )"\$([A-Z0-9_]+)" ([a-z.-]+)$/gm)];
  assert.deepEqual(
    calls.map(([, address, sum, name]) => [address.replace(/\$([A-Z_]+)/g, (_, key) => valueOf(key)), sum, name]),
    [
      [`https://nodejs.org/dist/v${valueOf('NODE')}/node-v${valueOf('NODE')}-win-x64.zip`, 'NODE_SHA256', 'node.zip'],
      [`https://static.rust-lang.org/rustup/archive/${valueOf('RUSTUP')}/x86_64-pc-windows-msvc/rustup-init.exe`, 'RUSTUP_SHA256', 'rustup-init.exe'],
      [`https://github.com/ggml-org/llama.cpp/releases/download/${valueOf('LLAMA_TAG')}/llama-${valueOf('LLAMA_TAG')}-bin-win-vulkan-x64.zip`, 'LLAMA_SHA256', 'llama-server.zip'],
    ],
    'expected three downloads: Node, rustup, and llama-server, for 64-bit Windows',
  );
  for (const [, , sum] of calls) assert.match(valueOf(sum), HEX, `${sum} is not a SHA-256`);

  // One curl, in fetch, over HTTPS only, and the file is checked before it is kept.
  assert.equal(commandsWith(/\bcurl\b/).length, 1);
  assert.deepEqual(commandsWith(/\b(wget|git clone|Invoke-WebRequest|iwr|bitsadmin|certutil)\b/i), []);
  const fetch = /^fetch\(\) \{\n([\s\S]*?)\n\}$/m.exec(SCRIPT)[1];
  assert.match(fetch, /curl --fail .*--proto '=https' --proto-redir '=https' --tlsv1\.2/);
  const kept = fetch.indexOf('mv "$WORK/downloads/$3.part" "$WORK/downloads/$3"');
  const checked = fetch.indexOf('check "$2" "$WORK/downloads/$3.part" || fail');
  assert.ok(checked > 0 && kept > checked, 'a download is kept before its checksum is checked');
  assert.match(SCRIPT, /^check\(\) \{\n\s+\[ "\$\(sha256sum "\$2" \| cut -c1-64\)" = "\$1" \]\n\}$/m);
});

test('it fetches the pinned llama-server and packs it with the app', () => {
  // Brad, 2026-11-28: "I should be able to run RB on this machine as a part
  // of our workhorse". Until now the installer carried no engine, and the
  // window opened and said it found none.
  assert.match(valueOf('LLAMA_TAG'), /^b\d+$/, 'LLAMA_TAG is not a pinned llama.cpp build');
  assert.match(valueOf('LLAMA_SHA256'), HEX, 'LLAMA_SHA256 is not a SHA-256');
  // Windows and Linux carry the same llama.cpp, so the app meets one engine.
  assert.equal(valueOf('LLAMA_TAG'), valueOf('LLAMA_TAG', commandsOf(read('scripts/linux-app.sh'))), 'Windows and Linux pin different llama.cpp builds');

  // The engine is fetched before the build, unpacked into src-tauri/engine
  // (which the bundle's resources pack), and its presence is checked after.
  const fetched = COMMANDS.find((command) => command.startsWith('fetch "https://github.com/ggml-org/llama.cpp/releases/download/'));
  const built = COMMANDS.find((command) => command.startsWith('(cd "$DESKTOP"'));
  assert.ok(fetched, 'the engine is not fetched');
  assert.ok(built, 'the build was not found');
  assert.ok(COMMANDS.indexOf(fetched) < COMMANDS.indexOf(built), 'the engine is not fetched before the build');
  // The Vulkan build: it also runs on the processor alone, where a computer
  // has no Vulkan, and holds a part for each kind of processor.
  assert.match(fetched, /-bin-win-vulkan-x64\.zip" /, 'the engine is not the Vulkan build for 64-bit Windows');
  assert.ok(COMMANDS.includes('rm -rf "$TAURI/engine"'), 'the engine folder is not cleaned first');
  assert.ok(
    COMMANDS.includes('"$SYSTEM/tar.exe" -xf "$(cygpath -w "$WORK/downloads/llama-server.zip")" -C "$(cygpath -w "$TAURI/engine")"'),
    'the engine is not unpacked into src-tauri/engine',
  );
  assert.ok(
    COMMANDS.includes('[ -f "$TAURI/engine/llama-server.exe" ] || fail "The llama.cpp download holds no llama-server.exe."'),
    'the download is not checked for llama-server.exe',
  );
  const order = [COMMANDS.indexOf('rm -rf "$TAURI/engine"'), COMMANDS.indexOf(fetched), firstAt(/tar\.exe" -xf .*llama-server\.zip/), COMMANDS.indexOf(built)];
  assert.deepEqual(order, [...order].sort((a, b) => a - b), 'the engine steps are out of order');

  // Only the Windows build packs the folder, and git never holds it.
  const bundle = JSON.parse(read('apps/desktop/src-tauri/tauri.conf.json')).bundle;
  assert.ok(!bundle.resources, 'tauri.conf.json packs the engine folder for every system');
  const windowsBundle = JSON.parse(read('apps/desktop/src-tauri/windows-bundle.json'));
  assert.deepEqual(windowsBundle, { bundle: { resources: ['engine/**/*'] } }, 'the Windows override does not pack the engine folder, and that alone');
  assert.match(read('apps/desktop/src-tauri/.gitignore'), /^\/engine\/$/m, 'git would hold the fetched engine');

  // After the build, what Tauri packed is checked for the engine and for
  // the libraries it cannot start without.
  assert.equal(valueOf('packed'), '"$TAURI/target/release/engine"');
  const packedAt = firstAt(/^\[ -f "\$packed\/llama-server\.exe" \] \|\| fail /);
  assert.ok(packedAt > COMMANDS.indexOf(built), 'the installer is not checked for the engine after the build');
  const libraries = COMMANDS[packedAt + 1];
  for (const library of ['llama-server-impl.dll', 'ggml-base.dll', 'ggml-cpu-x64.dll', 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll']) {
    assert.ok(libraries.split(/[ ;]/).includes(library), `the installer is not checked for ${library}`);
  }
  assert.equal(COMMANDS[packedAt + 2], '[ -f "$packed/$library" ] || fail "Tauri left llama-server.exe without $library."');
});

test("the engine carries Microsoft's C++ libraries, read from the build tools and never fetched", () => {
  // Brad, 2026-11-28: "wide support for win 10, 11". llama-server.exe needs
  // msvcp140.dll, vcruntime140.dll, and vcruntime140_1.dll, and a Windows
  // has them only once some program installed them. Beside the engine, they
  // are found before the system is asked.
  const copy = /^for library in ([a-z0-9_. ]+); do\n {2}\[ -f "\$runtime\/\$library" \] \|\| fail "Microsoft's C\+\+ build tools hold no \$library\."\n {2}cp "\$runtime\/\$library" "\$TAURI\/engine\/\$library"\ndone$/m.exec(SCRIPT);
  assert.ok(copy, 'the libraries are not copied beside the engine');
  assert.deepEqual(copy[1].split(' '), ['msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll']);

  // They come from the build tools' own copies for 64-bit programs, found
  // with the tools' own finder, and the newest is taken.
  assert.equal(valueOf('vswhere'), '"$(cygpath -u -F 42)/Microsoft Visual Studio/Installer/vswhere.exe"');
  const found = COMMANDS.find((command) => command.startsWith('runtime=$("$vswhere" '));
  assert.ok(found, 'the runtime is not looked for with vswhere');
  assert.ok(found.includes("-find 'VC\\Redist\\MSVC\\*\\x64\\Microsoft.VC*.CRT\\vcruntime140.dll'"), 'the runtime is not the build tools\' own for 64-bit programs');
  assert.ok(found.endsWith("| tr -d '\\r' | sort -V | tail -n 1)"), 'the newest runtime is not the one taken');
  assert.ok(COMMANDS.includes('runtime=$(dirname "$(cygpath -u "$runtime")")'));
  for (const stop of [
    '[ -f "$vswhere" ] || fail "The build needs Microsoft\'s C++ build tools, and found no vswhere.exe."',
    '[ -n "$runtime" ] || fail "Microsoft\'s C++ build tools hold no runtime to carry. Add their C++ redistributable part."',
  ]) {
    assert.ok(COMMANDS.includes(stop), `the script goes on without: ${stop}`);
  }

  // The build tools' folder is only read: nothing names it but the finder
  // and the copy out of it.
  assert.deepEqual(
    commandsWith(/\$vswhere|\$runtime/).filter((command) => !/^(vswhere=|runtime=|\[ -[fn] "\$(vswhere|runtime)[/"]|cp "\$runtime\/\$library" "\$TAURI\/engine\/)/.test(command)),
    [],
    'the build tools\' folder is used for more than reading the runtime',
  );
  // The copy comes after the engine is unpacked and before the build.
  const order = [firstAt(/tar\.exe" -xf .*llama-server\.zip/), firstAt(/^cp "\$runtime\//), firstAt(/^\(cd "\$DESKTOP"/)];
  assert.ok(order.every((at) => at >= 0), `a step is missing: ${order}`);
  assert.deepEqual(order, [...order].sort((a, b) => a - b), 'the libraries are copied out of order');
});

test('every tool and cache it makes stays inside target/windows, which git ignores', () => {
  assert.equal(valueOf('TAURI'), '$DESKTOP/src-tauri');
  assert.equal(valueOf('WORK'), '$(pwd -P)/$TAURI/target/windows');
  assert.match(read('apps/desktop/src-tauri/.gitignore'), /^\/target\/$/m);

  for (const [name, value] of Object.entries({
    RUSTUP_HOME: '$(cygpath -w "$WORK/tools/rustup")',
    CARGO_HOME: '$(cygpath -w "$WORK/tools/cargo")',
    npm_config_cache: '$(cygpath -w "$WORK/tools/npm-cache")',
    npm_config_userconfig: '$(cygpath -w "$WORK/tools/npmrc")',
  })) {
    assert.equal(valueOf(name), value, `${name} is not ${value}`);
  }
  assert.ok(COMMANDS.includes('export RUSTUP_TOOLCHAIN=$RUST'), 'Rust is not held to its pinned version');
  assert.equal(valueOf('node_home'), '$WORK/tools/node-$NODE');
  assert.equal(valueOf('cargo_bin'), '$WORK/tools/cargo/bin');
  assert.match(SCRIPT, /rustup-init\.exe" -y --quiet --no-modify-path /, "rustup may change the account's PATH");

  // Nothing is written to the account or the system.
  for (const reach of [
    /\$HOME\b|\$\{HOME\b|~\//,
    /USERPROFILE|APPDATA/,
    /\bsudo\b|\brunas\b/,
    /\b(choco|winget|scoop|pacman|setx|reg|msiexec)\b/,
    /\bnpm (install|i) -g\b/,
    /\bcargo install\b/,
    /\/c\/(Program Files|Windows|Users)/i,
  ]) {
    assert.deepEqual(commandsWith(reach), [], `the script reaches past its folder with ${reach}`);
  }

  // Each PATH is Git Bash's own folders, Windows' own, and the tools fetched into target/windows.
  const allowed = ['/mingw64/bin', '/usr/bin', '/bin', '$SYSTEM', '$SYSTEM/Wbem', '$SYSTEM/WindowsPowerShell/v1.0', '$cargo_bin', '$node_home', '$PATH'];
  const paths = commandsWith(/\bPATH=/);
  assert.equal(paths.length, 2);
  assert.ok(paths[0].startsWith('export PATH=/mingw64/bin:'), "the first PATH does not start with Git Bash's own folders");
  for (const command of paths) {
    for (const [, value] of command.matchAll(/\bPATH=(\S+)/g)) {
      for (const folder of value.split(':')) assert.ok(allowed.includes(folder), `${folder} is on a PATH`);
    }
  }
  assert.equal(valueOf('SYSTEM'), '$(cygpath -u "${SYSTEMROOT:-${SystemRoot:-C:\\\\Windows}}")/System32');
});

test("it clears the shell's settings that change what is built, before it fetches anything", () => {
  const clear = /^while IFS= read -r name; do\n {2}case "\$name" in\n([\s\S]*?)\n {6}unset "\$name"\n {6};;\n {2}esac\ndone < <\(compgen -e\)$/m.exec(SCRIPT);
  assert.ok(clear, 'the script does not clear the settings the shell holds');
  const names = clear[1].replace(/\\\n/g, ' ').replace(/\)\s*$/, '').split('|').map((name) => name.trim());
  for (const name of ['CARGO*', 'RUST*', 'NODE*', 'NPM*', 'npm_*', 'TAURI*', 'VITE*', 'CC', 'CXX', 'CFLAGS*', 'LDFLAGS*', 'CL', '_CL_', 'LINK', '_LINK_', 'INCLUDE', 'LIB', 'LIBPATH', 'OPENSSL*', 'PERL*']) {
    assert.ok(names.includes(name), `${name} is not cleared`);
  }
  assert.ok(firstAt(/^done < <\(compgen -e\)$/) < firstAt(/^mkdir -p /), 'the settings are cleared after work starts');
});

test("OpenSSL's build is set up with Strawberry Perl, since Git Bash's own Perl lacks what it needs", () => {
  // The 0.8.6 Release run stopped here: OpenSSL's setup script, run by Git
  // Bash's Perl, could not find Locale::Maketext::Simple. Only Windows builds
  // its own OpenSSL, for the boards' database.
  assert.match(
    read('apps/desktop/src-tauri/Cargo.toml'),
    /^\[target\.'cfg\(windows\)'\.dependencies\]\nrusqlite = \{[^}\n]*"bundled-sqlcipher-vendored-openssl"/m,
    'Windows no longer builds its own OpenSSL, so scripts/windows-app.sh needs no Perl',
  );
  assert.equal(valueOf('perl_exe'), '/c/Strawberry/perl/bin/perl.exe');
  assert.ok(COMMANDS.includes('export OPENSSL_SRC_PERL'), 'OpenSSL is not told which Perl to use');
  assert.equal(valueOf('OPENSSL_SRC_PERL'), '$(cygpath -w "$perl_exe")', 'OpenSSL is not given Strawberry Perl the Windows way');
  const order = [/^done < <\(compgen -e\)$/, /^\[ -f "\$perl_exe" \] \|\| fail /, /^OPENSSL_SRC_PERL=/, /npm run tauri -- build/].map(firstAt);
  assert.ok(order.every((at) => at >= 0), `a step is missing: ${order}`);
  assert.deepEqual(order, [...order].sort((a, b) => a - b), 'Strawberry Perl is not looked for and set after the settings are cleared and before the build');
});

test('without Strawberry Perl it says what to install, and stops before it fetches or builds anything', () => {
  const perl = '/c/Strawberry/perl/bin/perl.exe';
  assert.equal(existsSync(perl), false, `this computer has ${perl}`);
  const work = path.join(REPO, 'apps/desktop/src-tauri/target/windows');
  const workBefore = existsSync(work);
  const folder = mkdtempSync(path.join(tmpdir(), 'windows-app-perl-'));
  try {
    // Stand-ins that answer as Git Bash on 64-bit Windows does.
    writeFileSync(path.join(folder, 'uname'), '#!/bin/sh\ncase "$1" in -s) echo MINGW64_NT-10.0-26100 ;; -m) echo x86_64 ;; esac\n', { mode: 0o755 });
    writeFileSync(path.join(folder, 'cygpath'), '#!/bin/sh\necho /c/Windows\n', { mode: 0o755 });
    const here = spawnSync('/bin/bash', [path.join(REPO, 'scripts/windows-app.sh')], {
      encoding: 'utf8',
      env: { PATH: `${folder}:/usr/bin:/bin`, PERL: '/usr/bin/perl', OPENSSL_SRC_PERL: '/usr/bin/perl' },
    });
    assert.equal(here.status, 1, 'scripts/windows-app.sh did not stop without Strawberry Perl');
    assert.equal(
      here.stderr,
      "OpenSSL, which encrypts the boards, is set up with Perl, and Git Bash's own Perl lacks what it needs. Install Strawberry Perl in C:\\Strawberry, then run this again.\n",
    );
    assert.equal(here.stdout, '');
    if (!workBefore) assert.equal(existsSync(work), false, 'the script made target/windows before it stopped');
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test('it removes only what it made, inside target/windows, and the engine folder git ignores', () => {
  const removals = commandsWith(/(^|[;&|(]\s*)rm(dir)?\s/);
  assert.equal(removals.length, 4, 'the removals were not found');
  for (const command of removals) {
    const targets = command.replace(/^.*?\brm(dir)?\s+(-[a-z]+\s+)?/, '').split(/\s+/);
    for (const target of targets) {
      assert.ok(target.startsWith('"$WORK/') || target === '"$TAURI/engine"', `${command} removes ${target}`);
    }
  }
});

test('it builds the installer alone, and keeps it under one name with its checksum beside it', () => {
  assert.equal(valueOf('EXE'), 'Rusty-Business-windows-x64-setup.exe');
  assert.ok(COMMANDS.includes('(cd "$DESKTOP" && { [ -d node_modules ] || npm ci; } && npm run tauri -- build --bundles nsis --config src-tauri/windows-bundle.json)'), 'the build is not the NSIS installer alone, from the lockfile, with the engine packed');
  assert.equal(valueOf('APP'), `$(node -p "require('./$TAURI/tauri.conf.json').productName")`);
  assert.equal(valueOf('VERSION'), `$(node -p "require('./$TAURI/tauri.conf.json').version")`);
  assert.equal(valueOf('built'), '"$TAURI/target/release/bundle/nsis/${APP}_${VERSION}_x64-setup.exe"');
  const order = [
    /^\[ -f "\$built" \] \|\| fail /,
    /^rm -f "\$WORK\/\$EXE" "\$WORK\/\$EXE\.sha256"$/,
    /^cp "\$built" "\$WORK\/\$EXE"$/,
    /^printf '%s {2}%s\\n' /,
  ].map(firstAt);
  assert.ok(order.every((at) => at >= 0), `a step is missing: ${order}`);
  assert.deepEqual(order, [...order].sort((a, b) => a - b), 'the steps are out of order');
  // The Windows installer's own setting: one account, no prompt for an administrator.
  const conf = JSON.parse(read('apps/desktop/src-tauri/tauri.conf.json'));
  assert.equal(conf.bundle.windows?.nsis?.installMode ?? 'currentUser', 'currentUser');
  assert.ok(conf.bundle.icon.includes('icons/icon.ico'), 'the installer has no Windows icon');
});

test('the scripts check out with plain line endings, even on Windows', () => {
  const rules = read('.gitattributes').split('\n').filter((line) => line.trim() && !line.startsWith('#'));
  assert.ok(rules.includes('*.sh text eol=lf'), '.gitattributes does not keep the .sh files at LF');
  for (const name of readdirSync(path.join(REPO, 'scripts')).filter((file) => file.endsWith('.sh'))) {
    assert.doesNotMatch(read(`scripts/${name}`), /\r/, `scripts/${name} has a Windows line ending`);
  }
});
