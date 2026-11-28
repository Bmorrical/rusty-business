// The rig: many models at once on servers on your private network.
//
// Brad, 2026-11-24: "many models at once on the LAN, a pie per card, a slider
// per model, shares can span cards".
//
// The page edits a draft of the plan: each model has one slider per card,
// from 0 to 100 percent. Rust checks the plan when it is saved (rig.rs), and
// works out what it comes to. These helpers turn the draft into the plan and
// back, and draw each card's pie.
//
// Brad, 2026-11-25: "I can assign a model to a worker node, or logically split
// it's resource parts. this requires containerization, and heavy
// orchistration". His answers, 2026-11-28: each card is split "Both" ways,
// in shares (MPS) or in slices (MIG), picked per card; "You pick the cards";
// and the rig helper takes the split, signed, and starts each model in a
// container of its own ("Own helper + Compose").

/** The most cards and models a plan holds, as rig.rs keeps them. */
export const CARDS_MOST = 4;
export const MODELS_MOST = 16;
/** How far one move of a slider goes. */
export const SHARE_STEP = 5;
/** How many slices a card in slices can be cut into, as rig.rs keeps them. */
export const SLICE_COUNTS = [2, 3, 4, 7];

/** The colors of a pie's slices, one per model in the plan's order. */
export const SLICE_COLORS = ["#ff5b1f", "#2f7d4f", "#3f6fd8", "#b8860b", "#8e5bd0", "#0f8f8f"];

/** The draft the page edits, from a kept plan. */
export function draftOf(plan) {
  const cards = (plan?.cards ?? []).map((card) => ({
    name: card.name,
    memoryGb: card.memoryGb,
    mode: card.mode === "slices" ? "slices" : "shares",
    slices: card.mode === "slices" ? card.slices : 0,
  }));
  const models = (plan?.models ?? []).map((model) => ({
    id: model.id,
    name: model.name,
    address: model.address,
    model: model.model,
    keyFile: model.keyFile ?? "",
    file: model.file ?? "",
    needsGb: model.needsGb ?? "",
    percents: cards.map((_, place) => model.shares?.find((share) => share.card === place)?.percent ?? 0),
  }));
  const helper = { address: plan?.helper?.address ?? "", keyFile: plan?.helper?.keyFile ?? "" };
  return { cards, models, helper };
}

/** The plan to save, from the draft: a share for each slider above 0. */
export function planOf(draft) {
  return {
    cards: draft.cards.map((card) => {
      const sliced = card.mode === "slices";
      return { name: String(card.name ?? ""), memoryGb: Number(card.memoryGb), mode: sliced ? "slices" : "shares", slices: sliced ? Number(card.slices) : 0 };
    }),
    models: draft.models.map((model) => {
      const needs = String(model.needsGb ?? "").trim();
      const keyFile = String(model.keyFile ?? "").trim();
      const file = String(model.file ?? "").trim();
      return {
        id: model.id ?? "",
        name: String(model.name ?? ""),
        address: String(model.address ?? ""),
        model: String(model.model ?? ""),
        keyFile: keyFile || null,
        file: file || null,
        needsGb: needs ? Number(needs) : null,
        shares: model.percents
          .map((percent, card) => ({ card, percent: Number(percent) }))
          .filter((share) => share.percent > 0),
      };
    }),
    helper: helperOf(draft.helper),
  };
}

/** The rig helper to keep: none when both boxes are blank. */
function helperOf(helper) {
  const address = String(helper?.address ?? "").trim();
  const keyFile = String(helper?.keyFile ?? "").trim();
  return address || keyFile ? { address, keyFile } : null;
}

/** One slice of a card in slices, in percent; 0 for a card in shares. */
export function sliceOf(card) {
  return card?.mode === "slices" && card.slices > 0 ? Math.floor(100 / card.slices) : 0;
}

/** How far one move of a model's slider on a card goes: a slice, or a step. */
export function stepFor(draft, card) {
  return sliceOf(draft.cards[card]) || SHARE_STEP;
}

/** The slices of a card no model holds yet. */
export function slicesFree(draft, card) {
  const held = draft.models.filter((model) => Number(model.percents[card] ?? 0) > 0).length;
  return Math.max(0, Number(draft.cards[card]?.slices ?? 0) - held);
}

/** A model's share of a card as it may be for that card: a whole slice or none. */
function snapped(percent, slice) {
  if (!slice) return percent;
  return Number(percent) > 0 ? slice : 0;
}

