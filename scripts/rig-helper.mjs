// The rig helper: the small server on the rig that takes the split the app
// hands it and starts one model server per model, with Docker Compose.
//
// Brad, 2026-11-25: "I can assign a model to a worker node, or logically
// split it's resource parts. this requires containerization, and heavy
// orchistration". Then, 2026-11-28, his answers: what takes the split is
// "Own helper + Compose", each card is split "Both" ways, in hardware slices
// or in shares, "You pick the cards" for each model, and "Split yes, models
// if set": the split always needs the helper's key, and a model needs a key
// only where its server asks for one.
//
//   node scripts/rig-helper.mjs --listen 192.168.1.20:8090 --key ~/rig/helper.key \
//     --models ~/rig/models --keys ~/rig/keys
//
// It uses only what Node itself has, so nothing is installed for it. It
// listens on one private address, and takes only a request from this
// computer or the private network, signed with the helper's key the way one
// install signs a request to another: a signature that does not hold, a time
// more than two minutes off, or a number seen before is turned away, and each
// answer carries its proof. The split names cards, shares, model files, and
// ports, never a key: a model whose server asks for one reads it from the
// keys folder here, so it never crosses the network.
//
// Each model gets a service in compose.yaml, written in the helper's folder
// readable by this account alone, and `docker compose up` starts them all
// and stops any no longer on the split. A split with no models stops every
// one. With --dry-run it prints the file and runs nothing.

import { execFile } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

/** The header a signed request carries, and the one an answer proves itself with. */
export const SIGNED = 'Rusty-Business-Install';
export const PROOF = 'Rusty-Business-Proof';
/** How far apart the two clocks may be, in seconds, as handshake.rs keeps it. */
export const CLOCK_SLACK = 120;
const ASK_LABEL = 'rusty-business ask v1';
const ANSWER_LABEL = 'rusty-business answer v1';

/** The Compose project every model server runs under. */
export const PROJECT = 'rusty-rig';
/** The image each model server runs: llama.cpp's server, built for CUDA. */
export const IMAGE = 'ghcr.io/ggml-org/llama.cpp:server-cuda';
/** The most cards and models a split holds, as rig.rs keeps them. */
export const CARDS_MOST = 4;
export const MODELS_MOST = 16;
/** How many even hardware slices a card may be cut into. */
export const SLICE_COUNTS = [2, 3, 4, 7];
/** The biggest split the helper reads. */
const BODY_MOST = 64 * 1024;
/** The folder each model server's own MPS control pipe is shared through. */
const MPS_PIPE = '/tmp/nvidia-mps';

// ---------------------------------------------------------------------------
// The handshake, as handshake.rs writes it
// ---------------------------------------------------------------------------

/** The secret both sides hold: the SHA-256 of the key, as lowercase hex. */
export function secretOf(key) {
  return crypto.createHash('sha256').update(key, 'utf8').digest('hex');
}

function mac(secret, message) {
  return crypto.createHmac('sha256', Buffer.from(secret, 'utf8')).update(message, 'utf8').digest('hex');
}

function askMac(secret, id, nonce, time, body) {
  const hash = crypto.createHash('sha256').update(body).digest('hex');
  return mac(secret, `${ASK_LABEL}\n${id}\n${nonce}\n${time}\n${hash}`);
}

/** The signed header's value for one request, as the app sends it. */
export function sign(secret, id, nonce, time, body) {
  return `id=${id}, nonce=${nonce}, time=${time}, mac=${askMac(secret, id, nonce, time, body)}`;
}

const HEX64 = /^[0-9a-f]{64}$/;

/** A signed header, read but not yet checked. Anything not in its exact shape is nothing. */
export function readSigned(value) {
  if (typeof value !== 'string') return null;
  const parts = value.split(', ');
  if (parts.length !== 4) return null;
  const take = (part, name) => (part.startsWith(`${name}=`) ? part.slice(name.length + 1) : null);
  const id = take(parts[0], 'id');
  const nonce = take(parts[1], 'nonce');
  const time = take(parts[2], 'time');
  const said = take(parts[3], 'mac');
  if (id === null || nonce === null || time === null || said === null) return null;
  if (!/^[A-Za-z0-9-]{1,64}$/.test(id) || !HEX64.test(nonce) || !HEX64.test(said) || !/^\d{1,20}$/.test(time)) return null;
  return { id, nonce, time: Number(time), mac: said };
}

