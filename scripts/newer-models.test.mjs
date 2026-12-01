// The newer models on the list, and where each maker is based, as the code,
// the page, and the pictures keep them, checked on every test run.
//
// It answers Brad's ask, 2026-11-25: "put in the country of origin and it's
// filterable", so the "user can easily see what is us and what is not", and
// "user must click to get the ones they want". Then, 2026-11-28: the country
// is "Where it's based (Recommended)", the filter is "US / not US + each
// (Recommended)", and the sizes are "Fits this computer (Recommended)".
//
// engine.rs holds the list and where each maker is based, and its Rust tests
// check them. These fail when those files stop quoting the ask, when a maker
// on the list says nowhere, when a download grows past 20 GB, when the page
// stops showing the country or filtering by it, in Settings or on a first
// run, when something downloads that was not pressed, or when the pictures'
// stand-in says a maker is based somewhere else.
//
// The checks read the files as text, so nothing has to be installed to run
// them.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

import { makersStatus } from './screenshots.mjs';

const REPO = fileURLToPath(new URL('..', import.meta.url));
const ENGINE = 'apps/desktop/src-tauri/src/engine.rs';
const DOWNLOADS = 'apps/desktop/src-tauri/src/downloads.rs';
const MAKERS = 'apps/desktop/src-tauri/src/makers.rs';
const PINS = ['apps/desktop/src-tauri/pinned-models.json', 'apps/desktop/src-tauri/pinned-gguf-models.json'];
const APP = 'apps/desktop/src/App.vue';
const HELPERS = 'apps/desktop/src/chat.js';

const ASK = '"put in the country of origin and it\'s filterable"';
const FILTER = '"US / not US + each (Recommended)"';
const SIZES = '"Fits this computer (Recommended)"';

/** The most any one download may be, in bytes. */
const MOST = 20_000_000_000;

function read(file) {
  return readFileSync(path.join(REPO, file), 'utf8');
}

/** Text with its line breaks and comment marks folded, so a quote can wrap. */
function flat(text) {
  return text.replace(/\n\s*(?:\/\/[!/]?|\*)?\s*/g, ' ').replace(/\s+/g, ' ');
}

/** The makers on the list in engine.rs, once each, in the list's order: its
 * models first, then its next-step models. */
