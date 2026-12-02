// The engine's one-click install, on Windows, checked on every test run.
//
// Brad, 2026-11-28: "ensure user gets a 1 click install options in the app
// too for the default support", and "1 click anything". The Windows installer
// carries the engine. A copy of the app that carries none, such as one run
// from source, offers to install llama.cpp's in one click.
//
// Rust's own tests in engine_install.rs check how it behaves. These fail
// when the app and the installer pin different files, when the install could
// start by itself or turn a gate on, when the one click leaves the foot of
// the side or the Installers page, when Uninstall could delete, when a Rust
// test that keeps a rule goes missing, or when the README or the security
// policy stops saying what is downloaded.
//
// The checks read the files as text, so nothing has to be installed to run
// them.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const REPO = fileURLToPath(new URL('..', import.meta.url));
const APP = 'apps/desktop/src/App.vue';
const RUST = 'apps/desktop/src-tauri/src/engine_install.rs';
const STARTER = 'apps/desktop/src-tauri/src/starter.rs';
const LIB = 'apps/desktop/src-tauri/src/lib.rs';
const SCRIPT = 'scripts/windows-app.sh';

function read(file) {
  return readFileSync(path.join(REPO, file), 'utf8');
}

/** engine_install.rs without its tests: what ships in the app. */
function shipped() {
  const rust = read(RUST);
  const at = rust.indexOf('#[cfg(test)]');
  assert.ok(at > 0, `${RUST} keeps its tests at the end`);
  return rust.slice(0, at);
}

/** One function of the page's script, up to the next one. */
function pageFn(source, name) {
  const start = source.indexOf(`function ${name}(`);
  assert.ok(start >= 0, `${APP} has no ${name}`);
  const end = source.slice(start + 1).search(/\n(async )?function |\n\/\*\*/);
  return source.slice(start, end < 0 ? undefined : start + 1 + end);
}

/** The value of a `const NAME: type = value;` line in Rust. */
function rustConst(source, name) {
  const found = new RegExp(`^(?:pub )?const ${name}: [^=]+= ([^;]+);$`, 'm').exec(source);
  assert.ok(found, `${RUST} has no ${name}`);
  return found[1].replace(/^"|"$/g, '');
}

/** The value a NAME=value line gives in the Windows build script. */
function scriptValue(name) {
  const found = new RegExp(`^${name}=(\\S+)$`, 'm').exec(read(SCRIPT));
  assert.ok(found, `${SCRIPT} sets no ${name}`);
  return found[1];
}