/**
 * The draft with one card in shares or in slices. A card cut into slices
 * starts at two, and each model on it takes one whole slice.
 */
export function withMode(draft, card, mode) {
  const sliced = mode === "slices";
  const cards = draft.cards.map((one, index) =>
    index === card ? { ...one, mode: sliced ? "slices" : "shares", slices: sliced ? one.slices || SLICE_COUNTS[0] : 0 } : one,
  );
  return snappedTo({ ...draft, cards }, card);
}

/** The draft with one card in slices cut into `slices`. */
export function withSlices(draft, card, slices) {
  const cards = draft.cards.map((one, index) => (index === card ? { ...one, slices: Number(slices) } : one));
  return snappedTo({ ...draft, cards }, card);
}

function snappedTo(draft, card) {
  const slice = sliceOf(draft.cards[card]);
  return {
    ...draft,
    models: draft.models.map((model) => ({
      ...model,
      percents: model.percents.map((percent, index) => (index === card ? snapped(percent, slice) : percent)),
    })),
  };
}

/** A new card, at the end. */
export function withCard(draft) {
  if (draft.cards.length >= CARDS_MOST) return draft;
  return {
    ...draft,
    cards: [...draft.cards, { name: `Card ${draft.cards.length + 1}`, memoryGb: 24, mode: "shares", slices: 0 }],
    models: draft.models.map((model) => ({ ...model, percents: [...model.percents, 0] })),
  };
}

/** The draft without one card, and without each model's share of it. */
export function withoutCard(draft, place) {
  return {
    ...draft,
    cards: draft.cards.filter((_, index) => index !== place),
    models: draft.models.map((model) => ({ ...model, percents: model.percents.filter((_, index) => index !== place) })),
  };
}

/** A new model, with no share yet. */
export function withModel(draft) {
  if (draft.models.length >= MODELS_MOST || !draft.cards.length) return draft;
  const model = { id: "", name: "", address: "", model: "", keyFile: "", file: "", needsGb: "", percents: draft.cards.map(() => 0) };
  return { ...draft, models: [...draft.models, model] };
}

/** The draft without one model. */
export function withoutModel(draft, place) {
  return { ...draft, models: draft.models.filter((_, index) => index !== place) };
}

/**
 * What is left of a card for one model's slider: its own share and what is
 * free. On a card in slices it is one slice while one is free, or none.
 */
export function roomFor(draft, model, card) {
  const slice = sliceOf(draft.cards[card]);
  if (slice) {
    const mine = Number(draft.models[model]?.percents[card] ?? 0) > 0;
    return mine || slicesFree(draft, card) > 0 ? slice : 0;
  }
  const others = draft.models.reduce((sum, other, index) => (index === model ? sum : sum + Number(other.percents[card] ?? 0)), 0);
  return Math.max(0, 100 - others);
}

/** One card's pie: each model's slice, in the plan's order, and what is free. */
export function pieOf(draft, card) {
  const slices = [];
  let used = 0;
  draft.models.forEach((model, index) => {
    const percent = Number(model.percents[card] ?? 0);
    if (percent <= 0) return;
    slices.push({ name: model.name || `Model ${index + 1}`, percent, color: SLICE_COLORS[index % SLICE_COLORS.length] });
    used += percent;
  });
  return { slices, free: Math.max(0, 100 - used), over: used > 100 };
}

/** The pie as a CSS conic gradient: the slices, then what is free. */
export function pieStyle(pie) {
  let from = 0;
  const stops = pie.slices.map((slice) => {
    const to = Math.min(100, from + slice.percent);
    const stop = `${slice.color} ${from}% ${to}%`;
    from = to;
    return stop;
  });
  stops.push(`var(--hover) ${from}% 100%`);
  return `background: conic-gradient(${stops.join(", ")});`;
}

/** "1.25 cards, 108 GB": what a model's shares come to. */
export function shareLine(view) {
  if (!view) return "";
  const cards = view.cards === 1 ? "1 card" : `${view.cards} cards`;
  const line = `${cards}, ${view.memoryGb} GB`;
  if (view.room === false) return `${line}, less than it needs`;
  return line;
}

/** The models the chat offers from the rig, while the LAN gate is on. */
export function rigModels(view, lanOpen) {
  if (!lanOpen) return [];
  return (view?.models ?? []).map((model) => ({
    id: model.chatId,
    name: model.name,
    maker: model.listedAs,
    context: model.context,
    rig: true,
    place: model.place,
  }));
}
