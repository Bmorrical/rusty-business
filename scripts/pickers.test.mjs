// The system's own picker for files, a folder, and a picture, checked on
// every test run.
//
// Brad, 2026-11-28, of the Windows side: "1 click anything". The paperclip,
// a project's Choose..., and the picture check's Choose a picture each open
// the system's own picker. A Mac shows AppleScript's. Windows shows its own
// dialog, from picker.rs. Before, Windows was told to drop the files or type
// the folder's path.
//
// Rust's own tests in picker.rs check the words, the kinds of picture, and
// what Windows is asked. These fail when a button stops asking Rust for the
// picker, when the page names a path or keeps anything after Cancel, when
// Windows is sent back to dropping and typing, when Linux is offered a picker
// it does not have, when the picker could open a file, start a program, or
// reach past this computer, when it brings a package the app does not already
// build, or when a Rust test that keeps a rule goes missing.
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
const SRC = 'apps/desktop/src-tauri/src';
const RUST = `${SRC}/picker.rs`;
const LIB = `${SRC}/lib.rs`;
const CARGO = 'apps/desktop/src-tauri/Cargo.toml';
const LOCK = 'apps/desktop/src-tauri/Cargo.lock';

function read(file) {
  return readFileSync(path.join(REPO, file), 'utf8');
}

/** A Rust file without its tests: what ships in the app. */
function shipped(file) {
  const rust = read(file);
  const at = rust.indexOf('#[cfg(test)]');
  assert.ok(at > 0, `${file} keeps its tests at the end`);
  return rust.slice(0, at);
}