function same(one, other) {
  const a = Buffer.from(one, 'utf8');
  const b = Buffer.from(other, 'utf8');
  return a.length === b.length && crypto.timingSafeEqual(a, b);
}

/** True when the signature holds for this secret and body, and its time is near `now`. */
export function holds(signed, secret, body, now) {
  return same(askMac(secret, signed.id, signed.nonce, signed.time, body), signed.mac) && Math.abs(now - signed.time) <= CLOCK_SLACK;
}

/** The proof an answer carries, for the asker's number. */
export function proof(secret, nonce) {
  return mac(secret, `${ANSWER_LABEL}\n${nonce}`);
}

/** A key as the app reads one: the file's text, trimmed, 20 to 256 plain characters. */
export function keyIn(text) {
  const key = String(text).trim();
  if (key.length < 20 || key.length > 256 || !/^[\x21-\x7e]+$/.test(key)) {
    throw new Error('That file does not hold just a key. Put the key alone in it, on one line.');
  }
  return key;
}

// ---------------------------------------------------------------------------
// Private addresses
// ---------------------------------------------------------------------------

/** True for an address on this computer or the private network. */
export function isPrivate(address) {
  let ip = String(address ?? '');
  if (ip === '::1') return true;
  if (ip.startsWith('::ffff:')) ip = ip.slice(7);
  const parts = ip.split('.');
  if (parts.length !== 4 || !parts.every((part) => /^\d{1,3}$/.test(part) && Number(part) <= 255)) return false;
  const [a, b] = parts.map(Number);
  return a === 10 || a === 127 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168);
}

// ---------------------------------------------------------------------------
// The split
// ---------------------------------------------------------------------------

const MODEL_ID = /^m\d{1,3}$/;
const FILE_NAME = /^[A-Za-z0-9][A-Za-z0-9._-]{0,195}\.gguf$/;
const ALIAS = /^[A-Za-z0-9][A-Za-z0-9._:/-]{0,199}$/;

function only(object, keys, what) {
  if (!object || typeof object !== 'object' || Array.isArray(object)) throw new Error(`${what} is not in the split's shape.`);
  for (const key of Object.keys(object)) {
    if (!keys.includes(key)) throw new Error(`${what} has ${JSON.stringify(key).slice(0, 40)}, which a split never holds.`);
  }
}

function whole(value, from, to) {
  return Number.isInteger(value) && value >= from && value <= to;
}

