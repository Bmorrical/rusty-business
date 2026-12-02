// Small pure helpers for the chat window. No Tauri and no Vue in here, so
// `npm test` can run them with Node alone.

const TITLE_LIMIT = 60;

/** A session's title: the first line of its first message, cut to fit. */
export function titleFrom(text) {
  const line =
    String(text ?? "")
      .split("\n")
      .map((part) => part.replace(/\s+/g, " ").trim())
      .find((part) => part) ?? "";
  if (!line) return "New chat";
  const characters = Array.from(line);
  if (characters.length <= TITLE_LIMIT) return line;
  return `${characters.slice(0, TITLE_LIMIT - 3).join("").trimEnd()}...`;
}

/**
 * The role of the turn that grades a question's answers and sums them up. It
 * is the chat's own record, never sent to a model as part of the chat.
 */
export const GRADE_ROLE = "grade";

/**
 * The chat in rounds: each question, the answers that came after it, one for
 * each model asked, and the grade of those answers when there is one. The
 * turns are the chat's own, not copies, so a reply that is still arriving
 * shows as it grows.
 */
export function groups(turns) {
  const rounds = [];
  for (const [index, turn] of (turns ?? []).entries()) {
    if (turn.role === "user" || !rounds.length) {
      rounds.push({ key: index, question: turn.role === "user" ? turn : null, answers: [], grade: null });
    }
    if (turn.role === GRADE_ROLE) rounds.at(-1).grade ??= turn;
    else if (turn.role !== "user") rounds.at(-1).answers.push(turn);
  }
  return rounds;
}

/**
 * The chat as one model sees it: each question with that model's own answer,
 * or with the first answer when that model was not asked, so every model
 * reads one answer to each question.
 */
function threadFor(turns, modelId) {
  const kept = [];
  for (const round of groups(turns)) {
    if (round.question) kept.push(round.question);
    const replies = round.answers.filter((turn) => turn.role === "assistant" && String(turn.content ?? "").trim());
    kept.push(...round.answers.filter((turn) => turn.role !== "assistant"));
    const own = replies.find((turn) => turn.model === modelId) ?? replies[0];
    if (own) kept.push(own);
  }
  return kept;
}

/**
 * What goes to the engine: role and answer only. Thinking is never sent
 * back, an empty turn is left out, and two turns in a row from the same
 * side (a reply that was stopped before it began) are joined, because some
 * models refuse a chat whose turns do not alternate. Given a model, each
 * question carries one answer, that model's own when it gave one.
 */
export function requestMessages(turns, modelId, system = "", seesPictures = false) {
  const messages = [];
  const instructions = String(system ?? "").trim();
  if (instructions) messages.push({ role: "system", content: instructions });
  for (const turn of modelId ? threadFor(turns, modelId) : (turns ?? [])) {
    if (!["system", "user", "assistant"].includes(turn.role)) continue;
    const pictures = turn.role === "user" ? picturesOf(turn) : [];
    let content = withAttachments(turn);
    if (pictures.length && !seesPictures) {
      // A model that cannot read pictures is told one was attached, and is
      // never sent it.
      content = [content, pictureUnseenLine(pictures.length)].filter(Boolean).join("\n\n");
    } else if (pictures.length && !content) {
      content = pictures.length === 1 ? "The user attached a picture." : "The user attached pictures.";
    }
    if (!content) continue;
    const images = seesPictures ? pictures : [];
    const last = messages[messages.length - 1];
    if (last && last.role === turn.role && turn.role !== "system") {
      last.content = `${last.content}\n\n${content}`;
      if (images.length) last.images = [...(last.images ?? []), ...images].slice(-PICTURES_PER_QUESTION);
    } else {
      messages.push(images.length ? { role: turn.role, content, images } : { role: turn.role, content });
    }
  }
  return messages;
}

/**
 * Brad, 2026-11-22: "allow all 3 models, user can on click to install, start
 * a grouping, maybe tabbed screens". A question can carry pictures, which go
 * only to a model on this computer that reads them.
 */
export const PICTURES_PER_QUESTION = 4;

/** The kinds of picture a question can carry, by their file's end. */
export const PICTURE_ENDS = ["jpg", "jpeg", "png", "webp"];

/** True when the path names a picture a model can read. */
export function isPicturePath(path) {
  const end = String(path ?? "").split(/[\\/]/).pop().split(".");
  return end.length > 1 && PICTURE_ENDS.includes(end.pop().toLowerCase());
}

/** The pictures a turn carries, as data URLs. */
export function picturesOf(turn) {
  return (turn?.attachments ?? [])
    .map((file) => file?.picture)
    .filter((url) => typeof url === "string" && /^data:image\/(jpeg|png|webp);base64,/.test(url));
}

/** Said to a model that cannot read the pictures a question carries. */
export function pictureUnseenLine(count) {
  return count === 1
    ? "(The user attached a picture, which this model cannot see.)"
    : `(The user attached ${count} pictures, which this model cannot see.)`;
}

/**
 * The size a picture is shrunk to before it is sent: its long side at most
 * `long` pixels, never made larger.
 */
export function shrunkSize(width, height, long = 1344) {
  const w = Math.max(1, Math.round(Number(width) || 1));
  const h = Math.max(1, Math.round(Number(height) || 1));
  const scale = Math.min(1, long / Math.max(w, h));
  return { width: Math.max(1, Math.round(w * scale)), height: Math.max(1, Math.round(h * scale)) };
}

/**
 * Tokens the chat held after its latest measured reply, or null if none.
 * Given a model, only that model's replies count.
 */
export function tokensUsed(turns, modelId) {
  for (let index = (turns ?? []).length - 1; index >= 0; index -= 1) {
    const turn = turns[index];
    if (turn.role === "assistant" && Number.isFinite(turn.promptTokens) && (!modelId || turn.model === modelId)) {
      return turn.promptTokens + (turn.completionTokens ?? 0);
    }
  }
  return null;
}

/** How full the model's window is, from 0 to 1. */
export function fullness(used, context) {
  if (!used || !context) return 0;
  return Math.min(1, used / context);
}

/**
 * Of the models asked, the one whose window is fullest, with its tokens used:
 * its own latest count, or the chat's latest when it has not answered yet.
 * Null when nothing has been counted.
 */
export function fullest(turns, models) {
  let top = null;
  for (const entry of models ?? []) {
    const used = tokensUsed(turns, entry.id) ?? tokensUsed(turns);
    // A window not known, as with some outside engines' models, cannot be measured.
    if (!used || !entry.context) continue;
    const full = fullness(used, entry.context);
    if (!top || full > top.full) top = { model: entry, used, full };
  }
  return top;
}

/** "184 of 16,384 tokens", naming the model when several are asked. */
export function meterLine(top, many) {
  const count = `${formatCount(top.used)} of ${formatCount(top.model.context)} tokens`;
  return many ? `Fullest window, ${top.model.name}: ${count}` : count;
}

