import assert from "node:assert/strict";
import { test } from "node:test";

import {
  CARDS_MOST,
  draftOf,
  MODELS_MOST,
  pieOf,
  pieStyle,
  planOf,
  rigModels,
  roomFor,
  shareLine,
  SLICE_COUNTS,
  slicesFree,
  stepFor,
  withCard,
  withMode,
  withModel,
  withoutCard,
  withoutModel,
  withSlices,
} from "./rig.js";

// Brad, 2026-11-24: "many models at once on the LAN, a pie per card, a slider
// per model, shares can span cards".

const PLAN = {
  cards: [
    { name: "One", memoryGb: 96, mode: "shares", slices: 0 },
    { name: "Two", memoryGb: 96, mode: "shares", slices: 0 },
  ],
  models: [
    { id: "m1", name: "Big", address: "http://192.168.1.20:8091/v1", model: "phi-4", keyFile: null, file: "phi-4-q4.gguf", needsGb: 100, shares: [{ card: 0, percent: 50 }, { card: 1, percent: 50 }] },
    { id: "m2", name: "Small", address: "http://192.168.1.20:8092/v1", model: "gemma-4", keyFile: "/keys/rig.key", file: null, needsGb: null, shares: [{ card: 1, percent: 30 }] },
  ],
  helper: { address: "http://192.168.1.20:8090/v1", keyFile: "/keys/helper.key" },
};

test("a kept plan becomes a slider per card for each model, and back", () => {
  const draft = draftOf(PLAN);
  assert.deepEqual(draft.models.map((model) => model.percents), [[50, 50], [0, 30]]);
  assert.equal(draft.models[0].keyFile, "");
  assert.equal(draft.models[1].needsGb, "");
  assert.deepEqual(planOf(draft), PLAN);
  assert.equal(draft.models[1].file, "");
  assert.deepEqual(draftOf(null), { cards: [], models: [], helper: { address: "", keyFile: "" } });
  assert.equal(planOf(draftOf(null)).helper, null, "a plan with no helper keeps one with blank boxes");
});

test("a slider at 0 is no share, and blank boxes are none", () => {
  const draft = draftOf(PLAN);
  draft.models[0].percents = [0, 40];
  draft.models[0].needsGb = " ";
  draft.models[1].keyFile = "  ";
  draft.models[0].file = " ";
  const plan = planOf(draft);
  assert.equal(plan.models[0].file, null);
  assert.deepEqual(plan.models[0].shares, [{ card: 1, percent: 40 }]);
  assert.equal(plan.models[0].needsGb, null);
  assert.equal(plan.models[1].keyFile, null);
});

test("a share can span cards, and one card holds many shares", () => {
  const draft = draftOf(PLAN);
  assert.deepEqual(pieOf(draft, 0), { slices: [{ name: "Big", percent: 50, color: "#ff5b1f" }], free: 50, over: false });
  const two = pieOf(draft, 1);
  assert.deepEqual(two.slices.map((slice) => [slice.name, slice.percent]), [["Big", 50], ["Small", 30]]);
  assert.equal(two.free, 20);
  assert.equal(pieStyle(two), "background: conic-gradient(#ff5b1f 0% 50%, #2f7d4f 50% 80%, var(--hover) 80% 100%);");
  assert.equal(pieStyle({ slices: [], free: 100 }), "background: conic-gradient(var(--hover) 0% 100%);");
});

test("a slider goes only as far as the card has room", () => {
  const draft = draftOf(PLAN);
  assert.equal(roomFor(draft, 1, 1), 50, "Small could take the share Big holds");
  assert.equal(roomFor(draft, 0, 1), 70);
  assert.equal(roomFor(draft, 1, 0), 50);
  draft.models[1].percents = [0, 60];
  assert.equal(pieOf(draft, 1).over, true, "a card shared past 100 percent is not shown as one");
});