/** The split the app sent, checked to its last field. */
export function checkedSplit(split) {
  only(split, ['cards', 'models'], 'The split');
  const { cards, models } = split;
  if (!Array.isArray(cards) || cards.length > CARDS_MOST) throw new Error(`A split holds at most ${CARDS_MOST} cards.`);
  if (!Array.isArray(models) || models.length > MODELS_MOST) throw new Error(`A split holds at most ${MODELS_MOST} models.`);
  const checkedCards = cards.map((card, place) => {
    const what = `Card ${place + 1}`;
    only(card, ['mode', 'slices', 'memoryGb'], what);
    if (!(typeof card.memoryGb === 'number' && card.memoryGb > 0 && card.memoryGb <= 4096)) throw new Error(`${what}'s memory is not from 0 to 4096 GB.`);
    if (card.mode === 'shares') {
      if (card.slices !== undefined) throw new Error(`${what} is split in shares, so it has no slices.`);
      return { mode: 'shares', memoryGb: card.memoryGb };
    }
    if (card.mode === 'slices') {
      if (!SLICE_COUNTS.includes(card.slices)) throw new Error(`${what} is cut into ${SLICE_COUNTS.join(', ')} slices, no other count.`);
      return { mode: 'slices', slices: card.slices, memoryGb: card.memoryGb };
    }
    throw new Error(`${what} is split in shares or in slices.`);
  });
  const ids = new Set();
  const ports = new Set();
  const taken = checkedCards.map(() => 0);
  const slicesTaken = checkedCards.map(() => new Set());
  const checkedModels = models.map((model, place) => {
    only(model, ['id', 'file', 'port', 'alias', 'gated', 'shares'], `Model ${place + 1}`);
    if (typeof model.id !== 'string' || !MODEL_ID.test(model.id) || ids.has(model.id)) throw new Error(`Model ${place + 1}'s id is not one of the plan's.`);
    ids.add(model.id);
    const what = model.id;
    if (typeof model.file !== 'string' || !FILE_NAME.test(model.file) || model.file.includes('..')) throw new Error(`${what}'s file is not a plain .gguf file name.`);
    if (!whole(model.port, 1024, 65535) || ports.has(model.port)) throw new Error(`${what}'s port is not one of its own from 1024 to 65535.`);
    ports.add(model.port);
    if (typeof model.alias !== 'string' || !ALIAS.test(model.alias)) throw new Error(`${what}'s model id is not one a server can name.`);
    if (typeof model.gated !== 'boolean') throw new Error(`${what} does not say whether its server asks for a key.`);
    if (!Array.isArray(model.shares) || !model.shares.length || model.shares.length > CARDS_MOST) throw new Error(`${what} has a share of no card.`);
    const shares = model.shares.map((share) => {
      only(share, ['card', 'percent', 'slice'], `A share of ${what}`);
      if (!whole(share.card, 0, checkedCards.length - 1)) throw new Error(`${what} has a share of a card that is not on the split.`);
      if (!whole(share.percent, 1, 100)) throw new Error(`${what}'s share of a card is from 1 to 100 percent.`);
      const card = checkedCards[share.card];
      if (card.mode === 'slices') {
        if (model.shares.length !== 1) throw new Error(`${what} is in a slice, so it has no share of another card.`);
        if (share.percent !== Math.floor(100 / card.slices)) throw new Error(`${what}'s share of card ${share.card + 1} is one slice.`);
        if (!whole(share.slice, 0, card.slices - 1) || slicesTaken[share.card].has(share.slice)) throw new Error(`${what}'s slice of card ${share.card + 1} is not a free one.`);
        slicesTaken[share.card].add(share.slice);
      } else if (share.slice !== undefined) {
        throw new Error(`Card ${share.card + 1} is split in shares, so ${what} has no slice of it.`);
      }
      taken[share.card] += share.percent;
      if (taken[share.card] > 100) throw new Error(`Card ${share.card + 1} is shared past 100 percent.`);
      return { ...share };
    });
    const cardsSeen = new Set(shares.map((share) => share.card));
    if (cardsSeen.size !== shares.length) throw new Error(`${what} has two shares of one card.`);
    shares.sort((one, other) => one.card - other.card);
    return { id: model.id, file: model.file, port: model.port, alias: model.alias, gated: model.gated, shares };
  });
  return { cards: checkedCards, models: checkedModels };
}

/** Each card's MIG slices, by the card's number, from `nvidia-smi -L`. */
export function migSlices(listed) {
  const cards = [];
  let card = -1;
  for (const line of String(listed).split('\n')) {
    const gpu = line.match(/^GPU (\d+):/);
    if (gpu) {
      card = Number(gpu[1]);
      cards[card] = [];
      continue;
    }
    const mig = line.match(/^\s+MIG .*\(UUID: (MIG-[0-9A-Za-z-]+)\)\s*$/);
    if (mig && card >= 0) cards[card].push(mig[1]);
  }
  return cards;
}

function gcd(a, b) {
  return b === 0 ? a : gcd(b, a % b);
}

/**
 * The Compose file for a checked split, as an object. JSON is YAML, so it is
 * written as JSON and nothing in it needs quoting by hand.
 *
 * A card in shares is shared through MPS: each model's server gets the
 * largest of its shares as its part of each card's compute (CUDA takes one
 * percentage for a whole process) and its share of each card's memory as a
 * hard cap. A card in slices gives each model one whole MIG slice of its own.
 * A model across cards is split over them in proportion to its shares.
 */