/** "Phi-4", "Phi-4 and gpt-oss 20B", or "Phi-4, gpt-oss 20B, and Nemotron". */
export function namesLine(names) {
  const list = [...new Set(names ?? [])];
  if (list.length <= 2) return list.join(" and ");
  return `${list.slice(0, -1).join(", ")}, and ${list.at(-1)}`;
}

/**
 * The models picked once `id` is added (`on`) or taken away, in the order
 * of `ids`, the models on hand. The last one picked stays: a question always
 * goes to at least one model.
 */
export function withPick(picks, id, on, ids) {
  const kept = (ids ?? []).filter((each) => (each === id ? on : (picks ?? []).includes(each)));
  return kept.length ? kept : (ids ?? []).filter((each) => (picks ?? []).includes(each));
}

/**
 * The first of the lists given that names a model on hand, kept to those on
 * hand and in their order. Empty when none does.
 */
export function keptPicks(ids, ...lists) {
  for (const list of lists) {
    const kept = (ids ?? []).filter((id) => (list ?? []).includes(id));
    if (kept.length) return kept;
  }
  return [];
}

/**
 * The models that answered the latest question, each once, in the order they
 * answered. Rust names the same ones in the list of saved chats.
 */
export function latestAnswers(turns) {
  const list = turns ?? [];
  const start = list.findLastIndex((turn) => turn.role === "user") + 1;
  return [...new Set(list.slice(start).filter((turn) => turn.role === "assistant" && turn.model).map((turn) => turn.model))];
}

/** The models a saved chat was last asked with: its latest answers, or its model. */
export function chatModels(session) {
  const answered = latestAnswers(session?.messages);
  return answered.length ? answered : [session?.model].filter(Boolean);
}

/** "Phi-4", or "Phi-4 and 2 more": a saved chat's models in the list's width. */
export function moreLine(names) {
  const list = [...new Set((names ?? []).filter(Boolean))];
  if (list.length <= 1) return list[0] ?? "";
  return `${list[0]} and ${list.length - 1} more`;
}

/** What a new chat says will answer: one model and its room, or each in turn. */
export function answersLine(models) {
  const list = models ?? [];
  if (!list.length) return "";
  if (list.length === 1) {
    const [only] = list;
    if (!only.context) return `${only.name} by ${only.maker} answers.`;
    return `${only.name} by ${only.maker} answers, with room for ${formatCount(only.context)} tokens.`;
  }
  return `${namesLine(list.map((entry) => entry.name))} answer in turn, side by side.`;
}

export function formatCount(count) {
  return Number(count ?? 0).toLocaleString("en-US");
}

/**
 * "16K", "200K", or "1M": a context window as its maker counts it. A window
 * in round thousands (200,000) reads in thousands; one in powers of two
 * (16,384) reads in 1,024s, as the models on this computer count theirs.
 */
export function formatWindow(context) {
  const tokens = Number(context ?? 0);
  const step = tokens % 1000 === 0 ? 1000 : 1024;
  const thousands = Math.round(tokens / step);
  return thousands >= step && thousands % step === 0 ? `${thousands / step}M` : `${thousands}K`;
}

/**
 * One sentence naming the app's models that are on this computer's disk,
 * each name once, in the order given.
 */
export function onDiskLine(models) {
  const names = (models ?? []).map((entry) => entry.name);
  if (!names.length) return "None of this app's models is on this computer yet.";
  return `On this computer: ${namesLine(names)}.`;
}

/**
 * True when the app's report says no engine answers, which is when the app
 * starts one. An engine that answers is never started again.
 */
export function shouldStart(engine) {
  return Boolean(engine) && !engine.remote && engine.reachable === false;
}

/**
 * The line under the engine's own after the app tried to start one: why it
 * could not, in the app's words. Nothing when an engine answers, when no
 * reason came back, or when the reason is the line already shown above it.
 */
export function startLine(start, engine) {
  const reason = (start?.reason ?? "").trim();
  if (!reason || start?.answering || engine?.reachable || reason === engine?.error) return "";
  return reason;
}

/**
 * True when the footer should show the command that starts the engine by
 * hand. Not while the app starts one, and not where there is no such
 * command: on Windows and Linux the app starts `llama-server` itself, with
 * the app's own models folder, so no one command fits and the app sends none.
 */
export function showsStartHint(engine, starting) {
  return !starting && Boolean((engine?.startHint ?? "").trim());
}

/** What the footer says while the app starts the stack. */
export const STACK_STARTING = "Starting the stack. The first start downloads it, which takes a few minutes.";

/**
 * The footer's line about the stack: that it is starting, where its front
 * door answers once it runs, or why it is not running, in the app's words.
 * Nothing before the app has asked.
 */
export function stackLine(stack, starting) {
  if (starting) return STACK_STARTING;
  if (!stack) return "";
  if (stack.running) return `Stack on ${stack.address}`;
  return (stack.reason ?? "").trim() || "The stack is not running.";
}

/** Tokens a second for one reply, or null when it cannot be worked out. */
export function tokensPerSecond(turn) {
  if (!turn?.completionTokens || !turn?.seconds || turn.seconds < 0.05) return null;
  return Math.round(turn.completionTokens / turn.seconds);
}

