// The rig helper, run for real on this computer with Docker swapped out.
//
// Brad, 2026-11-25: "I can assign a model to a worker node, or logically
// split it's resource parts. this requires containerization, and heavy
// orchistration". His answers, 2026-11-28: "Own helper + Compose", "Both",
// "You pick the cards", and "Split yes, models if set".
//
// These start the helper on 127.0.0.1, sign each split the way rig.rs does,
// and read the compose file it writes. They fail when a split goes through
// unsigned, signed with another key, sent a second time, or too late; when an
// answer comes without its proof; when a card in slices does not give each
// model a MIG slice of its own, or a card in shares does not cap each model's
// compute and memory; when a key could ride in the split or a gated model
// starts with no key on the rig; when the helper runs a program through a
// shell; or when the signing differs from rig.rs's by a byte.

import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { copyFileSync, mkdtempSync, readFileSync, statSync, writeFileSync, mkdirSync } from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

import {
  PROOF,
  SIGNED,
  checkedSplit,
  composeOf,
  helperOf,
  isPrivate,
  keyIn,
  migSlices,
  optionsOf,
  proof,
  readSigned,
  secretOf,
  sign,
} from './rig-helper.mjs';

const REPO = fileURLToPath(new URL('..', import.meta.url));
const HELPER = 'scripts/rig-helper.mjs';
const RIG = 'apps/desktop/src-tauri/src/rig.rs';

const SECRET = secretOf('the rig helper key, for a test only');
const NOW = 1_000_000;

const LISTED = [
  'GPU 0: Example Card (UUID: GPU-11111111-1111-1111-1111-111111111111)',
  '  MIG 3g.48gb     Device  0: (UUID: MIG-aaaaaaaa-0000-0000-0000-000000000000)',
  '  MIG 3g.48gb     Device  1: (UUID: MIG-aaaaaaaa-0000-0000-0000-000000000001)',
  'GPU 1: Example Card (UUID: GPU-22222222-2222-2222-2222-222222222222)',
  '',
].join('\n');

function read(file) {
  return readFileSync(path.join(REPO, file), 'utf8');
}

function nonce(n) {
  return n.toString(16).padStart(64, '0');
}