export function composeOf(split, { host, models, keys, image = IMAGE, migs = [] }) {
  const services = {};
  for (const model of split.models) {
    const sliced = split.cards[model.shares[0].card].mode === 'slices';
    const command = ['-m', `/models/${model.file}`, '--host', '0.0.0.0', '--port', '8080', '--alias', model.alias, '-ngl', '999'];
    const volumes = [`${models}:/models:ro`];
    const service = { image, restart: 'unless-stopped', ports: [`${host}:${model.port}:8080`] };
    let devices;
    if (sliced) {
      const share = model.shares[0];
      const uuid = migs[share.card]?.[share.slice];
      if (!uuid) throw new Error(`Card ${share.card + 1} has no slice ${share.slice + 1}. Cut the card into its slices first.`);
      devices = [uuid];
    } else {
      devices = model.shares.map((share) => String(share.card));
      if (model.shares.length > 1) {
        const common = model.shares.reduce((sum, share) => gcd(sum, share.percent), 0) || 1;
        command.push('--tensor-split', model.shares.map((share) => share.percent / common).join(','));
      }
      // Inside the container the cards are numbered from 0 in the model's own order.
      const memory = model.shares
        .map((share, place) => `${place}=${Math.floor((split.cards[share.card].memoryGb * 1024 * share.percent) / 100)}M`)
        .join(',');
      service.ipc = 'host';
      service.environment = {
        CUDA_MPS_PIPE_DIRECTORY: MPS_PIPE,
        CUDA_MPS_ACTIVE_THREAD_PERCENTAGE: String(Math.max(...model.shares.map((share) => share.percent))),
        CUDA_MPS_PINNED_DEVICE_MEM_LIMIT: memory,
      };
      volumes.push(`${MPS_PIPE}:${MPS_PIPE}`);
    }
    if (model.gated) {
      command.push('--api-key-file', `/keys/${model.id}.key`);
      volumes.push(`${path.join(keys, `${model.id}.key`)}:/keys/${model.id}.key:ro`);
    }
    service.command = command;
    service.volumes = volumes;
    service.deploy = { resources: { reservations: { devices: [{ driver: 'nvidia', device_ids: devices, capabilities: ['gpu'] }] } } };
    services[model.id] = service;
  }
  return { name: PROJECT, services };
}

/** Writes a file readable by this account alone, whole or not at all. */
function keep(file, text) {
  const part = `${file}.part`;
  fs.writeFileSync(part, text, { mode: 0o600 });
  fs.chmodSync(part, 0o600);
  fs.renameSync(part, file);
}

// ---------------------------------------------------------------------------
// The server
// ---------------------------------------------------------------------------