/** "Today", "Yesterday", or a short date. */
export function dayLabel(milliseconds, now = Date.now()) {
  if (!milliseconds) return "";
  const startOfDay = (value) => {
    const date = new Date(value);
    return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
  };
  const days = Math.round((startOfDay(now) - startOfDay(milliseconds)) / 86_400_000);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  return new Date(milliseconds).toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

/** A turn as it is saved: no window-only fields, no empty ones. */
export function savedTurn(turn) {
  const saved = { role: turn.role, content: turn.content ?? "" };
  for (const key of ["thinking", "model", "promptTokens", "completionTokens", "seconds", "stopped", "cutShort", "tool", "toolResult", "attachments", "rating", "best", "votedAt"]) {
    const value = turn[key];
    if (value !== undefined && value !== null && value !== "" && value !== false) saved[key] = value;
  }
  return saved;
}

/** "8.3 GB": a download's size, the way the app's own sentences give it. */
export function formatSize(bytes) {
  return `${(Number(bytes ?? 0) / 1e9).toFixed(1)} GB`;
}

/**
 * The models the page offers to download, in the app's order. Only on a first
 * run: when none of the app's models is on this computer's disk and the engine
 * serves none of them either. Otherwise nothing is offered.
 */
export function firstRunOffers(engine) {
  if (!engine || engine.onDisk?.length || engine.models?.length) return [];
  return engine.offers ?? [];
}

/**
 * Every model the app can download, each marked `here` when it is already on
 * this computer (on the disk, or held by the engine), for the Models settings.
 */
export function modelShelf(engine) {
  const here = new Set([...(engine?.onDisk ?? []), ...(engine?.models ?? [])].map((model) => model.id));
  return (engine?.offers ?? []).map((offer) => ({ ...offer, here: here.has(offer.id) }));
}

/** The offer that gets talking soonest: the smallest download. */
export function quickest(offers) {
  let best = null;
  for (const offer of offers ?? []) {
    if (!best || offer.bytes < best.bytes) best = offer;
  }
  return best?.id ?? "";
}

/** How far a download has come, from 0 to 1. */
export function downloaded(progress) {
  if (!progress?.total) return 0;
  return Math.min(1, Math.max(0, progress.done / progress.total));
}

/** "3.1 of 8.3 GB": how far a download has come, in words. */
export function downloadLine(progress) {
  const total = Number(progress?.total ?? 0);
  const done = Math.min(Number(progress?.done ?? 0), total);
  return `${(done / 1e9).toFixed(1)} of ${formatSize(total)}`;
}

/** How often the page asks whether a new version is out, while it stays open. */
export const UPDATE_EVERY = 24 * 60 * 60 * 1000;

/**
 * Whether to show the notice of a new version: when one was found, and the
 * person has not chosen Later for that same version.
 */
export function showsUpdate(update, later) {
  return Boolean(update?.version) && update.version !== later;
}

/** "Rusty Business™ 0.5.0 is ready.": the notice's first line. */
export function updateLine(update) {
  return `Rusty Business™ ${update.version} is ready.`;
}

/**
 * "This is 0.4.0. Download opens Rusty-Business-mac-arm64.dmg in your browser."
 * Where this copy installs new versions itself, it names Install and restart
 * first.
 */
export function updateDetail(update) {
  const download = `Download opens ${update.file} in your browser.`;
  if (update.install) {
    return `This is ${update.current}. Install and restart puts ${update.version} in place of this copy and opens it. ${download}`;
  }
  return `This is ${update.current}. ${download}`;
}

/** The notice's first button where this copy installs new versions itself. */
export function installButton(installing) {
  return installing ? "Installing..." : "Install and restart";
}

/**
 * What the Check for updates button found: the new version, or that this one,
 * `current`, is the newest.
 */
export function checkedLine(update, current) {
  if (update?.version) return updateLine(update);
  return current ? `Rusty Business™ ${current} is the newest version.` : "This is the newest version.";
}

/**
 * What the model is told before a chat: what it remembers about the person,
 * and, in a project, the project's name, instructions, and memory. Empty when
 * there is nothing to tell.
 */
export function systemPrompt(memory, project) {
  const parts = [];
  const section = (heading, text) => {
    const body = String(text ?? "").trim();
    if (body) parts.push(`${heading}:\n<memory>\n${body}\n</memory>`);
  };
  section("What you remember about the user", memory);
  if (project) {
    parts.push(`This conversation is part of the user's "${project.name}" project.`);
    const instructions = String(project.instructions ?? "").trim();
    if (instructions) parts.push(`<project_instructions>\n${instructions}\n</project_instructions>`);
    section("What you remember about this project", project.memory);
  }
  if (!parts.length) return "";
  return [
    "You have a long-term memory. Use what you remember naturally, without announcing it. When the user asks you to remember something, acknowledge it briefly.",
    ...parts,
  ].join("\n\n");
}

/**
 * The request that asks the model what, in the person's latest message, is
 * worth remembering. It answers with JSON alone.
 */
export function memoryRequest(message, memory, project) {
  const scopes = project
    ? `The chat is part of the "${project.name}" project. Use "project" for facts that only matter to it, and "user" for facts about the user in general.`
    : 'Use "user" for every fact.';
  const known = [memory, project?.memory].map((text) => String(text ?? "").trim()).filter(Boolean).join("\n");
  const system = [
    "You keep a chat assistant's long-term memory about the user. Read the user's message and list new facts worth remembering in later chats.",
    "Save a fact when the user asks you to remember something, or shares a lasting detail about themselves, their preferences, their work, or their plans. Do not save questions, one-off requests, temporary details, or anything already remembered. Most messages hold nothing worth saving, so an empty list is the usual answer.",
    'Write each fact as a short sentence, like "Lives in Denver". Answer with JSON only, in this shape: {"memories":[{"content":"...","scope":"user"}]}',
    scopes,
    known ? `Already remembered:\n<memory>\n${known}\n</memory>` : "",
  ]
    .filter(Boolean)
    .join("\n\n");
  return [
    { role: "system", content: system },
    { role: "user", content: String(message ?? "") },
  ];
}

/**
 * The facts in the model's answer to memoryRequest, split by where they go.
 * An answer that is not the JSON asked for gives none: a small model that
 * strays saves nothing rather than something wrong.
 */
export function parseFacts(answer, inProject) {
  const facts = { user: [], project: [] };
  const text = String(answer ?? "");
  const start = text.indexOf("{");
  const end = text.lastIndexOf("}");
  if (start < 0 || end <= start) return facts;
  let parsed;
  try {
    parsed = JSON.parse(text.slice(start, end + 1));
  } catch {
    return facts;
  }
  const list = Array.isArray(parsed?.memories) ? parsed.memories : [];
  for (const entry of list.slice(0, 5)) {
    const content = typeof entry?.content === "string" ? entry.content.trim() : "";
    if (!content) continue;
    if (inProject && entry.scope === "project") facts.project.push(content);
    else facts.user.push(content);
  }
  return facts;
}

/**
 * The side's lists: each project's chats, the pinned chats, and the rest by
 * age. A chat in a project that no longer exists counts as in none. Each
 * list keeps the order given, which is newest first.
 */
export function arrangeSessions(sessions, projects, now = Date.now()) {
  const known = new Set((projects ?? []).map((project) => project.id));
  const byProject = {};
  for (const project of projects ?? []) byProject[project.id] = [];
  const pinned = [];
  const ages = [
    { label: "Today", items: [] },
    { label: "Previous 7 days", items: [] },
    { label: "Previous 30 days", items: [] },
    { label: "Older", items: [] },
  ];
  const today = new Date(now);
  const startOfToday = new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime();
  for (const entry of sessions ?? []) {
    if (entry.project && known.has(entry.project)) byProject[entry.project].push(entry);
    else if (entry.pinned) pinned.push(entry);
    else {
      const days = (startOfToday - entry.updatedAt) / 86_400_000;
      const age = entry.updatedAt >= startOfToday ? 0 : days <= 7 ? 1 : days <= 30 ? 2 : 3;
      ages[age].items.push(entry);
    }
  }
  return { byProject, pinned, ages: ages.filter((age) => age.items.length) };
}

/** "Good morning", "Good afternoon", or "Good evening", by the hour. */
export function greeting(hour) {
  if (hour >= 5 && hour < 12) return "Good morning";
  if (hour >= 12 && hour < 17) return "Good afternoon";
  return "Good evening";
}

// ---------------------------------------------------------------------------
// A project's folder: the tools the model can use in it
// ---------------------------------------------------------------------------

/** Tools that change files, which run only after the person says yes. */
export const WRITE_TOOLS = ["write", "edit"];
/** Tools that work in a project's folder. */
export const FOLDER_TOOLS = ["list", "read", "search", ...WRITE_TOOLS];
/** The tool that searches the web, offered only while Settings allows it. */
export const WEB_TOOL = "web_search";
const TOOLS = [...FOLDER_TOOLS, WEB_TOOL];
/** Steps the model may take for one message before it has to answer. */
export const TOOL_STEPS = 16;

/** What the model is told about the folder and how to work in it. */
export function workspacePrompt(project, overview) {
  const name = String(project?.folder ?? "").split("/").filter(Boolean).pop() ?? "the folder";
  return [
    `This project has a folder of files, "${name}", that you can work in. Its top levels:`,
    `<folder>\n${String(overview ?? "").trim()}\n</folder>`,
    "To use a tool, end your message with exactly one tool block and nothing after it, then stop and wait for the result:",
    '```tool\n{"tool": "read", "path": "src/app.js"}\n```',
    "The tools, with paths relative to the folder:",
    '- {"tool": "list", "path": "src"}: the files and folders in a folder.',
    '- {"tool": "read", "path": "src/app.js", "from": 1, "to": 300}: a file\'s lines, numbered. from and to are optional.',
    '- {"tool": "search", "text": "createUser", "path": "src"}: lines that contain the text. path is optional.',
    '- {"tool": "edit", "path": "src/app.js", "find": "exact old text", "replace": "new text"}: changes text that appears exactly once in the file. Read the file first and copy the old text exactly, without line numbers.',
    '- {"tool": "write", "path": "src/new.js", "content": "the whole file"}: makes a file, or replaces all of one.',
    "When the user asks you to make, add, or change something, do it in the folder with these tools; never just show the code for them to copy. Start by listing or reading the files that matter, then write or edit.",
    "The user approves each edit and write before it happens, and may decline. Look before you change: read the files that matter instead of guessing. Use one tool per message. When you have what you need, answer normally with no tool block.",
  ].join("\n\n");
}

/** Told before the tools, when the folder's prompt does not already say how to call one. */
const TOOL_FORMAT = [
  "To use a tool, end your message with exactly one tool block and nothing after it, then stop and wait for the result:",
  '```tool\n{"tool": "web_search", "query": "plumbers in Jacksonville, FL"}\n```',
];

/**
 * What the model is told about searching the web. With a folder, the folder's
 * prompt has already said how to call a tool.
 */
export function webPrompt(today, withFolder = false) {
  return [
    ...(withFolder ? [] : TOOL_FORMAT),
    `You can search the web. Today is ${today}.`,
    '- {"tool": "web_search", "query": "plumbers in Jacksonville, FL"}: the top results, each with its title, address, and a few lines from the page.',
    "Search when the answer depends on the world outside this chat: businesses and places near somewhere, news, prices, opening hours, or anything that may have changed since you learned it. Do not search for what you already know well.",
    "Write searches the way a person types them. Search again with other words if the first results miss. Answer from what the results say, name the places you found with their web addresses, and say when the results do not settle it. When you have what you need, answer normally with no tool block.",
  ].join("\n\n");
}

/** Said to a model that showed code for the folder instead of using its tools. */
export const WORK_NUDGE =
  "You showed the code instead of making the change. Do the work in the folder with the tools: start with one tool block, such as a list or a read, and nothing after it.";

/** A reply that shows code without a tool block: work described, not done. */
export function describesWork(text) {
  const source = String(text ?? "");
  return /(^|\n)[ \t]*(```|~~~)/.test(source) && !/```tool/.test(source);
}

/** The tool block at the end of a reply, if any, with the text before it. */
export function parseToolCall(text) {
  const source = String(text ?? "");
  // The closing fence stands on a line of its own, so a fence inside the
  // JSON, such as in a README the model writes, stays part of the call.
  const match = /```tool[^\n]*\n([\s\S]*?)\n[ \t]*```[ \t]*(?=\n|$)/.exec(source) ?? plainToolFence(source);
  if (!match) return null;
  const call = readCall(match[1]);
  if (call === undefined) {
    return { tool: "", args: {}, before: source.slice(0, match.index).trim(), error: "The tool block was not valid JSON." };
  }
  if (!call || typeof call !== "object" || !TOOLS.includes(call.tool)) {
    return { tool: "", args: {}, before: source.slice(0, match.index).trim(), error: `There is no tool called ${call?.tool ?? "that"}.` };
  }
  const { tool, ...args } = call;
  return { tool, args, before: source.slice(0, match.index).trim() };
}

/**
 * A tool block's JSON, or undefined when it is not JSON. Line breaks and tabs
 * a model writes raw inside a string, as small models do with code, are read
 * as the escapes it meant.
 */
function readCall(body) {
  const text = String(body ?? "").trim();
  try {
    return JSON.parse(text);
  } catch {
    let fixed = "";
    let inString = false;
    let escaped = false;
    for (const char of text) {
      if (inString && !escaped && char === "\n") fixed += "\\n";
      else if (inString && !escaped && char === "\r") fixed += "\\r";
      else if (inString && !escaped && char === "\t") fixed += "\\t";
      else fixed += char;
      if (escaped) escaped = false;
      else if (char === "\\") escaped = inString;
      else if (char === '"') inString = !inString;
    }
    try {
      return JSON.parse(fixed);
    } catch {
      return undefined;
    }
  }
}

/** Whether a fence's body is meant as a tool call, valid JSON or not. */
function looksLikeCall(body) {
  return /^\s*\{\s*"tool"\s*:/.test(body);
}

/**
 * A tool call some models put in a plain or json fence instead of a tool
 * one: the first such fence that holds a call to a tool the app has.
 */
function plainToolFence(source) {
  for (const found of source.matchAll(/```(?:json)?[ \t]*\n([\s\S]*?)\n[ \t]*```[ \t]*(?=\n|$)/g)) {
    if (looksLikeCall(found[1])) return found;
  }
  return null;
}

/** A reply's text without the plain or json fences that hold tool calls. */
export function withoutToolFences(text) {
  return String(text ?? "").replace(/```(?:json)?[ \t]*\n([\s\S]*?)\n[ \t]*```[ \t]*(?=\n|$)/g, (whole, body) =>
    looksLikeCall(body) ? "" : whole,
  );
}

/** The tool a bare set of arguments points to, from the keys it has. */
function toolFor(args) {
  if (typeof args.tool === "string") return args.tool;
  if ("query" in args) return WEB_TOOL;
  if ("find" in args && "replace" in args) return "edit";
  if ("content" in args) return "write";
  if ("text" in args) return "search";
  if ("path" in args) return "from" in args || "to" in args || /\.[\w]+$/.test(args.path) ? "read" : "list";
  return "";
}

/**
 * The tool call in a reply. A model trained on its own tool format, such as
 * gpt-oss, may answer with nothing and leave the call's arguments at the end
 * of its thinking instead of in a tool block; that call is read from there,
 * and given back as a tool block so the chat's history shows it.
 */
export function findToolCall(answer, thinking) {
  const found = parseToolCall(answer);
  if (found || shownReply(answer)) return found ? { ...found, block: "" } : null;
  const inThinking = parseToolCall(thinking);
  if (inThinking && !inThinking.error) return { ...inThinking, before: "", block: toolBlock(inThinking) };
  const tail = /(\{[^{}]*\})\s*$/.exec(String(thinking ?? ""));
  if (!tail) return null;
  let args;
  try {
    args = JSON.parse(tail[1]);
  } catch {
    return null;
  }
  const tool = toolFor(args);
  if (!TOOLS.includes(tool)) return null;
  const { tool: _named, ...rest } = args;
  const call = { tool, args: rest, before: "" };
  return { ...call, block: toolBlock(call) };
}

/** A call written out as the tool block the model is asked for. */
export function toolBlock(call) {
  return "```tool\n" + JSON.stringify({ tool: call.tool, ...call.args }) + "\n```";
}

/**
 * A reply's words without the tool block it ends with, including one still
 * streaming in. A tool block with words after it, such as an example in an
 * answer about the format, stays.
 */
export function shownReply(text) {
  const source = String(text ?? "");
  const last = [...source.matchAll(/(?:^|\n)[ \t]*```tool/g)].at(-1);
  if (!last) return source.trim();
  const rest = source.slice(last.index);
  const closed = /```tool[^\n]*\n[\s\S]*?\n[ \t]*```[ \t]*(?=\n|$)/.exec(rest);
  if (closed && rest.slice(closed.index + closed[0].length).trim()) return source.trim();
  return source.slice(0, last.index).trim();
}

/** "Read src/app.js": a step, in a few words. */
export function toolLabel(call) {
  const args = call?.args ?? {};
  const path = args.path || ".";
  switch (call?.tool) {
    case "list":
      return `Listed ${path}`;
    case "read":
      return args.from ? `Read ${path}:${args.from}-${args.to ?? ""}`.replace(/-$/, "") : `Read ${path}`;
    case "search":
      return `Searched for "${args.text ?? ""}"${args.path ? ` in ${args.path}` : ""}`;
    case "edit":
      return `Edit ${path}`;
    case "write":
      return `Write ${path}`;
    case WEB_TOOL:
      return `Searched the web for "${args.query ?? ""}"`;
    default:
      return "A tool the app does not have";
  }
}

/** What a step found, as the message that goes back to the model. */
export function toolResult(call, output, failed = false) {
  const tag = failed ? "tool_error" : "tool_result";
  return `<${tag} tool="${call?.tool ?? ""}">\n${String(output ?? "").trim()}\n</${tag}>`;
}

/** A change the model asks to make, as lines marked "-" (gone) and "+" (new). */
export function changeLines(call) {
  const args = call?.args ?? {};
  const split = (text) => String(text ?? "").replace(/\n$/, "").split("\n");
  if (call?.tool === "edit") {
    return [...split(args.find).map((text) => ({ kind: "gone", text })), ...split(args.replace).map((text) => ({ kind: "new", text }))];
  }
  if (call?.tool === "write") return split(args.content).map((text) => ({ kind: "new", text }));
  return [];
}

// ---------------------------------------------------------------------------
// Files attached to a message
// ---------------------------------------------------------------------------

/** A message's words, with the text of each file attached to it first. */
export function withAttachments(turn) {
  const text = String(turn?.content ?? "").trim();
  const files = (turn?.attachments ?? []).filter((file) => file?.text);
  if (!files.length) return text;
  const blocks = files.map((file) => {
    const cut = file.cut ? `\n(The file goes on; this is the first ${formatCount(file.text.length)} characters of ${formatCount(file.chars)}.)` : "";
    return `<attachment name="${String(file.name).replace(/"/g, "'")}">\n${file.text}${cut}\n</attachment>`;
  });
  return [...blocks, text || "The user attached the files above."].join("\n\n");
}

/**
 * Roughly how many tokens files take, at about 3.5 characters a token: close
 * enough to warn before a model's window overflows.
 */
export function attachmentTokens(files) {
  return Math.ceil((files ?? []).reduce((sum, file) => sum + String(file?.text ?? "").length, 0) / 3.5);
}

/** "PDF · 12K characters": a file's label in the chat. */
export function attachmentLine(file) {
  if (file?.picture) return file.width && file.height ? `Picture · ${file.width} × ${file.height}` : "Picture";
  const size = Number(file?.chars ?? 0);
  const amount = size >= 1000 ? `${Math.round(size / 1000)}K characters` : `${size} characters`;
  return `${file?.kind ?? "File"} · ${amount}${file?.cut ? ", cut short" : ""}`;
}

/** The line under the WAN gate's switch. */
export function gateLine(open) {
  return open
    ? "Gate on. The app may go online to check for updates, download models, start the stack, and ask the outside engines you add."
    : "Gate off. Internet features are paused.";
}

/** The names of the model makers picked, in the list's order. */
export function pickedMakers(makers) {
  return (makers ?? []).filter((maker) => maker.picked).map((maker) => maker.name);
}

/**
 * The makers picked once `name` is added (`on`) or taken away, in the list's
 * order. The last one picked stays: at least one maker is always picked.
 */
export function withMaker(makers, name, on) {
  const picked = (makers ?? []).filter((maker) => (maker.name === name ? on : maker.picked)).map((maker) => maker.name);
  return picked.length ? picked : pickedMakers(makers);
}

/** Whether a maker can be taken away: it is picked, and not the only one. */
export function canRemove(makers, name) {
  const picked = pickedMakers(makers);
  return picked.includes(name) && picked.length > 1;
}

// Brad, 2026-11-25: "put in the country of origin and it's filterable", so
// the "user can easily see what is us and what is not". Then, 2026-11-28, the
// filter is "US / not US + each (Recommended)". Rust says where each maker is
// based (`engine.rs`); the page shows it beside the maker and filters by it.

/** The country the United States filter keeps. */
export const UNITED_STATES = "United States";

/**
 * The filters the makers' countries offer: every maker, the United States,
 * everywhere else, and each other country once, in the list's order. A list
 * with makers from one country only needs no filter, and gets none.
 */
export function countryChoices(makers) {
  const countries = [...new Set((makers ?? []).map((maker) => maker.country).filter(Boolean))];
  if (countries.length < 2) return [];
  return [
    { key: "all", label: "Everywhere" },
    ...(countries.includes(UNITED_STATES) ? [{ key: "us", label: UNITED_STATES }, { key: "not-us", label: "Not the United States" }] : []),
    ...countries.filter((country) => country !== UNITED_STATES).map((country) => ({ key: country, label: country })),
  ];
}

/** Whether a maker passes the country filter `key` ("all" when unset). */
export function inCountry(maker, key) {
  const country = maker?.country ?? "";
  if (!key || key === "all") return true;
  if (key === "us") return country === UNITED_STATES;
  if (key === "not-us") return country !== UNITED_STATES;
  return country === key;
}

/** The makers that pass the country filter `key`, in the list's order. */
export function makersIn(makers, key) {
  return (makers ?? []).filter((maker) => inCountry(maker, key));
}

/** The offers whose maker passes the country filter `key`. */
export function offersIn(offers, makers, key) {
  const shown = new Set(makersIn(makers, key).map((maker) => maker.name));
  return (offers ?? []).filter((offer) => !key || key === "all" || shown.has(offer.maker));
}

/** "MIT · on this computer", "Apache 2.0 · 15.4 GB", or why it cannot download. */
export function listedLine(model) {
  if (model.onDisk && model.unseen) return `${model.license} · on this computer, not listed by the engine`;
  if (model.onDisk) return `${model.license} · ${model.remote ? "on the LAN server" : "on this computer"}`;
  if (model.nextStep) return `${model.license} · a next step, under Next-step models`;
  if (model.offer) return `${model.license} · ${model.remote ? "about " : ""}${formatSize(model.offer.bytes)}`;
  return `${model.license} · no download for this computer`;
}

// Brad, 2026-12-01: "I want RB to add some "next step" models, in app it
// would show "you are missing the following capabilities to run this" and pick
// the next 10, us first but not exclusive". Rust lists the ten, with what this
// computer is missing to run each; a next step is never a first download.

/** The makers the first run offers to show: those with a first model. */
export function firstRunMakers(makers) {
  return (makers ?? []).filter((maker) => (maker.models ?? []).some((entry) => !entry.nextStep));
}

/** Under a next-step model: "OpenAI · Apache 2.0 · 63.4 GB", and whether it is here. */
export function nextStepLine(next) {
  const size = next.bytes ? ` · ${formatSize(next.bytes)}` : "";
  const place = next.onDisk ? " · on this computer" : "";
  return `${next.maker} · ${next.license}${size}${place}`;
}

/**
 * Under a model on the Installers page: the line Settings gives it, and, for
 * a model on this computer whose maker is not added, that it shows once its
 * maker is.
 */
export function installLine(maker, model) {
  const line = listedLine(model);
  return model.onDisk && !maker.picked ? `${line}, shown once ${maker.name} is added` : line;
}

// "I should be able to deactivate and uninstall a model." A model switched
// off stays where it is, but is left out of the models a question goes to,
// out of grading, and out of every comparison. Rust keeps the ids switched
// off, `off` here.

/** The models switched on, in the list's order. */
export function switchedOn(models, off) {
  const away = new Set(off ?? []);
  return (models ?? []).filter((entry) => !away.has(entry.id));
}

// "why can't I pick the 2 missing but installed models?" A question goes
// only to a model the engine lists. The app uses an engine that is already
// answering as it is, so one started earlier, by another copy of the app or
// by hand, can list fewer models than this computer holds. The app says so,
// and never stops an engine it did not start.

/**
 * The models on this computer, switched on, that the engine answering does
 * not list. None for a LAN server, whose models are not on this computer,
 * and none while no engine answers.
 */
export function unseenModels(engine, off) {
  if (!engine?.reachable || engine.remote) return [];
  return switchedOn(engine.unseen, off);
}

/** Beside the models that can be asked: how many more the engine leaves out. */
export function unseenShort(engine, off) {
  const count = unseenModels(engine, off).length;
  if (!count) return "";
  return count === 1 ? "1 more is not listed by the engine" : `${count} more are not listed by the engine`;
}

/**
 * Under the engine's line: which models it leaves out, and what to do. An
 * engine this window did not start is left running, so the way to a fresh
 * one is to stop that one first.
 */
export function unseenLine(engine, off, address) {
  const names = unseenModels(engine, off).map((entry) => entry.name);
  if (!names.length) return "";
  const one = new Set(names).size === 1;
  const held = `${namesLine(names)} ${one ? "is" : "are"} on this computer, but the engine at ${address} does not list ${one ? "it" : "them"}.`;
  if (engine.ours) return `${held} Quit the app and open it again.`;
  return `${held} This window did not start that engine. Quit any other copy of the app, stop any engine you started yourself, then press Check again, and this window starts its own.`;
}

/**
 * True when an engine on this computer answers and this window did not start
 * it. The footer says so in a quiet line.
 */
export function startedElsewhere(engine) {
  return Boolean(engine?.reachable) && !engine.remote && engine.ours === false;
}

/**
 * The makers, with each model the engine leaves out marked `unseen`, so its
 * row in Settings and on the Installers page says so.
 */
export function markUnseen(makers, engine) {
  const names = new Set(unseenModels(engine, []).map((entry) => entry.name));
  if (!names.size) return makers ?? [];
  return (makers ?? []).map((maker) => ({
    ...maker,
    models: maker.models.map((entry) => (names.has(entry.name) ? { ...entry, unseen: true } : entry)),
  }));
}

/** True when none of a model's ids is switched off. */
export function isOn(ids, off) {
  const away = new Set(off ?? []);
  return !(ids ?? []).some((id) => away.has(id));
}

/** Under a model in Settings: its line, and that it is switched off. */
export function modelLine(model, off) {
  const line = listedLine(model);
  return model.ids?.length && !isOn(model.ids, off) ? `${line}, switched off` : line;
}

/**
 * The question before Uninstall moves a model: "Move Phi-4 to the Trash?",
 * and, where models sit in the Hugging Face cache, that other apps that read
 * the cache lose it too. `place` is where Rust says it goes.
 */
export function uninstallAsk(name, place) {
  const ask = `Move ${name} to ${place?.trash || "the Trash"}?`;
  return place?.sharedCache ? `${ask} Other apps that use the Hugging Face cache lose it too.` : ask;
}

/** After Uninstall: "Phi-4 is in the Trash." */
export function uninstalledLine(name, place) {
  return `${name} is in ${place?.trash || "the Trash"}.`;
}

/**
 * True when the app can install an engine itself and has none of its own: on
 * Windows, in a copy that carries none, before one is installed. The footer
 * then offers it in one click. `status` is what Rust says of the install.
 */
export function offersEngineInstall(status) {
  return Boolean(status?.supported) && !status.carried && !status.installed;
}

/** The line under the engine's name on the Installers page. */
export function engineInstallLine(status) {
  if (!status) return "";
  if (status.carried) return "Came with the app";
  if (status.installed) return "Installed";
  return `${(Number(status.bytes ?? 0) / 1e6).toFixed(1)} MB, not installed`;
}

/** The footer's button: "Install the engine (38.9 MB)". */
export function engineInstallButton(status) {
  return `Install the engine (${(Number(status?.bytes ?? 0) / 1e6).toFixed(1)} MB)`;
}

/**
 * The starts of the model ids that name an outside engine's models: Grok's,
 * asked at xAI, GPT's, asked at OpenAI, Claude's, asked at Anthropic, and
 * Gemini's, asked at Google.
 */
export const OUTSIDE_PREFIXES = ["xai:", "openai:", "anthropic:", "google:"];

/** True for a model asked outside this computer. */
export function isOutside(id) {
  const text = String(id ?? "");
  return OUTSIDE_PREFIXES.some((prefix) => text.startsWith(prefix));
}

/**
 * Under a model's name on its chip: "Microsoft · 16K", or "xAI · online · 256K"
 * for one asked outside this computer, which leaves out a window not known.
 */
export function chipDetail(entry) {
  const parts = [entry.maker];
  if (isOutside(entry.id)) parts.push("online");
  if (entry.context) parts.push(formatWindow(entry.context));
  return parts.join(" · ");
}

/**
 * True when what was typed reads as a path to a file, as /, ~/, C:\, or \\
 * would start one. Anything else, such as a key pasted where the path goes,
 * is cleared from the box once Rust refuses it, so it does not stay on screen.
 */
export function looksLikePath(text) {
  return /^(?:\/|~[\/\\]|[A-Za-z]:[\/\\]|\\\\)/.test(String(text ?? "").trim());
}

/** "Grok's models: Grok 4.7 and Grok 4.7 Fast.", or that none is found yet. */
export function outsideModelsLine(status) {
  const names = (status?.models ?? []).map((entry) => entry.name);
  if (!names.length) return status?.name ? `No ${status.name} models found yet.` : "No models found yet.";
  return `${status.name}'s models: ${namesLine(names)}.`;
}

// Grading: once every answer to a question is in, one model grades each and
// sums them up.

/** The answers a round's grade numbers, in order: each answer with words in it. */
export function gradedAnswers(round) {
  return (round?.answers ?? []).filter((turn) => turn.role === "assistant" && String(turn.content ?? "").trim());
}

/** True when a round has answers from several models to grade, and no grade yet. */
export function canGrade(round) {
  return Boolean(round) && !round.grade && gradedAnswers(round).length > 1;
}

/** What the grader is told, before the question and the answers. */
export const GRADE_INSTRUCTIONS = [
  "You grade answers to one question. The answers are numbered, and the names of the models that wrote them are left out.",
  "For each answer, write one line: Answer, its number, a colon, a letter grade from A to F, a period, and one short sentence on why. For example: Answer 1: B. Right, but it leaves out the second step.",
  "Then write Summary, a colon, and a short summary: what the answers agree on, where they differ, and which is best.",
  "An answer that ends in [cut to fit] went on longer; grade what is shown.",
].join(" ");

/** What ends an answer cut short to fit the grader's window. */
export const CUT_MARK = "[cut to fit]";

// Tokens kept free in the grader's window, for its instructions and its reply.
const GRADE_RESERVE = 5120;
// Characters to a token, counted low so an answer cut to fit does fit.
const CHARS_PER_TOKEN = 3;
// The fewest characters of an answer the grader always reads.
const GRADE_FLOOR = 600;

/**
 * The characters of each answer the grader can read: all of each when its
 * window is not known, or an even share of the room the question leaves.
 */
export function answerRoom(count, context, asked = 0) {
  if (!context || !count) return Infinity;
  const room = Math.floor(((context - GRADE_RESERVE) * CHARS_PER_TOKEN - asked) / count);
  return Math.max(GRADE_FLOOR, room);
}

function cutToFit(text, room) {
  const characters = Array.from(text);
  if (characters.length <= room) return text;
  return `${characters.slice(0, room).join("").trimEnd()}\n${CUT_MARK}`;
}

/**
 * What the grader is sent: the question and each answer, numbered. Only the
 * answers' words are given, so no model's name reaches the grader, and each
 * answer is cut to fit the grader's window, `context`.
 */
export function gradeMessages(question, answers, context) {
  const asked = String(question ?? "").trim();
  const texts = (answers ?? []).map((text) => String(text ?? "").trim());
  const room = answerRoom(texts.length, context, asked.length);
  const parts = [`Question:\n${asked}`, ...texts.map((text, index) => `Answer ${index + 1}:\n${cutToFit(text, room)}`)];
  return [
    { role: "system", content: GRADE_INSTRUCTIONS },
    { role: "user", content: parts.join("\n\n") },
  ];
}

// "Answer 2: B. Why.", with or without bold, a bullet, a list number, or the
// word Grade. The letter is a capital, so "Answer 1: a clear one" is not read
// as an A, and "Answer 1: Accurate" is not read as one either.
const GRADE_LINE = /^(?:[-•*]\s*|\d+[.)]\s+)?(?:[Aa]nswer|ANSWER)\s+#?(\d+)\s*[:.()\-–—]?\s*(?:(?:[Gg]rade|GRADE)\s*:?\s*)?([A-F][+-]?)(?![A-Za-z0-9])[\s.:,)\-–—]*(.*)$/;
const SUMMARY_LINE = /^(?:#+\s*)?(?:[Ss]ummary|SUMMARY)\b\s*[:.\-–—]?\s*(.*)$/;

/**
 * The grader's reply, read: a grade and its reason for each of `count`
 * answers, null where none was given, and the summary. Everything after the
 * Summary line is the summary. A reply with no Summary line keeps whatever is
 * not a grade as its summary, so nothing the grader said is lost.
 */
export function parseGrades(text, count) {
  const grades = Array.from({ length: Math.max(0, count ?? 0) }, () => null);
  const summary = [];
  const other = [];
  let summed = false;
  for (const raw of String(text ?? "").split("\n")) {
    const line = raw.replace(/\*\*|__/g, "").trim();
    if (summed) {
      summary.push(line);
      continue;
    }
    const graded = GRADE_LINE.exec(line);
    if (graded) {
      const at = Number(graded[1]) - 1;
      // The first grade given an answer stands; a number with no answer is left out.
      if (at >= 0 && at < grades.length && !grades[at]) grades[at] = { letter: graded[2], why: graded[3].trim() };
      continue;
    }
    const heading = SUMMARY_LINE.exec(line);
    if (heading) {
      summed = true;
      summary.push(heading[1]);
    } else {
      other.push(line);
    }
  }
  const said = (summed ? summary : other).join("\n").replace(/\n{3,}/g, "\n\n").trim();
  return { grades, summary: said, summed };
}

/**
 * A round's grades, one for each of its answers in order (null for an answer
 * not graded), and its summary. While the grade is still arriving, the
 * summary shows once its Summary line has come. `nameOf` gives a model's
 * name, so where the grader wrote "Answer 2", the page shows
 * "Answer 2 (gpt-oss 20B)".
 */
export function roundGrades(round, nameOf) {
  const answers = round?.answers ?? [];
  if (!round?.grade) return { grades: answers.map(() => null), summary: "" };
  const graded = gradedAnswers(round);
  const read = parseGrades(round.grade.content, graded.length);
  const named = (text) => nameAnswers(text, graded, nameOf);
  const summary = round.grade.pending && !read.summed ? "" : named(read.summary);
  const grades = answers.map((turn) => {
    const grade = read.grades[graded.indexOf(turn)];
    return grade ? { ...grade, why: named(grade.why) } : null;
  });
  return { grades, summary };
}

// "Answer 2", not yet followed by a name in brackets.
const ANSWER_NUMBER = /\b(?:[Aa]nswer|ANSWER)\s+#?(\d+)\b(?!\s*\()/g;

/**
 * The grader's words, with each answer's number followed by the name of the
 * model that wrote it. The grader never had the names; only the page adds
 * them, once the grade is in. A number with no answer is left as it is.
 */
export function nameAnswers(text, graded, nameOf) {
  if (!nameOf) return text;
  return String(text ?? "").replace(ANSWER_NUMBER, (whole, number) => {
    const turn = graded[Number(number) - 1];
    const name = turn ? nameOf(turn.model) : "";
    return name ? `${whole} (${name})` : whole;
  });
}

/**
 * The model that grades, of the models on hand: the one picked in Settings,
 * `saved`, or, until one is picked, the first outside engine's first model, in
 * the order the Installers page lists them. "" picked means no grading. Null
 * when no model grades.
 */
export function graderFor(saved, models) {
  const list = models ?? [];
  if (saved === null || saved === undefined) return list.find((entry) => isOutside(entry.id)) ?? null;
  return list.find((entry) => entry.id === saved) ?? null;
}

/** "Grok 4.7 grades the answers once all are in." */
export function gradesLine(grader) {
  return `${grader.name} grades the answers once all are in.`;
}

// Brad, 2026-11-22: "the reader should choose the viewport position."
//
// While answers come in, the chat's view is in one of three states:
// "start" follows the newest line until the question reaches the top, then
// holds; "end" follows the newest line; "stay" never moves. A question sent
// begins in "start". The reader changes it by scrolling: up, or anywhere
// short of the end, is "stay"; down to the end is "end".
export const VIEW_START = "start";
export const VIEW_END = "end";
export const VIEW_STAY = "stay";

// How close to the end, in pixels, still counts as at the end.
export const END_SLACK = 16;

/**
 * The view's state once the reader may have scrolled. `was` is where the
 * view stood when the app last looked, and `pane` the scrolling box now
 * (`scrollTop`, `scrollHeight`, and `clientHeight`). A view the page pulled
 * up because the chat got shorter is not the reader's move.
 */
export function viewAfterMove(mode, was, pane) {
  const moved = pane.scrollTop - was;
  const fromEnd = pane.scrollHeight - pane.scrollTop - pane.clientHeight;
  if (Math.abs(moved) < 1) return mode;
  if (moved < 0 && fromEnd <= 1) return mode;
  if (moved > 0 && fromEnd <= END_SLACK) return VIEW_END;
  return VIEW_STAY;
}

/**
 * Where to move the view, or null to leave it. `box` is the part being
 * answered, `top` and `bottom` measured from the start of the chat. The view
 * only ever moves down, so it never takes back a line the reader has.
 */
export function viewTarget(mode, pane, box) {
  const end = Math.max(0, pane.scrollHeight - pane.clientHeight);
  let target = null;
  if (mode === VIEW_END) target = end;
  else if (mode === VIEW_START && box) target = Math.min(end, box.bottom - pane.clientHeight, box.top);
  return target !== null && target > pane.scrollTop + 0.5 ? target : null;
}

/**
 * The answers open wide once the reader clicks one. `wide` holds the answers
 * open now, and `answers` is the round the clicked one sits in. Opening an
 * answer closes any other in its round, and a second click closes it, back to
 * side by side. Nothing else changes, and nothing is saved.
 */
export function withWide(wide, answers, turn) {
  const next = new Set([...wide].filter((open) => !answers.includes(open)));
  if (!wide.has(turn)) next.add(turn);
  return next;
}

/**
 * An answer's rating after a click on up or down: the same one again takes it
 * back. Brad, 2026-11-20: "I should be able to rate answers".
 */
export function withRating(turn, rating, now = Date.now()) {
  return { rating: turn.rating === rating ? undefined : rating, votedAt: now };
}

/**
 * Whether the best of a question's answers can be picked: every answer is in,
 * and two or more of them have words.
 */
export function canPickBest(round) {
  const answers = (round?.answers ?? []).filter((turn) => turn.role === "assistant");
  if (answers.some((turn) => turn.pending || turn.waiting)) return false;
  return answers.filter((turn) => String(turn.content ?? "").trim()).length > 1;
}

/**
 * What changes when an answer is voted best: it becomes the round's one best,
 * or, when it already was, the round has none. Each change is a pair of the
 * answer and the fields it gets.
 */
export function bestChanges(answers, turn, now = Date.now()) {
  const pick = turn.best ? null : turn;
  const changes = (answers ?? []).filter((answer) => answer.best && answer !== pick).map((answer) => [answer, { best: undefined }]);
  if (pick) changes.push([pick, { best: true, votedAt: now }]);
  return changes;
}

/**
 * The votes by model, from the questions Rust found votes on, newest first:
 * how often each model was voted best and out of how many questions where a
 * best was picked among its answers, its ups and downs, and the questions it
 * won. Brad, 2026-11-20: "it keeps track of which answers were asked when it
 * got voted the best one."
 */
export function voteTally(rounds) {
  const rows = new Map();
  const row = (model) => {
    if (!rows.has(model)) rows.set(model, { model, best: 0, of: 0, up: 0, down: 0, won: [] });
    return rows.get(model);
  };
  for (const round of rounds ?? []) {
    const answers = round.answers ?? [];
    const picked = answers.some((answer) => answer.best);
    for (const answer of answers) {
      const entry = row(answer.model);
      if (answer.rating === "up") entry.up += 1;
      if (answer.rating === "down") entry.down += 1;
      if (!picked) continue;
      entry.of += 1;
      if (!answer.best) continue;
      entry.best += 1;
      entry.won.push({
        session: round.session,
        title: round.title,
        question: round.question,
        votedAt: round.votedAt,
        over: answers.filter((other) => other !== answer).map((other) => other.model),
      });
    }
  }
  return [...rows.values()]
    .filter((entry) => entry.of || entry.up || entry.down)
    .sort((a, b) => b.best - a.best || b.up - b.down - (a.up - a.down) || a.model.localeCompare(b.model));
}

/** "Best in 3 of 5 questions; 4 up, 1 down": one model's votes in a line. */
export function tallyLine(entry) {
  const parts = [];
  if (entry.of) parts.push(`best in ${entry.best} of ${entry.of} ${entry.of === 1 ? "question" : "questions"}`);
  if (entry.up || entry.down) parts.push(`${entry.up} up, ${entry.down} down`);
  const line = parts.join("; ");
  return line ? line[0].toUpperCase() + line.slice(1) : "";
}