test('the app installs the same llama.cpp file the Windows installer carries', () => {
  const rust = shipped();
  assert.equal(rustConst(rust, 'RELEASE'), scriptValue('LLAMA_TAG'), 'the app and the installer pin different llama.cpp releases');
  assert.equal(rustConst(rust, 'ARCHIVE_SHA256'), scriptValue('LLAMA_SHA256'), 'the app and the installer pin different checksums');
  assert.match(rustConst(rust, 'ARCHIVE_SHA256'), /^[0-9a-f]{64}$/);
  assert.match(rustConst(rust, 'ARCHIVE_BYTES'), /^[0-9_]+$/, 'the download has no pinned size');

  // The same file, from the same place.
  assert.equal(rustConst(rust, 'SOURCE'), 'https://github.com/ggml-org/llama.cpp/releases/download');
  assert.ok(rust.includes('format!("{SOURCE}/{RELEASE}/llama-{RELEASE}-bin-win-vulkan-x64.zip")'), 'the app asks for another file than the installer carries');
  assert.ok(
    read(SCRIPT).includes('fetch "https://github.com/ggml-org/llama.cpp/releases/download/$LLAMA_TAG/llama-$LLAMA_TAG-bin-win-vulkan-x64.zip" "$LLAMA_SHA256" llama-server.zip'),
    'the installer carries another file than the app asks for',
  );
  // And the program inside is the one the app starts on Windows.
  assert.equal(rustConst(rust, 'PROGRAM'), 'llama-server.exe');
  assert.ok(read(STARTER).includes('Engine::Llama { .. } if os == "windows" => "llama-server.exe"'));

  // The archive carries none of Microsoft's C++ runtime, which the installer puts
  // beside its engine, so the app looks for the same three libraries before it
  // downloads anything.
  assert.ok(rust.includes('const RUNTIME: [&str; 3] = ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"];'), 'the app looks for another runtime than the installer carries');
  assert.ok(read(SCRIPT).includes('for library in msvcp140.dll vcruntime140.dll vcruntime140_1.dll; do'), 'the installer carries another runtime than the app looks for');
  const check = rust.search(/if !has_runtime\(&install\.runtime\) \{\s+return Err\(NO_RUNTIME\.to_string\(\)\);/);
  assert.ok(check > 0, 'the install does not look for the runtime');
  assert.ok(check < rust.indexOf('downloads.turn("engine")'), 'the install takes its turn before it looks for the runtime');
});

test('it downloads only when asked, through the WAN gate, and turns no gate on', () => {
  const rust = shipped();
  // Every connection is the gate's own client, and the gate is asked first.
  assert.ok(rust.includes('gate.client(GATE_OFF, |builder| {'), 'the install has a client the gate does not make');
  assert.doesNotMatch(rust, /Client::builder\(\)|Client::new\(\)|reqwest::get\(/, 'the install builds a client of its own');
  assert.match(rust, /if !gate\.is_open\(\) \{\s+return Err\(GATE_OFF\.to_string\(\)\);/, 'the install does not stop at a gate that is off');
  assert.doesNotMatch(rust, /\.set\(true\)|set_gate|set_lan_gate/, 'the install turns a gate on');

  // The page asks only from the two places a person clicks, and never
  // changes the gate there.
  const app = read(APP);
  assert.equal(app.split('invoke("install_engine"').length, 2, 'one call installs the engine');
  const install = pageFn(app, 'installEngine');
  assert.match(install, /if \(downloading\.value \|\| !gate\.value\) return;/, 'the page asks for the engine with the gate off, or during another download');
  assert.match(install, /invoke\("install_engine", \{ onProgress: channel \}\)/);
  assert.doesNotMatch(install, /setGate|set_gate|turnOnInstallGate/, 'installing the engine turns a gate on');
  assert.equal(app.match(/\binstallEngine\b/g).length, 3, 'the engine is installed from more than its function and two buttons');
  assert.equal(app.split('@click="installEngine"').length - 1, 2, 'the foot of the side and the Installers page each have one Install');
  // Each Install is off while the gate is off, and during another download:
  // the line above its click says so.
  const lines = app.split('\n');
  const clicks = lines.flatMap((line, at) => (line.includes('@click="installEngine"') ? [at] : []));
  assert.equal(clicks.length, 2);
  for (const at of clicks) {
    assert.equal(lines[at - 1].trim(), ':disabled="!gate || Boolean(downloading)"', 'Install can be pressed with the gate off, or during another download');
  }
  // Nothing asks when the window opens: the page only reads where it stands.
  const mounted = app.slice(app.indexOf('onMounted(async () => {'), app.indexOf('onBeforeUnmount('));
  assert.ok(mounted.includes('readEngineInstall();'), 'the window does not read whether it can install an engine');
  assert.ok(!mounted.includes('installEngine'), 'the window installs an engine as it opens');
  assert.match(pageFn(app, 'readEngineInstall'), /invoke\("engine_install_status"\)/);
});

test('one click is at the foot of the side when no engine is found, and on the Installers page', () => {
  const app = read(APP);
  // The foot of the side, where the app says no engine answers.
  const footer = app.slice(app.indexOf('<footer v-if="engineWords" class="engine"'), app.indexOf('</footer>'));
  const offer = footer.indexOf('<div v-if="!lanEngine && !starting && offersEngineInstall(engineInstall)" class="engine-install">');
  assert.ok(offer > 0, 'the foot of the side does not offer the engine');
  assert.ok(offer > footer.indexOf('{{ startNote }}'), 'the offer comes before the reason no engine started');
  assert.ok(footer.slice(offer).includes('{{ engineInstallButton(engineInstall) }}'), 'the button does not say what it installs, and its size');
  assert.ok(footer.slice(offer).includes('@click="cancelDownload">Cancel</button>'), 'the install cannot be cancelled from the foot of the side');

  // The Installers page: a tab, and a pane with Install and Uninstall.
  assert.ok(app.includes(`@click="openTab('installers', 'engine')">Engine</button>`), 'the Installers page has no Engine tab');
  const start = app.indexOf(`installersTab === 'engine'" class="settings-pane">`);
  assert.ok(start > 0, 'the Installers page has no Engine pane');
  const pane = app.slice(start, app.indexOf('<h3>Outside engines</h3>', start));
  assert.match(pane, /^[^\n]+\n\s*<h3>Engine<\/h3>/);
  for (const part of ['aria-label="Install the engine"', 'aria-label="Uninstall the engine"', '@click="cancelDownload">Cancel</button>', '{{ engineInstallLine(engineInstall) }}', 'Turn on the WAN gate to install the engine.']) {
    assert.ok(pane.includes(part), `the Engine pane has lost ${part}`);
  }
  // Uninstall asks first.
  assert.ok(pane.includes('@click="askUninstall = ENGINE_INSTALL"'), 'Uninstall moves the engine without asking');
  assert.ok(pane.includes('aria-label="Yes, move the engine"') && pane.includes('@click="uninstallEngine"'));
  assert.equal(app.split('invoke("uninstall_engine")').length, 2, 'one call uninstalls the engine');
  // Neither during a download nor while a model is answering, as a model's
  // own Uninstall: both buttons are off, and the function says no.
  assert.ok(
    pane.includes('aria-label="Yes, move the engine" :disabled="busy || Boolean(downloading)"'),
    'Yes moves the engine during a download, or while a model answers',
  );
  assert.match(pane, /aria-label="Uninstall the engine"\n\s+:disabled="busy \|\| Boolean\(downloading\)"/, 'Uninstall can be pressed during a download, or while a model answers');
  assert.match(pageFn(app, 'uninstallEngine'), /if \(downloading\.value \|\| busy\.value\) return;/, 'the engine is moved during a download, or while a model answers');
});

test('Uninstall moves the engine to the Recycle Bin, and nothing deletes', () => {
  const rust = shipped();
  assert.doesNotMatch(rust, /remove_dir_all|remove_dir\(|remove_file|fs::write\(/, 'engine_install.rs can delete or write over a file');
  assert.ok(rust.includes('uninstall_from(&folder, uninstall::to_trash)'), 'Uninstall does not go to the Recycle Bin');
  assert.ok(rust.includes('.create_new(true)'), 'a file being unpacked could write over another');
  assert.match(rust, /if fs::symlink_metadata\(folder\)\.is_ok\(\) \{\s+return Err\(PART_THERE\.to_string\(\)\);/, 'the engine could move in over a folder that is already there');
});

test("Rust lists the three commands, and looks in the engine's folder", () => {
  const lib = read(LIB);
  for (const name of ['engine_install_status', 'install_engine', 'uninstall_engine']) {
    assert.ok(lib.includes(`engine_install::${name},`), `lib.rs does not list ${name}`);
  }
  assert.ok(lib.includes('starter::use_installed_folder(Some(engine_install::folder_in(&data)));'), 'the app never looks where the engine is installed');
  // The carried engine comes first, then the installed one, then PATH.
  const starter = read(STARTER);
  assert.ok(starter.includes('let carried = own_folder(engine.program(), carried.as_deref(), installed);'));
});

test('the Rust tests that keep each rule are there', () => {
  const rust = read(RUST);
  for (const name of [
    'one_click_puts_the_engine_in_the_apps_own_folder',
    'only_windows_is_offered_an_install',
    'with_the_gate_off_no_engine_is_downloaded',
    'turning_the_gate_off_stops_the_install_and_keeps_nothing',
    'cancel_stops_the_install_and_keeps_nothing',
    'the_gate_going_off_stops_the_install_with_no_cancel_pressed',
    'a_gate_off_when_the_turn_is_taken_sends_no_request',
    'cancel_while_unpacking_stops_before_the_move_and_keeps_nothing',
    'the_turn_is_given_back_only_once_its_folder_is_cleared',
    'without_microsofts_runtime_no_engine_is_downloaded',
    'windows_looks_in_its_own_folders_then_on_path',
    'a_download_that_is_not_the_pinned_file_is_thrown_away',
    'only_plain_files_with_plain_names_leave_the_archive',
    'nothing_already_in_the_engines_folder_is_written_over',
    'one_download_at_a_time',
    'the_engine_comes_only_from_llama_cpps_releases_on_github',
    'uninstall_moves_the_folder_and_deletes_nothing',
  ]) {
    assert.match(rust, new RegExp(`#\\[test\\]\\n {4}fn ${name}\\(\\)`), `${RUST} has lost the test ${name}`);
  }
  const starter = read(STARTER);
  assert.match(starter, /#\[test\]\n {4}fn the_carried_engine_comes_before_one_installed_from_the_app\(\)/);
});

test('the README and the security policy say what is downloaded, and when', () => {
  const flat = (file) => read(file).replace(/\s+/g, ' ');
  const readme = flat('README.md');
  assert.ok(readme.includes('offers Install the engine at the foot of the side, and on the Installers page under Engine'), 'the README does not say where the one click is');
  assert.ok(readme.includes("one click downloads the same pinned file from llama.cpp's releases on GitHub, checks it, and unpacks it into the app's own data folder"), 'the README does not say what the click downloads, or where it goes');
  assert.ok(readme.includes("It needs Microsoft's Visual C++ runtime, which the installer carries and this download does not; on a computer without it, nothing is downloaded, and the app says what to install."), 'the README does not say the download needs the C++ runtime');
  assert.ok(readme.includes('Uninstall moves it to the Recycle Bin'), 'the README does not say where Uninstall puts it');
  // Beside the other things the WAN gate lets through.
  assert.ok(readme.includes("and so does Install the engine, on Windows, in a copy of the app that carries none: one file from llama.cpp's releases on GitHub, checked against a pinned checksum"), 'the README does not list the download with the others the WAN gate allows');

  const policy = flat('SECURITY.md');
  assert.ok(policy.includes('downloads nothing until you click Install, and only while the WAN gate is on'), 'the policy does not say the install waits for a click and the gate');
  assert.ok(policy.includes("one file from llama.cpp's releases on github.com"), 'the policy does not say where the engine comes from');
  assert.ok(policy.includes('keeps the file only when its size and SHA-256 are the ones pinned in the app'), 'the policy does not say the download is checked');
});