function listed() {
  const engine = read(ENGINE);
  const makers = [];
  for (const list of ['const CATALOG', 'const NEXT_STEPS']) {
    const start = engine.indexOf(list);
    assert.ok(start >= 0, `${ENGINE} has lost ${list}`);
    const entries = engine.slice(start, engine.indexOf('\n];', start));
    makers.push(...[...entries.matchAll(/maker: "([^"]+)"/g)].map((found) => found[1]));
  }
  return [...new Set(makers)];
}

/** Where engine.rs says each maker is based, in its order. */
function countries() {
  const engine = read(ENGINE);
  const start = engine.indexOf('const COUNTRIES');
  assert.ok(start >= 0, `${ENGINE} no longer says where each maker is based`);
  const list = engine.slice(start, engine.indexOf('];', start));
  return [...list.matchAll(/\("([^"]+)", "([^"]+)"\)/g)].map((found) => [found[1], found[2]]);
}

test("the country and the sizes keep Brad's words, and the Rust tests that keep them", () => {
  assert.ok(flat(read(ENGINE)).includes(ASK), `${ENGINE} no longer quotes the ask`);
  for (const file of [HELPERS, 'apps/desktop/src/chat.test.js']) {
    const text = flat(read(file));
    assert.ok(text.includes(ASK), `${file} no longer quotes the ask`);
    assert.ok(text.includes(FILTER), `${file} no longer quotes the filter Brad picked`);
  }
  assert.ok(flat(read(DOWNLOADS)).includes(SIZES), `${DOWNLOADS} no longer quotes the sizes Brad picked`);
  assert.match(read(ENGINE), /#\[test\]\s+fn every_maker_on_the_list_says_where_it_is_based\(/, `${ENGINE} has lost the test of the countries`);
  assert.match(read(DOWNLOADS), /#\[test\]\s+fn every_download_fits_in_twenty_gigabytes\(/, `${DOWNLOADS} has lost the test of the sizes`);
});

test('every maker on the list says where it is based, once, in the list\'s order', () => {
  const makers = listed();
  assert.ok(makers.includes('Alibaba'), 'Qwen, by Alibaba, is no longer on the list');
  assert.deepEqual(countries().map(([maker]) => maker), makers, 'a maker on the list says nowhere, or one off it is placed');
  assert.ok(countries().some(([, country]) => country === 'United States'), 'no maker on the list is in the United States');
  assert.ok(countries().some(([, country]) => country !== 'United States'), 'no maker on the list is outside the United States');
  const maker = read(MAKERS);
  assert.ok(maker.includes('pub country: String,'), `${MAKERS} no longer tells the page where a maker is based`);
  assert.ok(maker.includes('engine::country_of('), `${MAKERS} no longer takes the country from engine.rs`);
});

test('the pictures place each maker where engine.rs does', () => {
  const report = { offers: listed().map((maker) => ({ id: maker, name: maker, maker, license: '' })), onDisk: [] };
  assert.deepEqual(
    makersStatus(report, []).map((maker) => [maker.name, maker.country]),
    countries(),
    "the pictures' stand-in places a maker somewhere engine.rs does not",
  );
});

test('no download is more than 20 GB, on any system', () => {
  for (const file of PINS) {
    const pins = JSON.parse(read(file));
    assert.ok(pins.length > 0, `${file} holds no models`);
    for (const pin of pins) {
      const bytes = pin.files.reduce((sum, each) => sum + each.bytes, 0);
      assert.ok(bytes <= MOST, `${pin.id} in ${file} is ${bytes} bytes, more than 20 GB`);
    }
  }
});

test('the page shows where each maker is based, and filters by it, in Settings and on a first run', () => {
  const app = read(APP);
  assert.ok(app.includes('const countryShown = ref("all");'), 'the page starts filtered, so a maker is hidden before the person picks');
  assert.ok(app.includes('const countries = computed(() => countryChoices(makers.value));'), 'the filter no longer comes from the makers');
  assert.ok(app.includes('const shownMakers = computed(() => makersIn(displayMakers.value, countryShown.value));'), 'Settings no longer filters its makers');
  assert.ok(app.includes('const pickMakers = computed(() => makersIn(firstRunMakers(makers.value), countryShown.value));'), 'the first run no longer filters its makers');
  assert.ok(app.includes('const firstRunCountries = computed(() => countryChoices(firstRunMakers(makers.value)));'), "the first run's filter no longer comes from its makers");
  assert.ok(app.includes('const shownOffers = computed(() => offersIn(offers.value, makers.value, countryShown.value));'), 'the first run no longer filters its downloads');
  for (const [name, choices] of [['country-settings', 'countries'], ['country-first-run', 'firstRunCountries']]) {
    const at = app.indexOf(`name="${name}"`);
    assert.ok(at >= 0, `the page has lost the filter ${name}`);
    const box = app.slice(app.lastIndexOf('<fieldset', at), app.indexOf('</fieldset>', at));
    assert.ok(box.includes(`v-if="${choices}.length"`), `${name} shows with nothing to filter`);
    assert.ok(box.includes('Where the maker is based'), `${name} no longer says what it filters`);
    assert.ok(box.includes('<input v-model="countryShown" type="radio"'), `${name} is no longer one choice of the filter`);
  }
  assert.ok(app.includes('<li v-for="maker in shownMakers" :key="maker.name" class="maker">'), 'Settings lists makers the filter leaves out');
  assert.ok(app.includes('<label v-for="maker in pickMakers" :key="maker.name" class="maker-check">'), 'the first run lists makers the filter leaves out');
  assert.ok(app.includes('<li v-for="offer in shownOffers" :key="offer.id" class="offer">'), 'the first run offers models the filter leaves out');
  assert.equal(
    (app.match(/<span v-if="maker\.country" class="[^"]+">\{\{ maker\.country \}\}<\/span>/g) ?? []).length,
    2,
    'Settings or the first run no longer shows where each maker is based',
  );
  assert.ok(app.includes('No maker on the list is based there.'), 'an empty Settings list says nothing');
  assert.ok(app.includes('None of the makers picked is based there.'), 'an empty first run says nothing');
});

test('nothing downloads until the person presses its button', () => {
  // Brad, 2026-11-25: "user must click to get the ones they want".
  const app = read(APP);
  assert.equal((app.match(/invoke\("download_model"/g) ?? []).length, 1, 'a model downloads some way other than download()');
  const calls = [...app.matchAll(/[^\w.]download\(/g)].map((found) => app.slice(app.lastIndexOf('\n', found.index) + 1, app.indexOf('\n', found.index)).trim());
  assert.deepEqual(
    calls.filter((line) => !line.startsWith('async function download(')),
    ['if (!(await download(offer))) return;', '@click="download(offer)"'],
    'a download starts without a press',
  );
  const installs = [...app.matchAll(/[^\w.]install\(/g)].map((found) => app.slice(app.lastIndexOf('\n', found.index) + 1, app.indexOf('\n', found.index)).trim());
  assert.ok(
    installs.filter((line) => !line.startsWith('async function install(')).every((line) => line.startsWith('@click="install(')),
    'an install starts without a press',
  );
});
