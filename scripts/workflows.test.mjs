// The rules for the GitHub workflows, checked on every test run. The one
// they all serve: nothing deploys and nothing is released until the gate is
// green.
//
// The checks read the files as text. That is enough for these rules, and
// it means nothing has to be installed to run them.

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const FOLDER = fileURLToPath(new URL('../.github/workflows/', import.meta.url));

const workflows = readdirSync(FOLDER)
  .filter((name) => /\.ya?ml$/.test(name))
  .sort()
  .map((name) => ({ name, text: readFileSync(path.join(FOLDER, name), 'utf8') }));

/** A workflow's text with comments taken out, so a comment can't pass a check. */
export function withoutComments(text) {
  return text
    .split('\n')
    .map((line) => line.replace(/(^|\s)#.*$/, ''))
    .join('\n');
}

/** Each job in a workflow: its name and the text of its block. */
export function jobsOf(text) {
  const lines = withoutComments(text).split('\n');
  const start = lines.indexOf('jobs:');
  if (start === -1) return [];
  const jobs = [];
  for (const line of lines.slice(start + 1)) {
    if (/^\S/.test(line)) break;
    const header = /^ {2}([A-Za-z0-9_-]+):\s*$/.exec(line);
    if (header) jobs.push({ id: header[1], body: '' });
    else if (jobs.length) jobs.at(-1).body += `${line}\n`;
  }
  return jobs;
}

/** What starts a workflow: the names under its top-level `on:`. */
export function triggersOf(text) {
  const lines = withoutComments(text).split('\n');
  const start = lines.indexOf('on:');
  if (start === -1) return [];
  const triggers = [];
  for (const line of lines.slice(start + 1)) {
    if (/^\S/.test(line)) break;
    const name = /^ {2}([a-z_]+):/.exec(line);
    if (name) triggers.push(name[1]);
  }
  return triggers.sort();
}

/** The permissions a job sets for itself, one "name: level" each, or null when it sets none. */
export function jobPermissions(body) {
  const lines = body.split('\n');
  const start = lines.findIndex((line) => /^ {4}permissions:/.test(line));
  if (start === -1) return null;
  const inline = /^ {4}permissions:\s*(\S.*?)\s*$/.exec(lines[start]);
  if (inline) return [inline[1]];
  const found = [];
  for (const line of lines.slice(start + 1)) {
    const entry = /^ {6}([a-z-]+):\s*(\S+)\s*$/.exec(line);
    if (!entry) break;
    found.push(`${entry[1]}: ${entry[2]}`);
  }
  return found;
}

/**
 * The text of every `run:` in a workflow, a block of several lines included.
 * Read with comments left in: GitHub fills in an expression even inside a
 * shell comment.
 */
export function runsOf(text) {
  const lines = text.split('\n');
  const runs = [];
  for (let at = 0; at < lines.length; at += 1) {
    const step = /^(\s*)(?:- )?run:\s*(.*)$/.exec(lines[at]);
    if (!step) continue;
    let body = step[2];
    if (/^[|>][-+]?\s*$/.test(body)) {
      body = '';
      while (at + 1 < lines.length && (lines[at + 1].trim() === '' || lines[at + 1].search(/\S/) > step[1].length)) {
        at += 1;
        body += `${lines[at]}\n`;
      }
    }
    runs.push(body);
  }
  return runs;
}

// The jobs that may write, and what each may write. Deploy's two image jobs
// may also write packages: they push the images. Release's last job may
// write the repository's contents, and nothing else: it makes the release
// and its tag. No other job, in any workflow, sets permissions of its own.
const WRITERS = new Map([
  ['deploy.yml', { jobs: ['build', 'publish'], permissions: ['contents: read', 'packages: write'] }],
  ['release.yml', { jobs: ['publish'], permissions: ['contents: write'] }],
]);

// GitHub's own token, and the lines that may hand it on: one in Deploy, to
// Docker's sign-in, and two in Release, to gh. Release's first job, which
// can only read, asks whether the version is out, and its last job makes the
// release. Release also hands the five Mac signing secrets to its sign job,
// and the Tauri key and its password to its updater job, each by its own
// name, and to no other job.
const MAC_SECRETS = ['MAC_CERTIFICATE', 'MAC_CERTIFICATE_PASSWORD', 'MAC_NOTARY_KEY', 'MAC_NOTARY_KEY_ID', 'MAC_NOTARY_ISSUER'];
const TAURI_SECRETS = ['TAURI_SIGNING_PRIVATE_KEY', 'TAURI_SIGNING_PRIVATE_KEY_PASSWORD'];
const TOKEN_LINES = new Map([
  ['deploy.yml', /^ {10}REGISTRY_TOKEN: \$\{\{ secrets\.GITHUB_TOKEN \}\}$/],
  [
    'release.yml',
    new RegExp(
      `^ {10}(?:GH_TOKEN: \\$\\{\\{ secrets\\.GITHUB_TOKEN \\}\\}|(${[...MAC_SECRETS, ...TAURI_SECRETS].join('|')}): \\$\\{\\{ secrets\\.\\1 \\}\\})$`,
    ),
  ],
]);

// The sign job's one signing step, word for word: the switch from the
// release environment's variables, and the five secrets, in its own env.
const SIGN_STEP = [
  '      - name: Sign and notarize the app and the .dmg, when the switch is on',
  '        id: sign',
  '        env:',
  '          MAC_SIGNING: ${{ vars.MAC_SIGNING }}',
  ...MAC_SECRETS.map((name) => `          ${name}: \${{ secrets.${name} }}`),
  '        run: scripts/mac-sign.sh',
  '',
].join('\n');

// The updater job's one signing step, word for word: the Tauri key and its
// password in its own env, and Node with the repository's own script.
const UPDATER_STEP = [
  '      - name: Sign the four files, and make latest.json',
  '        env:',
  ...TAURI_SECRETS.map((name) => `          ${name}: \${{ secrets.${name} }}`),
  '        run: node scripts/updater.mjs sign dist',
  '',
].join('\n');

// Release's one job ahead of the gate, and its one step, word for word: the
// workflow's own token, which can only read, in the step's own env, and the
// release script's one question.
const BEFORE_THE_GATE = 'unreleased';
const CHECK_STEP = [
  "      - name: Ask GitHub whether this version's tag is there",
  '        env:',
  '          GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}',
  '        run: scripts/release.sh check',
  '',
].join('\n');

// The one line that signs in to the registry, word for word. The token
// reaches Docker on its standard input, never on a command line.
const SIGN_IN =
  'run: printf \'%s\' "${REGISTRY_TOKEN}" | docker login ghcr.io --username "${GITHUB_ACTOR}" --password-stdin';

// The .dmg's name and the .app.tar.gz's, as `make dmg` gives them, the .exe's, as
// scripts/windows-app.sh gives it, and the Linux three, as
// scripts/linux-app.sh gives them.
const DMG = /^DMG=(\S+)$/m.exec(readFileSync(new URL('mac-app.sh', import.meta.url), 'utf8'))?.[1];
const APP_TGZ = /^APP_TGZ=(\S+)$/m.exec(readFileSync(new URL('mac-app.sh', import.meta.url), 'utf8'))?.[1];
const EXE = /^EXE=(\S+)$/m.exec(readFileSync(new URL('windows-app.sh', import.meta.url), 'utf8'))?.[1];
const LINUX = readFileSync(new URL('linux-app.sh', import.meta.url), 'utf8');
const [DEB, RPM, TGZ] = ['DEB', 'RPM', 'TGZ'].map((name) => new RegExp(`^${name}=(\\S+)$`, 'm').exec(LINUX)?.[1]);

function workflow(name) {
  const found = workflows.find((each) => each.name === name);
  assert.ok(found, `${name} is missing from .github/workflows`);
  return found.text;
}

test('the gate, the deploy workflow, and the release workflow are all here', () => {
  assert.deepEqual(
    workflows.map((each) => each.name),
    ['deploy.yml', 'gate.yml', 'release.yml'],
  );
});

test('every action is pinned to a full commit', () => {
  for (const { name, text } of workflows) {
    const uses = [...withoutComments(text).matchAll(/^\s*(?:- )?uses:\s*(\S+)\s*$/gm)].map(
      (match) => match[1],
    );
    assert.ok(uses.length > 0, `${name} uses nothing, which looks wrong`);
    for (const use of uses) {
      if (use.startsWith('./')) continue;
      assert.match(use, /^[\w.-]+\/[\w./-]+@[0-9a-f]{40}$/, `${name}: ${use} is not pinned to a commit`);
    }
  }
});

test('every workflow can only read the repository, and only the jobs listed write, and only what is listed', () => {
  for (const { name, text } of workflows) {
    const plain = withoutComments(text);
    assert.match(plain, /^permissions:\n {2}contents: read\n(?! )/m, `${name}: top-level permissions`);

    const { jobs: writers, permissions } = WRITERS.get(name) ?? { jobs: [], permissions: [] };
    const setting = jobsOf(text).filter((job) => jobPermissions(job.body) !== null);
    assert.deepEqual(
      setting.map((job) => job.id),
      writers,
      `${name}: the jobs that set their own permissions`,
    );
    for (const job of setting) {
      assert.deepEqual(jobPermissions(job.body), permissions, `${name}: the ${job.id} job's permissions`);
    }
    assert.equal(
      plain.match(/^\s*permissions:/gm).length,
      1 + writers.length,
      `${name}: permissions set somewhere other than the top and the jobs listed`,
    );
    assert.equal(
      (plain.match(/write/g) ?? []).length,
      writers.length,
      `${name}: write access given anywhere but the jobs listed`,
    );
  }
});

test('no expression is written into a command', () => {
  // A value reaches a command through env:, so it is never read as shell.
  for (const { name, text } of workflows) {
    const runs = runsOf(text);
    assert.ok(runs.length > 0, `${name} runs nothing, which looks wrong`);
    for (const run of runs) {
      assert.doesNotMatch(run, /\$\{\{/, `${name}: an expression inside run: ${run.trim()}`);
    }
  }
});

test('every checkout keeps no credentials behind', () => {
  for (const { name, text } of workflows) {
    const lines = withoutComments(text).split('\n');
    const checkouts = lines.flatMap((line, at) => (/uses: actions\/checkout@/.test(line) ? [at] : []));
    assert.ok(checkouts.length > 0, `${name} checks nothing out, which looks wrong`);
    for (const at of checkouts) {
      assert.match(lines[at + 1], /^\s+with:$/, `${name}: the checkout on line ${at + 1} has no with:`);
      assert.match(
        lines[at + 2],
        /^\s+persist-credentials: false$/,
        `${name}: the checkout on line ${at + 1} keeps its credentials`,
      );
    }
  }
});

test('the token reaches Docker only on its standard input, and gh only from its own step', () => {
  for (const { name, text } of workflows) {
    const plain = withoutComments(text);
    const allowed = TOKEN_LINES.get(name) ?? /^(?!)/;
    for (const [line] of plain.matchAll(/^.*secrets\..*$/gm)) {
      assert.match(line, allowed, `${name}: a secret used anywhere but its one place: ${line.trim()}`);
    }
    assert.doesNotMatch(plain, /github\.token/, `${name}: the token reached another way than secrets`);
    assert.doesNotMatch(plain, /--password(?!-stdin)|\s-p\s/, `${name}: a password on a command line`);
    assert.doesNotMatch(plain, /^\s+REGISTRY:/m, `${name}: the images sent to a registry other than GitHub's`);
  }

  const release = withoutComments(workflow('release.yml'));
  assert.equal(
    (release.match(/secrets\./g) ?? []).length,
    2 + MAC_SECRETS.length + TAURI_SECRETS.length,
    'release.yml: a secret is handed on more than once, or the token more than twice',
  );
  const publish = jobsOf(workflow('release.yml')).find((each) => each.id === 'publish');
  assert.match(
    publish?.body ?? '',
    /^ {6}- name: .*\n {8}env:\n {10}GH_TOKEN: \$\{\{ secrets\.GITHUB_TOKEN \}\}\n {10}MAC_SIGNED: \$\{\{ needs\.sign\.outputs\.signed \}\}\n {8}run: scripts\/release\.sh publish dist\n/m,
    "release.yml: the token goes anywhere but the release step's own env",
  );
  const first = jobsOf(workflow('release.yml')).find((each) => each.id === BEFORE_THE_GATE);
  assert.ok(first?.body.includes(CHECK_STEP), "release.yml: the token goes anywhere but the first job's one step, in its own env");
  for (const job of jobsOf(workflow('release.yml')).filter((each) => ![BEFORE_THE_GATE, 'publish'].includes(each.id))) {
    assert.doesNotMatch(job.body, /GH_TOKEN|GITHUB_TOKEN/, `release.yml: the ${job.id} job is handed the token`);
  }
  const sign = jobsOf(workflow('release.yml')).find((each) => each.id === 'sign');
  assert.ok(sign?.body.includes(SIGN_STEP), "release.yml: the signing secrets go anywhere but the sign step's own env");
  const updater = jobsOf(workflow('release.yml')).find((each) => each.id === 'updater');
  assert.ok(updater?.body.includes(UPDATER_STEP), "release.yml: the Tauri key goes anywhere but the updater step's own env");
  for (const job of jobsOf(workflow('release.yml')).filter((each) => each.id !== 'updater')) {
    assert.doesNotMatch(job.body, /TAURI_/, `release.yml: the ${job.id} job is handed the Tauri key`);
  }
  for (const other of ['deploy.yml', 'gate.yml']) {
    assert.doesNotMatch(workflow(other), /MAC_|TAURI_|vars\.|environment:/, `${other}: a signing secret, the switch, or an environment`);
  }
  for (const other of ['deploy.yml', 'gate.yml']) {
    assert.doesNotMatch(workflow(other), /GH_TOKEN/, `${other}: the token reaches gh`);
  }

  for (const name of ['deploy.yml']) {
    const text = workflow(name);
    for (const id of WRITERS.get(name).jobs) {
      const job = jobsOf(text).find((each) => each.id === id);
      const signIn = job.body.indexOf(SIGN_IN);
      assert.ok(signIn > 0, `${name}: the ${id} job does not sign in the one way allowed`);
      assert.match(
        job.body.slice(job.body.lastIndexOf('- name:', signIn)),
        /^- name: .*\n {8}env:\n {10}REGISTRY_TOKEN: \$\{\{ secrets\.GITHUB_TOKEN \}\}\n {8}run: printf/,
        `${name}: the ${id} job's sign-in does not read the token from its own env`,
      );
      assert.ok(
        signIn < job.body.indexOf('scripts/publish-images.sh'),
        `${name}: the ${id} job pushes before it signs in`,
      );
    }
  }
});

test('Deploy builds each kind of image on its own kind of computer, then joins them', () => {
  const jobs = jobsOf(workflow('deploy.yml'));
  assert.deepEqual(
    jobs.map((job) => job.id),
    ['gate', 'build', 'publish'],
  );
  const [, build, publish] = jobs;

  assert.match(build.body, /^ {4}runs-on: \$\{\{ matrix\.runner \}\}$/m);
  assert.match(build.body, /^ {6}fail-fast: true$/m);
  assert.match(
    build.body,
    / {8}include:\n {10}- arch: amd64\n {12}runner: ubuntu-24\.04\n {10}- arch: arm64\n {12}runner: ubuntu-24\.04-arm\n {4}steps:/,
  );
  assert.match(build.body, / {10}ARCH: \$\{\{ matrix\.arch \}\}\n {8}run: scripts\/publish-images\.sh build "\$\{ARCH\}"\n/);

  assert.match(publish.body, /^ {4}needs: \[gate, build\]$/m);
  assert.match(publish.body, /^ {4}runs-on: ubuntu-24\.04$/m);
  assert.match(publish.body, /^ {8}run: scripts\/publish-images\.sh join$/m);
  assert.equal(
    (publish.body.match(/publish-images\.sh/g) ?? []).length,
    1,
    'the publish job runs the script once',
  );
});

// Brad, 2026-11-19, for CONTRIBUTING.md: "all checks pass pr's before
// merge". So the gate runs on every pull request, and only the gate does: a
// pull request from a fork gets read access and no secret, and nothing on a
// pull request deploys or releases.
test('only the gate runs on a pull request, and never with the base branch\'s rights', () => {
  for (const { name, text } of workflows) {
    for (const trigger of triggersOf(text)) {
      assert.notEqual(trigger, 'pull_request_target', `${name} runs on ${trigger}`);
      if (trigger.startsWith('pull_request')) assert.equal(name, 'gate.yml', `${name} runs on ${trigger}`);
    }
  }
});

test('the gate runs on every pull request, on each push to main, on request, and when called', () => {
  const text = withoutComments(workflow('gate.yml'));
  assert.deepEqual(triggersOf(text), ['pull_request', 'push', 'workflow_call', 'workflow_dispatch']);
  assert.match(text, /^ {2}pull_request:\n {2}push:\n/m, 'the gate runs on only some pull requests');
  assert.match(text, /^ {2}push:\n {4}branches: \[main\]\n/m);
});

test('the gate is green only when every other job is green', () => {
  const jobs = jobsOf(workflow('gate.yml'));
  const others = jobs.map((job) => job.id).filter((id) => id !== 'gate');
  assert.deepEqual(others, ['services', 'desktop', 'desktop-windows', 'e2e']);

  const gate = jobs.find((job) => job.id === 'gate');
  assert.match(gate.body, /^ {4}if: always\(\)$/m, 'the gate job must run even when a job fails');
  assert.match(gate.body, new RegExp(`^ {4}needs: \\[${others.join(', ')}\\]$`, 'm'));
  assert.match(gate.body, /needs\.\*\.result/);
});

test("a deploy or a release starts only on request, from main, and every job waits for the gate, but Release's first, which only asks whether the version is out", () => {
  for (const name of ['deploy.yml', 'release.yml']) {
    const text = workflow(name);
    assert.deepEqual(triggersOf(text), ['workflow_dispatch'], `${name}: what starts it`);

    const jobs = jobsOf(text);
    const gate = jobs.find((job) => job.id === 'gate');
    assert.ok(gate, `${name} has no gate job`);
    assert.match(gate.body, /^ {4}uses: \.\/\.github\/workflows\/gate\.yml$/m, `${name}: the gate job`);
    assert.match(gate.body, /^ {4}if: github\.ref == 'refs\/heads\/main'$/m, `${name}: the gate runs on other branches`);

    // Only Release has a job ahead of the gate, and only the one. The test
    // below holds it to its one question.
    const ahead = name === 'release.yml' ? [BEFORE_THE_GATE] : [];
    assert.deepEqual(
      jobs.slice(0, jobs.indexOf(gate)).map((job) => job.id),
      ahead,
      `${name}: the jobs ahead of the gate`,
    );
    if (ahead.length) assert.match(gate.body, new RegExp(`^ {4}needs: ${BEFORE_THE_GATE}$`, 'm'), `${name}: the gate does not wait for the check`);
    else assert.doesNotMatch(gate.body, /^ {4}needs:/m, `${name}: the gate waits for something`);

    const others = jobs.slice(jobs.indexOf(gate) + 1);
    assert.ok(others.length > 0, `${name} has no job but the gate`);
    for (const job of others) {
      assert.match(
        job.body,
        /^ {4}needs: (gate|\[(.*, )?gate(, .*)?\])$/m,
        `${name}: the ${job.id} job does not wait for the gate`,
      );
      assert.doesNotMatch(job.body, /^ {4}if: /m, `${name}: the ${job.id} job may run past a red gate`);
    }
  }
});

// Brad, 2026-12-05, of a second Release run for 0.8.9, started after the first
// had published it: "release is red", "seems like they need queue one after
// the other", and "let's take a fresh look". The second run passed the gate
// and built all three apps again before its last step found the version
// out. The question is asked first now, and runs take turns.
test('Release asks first whether the version is out, in a job that builds nothing and can only read, and runs take turns', () => {
  const text = workflow('release.yml');
  // One run at a time, and a second one waits: it is never cancelled.
  assert.match(withoutComments(text), /^concurrency:\n {2}group: release\n {2}cancel-in-progress: false\n/m);

  const jobs = jobsOf(text);
  const [first, gate] = jobs;
  assert.equal(first.id, BEFORE_THE_GATE, 'the first job of Release is not the check');
  assert.equal(gate.id, 'gate', 'the second job of Release is not the gate');
  assert.match(gate.body, new RegExp(`^ {4}needs: ${BEFORE_THE_GATE}$`, 'm'), 'the gate starts before the check is done');

  assert.match(first.body, /^ {4}if: github\.ref == 'refs\/heads\/main'$/m, 'the check runs on other branches');
  assert.doesNotMatch(first.body, /^ {4}needs:/m, 'the check waits for something, so it is not first');
  assert.match(first.body, /^ {4}runs-on: ubuntu-24\.04$/m);
  assert.equal(jobPermissions(first.body), null, 'the check sets permissions of its own');
  assert.doesNotMatch(first.body, /environment:|vars\.|MAC_|TAURI_/, 'the check is handed the release environment, the switch, or a signing secret');
  assert.deepEqual(
    [...first.body.matchAll(/^\s*(?:- )?uses:\s*(\S+)/gm)].map((match) => match[1].split('@')[0]),
    ['actions/checkout'],
    'the check uses anything but the checkout',
  );
  assert.doesNotMatch(first.body, /upload-artifact|download-artifact/, 'the check keeps or takes a file');
  assert.deepEqual(runsOf(first.body), ['scripts/release.sh check'], "the check runs anything but the release script's one question");
  assert.ok(first.body.includes(CHECK_STEP), 'the check step is not word for word');

  // The same question is asked again by the last job, before it makes the
  // release: the script's publish does it (release.test.mjs).
  const script = readFileSync(new URL('release.sh', import.meta.url), 'utf8');
  assert.match(script, /^check\(\) \{\n(?: {4}.*\n)*? {4}stop_if_out "\$\{tag\}"\n/m, 'release.sh check does not ask whether the tag is there');
  assert.match(script, /^publish\(\) \{\n(?:(?: {4}.*)?\n)*? {4}stop_if_out "\$\{tag\}"\n/m, 'release.sh publish no longer asks whether the tag is there');
});

// Brad, 2026-11-16: "I should be able to just pull the .dmg or .exe from
// read me and install and go, one click ready." Release puts the .dmg and the
// .exe where the README's links find them, after a green gate.
//
// The roadmap: "An `.exe`, linked from the README beside the Mac's `.dmg`:
// download, open, and go."
//
// Brad, 2026-11-17, to a request for Linux downloads (.deb, .rpm, and
// .tar.gz): "I got you in coming build". Release builds those three too.
test('Release builds the Mac app on a Mac, the Windows installer on Windows, and the Linux packages on Linux, each with the command a person runs, and only its last job publishes', () => {
  const text = workflow('release.yml');
  assert.match(withoutComments(text), /^concurrency:\n {2}group: release\n {2}cancel-in-progress: false\n/m);

  const jobs = jobsOf(text);
  assert.deepEqual(
    jobs.map((job) => job.id),
    [BEFORE_THE_GATE, 'gate', 'mac', 'sign', 'windows', 'linux', 'updater', 'publish'],
  );
  const [, , mac, , windows, linux, , publish] = jobs;
  assert.ok(DMG, 'scripts/mac-app.sh names no .dmg');
  assert.ok(APP_TGZ, 'scripts/mac-app.sh names no .app.tar.gz');
  assert.ok(EXE, 'scripts/windows-app.sh names no .exe');
  assert.ok(DEB && RPM && TGZ, 'scripts/linux-app.sh does not name its three downloads');

  /** The upload step's block, which must keep exactly these files and their checksums, and stop when any is missing. */
  const keeps = (name, folder, ...files) =>
    [
      '        with:',
      `          name: ${name}`,
      '          path: |',
      ...files.flatMap((file) => [`            ${folder}/${file}`, `            ${folder}/${file}.sha256`]),
      '          if-no-files-found: error',
    ].join('\n');

  // macos-15 is GitHub's Mac with Apple silicon, the only kind the Mac app is for.
  assert.match(mac.body, /^ {4}needs: gate$/m);
  assert.match(mac.body, /^ {4}runs-on: macos-15$/m);
  assert.deepEqual(runsOf(mac.body), ['make dmg'], 'the mac job runs anything but make dmg');
  assert.ok(
    mac.body.includes(keeps('mac-dmg-built', 'apps/desktop/src-tauri/target/mac', DMG, APP_TGZ)),
    'the mac job does not keep exactly the .dmg, the .app.tar.gz, and their checksums, or goes on without them',
  );

  // windows-2025 is a 64-bit Windows with Microsoft's C++ build tools, which
  // Rust needs there, and Strawberry Perl, which sets up the build of OpenSSL.
  // The script runs in Git Bash, as it does for a person.
  assert.match(windows.body, /^ {4}needs: gate$/m);
  assert.match(windows.body, /^ {4}runs-on: windows-2025$/m);
  assert.deepEqual(runsOf(windows.body), ['bash scripts/windows-app.sh'], 'the windows job runs anything but the build script');
  assert.match(windows.body, /^ {8}shell: bash\n {8}run: bash scripts\/windows-app\.sh$/m, 'the build script does not run in Git Bash');
  assert.ok(
    windows.body.includes(keeps('windows-exe', 'apps/desktop/src-tauri/target/windows', EXE)),
    'the windows job does not keep exactly the .exe and its checksum, or goes on without them',
  );

  // ubuntu-24.04 is a 64-bit Linux on an Intel or AMD processor, and the
  // packages are built on it in Ubuntu 22.04's image, pinned by digest: a
  // program built against a newer C library does not start on an older one,
  // so a build on 24.04 would not start on Ubuntu 22.04 or Debian 12.
  // WebKitGTK, OpenSSL, and a C compiler come from Ubuntu, as for a person,
  // and the script checks they are there.
  assert.match(linux.body, /^ {4}needs: gate$/m);
  assert.match(linux.body, /^ {4}runs-on: ubuntu-24\.04$/m);
  assert.match(linux.body, /^ {4}container: ubuntu:22\.04@sha256:[0-9a-f]{64}$/m, 'the Linux packages are not built in Ubuntu 22.04');
  // The README and the release notes name that Ubuntu as the oldest the
  // packages are for.
  const oldest = /^ {4}container: ubuntu:(\d+\.\d+)@/m.exec(linux.body)?.[1];
  for (const file of ['../README.md', 'release.sh']) {
    assert.ok(
      readFileSync(new URL(file, import.meta.url), 'utf8').includes(`Ubuntu ${oldest} or later`),
      `${file.replace('../', '')} does not say the Linux packages are for Ubuntu ${oldest} or later`,
    );
  }
  assert.deepEqual(
    runsOf(linux.body),
    [
      'apt-get update && apt-get install --yes --no-install-recommends ca-certificates build-essential curl pkg-config libwebkit2gtk-4.1-dev libssl-dev',
      'bash scripts/linux-app.sh',
    ],
    'the linux job runs anything but the packages it needs and the build script',
  );
  assert.ok(
    linux.body.includes(keeps('linux-packages', 'apps/desktop/src-tauri/target/linux', DEB, RPM, TGZ)),
    'the linux job does not keep exactly the three downloads and their checksums, or goes on without them',
  );

  assert.match(publish.body, /^ {4}needs: \[gate, mac, sign, windows, linux, updater\]$/m);
  assert.match(publish.body, /^ {4}runs-on: ubuntu-24\.04$/m);
  for (const name of ['mac-dmg', 'windows-exe', 'linux-packages', 'updater']) {
    assert.ok(
      publish.body.includes(['        with:', `          name: ${name}`, '          path: dist\n'].join('\n')),
      `the publish job does not take ${name} into dist`,
    );
  }
  assert.equal(
    (publish.body.match(/download-artifact@/g) ?? []).length,
    4,
    'the publish job takes in more than the three builds and latest.json',
  );
  // Every signature in latest.json is checked against the app's public key
  // before anything is released.
  assert.deepEqual(
    runsOf(publish.body),
    ['node scripts/updater.mjs check dist', 'scripts/release.sh publish dist'],
    'the publish job runs anything but the signature check, then the release script',
  );
});

// Brad, 2026-11-19: "when can we do an in app install rather than a new dmg
// download? is that after the signing? if we can do it now, then roll that
// next". Install and restart installs a file only when its signature matches
// the app's public key, so the release signs each file that installs, in a
// job of its own, with the Tauri key from the release environment.
test('Release signs the files Install and restart puts in place only in its updater job, with the Tauri key, and keeps only latest.json', () => {
  const text = workflow('release.yml');
  const updater = jobsOf(text).find((job) => job.id === 'updater');
  assert.ok(updater, 'release.yml has no updater job');

  assert.match(updater.body, /^ {4}needs: \[gate, sign, windows, linux\]$/m);
  assert.match(updater.body, /^ {4}runs-on: ubuntu-24\.04$/m);
  assert.match(updater.body, /^ {4}environment: release$/m, 'the updater job does not run in the release environment');
  assert.equal(jobPermissions(updater.body), null, 'the updater job sets permissions of its own');
  assert.ok(updater.body.includes(UPDATER_STEP), "the Tauri key goes anywhere but the updater step's own env");
  // Only the repository's own script runs, with the runner's Node: nothing
  // is installed or fetched while the key is there.
  assert.deepEqual(runsOf(updater.body), ['node scripts/updater.mjs sign dist'], 'the updater job runs anything but scripts/updater.mjs');
  assert.doesNotMatch(withoutComments(updater.body), /setup-node|\bnpm\b|\bnpx\b|cache:/, 'the updater job installs or fetches something');

  for (const name of ['mac-dmg', 'windows-exe', 'linux-packages']) {
    assert.ok(
      updater.body.includes(['        with:', `          name: ${name}`, '          path: dist\n'].join('\n')),
      `the updater job does not take ${name} into dist`,
    );
  }
  assert.equal((updater.body.match(/download-artifact@/g) ?? []).length, 3, 'the updater job takes in more than the three builds');
  assert.equal((updater.body.match(/upload-artifact@/g) ?? []).length, 1);
  assert.ok(
    updater.body.includes(
      ['        with:', '          name: updater', '          path: dist/latest.json', '          if-no-files-found: error'].join('\n'),
    ),
    'the updater job keeps anything but latest.json, or goes on without it',
  );
  assert.ok(updater.body.indexOf(UPDATER_STEP) < updater.body.indexOf('upload-artifact@'), 'the updater job keeps latest.json before it is made');
});

// Brad, 2026-11-19: "keep shipping self-signed as an option until all the
// peices are ready, when ready we can light it up". Then: "self signed for
// now". The sign job is a switch, the release environment's MAC_SIGNING,
// and while it is off the .dmg goes on as the mac job built it.
test('Release signs the Mac app only in its sign job, on a Mac of its own, behind a switch in the release environment', () => {
  const text = workflow('release.yml');
  const plain = withoutComments(text);
  const jobs = jobsOf(text);
  const mac = jobs.find((job) => job.id === 'mac');
  const sign = jobs.find((job) => job.id === 'sign');
  const folder = 'apps/desktop/src-tauri/target/mac';

  // The job that builds, and runs what it fetches, is handed nothing.
  assert.doesNotMatch(mac.body, /secrets\.|vars\.|environment:/, 'the mac job is handed a secret, the switch, or the environment');

  assert.match(sign.body, /^ {4}needs: \[gate, mac\]$/m);
  assert.match(sign.body, /^ {4}runs-on: macos-15$/m);
  assert.match(sign.body, /^ {4}environment: release$/m, 'the sign job does not run in the release environment');
  assert.match(sign.body, /^ {4}outputs:\n {6}signed: \$\{\{ steps\.sign\.outputs\.signed \}\}\n/m);
  assert.equal(
    (plain.match(/environment:/g) ?? []).length,
    2,
    'release.yml: an environment anywhere but the sign job and the updater job',
  );
  assert.equal((plain.match(/vars\./g) ?? []).length, 1, 'release.yml: a variable read anywhere but the switch');
  assert.deepEqual(runsOf(sign.body), ['scripts/mac-sign.sh'], 'the sign job runs anything but scripts/mac-sign.sh');

  // In order: the built .dmg in, signed, and kept for the publish job.
  const takes = ['        with:', '          name: mac-dmg-built', `          path: ${folder}\n`].join('\n');
  const keeps = [
    '        with:',
    '          name: mac-dmg',
    '          path: |',
    `            ${folder}/${DMG}`,
    `            ${folder}/${DMG}.sha256`,
    `            ${folder}/${APP_TGZ}`,
    `            ${folder}/${APP_TGZ}.sha256`,
    '          if-no-files-found: error',
  ].join('\n');
  assert.equal((sign.body.match(/download-artifact@/g) ?? []).length, 1, 'the sign job takes in more than the built .dmg');
  assert.ok(sign.body.indexOf(takes) > 0, 'the sign job does not take the built .dmg into its folder');
  assert.ok(sign.body.indexOf(takes) < sign.body.indexOf(SIGN_STEP), 'the sign job signs before the .dmg is in');
  assert.ok(sign.body.indexOf(SIGN_STEP) < sign.body.indexOf(keeps), 'the sign job keeps the .dmg before it is signed');
});

test('jobs and triggers are read from the text, and comments are ignored', () => {
  const text = [
    'on:',
    '  push: # pull_request:',
    '    branches: [main]',
    '  workflow_dispatch:',
    'jobs:',
    '  one:',
    '    runs-on: x',
    '  # two:',
    '  three:',
    '    needs: one',
    '',
  ].join('\n');
  assert.deepEqual(triggersOf(text), ['push', 'workflow_dispatch']);
  assert.deepEqual(
    jobsOf(text).map((job) => job.id),
    ['one', 'three'],
  );
  assert.match(jobsOf(text)[1].body, /needs: one/);
});

test('permissions and run lines are read from the text', () => {
  assert.equal(jobPermissions('    runs-on: x\n'), null);
  assert.deepEqual(jobPermissions('    permissions: write-all\n'), ['write-all']);
  assert.deepEqual(jobPermissions('    permissions:\n      contents: read\n      packages: write\n    steps:\n'), [
    'contents: read',
    'packages: write',
  ]);

  const text = [
    '      - run: echo one',
    '      - name: two',
    '        run: |',
    '          echo two',
    '          # ${{ hidden }}',
    '        env:',
    '  # run: not a step',
    '',
  ].join('\n');
  assert.deepEqual(runsOf(text), ['echo one', '          echo two\n          # ${{ hidden }}\n']);
});

const REPO = fileURLToPath(new URL('..', import.meta.url));

/** Every file git tracks or would track. */
function projectFiles() {
  return execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard', '-z'], {
    cwd: REPO,
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
  })
    .split('\0')
    .filter(Boolean);
}

/** One Makefile target: what it runs first, and its own commands, each without its tab. */
export function target(makefile, name) {
  const lines = makefile.split('\n');
  const start = lines.findIndex((line) => line.startsWith(`${name}:`));
  if (start === -1) return null;
  const before = lines[start].slice(name.length + 1).split('##')[0].trim();
  const commands = [];
  for (const line of lines.slice(start + 1)) {
    if (!line.startsWith('\t')) break;
    commands.push(line.slice(1));
  }
  return { before: before ? before.split(/\s+/) : [], commands };
}

// Brad, 2026-11-19: "I want to ensure all the tests run before the build goes
// out at the start of the "release" workflow.  Manual trigger is perfect, and
// doesn't go out until green, this is backend + e2e + anything else."
//
// Release starts only on request, and the gate comes ahead of every job that
// builds or publishes (the tests above). These fail when the gate stops
// running any test there is: a test
// file nothing runs, a crate nothing formats, lints, or tests, or a part of
// the stack nothing checks end to end. The desktop app's tests marked
// `#[ignore]` need a model engine on this computer or the internet, and are
// run by hand, as its README says.
test('the gate runs every test there is, so a release waits on all of them', () => {
  const makefile = readFileSync(path.join(REPO, 'Makefile'), 'utf8');
  const files = projectFiles();

  assert.deepEqual(target(makefile, 'test').before, ['test-services', 'test-repo', 'test-desktop']);

  // Every crate is formatted, linted, and tested: the workspace's, and the
  // desktop app's, which the workspace leaves out.
  const crates = files.filter((file) => path.posix.basename(file) === 'Cargo.toml').map(path.posix.dirname);
  const members = JSON.parse(/^members = (\[.*\])$/m.exec(readFileSync(path.join(REPO, 'Cargo.toml'), 'utf8'))[1]);
  assert.deepEqual(crates.sort(), ['.', 'apps/desktop/src-tauri', ...members].sort(), 'a crate is in neither the workspace nor the desktop app');
  assert.deepEqual(target(makefile, 'test-services').commands, [
    'cargo fmt --all --check',
    'cargo clippy --workspace --all-targets --locked -- -D warnings',
    'cargo test --workspace --locked',
  ]);
  assert.deepEqual(target(makefile, 'test-desktop').commands, [
    'cd apps/desktop && { [ -d node_modules ] || npm ci; } && npm test && npm run build',
    'cd apps/desktop/src-tauri && cargo fmt --check',
    'cd apps/desktop/src-tauri && cargo clippy --all-targets --locked -- -D warnings',
    'cd apps/desktop/src-tauri && cargo test --locked',
  ]);
  assert.deepEqual(target(makefile, 'test-live').commands, ['scripts/stack-env.sh cargo test --package rusty-api --locked -- --ignored']);

  // Every test file is one that a command runs.
  assert.deepEqual(target(makefile, 'test-repo').commands, ['node --test scripts/*.test.mjs']);
  assert.deepEqual(target(makefile, 'e2e').commands, ['scripts/stack-env.sh node --test e2e/*.test.mjs']);
  const page = JSON.parse(readFileSync(path.join(REPO, 'apps/desktop/package.json'), 'utf8')).scripts.test;
  assert.equal(page, 'node --test "src/*.test.js"', 'npm test does not run every page test');
  const reached = [/^scripts\/[^/]+\.test\.mjs$/, /^e2e\/[^/]+\.test\.mjs$/, /^apps\/desktop\/src\/[^/]+\.test\.js$/];
  const tests = files.filter((file) => /\.(test|spec)\.[cm]?[jt]sx?$/.test(path.posix.basename(file)));
  assert.ok(tests.includes('apps/desktop/src/markdown.test.js'), 'the check no longer sees the page tests');
  for (const file of tests) {
    assert.ok(reached.some((rule) => rule.test(file)), `nothing runs ${file}`);
  }

  // The gate's jobs run those commands, with the tools each one needs.
  const runs = Object.fromEntries(jobsOf(workflow('gate.yml')).map((job) => [job.id, runsOf(withoutComments(job.body))]));
  const tools = 'rustup toolchain install stable --profile minimal --component rustfmt --component clippy && rustup default stable';
  assert.deepEqual(runs.services, [tools, 'make test-services', 'make test-repo']);
  assert.deepEqual(runs.desktop, [tools, 'make test-desktop']);
  for (const command of ['scripts/bootstrap.sh', 'make test-live', 'make e2e']) {
    assert.ok(runs.e2e.includes(command), `the end-to-end job does not run ${command}`);
  }
});

// The desktop job runs on a Mac, so it never compiles the app's code marked
// for Windows alone (`#[cfg(windows)]`). Release builds the Windows installer
// from main, and a mistake in that code would show only then. So the gate
// checks the app's Rust on Windows too, with the commands of make
// test-desktop. It leaves out the page tests, which are the same on every
// system.
test("the gate checks the desktop app's Rust on Windows too, with the commands make test-desktop runs", () => {
  const gate = jobsOf(workflow('gate.yml'));
  const job = gate.find((each) => each.id === 'desktop-windows');
  assert.ok(job, 'the gate has no desktop-windows job');

  // The same Windows that Release builds the installer on.
  const machine = (body) => /^ {4}runs-on: (\S+)$/m.exec(body)?.[1];
  assert.equal(machine(job.body), 'windows-2025');
  assert.equal(
    machine(job.body),
    machine(jobsOf(workflow('release.yml')).find((each) => each.id === 'windows').body),
    'the gate checks on another Windows than Release builds on',
  );

  // What make test-desktop runs: the page's part first, then each Rust
  // command, in the folder make moves to.
  const makefile = readFileSync(path.join(REPO, 'Makefile'), 'utf8');
  const [page, ...rust] = target(makefile, 'test-desktop').commands.map((command) => /^cd (\S+) && (.+)$/.exec(command));
  assert.ok(page && rust.length === 3 && rust.every(Boolean), 'make test-desktop no longer moves to a folder for each command');
  const steps = [
    { folder: page[1], command: 'npm ci && npm run build' },
    ...rust.map(([, folder, command]) => ({ folder, command })),
  ];

  // The same Rust tools as the Mac's job, then those commands and nothing else.
  const tools = runsOf(withoutComments(gate.find((each) => each.id === 'desktop').body))[0];
  assert.deepEqual(
    runsOf(withoutComments(job.body)),
    [tools, ...steps.map((step) => step.command)],
    'the Windows job runs anything but the page build and the Rust checks of make test-desktop',
  );
  // Each in Git Bash, the shell Release runs its script in and a person
  // builds in, and each in a step of its own: make is not a given on Windows.
  assert.ok(job.body.includes(`        shell: bash\n        run: ${tools}\n`), 'the Rust tools are not installed in Git Bash');
  for (const { folder, command } of steps) {
    assert.ok(
      job.body.includes(`        shell: bash\n        working-directory: ${folder}\n        run: ${command}\n`),
      `"${command}" does not run in Git Bash, in ${folder}`,
    );
  }

  // Windows builds its own OpenSSL, for the boards' database, and its setup
  // needs Strawberry Perl: Git Bash's Perl lacks Locale::Maketext::Simple.
  // The job hands every step the same Perl scripts/windows-app.sh uses.
  assert.match(
    readFileSync(path.join(REPO, 'apps/desktop/src-tauri/Cargo.toml'), 'utf8'),
    /^\[target\.'cfg\(windows\)'\.dependencies\]\nrusqlite = \{[^}\n]*"bundled-sqlcipher-vendored-openssl"/m,
    'Windows no longer builds its own OpenSSL, so the job needs no Perl',
  );
  const script = readFileSync(path.join(REPO, 'scripts/windows-app.sh'), 'utf8');
  const perl = /^perl_exe=\/c\/(\S+)$/m.exec(script)?.[1];
  assert.ok(perl, 'scripts/windows-app.sh no longer names its Perl');
  assert.ok(
    job.body.includes(`    env:\n      OPENSSL_SRC_PERL: C:\\${perl.replaceAll('/', '\\')}\n    steps:\n`),
    'the Windows job does not give OpenSSL Strawberry Perl, the one scripts/windows-app.sh uses',
  );
});

// Git on Windows changes a text file's line endings on checkout, unless
// .gitattributes says otherwise. The app's Rust tests read its sources as
// text and look for "\n", and Release builds the Windows installer from the
// same files, so every checkout holds the bytes the repository does.
test('every text file checks out with plain line endings, on Windows too', () => {
  const rules = readFileSync(path.join(REPO, '.gitattributes'), 'utf8')
    .split('\n')
    .filter((line) => line.trim() && !line.startsWith('#'));
  assert.equal(rules[0], '* text=auto eol=lf', '.gitattributes does not start by keeping every text file at LF');
  for (const rule of rules) {
    assert.doesNotMatch(rule, /crlf/i, `.gitattributes: "${rule}" checks a file out with Windows line endings`);
  }

  // Git's own word on each file: what it holds in the repository, and the
  // rule it checks the file out by.
  const kept = execFileSync('git', ['ls-files', '--eol'], { cwd: REPO, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 })
    .split('\n')
    .filter(Boolean)
    .map((line) => /^i\/(\S*)\s+w\/\S*\s+attr\/(.*?)\s*\t(.*)$/.exec(line));
  assert.ok(kept.length > 0 && kept.every(Boolean), 'git no longer says how each file is kept');
  for (const [, inRepository, rule, file] of kept) {
    assert.ok(
      ['lf', 'none', '-text'].includes(inRepository),
      `${file} is in the repository with Windows line endings`,
    );
    if (inRepository !== '-text') {
      assert.match(rule, /^text(=auto)? eol=lf$/, `${file} could check out with Windows line endings`);
    }
  }
});

test('a Makefile target is read with what it runs first and its own commands', () => {
  const makefile = ['all: one two ## Both', '\techo all', '', 'one: ## One', '\techo one', '\techo again', 'two:', ''].join('\n');
  assert.deepEqual(target(makefile, 'all'), { before: ['one', 'two'], commands: ['echo all'] });
  assert.deepEqual(target(makefile, 'one'), { before: [], commands: ['echo one', 'echo again'] });
  assert.deepEqual(target(makefile, 'two'), { before: [], commands: [] });
  assert.equal(target(makefile, 'three'), null);
});