test("cards and models are added and taken away, with their sliders", () => {
  let draft = withCard(draftOf(PLAN));
  assert.equal(draft.cards.length, 3);
  assert.deepEqual(draft.models.map((model) => model.percents), [[50, 50, 0], [0, 30, 0]]);
  draft = withoutCard(draft, 0);
  assert.deepEqual(draft.models.map((model) => model.percents), [[50, 0], [30, 0]]);
  draft = withModel(draft);
  assert.deepEqual(draft.models.at(-1).percents, [0, 0]);
  draft = withoutModel(draft, 0);
  assert.deepEqual(draft.models.map((model) => model.name), ["Small", ""]);

  assert.deepEqual(draft.helper, PLAN.helper, "adding or taking away a card or a model drops the helper");
  let full = { cards: [], models: [] };
  assert.equal(withModel(full), full, "a model was added with no card to share");
  for (let count = 0; count < CARDS_MOST + 1; count += 1) full = withCard(full);
  assert.equal(full.cards.length, CARDS_MOST);
  for (let count = 0; count < MODELS_MOST + 1; count += 1) full = withModel(full);
  assert.equal(full.models.length, MODELS_MOST);
});

test("what a model's shares come to reads plainly", () => {
  assert.equal(shareLine({ cards: 1.25, memoryGb: 108, room: true }), "1.25 cards, 108 GB");
  assert.equal(shareLine({ cards: 1, memoryGb: 96, room: null }), "1 card, 96 GB");
  assert.equal(shareLine({ cards: 0.3, memoryGb: 28.8, room: false }), "0.3 cards, 28.8 GB, less than it needs");
  assert.equal(shareLine(undefined), "");
});

test("the chat offers the rig's models only while the LAN gate is on", () => {
  const view = { models: [{ chatId: "rig:m1", name: "Big", listedAs: "Phi-4", context: 16384, place: "192.168.1.20:8091" }] };
  assert.deepEqual(rigModels(view, false), []);
  assert.deepEqual(rigModels(view, true), [{ id: "rig:m1", name: "Big", maker: "Phi-4", context: 16384, rig: true, place: "192.168.1.20:8091" }]);
  assert.deepEqual(rigModels(null, true), []);
});

// Brad's answers, 2026-11-28: each card is split "Both" ways, in shares (MPS)
// or in slices (MIG), picked per card, and "You pick the cards".
test("a card is split in shares or in slices, and a slice is one whole share", () => {
  assert.deepEqual(SLICE_COUNTS, [2, 3, 4, 7]);
  let draft = withMode(draftOf(PLAN), 1, "slices");
  assert.deepEqual(draft.cards[1], { name: "Two", memoryGb: 96, mode: "slices", slices: 2 });
  assert.deepEqual(draft.models.map((model) => model.percents), [[50, 50], [0, 50]], "a share on a card in slices is not one whole slice");
  assert.equal(stepFor(draft, 1), 50);
  assert.equal(stepFor(draft, 0), 5);
  assert.equal(slicesFree(draft, 1), 0);
  assert.equal(roomFor(draft, 0, 1), 50, "a model loses the slice it holds");
  draft = withSlices(draft, 1, "7");
  assert.equal(draft.cards[1].slices, 7);
  assert.deepEqual(draft.models.map((model) => model.percents[1]), [14, 14]);
  assert.equal(slicesFree(draft, 1), 5);
  draft = withSlices(draft, 1, 3);
  assert.deepEqual(draft.models.map((model) => model.percents[1]), [33, 33]);
  // A third model takes the last slice of three, and a fourth finds none.
  draft = withModel(withModel(draft));
  assert.equal(roomFor(draft, 2, 1), 33);
  draft.models[2].percents[1] = 33;
  assert.equal(roomFor(draft, 3, 1), 0, "a model took a slice the card does not have");
  // Back in shares, the card keeps what each model holds, and has no slices.
  draft = withMode(draft, 1, "shares");
  assert.deepEqual(draft.cards[1], { name: "Two", memoryGb: 96, mode: "shares", slices: 0 });
  assert.equal(stepFor(draft, 1), 5);
  const plan = planOf(withMode(draftOf(PLAN), 0, "slices"));
  assert.deepEqual(plan.cards[0], { name: "One", memoryGb: 96, mode: "slices", slices: 2 });
  assert.deepEqual(draftOf(plan).cards[0].slices, 2);
  // A card is added in shares.
  assert.deepEqual(withCard(draftOf(PLAN)).cards[2], { name: "Card 3", memoryGb: 24, mode: "shares", slices: 0 });
});