/** One Rust command's text, from its name to the next function. */
function rustFn(source, name) {
  const start = source.indexOf(`pub async fn ${name}(`);
  assert.ok(start >= 0, `no command named ${name}`);
  const end = source.slice(start + 1).search(/\n(pub(\(crate\))? )?(async )?fn |\n#\[|\n\/\/\/ /);
  return source.slice(start, end < 0 ? undefined : start + 1 + end);
}

/** One function of the page's script, up to the next one. */
function pageFn(source, name) {
  const start = source.indexOf(`function ${name}(`);
  assert.ok(start >= 0, `${APP} has no ${name}`);
  const end = source.slice(start + 1).search(/\n(async )?function |\n\/\*\*/);
  return source.slice(start, end < 0 ? undefined : start + 1 + end);
}

/** The three pickers: the page's function, Rust's command, and where it lives. */
const PICKERS = [
  { page: 'pickFiles', command: 'pick_files', file: `${SRC}/attachments.rs`, ask: 'Files' },
  { page: 'chooseFolder', command: 'pick_folder', file: `${SRC}/workspace.rs`, ask: 'Folder' },
  { page: 'pickPicture', command: 'pick_picture', file: `${SRC}/picture.rs`, ask: 'Picture' },
];

// Brad, 2026-11-28: "1 click anything"
test('each of the three buttons asks Rust for the picker, in one click', () => {
  const app = read(APP);
  // The paperclip, beside the message box.
  assert.match(app, /<button class="icon attach" type="button" aria-label="Attach files" title="Attach files" :disabled="busy" @click="pickFiles">/);
  // Choose..., beside a project's folder.
  assert.match(app, /<input v-model="editing\.folder" type="text"[^>]*aria-label="Folder"[^>]*\/>\s*<button type="button" @click="chooseFolder">Choose\.\.\.<\/button>/);
  // Choose a picture, on the picture check's card.
  assert.match(app, /<button type="button" class="primary" :disabled="Boolean\(pictureBusy\)" @click="pickPicture">\s*Choose a picture\s*<\/button>/);
  for (const { page, command } of PICKERS) {
    assert.equal(app.split(`@click="${page}"`).length, 2, `${page} has one button`);
    assert.equal(app.match(new RegExp(`\\b${page}\\b`, 'g')).length, 2, `${page} is its function and its button, nothing else`);
    assert.equal(app.split(`invoke("${command}"`).length, 2, `one call asks for ${command}`);
    // The page hands Rust nothing: no path, no folder to start in, no window.
    assert.ok(pageFn(app, page).includes(`invoke("${command}")`), `${page} hands ${command} something`);
  }
});

test('Cancel changes nothing on the page, and a refusal is shown, not lost', () => {
  const app = read(APP);
  // An empty answer attaches nothing, sets no folder, and scores nothing.
  assert.ok(pageFn(app, 'attachPaths').includes('for (const path of paths ?? []) {'));
  assert.ok(pageFn(app, 'chooseFolder').includes('if (folder && editing.value) editing.value.folder = folder;'));
  assert.ok(pageFn(app, 'pickPicture').includes('if (picked) await scorePicture(picked, false);'));
  // What Rust says when no picker can be shown reaches the person.
  assert.ok(pageFn(app, 'pickFiles').includes('problem.value = String(error);'));
  assert.ok(pageFn(app, 'chooseFolder').includes('problem.value = String(error);'));
  assert.ok(pageFn(app, 'pickPicture').includes('pictureNote.value = String(error);'));
  // Nothing about a pick is kept past the page.
  for (const { page } of PICKERS) {
    assert.doesNotMatch(pageFn(app, page), /localStorage|sessionStorage|console\./, `${page} keeps or logs what was picked`);
  }
});

test('Windows gets its own picker from each command, and keeps what to do when it cannot open', () => {
  for (const { command, file, ask } of PICKERS) {
    const body = rustFn(shipped(file), command);
    // Rust finds the window the picker opens in front of. The page names none.
    assert.ok(body.startsWith(`pub async fn ${command}(window: tauri::WebviewWindow)`), `${command} takes something from the page`);
    assert.ok(body.includes('let owner = picker::owner(&window);'), `${command} opens its picker behind the window`);
    // Everything but a Mac goes to picker.rs. A Mac keeps AppleScript's.
    assert.ok(body.includes(`if !cfg!(target_os = "macos") {\n            return picker::pick(picker::Ask::${ask}, owner)`), `${command} does not ask picker.rs for ${ask}`);
    assert.ok(body.includes('std::process::Command::new("/usr/bin/osascript")'), `${command} lost the Mac's picker`);
  }
  // What each says where no picker can be shown: what it said before.
  assert.ok(rustFn(shipped(`${SRC}/attachments.rs`), 'pick_files').includes('.ok_or_else(|| "Drop the files on the window instead.".to_string());'));
  assert.ok(rustFn(shipped(`${SRC}/workspace.rs`), 'pick_folder').includes('.ok_or_else(|| "Type the folder\'s path.".to_string());'));
  const picture = rustFn(shipped(`${SRC}/picture.rs`), 'pick_picture');
  assert.ok(picture.includes('"Could not open the picker. Drop the picture here instead.".to_string()'));
  // No sentence tells Windows that choosing a file needs a Mac.
  for (const { file } of PICKERS) {
    assert.doesNotMatch(shipped(file), /Choosing [^"]*needs a Mac/, `${file} still says choosing needs a Mac`);
  }
  // Cancel stays an empty answer: an empty list, an empty path, or nothing.
  assert.ok(rustFn(shipped(`${SRC}/workspace.rs`), 'pick_folder').includes('.map(|picked| picker::one(picked).unwrap_or_default())'));
  assert.ok(picture.includes('.map(picker::one)'));
});

test('the picture check offers Choose a picture on a Mac and on Windows, and nowhere else', () => {
  const app = read(APP);
  assert.ok(app.includes('Drop a JPEG, PNG, or WebP picture here{{ pictureCheck?.picker ? ", or choose one" : "" }}.'));
  assert.match(app, /<span v-if="pictureCheck\?\.picker" class="settings-actions">\s*<button type="button" class="primary" :disabled="Boolean\(pictureBusy\)" @click="pickPicture">/);
  assert.ok(shipped(`${SRC}/picture.rs`).includes('picker: picker::HERE,'), 'the page is not told where a picker is');
  assert.ok(shipped(RUST).includes('pub const HERE: bool = cfg!(any(target_os = "macos", windows));'), 'a picker is offered on another system, or not on Windows');
  // No page text says a Mac is needed to choose a file.
  assert.doesNotMatch(app, /[Cc]hoos\w* [^<"]*needs a Mac/);
});

test('HEIC to JPEG keeps its own picker, on a Mac only', () => {
  const heic = rustFn(shipped(`${SRC}/utilities.rs`), 'pick_heic');
  assert.ok(heic.includes('return Err(MAC_ONLY.to_string());'));
  assert.ok(!heic.includes('picker::'), 'HEIC to JPEG is offered a picker off a Mac');
});

test('the picker names paths and nothing more: no file opened, no program started, no network', () => {
  const rust = shipped(RUST);
  assert.doesNotMatch(rust, /std::fs|\bfs::|File::|OpenOptions|read_to|write\(/, 'picker.rs opens, reads, or writes a file');
  assert.doesNotMatch(rust, /Command|powershell|osascript|\.spawn\(\)|\.output\(\)/, 'picker.rs starts a program');
  assert.doesNotMatch(rust, /reqwest|gate::|client\(|https?:\/\//, 'picker.rs reaches past this computer');
  assert.doesNotMatch(rust, /println!|eprintln!|dbg!|log::|tracing::/, 'picker.rs logs what was picked');
  // The page reaches it only through the three commands.
  assert.doesNotMatch(rust, /#\[tauri::command\]/, 'picker.rs holds a command of its own');
  assert.match(read(LIB), /^mod picker;$/m);
  const lib = read(LIB);
  for (const name of ['workspace::pick_folder', 'attachments::pick_files', 'picture::pick_picture']) {
    assert.ok(lib.includes(`${name},`), `lib.rs does not list ${name}`);
  }
});

test('it brings no package the app does not already build', () => {
  const cargo = read(CARGO);
  // For Windows only, so a Mac's and Linux's builds are as they were: it is
  // asked for once, in the table of what Windows alone depends on.
  const table = /\n\[target\.'cfg\(windows\)'\.dependencies\]\n((?:(?!\[).*\n)*)/.exec(cargo);
  assert.ok(table, `${CARGO} has no table of what Windows alone depends on`);
  const found = /^windows = \{ version = "(\d+\.\d+)", features = \[([^\]]*)\] \}$/m.exec(table[1]);
  assert.ok(found, `${CARGO} does not ask for windows on Windows alone`);
  assert.equal(cargo.match(/^windows = /gm).length, 1, 'windows is asked for once');
  assert.deepEqual(
    found[2].split(',').map((feature) => feature.trim().replace(/"/g, '')),
    ['Win32_Foundation', 'Win32_System_Com', 'Win32_UI_Shell', 'Win32_UI_Shell_Common'],
    'the picker asks windows for more than the dialog needs',
  );
  // One windows in the lock, the one Tauri and trash already use.
  const lock = read(LOCK);
  const versions = [...lock.matchAll(/\[\[package\]\]\nname = "windows"\nversion = "([^"]+)"/g)].map((one) => one[1]);
  assert.equal(versions.length, 1, 'the lock holds more than one windows');
  assert.ok(versions[0].startsWith(`${found[1]}.`), `the lock's windows is ${versions[0]}, and the app asks for ${found[1]}`);
  for (const user of ['tao', 'trash']) {
    const entry = new RegExp(`\\[\\[package\\]\\]\\nname = "${user}"\\n[\\s\\S]*?\\n\\n`).exec(lock);
    assert.ok(entry && entry[0].includes('\n "windows",\n'), `${user} no longer builds windows`);
  }
});

test('the Rust tests that keep each rule are there', () => {
  const rust = read(RUST);
  for (const name of [
    'the_picker_says_what_a_macs_picker_says',
    'the_picture_picker_shows_only_what_the_check_reads',
    'only_files_may_be_many_and_only_the_folder_is_a_folder',
    'text_reaches_windows_as_utf16_with_a_zero_at_the_end',
    'one_gives_the_first_chosen_and_nothing_after_cancel',
    'a_mac_and_windows_have_a_picker_and_linux_has_none',
    'off_windows_no_picker_is_shown_from_here',
    'on_windows_cancel_is_an_empty_answer_and_only_real_paths_come_back',
    'the_picker_touches_no_file_and_runs_no_program',
    'what_the_dialog_sets_up_is_taken_down_on_its_own_thread',
    'the_real_picker_gives_back_what_a_person_chooses',
  ]) {
    assert.match(rust, new RegExp(`#\\[test\\]\\n(?: {4}#\\[ignore[^\\n]*\\n)? {4}fn ${name}\\(\\)`), `${RUST} has lost the test ${name}`);
  }
});

test('the docs say where the picker lives and what it changed', () => {
  const flat = (file) => read(file).replace(/\s+/g, ' ');
  const src = flat(`${SRC}/README.md`);
  assert.ok(src.includes("| `picker.rs` | The system's own picker, on Windows:"), 'the Rust README does not list picker.rs');
  assert.ok(src.includes('Four more live in `picker.rs`, each with tests:'));
  assert.ok(src.includes('Cancel is an empty answer, never an error.'));
  assert.ok(flat('scripts/README.md').includes('| `pickers.test.mjs` | Fails when'), 'scripts/README.md has no row for this check');
  assert.ok(
    flat('RELEASES.md').includes("**Choose files and folders on Windows.** The paperclip, a project's Choose..., and the picture check's Choose a picture now open Windows' own picker"),
    'the release note does not say Windows has a picker',
  );
});