/** A helper on 127.0.0.1 with Docker swapped out, and what it was asked to run. */
async function started({ now = () => NOW, fail = false } = {}) {
  const place = mkdtempSync(path.join(os.tmpdir(), 'rig-helper-'));
  const keys = path.join(place, 'keys');
  mkdirSync(keys);
  const ran = [];
  const handler = helperOf({
    secret: SECRET,
    host: '192.168.1.20',
    folder: place,
    models: path.join(place, 'models'),
    keys,
    run: async (command, args) => {
      ran.push([command, ...args]);
      if (fail) throw Object.assign(new Error('failed'), { stderr: 'no such image\n' });
      return '';
    },
    list: async () => LISTED,
    now,
  });
  const server = http.createServer((request, response) => {
    handler(request, response).catch((error) => {
      response.writeHead(500);
      response.end(String(error));
    });
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const { port } = server.address();
  return { place, keys, ran, port, close: () => new Promise((resolve) => server.close(resolve)) };
}

async function send(port, split, { secret = SECRET, n = 1, time = NOW, header, path: where = '/v1/split', method = 'POST' } = {}) {
  const body = Buffer.from(typeof split === 'string' ? split : JSON.stringify(split));
  const headers = { 'Content-Type': 'application/json' };
  const signed = header !== undefined ? header : sign(secret, 'rusty-business', nonce(n), time, body);
  if (signed !== null) headers[SIGNED] = signed;
  const answer = await fetch(`http://127.0.0.1:${port}${where}`, { method, headers, body: method === 'POST' ? body : undefined });
  return { status: answer.status, proof: answer.headers.get(PROOF), body: await answer.json(), n };
}

const SHARES = {
  cards: [
    { mode: 'shares', memoryGb: 48 },
    { mode: 'shares', memoryGb: 24 },
  ],
  models: [
    { id: 'm1', file: 'one.gguf', port: 8091, alias: 'phi-4-q4', gated: false, shares: [{ card: 0, percent: 50 }, { card: 1, percent: 25 }] },
    { id: 'm2', file: 'two.gguf', port: 8092, alias: 'phi-4-q4', gated: true, shares: [{ card: 0, percent: 50 }] },
  ],
};

const SLICES = {
  cards: [
    { mode: 'slices', slices: 2, memoryGb: 96 },
    { mode: 'shares', memoryGb: 24 },
  ],
  models: [
    { id: 'm1', file: 'one.gguf', port: 8091, alias: 'phi-4-q4', gated: false, shares: [{ card: 0, percent: 50, slice: 1 }] },
    { id: 'm2', file: 'two.gguf', port: 8092, alias: 'phi-4-q4', gated: false, shares: [{ card: 0, percent: 50, slice: 0 }] },
    { id: 'm3', file: 'three.gguf', port: 8093, alias: 'phi-4-q4', gated: false, shares: [{ card: 1, percent: 100 }] },
  ],
};

test("the helper keeps Brad's words, uses only what Node has, and never runs a shell", () => {
  const helper = read(HELPER);
  assert.ok(helper.includes('"I can assign a model to a worker node, or logically'), `${HELPER} no longer quotes the ask`);
  assert.ok(helper.includes('"Own helper + Compose"'), `${HELPER} no longer quotes Brad's answer`);
  for (const [, from] of helper.matchAll(/^import .* from '([^']+)';$/gm)) {
    assert.match(from, /^node:/, `${HELPER} imports ${from}, which Node does not have`);
  }
  assert.doesNotMatch(helper, /\b(?:exec|spawn)(?:Sync)?\(|shell:\s*true/, `${HELPER} runs a program some way that could go through a shell`);
  assert.equal((helper.match(/execFile\(/g) ?? []).length, 1, `${HELPER} runs a program outside runProgram`);
});

test("the helper's signing is the app's to the byte", () => {
  // The same numbers rig.rs pins in a_split_is_signed_the_way_the_helper_checks_it.
  assert.equal(SECRET, '9cda24a66b939c427b299416bd907aa1350fc566377a5ffaf2e3d91b1fbfe060');
  const header = sign(SECRET, 'rusty-business', 'a'.repeat(64), 1000, Buffer.from('{"cards":[],"models":[]}'));
  assert.equal(header, `id=rusty-business, nonce=${'a'.repeat(64)}, time=1000, mac=addd8ad300f590e64b0973319494b0596ec36f0c242e6f19ee0247a4f6d25ddf`);
  assert.equal(proof(SECRET, 'a'.repeat(64)), '7223fa231c8be34226287a0ddb8cf1b3fd6f6c82813da78bf32a710d144d8b5f');
  const rig = read(RIG);
  for (const pinned of ['9cda24a66b939c427b299416bd907aa1350fc566377a5ffaf2e3d91b1fbfe060', 'addd8ad300f590e64b0973319494b0596ec36f0c242e6f19ee0247a4f6d25ddf', '7223fa231c8be34226287a0ddb8cf1b3fd6f6c82813da78bf32a710d144d8b5f']) {
    assert.ok(rig.includes(pinned), `${RIG} no longer pins ${pinned}, so the two sides can drift apart`);
  }
  assert.ok(rig.includes('const SPLIT_ID: &str = "rusty-business";'), `${RIG} no longer signs as rusty-business, the id these numbers are pinned to`);
  assert.ok(readSigned(header));
  for (const bad of [header.replace('id=', 'who='), `${header}, more=1`, header.replace('time=1000', 'time=soon')]) assert.equal(readSigned(bad), null);
});

test('a split unsigned, signed with another key, sent again, or late is turned away with no proof', async () => {
  const helper = await started();
  try {
    for (const asked of [
      { header: null },
      { header: 'id=x, nonce=1, time=1, mac=2' },
      { secret: secretOf('another key for a test only') },
      { time: NOW - 121 },
      { time: NOW + 121 },
    ]) {
      const answer = await send(helper.port, SHARES, { n: 9, ...asked });
      assert.equal(answer.status, 401, JSON.stringify(asked));
      assert.equal(answer.proof, null, 'a refused split carries a proof');
    }
    assert.equal(helper.ran.length, 0, 'a refused split ran something');
    // A body changed after it was signed.
    const body = JSON.stringify({ cards: [], models: [] });
    const header = sign(SECRET, 'rusty-business', nonce(7), NOW, Buffer.from(body));
    assert.equal((await send(helper.port, SHARES, { header })).status, 401);
    // Sent once, then again.
    const first = await send(helper.port, { cards: [], models: [] }, { n: 3 });
    assert.equal(first.status, 200);
    assert.equal(first.proof, proof(SECRET, nonce(3)), "the helper's answer does not prove itself");
    assert.equal((await send(helper.port, { cards: [], models: [] }, { n: 3 })).status, 401, 'a split copied off the network was taken again');
    // Within the two minutes either way, it holds.
    assert.equal((await send(helper.port, { cards: [], models: [] }, { n: 4, time: NOW - 120 })).status, 200);
    // Anything but a split, from the private network.
    assert.equal((await send(helper.port, SHARES, { n: 5, path: '/v1/other' })).status, 404);
  } finally {
    await helper.close();
  }
});

test('a card in shares caps each model, and a model across cards is split by its shares', async () => {
  const helper = await started();
  try {
    writeFileSync(path.join(helper.keys, 'm2.key'), 'a model key, for a test only\n');
    const answer = await send(helper.port, SHARES);
    assert.equal(answer.status, 200, JSON.stringify(answer.body));
    assert.deepEqual(answer.body, { started: ['m1', 'm2'] });
    const file = path.join(helper.place, 'compose.yaml');
    assert.equal(statSync(file).mode & 0o777, 0o600, 'the compose file can be read by other accounts');
    assert.deepEqual(helper.ran, [['docker', 'compose', '-p', 'rusty-rig', '-f', file, 'up', '-d', '--remove-orphans']]);
    const compose = JSON.parse(readFileSync(file, 'utf8'));
    const one = compose.services.m1;
    assert.deepEqual(one.ports, ['192.168.1.20:8091:8080'], 'a model server listens past the rig\'s own address');
    assert.deepEqual(one.deploy.resources.reservations.devices, [{ driver: 'nvidia', device_ids: ['0', '1'], capabilities: ['gpu'] }]);
    assert.deepEqual(one.command.slice(one.command.indexOf('--tensor-split'), one.command.indexOf('--tensor-split') + 2), ['--tensor-split', '2,1']);
    assert.equal(one.environment.CUDA_MPS_ACTIVE_THREAD_PERCENTAGE, '50');
    assert.equal(one.environment.CUDA_MPS_PINNED_DEVICE_MEM_LIMIT, '0=24576M,1=6144M');
    assert.equal(one.ipc, 'host');
    assert.ok(!one.command.includes('--api-key-file'), 'a model with no key is started with one');
    const two = compose.services.m2;
    assert.ok(!two.command.includes('--tensor-split'));
    assert.deepEqual(two.command.slice(-2), ['--api-key-file', '/keys/m2.key']);
    assert.ok(two.volumes.includes(`${path.join(helper.keys, 'm2.key')}:/keys/m2.key:ro`));
    assert.ok(two.volumes.every((volume) => volume.endsWith(':ro') || volume === '/tmp/nvidia-mps:/tmp/nvidia-mps'), 'a model server can write to the models or the keys');
    assert.doesNotMatch(readFileSync(file, 'utf8'), /a model key, for a test only/, 'a key is written into the compose file');
  } finally {
    await helper.close();
  }
});

test('a card in slices gives each model a MIG slice of its own', async () => {
  const helper = await started();
  try {
    const answer = await send(helper.port, SLICES);
    assert.equal(answer.status, 200, JSON.stringify(answer.body));
    const compose = JSON.parse(readFileSync(path.join(helper.place, 'compose.yaml'), 'utf8'));
    assert.deepEqual(compose.services.m1.deploy.resources.reservations.devices[0].device_ids, ['MIG-aaaaaaaa-0000-0000-0000-000000000001']);
    assert.deepEqual(compose.services.m2.deploy.resources.reservations.devices[0].device_ids, ['MIG-aaaaaaaa-0000-0000-0000-000000000000']);
    assert.equal(compose.services.m1.environment, undefined, 'a model in a slice is also shared through MPS');
    assert.deepEqual(compose.services.m3.deploy.resources.reservations.devices[0].device_ids, ['1']);
    // A card cut into more slices than the rig has made.
    const more = structuredClone(SLICES);
    more.cards[0].slices = 3;
    more.models[0].shares[0] = { card: 0, percent: 33, slice: 2 };
    more.models[1].shares[0] = { card: 0, percent: 33, slice: 0 };
    const short = await send(helper.port, more, { n: 2 });
    assert.equal(short.status, 400);
    assert.match(short.body.error, /Card 1 has no slice 3\. Cut the card into its slices first\./);
    assert.ok(short.proof, 'a refusal after the handshake carries no proof');
  } finally {
    await helper.close();
  }
});

test('a split never holds a key, and a model that asks for one needs it on the rig', async () => {
  const helper = await started();
  try {
    const keyed = structuredClone(SHARES);
    keyed.models[1].key = 'a model key, for a test only';
    const answer = await send(helper.port, keyed);
    assert.equal(answer.status, 400);
    assert.match(answer.body.error, /Model 2 has "key", which a split never holds\./);
    const missing = await send(helper.port, SHARES, { n: 2 });
    assert.equal(missing.status, 400);
    assert.match(missing.body.error, /m2's server asks for a key, and the rig has no m2\.key in its keys folder\./);
    assert.equal(helper.ran.length, 0);
  } finally {
    await helper.close();
  }
});

test('a split with no models stops every one, and what Docker says comes back short', async () => {
  const helper = await started();
  try {
    assert.equal((await send(helper.port, { cards: [], models: [] })).status, 200);
    assert.deepEqual(helper.ran[0].slice(-2), ['down', '--remove-orphans']);
  } finally {
    await helper.close();
  }
  const failing = await started({ fail: true });
  try {
    const answer = await send(failing.port, { cards: [{ mode: 'shares', memoryGb: 24 }], models: [SHARES.models[0]].map((m) => ({ ...m, shares: [{ card: 0, percent: 50 }] })) });
    assert.equal(answer.status, 500);
    assert.equal(answer.body.error, 'Docker Compose did not start the split: no such image');
  } finally {
    await failing.close();
  }
});

test('a split is checked to its last field', () => {
  assert.deepEqual(checkedSplit(SHARES).models[0].shares, SHARES.models[0].shares);
  const bad = (change) => {
    const split = structuredClone(SHARES);
    change(split);
    return () => checkedSplit(split);
  };
  for (const [change, words] of [
    [(s) => { s.extra = 1; }, /never holds/],
    [(s) => { s.models[0].file = '../one.gguf'; }, /plain \.gguf file name/],
    [(s) => { s.models[0].file = 'one.bin'; }, /plain \.gguf file name/],
    [(s) => { s.models[0].port = 80; }, /port/],
    [(s) => { s.models[1].port = 8091; }, /port/],
    [(s) => { s.models[0].id = 'x1'; }, /id/],
    [(s) => { s.models[0].alias = '-rm'; }, /model id/],
    [(s) => { s.models[0].alias = 'a b'; }, /model id/],
    [(s) => { s.models[1].shares[0].percent = 60; }, /past 100 percent/],
    [(s) => { s.models[0].shares[1].card = 2; }, /not on the split/],
    [(s) => { s.models[0].shares.push({ card: 0, percent: 1 }); }, /two shares of one card|past 100/],
    [(s) => { s.cards[0].mode = 'halves'; }, /shares or in slices/],
    [(s) => { s.cards[0].slices = 2; }, /no slices/],
    [(s) => { s.cards[0] = { mode: 'slices', slices: 5, memoryGb: 48 }; }, /2, 3, 4, 7 slices/],
  ]) {
    assert.throws(bad(change), words);
  }
  const sliced = (change) => {
    const split = structuredClone(SLICES);
    change(split);
    return () => checkedSplit(split);
  };
  assert.throws(sliced((s) => { s.models[1].shares[0].slice = 1; }), /not a free one/);
  assert.throws(sliced((s) => { s.models[0].shares[0].percent = 40; }), /is one slice/);
  assert.throws(sliced((s) => { s.models[0].shares.push({ card: 1, percent: 0 + 1 }); }), /no share of another card/);
  assert.throws(sliced((s) => { s.models[2].shares[0].slice = 0; }), /no slice of it/);
});

test('the helper listens only on a private address, and reads a key the way the app does', () => {
  for (const address of ['127.0.0.1', '10.1.2.3', '172.16.0.1', '172.31.255.255', '192.168.1.20', '::1', '::ffff:192.168.1.5']) assert.ok(isPrivate(address), address);
  for (const address of ['0.0.0.0', '8.8.8.8', '172.32.0.1', '192.169.0.1', '', undefined, '::', 'fe80::1']) assert.ok(!isPrivate(address), String(address));
  const options = optionsOf(['--listen', '192.168.1.20:8090', '--key', '/r/k', '--models', '/r/m', '--keys', '/r/keys']);
  assert.equal(options.host, '192.168.1.20');
  assert.equal(options.port, 8090);
  for (const listen of ['0.0.0.0:8090', '8.8.8.8:8090', '192.168.1.20', '192.168.1.20:80']) {
    assert.throws(() => optionsOf(['--listen', listen, '--key', '/r/k', '--models', '/r/m', '--keys', '/r/keys']), /private address/);
  }
  assert.throws(() => optionsOf(['--listen', '192.168.1.20:8090', '--models', '/r/m', '--keys', '/r/keys']), /--key/);
  assert.equal(keyIn('  the rig helper key, for a test only\n'.replace(/ /g, '-')), '--the-rig-helper-key,-for-a-test-only');
  for (const bad of ['short', 'has a space in the middle of it all', 'x'.repeat(257)]) assert.throws(() => keyIn(bad), /just a key/);
});

test('MIG slices are read from nvidia-smi, card by card', () => {
  assert.deepEqual(migSlices(LISTED), [
    ['MIG-aaaaaaaa-0000-0000-0000-000000000000', 'MIG-aaaaaaaa-0000-0000-0000-000000000001'],
    [],
  ]);
  assert.throws(() => composeOf(checkedSplit(SLICES), { host: '192.168.1.20', models: '/m', keys: '/k', migs: [] }), /has no slice/);
});

test('the helper starts from a folder with a space and a "#" in its path', async () => {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'rig helper #'));
  const copy = path.join(folder, 'rig-helper.mjs');
  copyFileSync(fileURLToPath(new URL('rig-helper.mjs', import.meta.url)), copy);
  // With no flags, a helper that starts says what it needs and leaves with 1.
  // One that never starts says nothing and leaves with 0.
  const left = await new Promise((resolve) => {
    execFile(process.execPath, [copy], { timeout: 10_000 }, (error, stdout, stderr) => resolve({ code: error?.code ?? 0, stderr }));
  });
  assert.equal(left.code, 1);
  assert.match(left.stderr, /^Give --listen as the rig's own private address/);
});