function answer(response, status, body, headers = {}) {
  response.writeHead(status, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store', ...headers });
  response.end(JSON.stringify(body));
}

/**
 * The helper's request handler. `run(command, args)` runs a program and
 * resolves with what it printed, and `list()` resolves with what
 * `nvidia-smi -L` prints; both can be swapped for a test.
 */
export function helperOf({ secret, host, folder, models, keys, image = IMAGE, run, list, now = () => Math.floor(Date.now() / 1000) }) {
  const seen = new Map();
  let busy = false;
  return async (request, response) => {
    if (!isPrivate(request.socket.remoteAddress)) {
      answer(response, 403, { error: 'The rig helper answers only this computer and the private network.' });
      request.destroy();
      return;
    }
    if (request.method !== 'POST' || request.url !== '/v1/split') {
      answer(response, 404, { error: 'The rig helper takes only a split.' });
      return;
    }
    const pieces = [];
    let size = 0;
    for await (const piece of request) {
      size += piece.length;
      if (size > BODY_MOST) {
        answer(response, 413, { error: 'That split is too big.' });
        request.destroy();
        return;
      }
      pieces.push(piece);
    }
    const body = Buffer.concat(pieces);
    const signed = readSigned(request.headers[SIGNED.toLowerCase()]);
    const time = now();
    for (const [nonce, when] of seen) if (Math.abs(time - when) > 2 * CLOCK_SLACK) seen.delete(nonce);
    if (!signed || !holds(signed, secret, body, time) || seen.has(signed.nonce)) {
      answer(response, 401, { error: "The rig helper's handshake did not hold." });
      return;
    }
    seen.set(signed.nonce, time);
    const proven = { [PROOF]: proof(secret, signed.nonce) };
    if (busy) {
      answer(response, 409, { error: 'The rig helper is still starting the last split.' }, proven);
      return;
    }
    busy = true;
    try {
      let split;
      try {
        split = checkedSplit(JSON.parse(body.toString('utf8')));
      } catch (error) {
        answer(response, 400, { error: error instanceof SyntaxError ? 'That split could not be read.' : error.message }, proven);
        return;
      }
      for (const model of split.models) {
        if (model.gated && !fs.existsSync(path.join(keys, `${model.id}.key`))) {
          answer(response, 400, { error: `${model.id}'s server asks for a key, and the rig has no ${model.id}.key in its keys folder.` }, proven);
          return;
        }
      }
      const sliced = split.cards.some((card) => card.mode === 'slices');
      let compose;
      try {
        compose = composeOf(split, { host, models, keys, image, migs: sliced ? migSlices(await list()) : [] });
      } catch (error) {
        answer(response, 400, { error: error.message }, proven);
        return;
      }
      const file = path.join(folder, 'compose.yaml');
      keep(file, `${JSON.stringify(compose, null, 2)}\n`);
      const args = split.models.length
        ? ['compose', '-p', PROJECT, '-f', file, 'up', '-d', '--remove-orphans']
        : ['compose', '-p', PROJECT, '-f', file, 'down', '--remove-orphans'];
      try {
        await run('docker', args);
      } catch (error) {
        const said = String(error?.stderr ?? error?.message ?? '').trim().split('\n').pop().slice(0, 200);
        answer(response, 500, { error: `Docker Compose did not start the split: ${said}` }, proven);
        return;
      }
      answer(response, 200, { started: split.models.map((model) => model.id) }, proven);
    } finally {
      busy = false;
    }
  };
}

/** Runs a program with no shell, and resolves with what it printed. */
export function runProgram(command, args) {
  return new Promise((resolve, reject) => {
    execFile(command, args, { timeout: 15 * 60 * 1000, maxBuffer: 4 * 1024 * 1024 }, (error, stdout, stderr) => {
      if (error) reject(Object.assign(error, { stderr }));
      else resolve(stdout);
    });
  });
}

function home(given) {
  return given.startsWith('~/') ? path.join(os.homedir(), given.slice(2)) : given;
}

/** The flags, read and checked. */
export function optionsOf(argv) {
  const options = { folder: '~/.rusty-rig', image: IMAGE, dryRun: false };
  for (let index = 0; index < argv.length; index += 1) {
    const flag = argv[index];
    if (flag === '--dry-run') {
      options.dryRun = true;
      continue;
    }
    const name = { '--listen': 'listen', '--key': 'key', '--models': 'models', '--keys': 'keys', '--folder': 'folder', '--image': 'image' }[flag];
    if (!name || index + 1 >= argv.length) throw new Error(`Unknown flag ${flag}. The flags are --listen, --key, --models, --keys, --folder, --image, and --dry-run.`);
    options[name] = argv[++index];
  }
  const listen = String(options.listen ?? '').match(/^(\d{1,3}(?:\.\d{1,3}){3}):(\d{1,5})$/);
  if (!listen || !isPrivate(listen[1]) || !whole(Number(listen[2]), 1024, 65535)) {
    throw new Error('Give --listen as the rig\'s own private address and a port, such as 192.168.1.20:8090.');
  }
  for (const name of ['key', 'models', 'keys']) {
    if (!options[name]) throw new Error(`Give --${name}.`);
    options[name] = path.resolve(home(options[name]));
  }
  options.folder = path.resolve(home(options.folder));
  return { ...options, host: listen[1], port: Number(listen[2]) };
}

/**
 * Whether node was told to run this file, from whatever folder it is in: a
 * space, a "#", a link, or a drive letter in the path makes no difference.
 */
function launched() {
  try {
    return Boolean(process.argv[1]) && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url);
  } catch {
    return false;
  }
}

if (launched()) {
  try {
    const options = optionsOf(process.argv.slice(2));
    const keyFile = fs.statSync(options.key);
    if (keyFile.size > 1024) throw new Error('That key file is too big to be a key.');
    if ((keyFile.mode & 0o077) !== 0) console.warn('Other accounts on the rig can read the key file. Run chmod 600 on it.');
    const secret = secretOf(keyIn(fs.readFileSync(options.key, 'utf8')));
    fs.mkdirSync(options.folder, { recursive: true, mode: 0o700 });
    const run = options.dryRun
      ? async (command, args) => {
          console.log(fs.readFileSync(path.join(options.folder, 'compose.yaml'), 'utf8'));
          console.log(`(dry run) ${command} ${args.join(' ')}`);
          return '';
        }
      : runProgram;
    const list = () => runProgram('nvidia-smi', ['-L']);
    const handler = helperOf({ ...options, secret, run, list });
    http.createServer((request, response) => {
      handler(request, response).catch(() => {
        if (!response.headersSent) answer(response, 500, { error: 'The rig helper could not take that split.' });
      });
    }).listen(options.port, options.host, () => {
      console.log(`rig helper on http://${options.host}:${options.port}/v1${options.dryRun ? ', a dry run' : ''}`);
    });
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
}
