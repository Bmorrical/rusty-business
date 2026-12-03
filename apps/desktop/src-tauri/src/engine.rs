//! The engine adapter.
//!
//! The app uses an OpenAI-style API to list models and stream chat replies.
//! It connects to MLX on a Mac, llama-server on Windows and Linux, or a
//! configured llama-server on the private network.
//!
//! Three rules live here:
//! - a prompt goes to the configured loopback or private-network engine
//!   with no proxy or redirects;
//! - only models on the list below are offered or accepted;
//! - a model's thinking is separated from its answer, so the window never
//!   shows raw markers.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures_util::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tokio::sync::watch;

use crate::courier::Courier;
use crate::gate::{Gate, LanGate};
use crate::installs::{self, Installs};
use crate::makers::Makers;
use crate::outside::{self, Outside};
use crate::rig::{self, Rig};
use crate::vision;

pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:8080/v1";
pub(crate) const DEFAULT_MAX_TOKENS: u32 = 4096;

// ---------------------------------------------------------------------------
// Where the engine is
// ---------------------------------------------------------------------------

/// The engine's address: `RUSTY_ENGINE_URL` when set, the default otherwise.
pub fn base_url() -> Result<String, String> {
    let raw = std::env::var("RUSTY_ENGINE_URL").unwrap_or_else(|_| DEFAULT_BASE_URL.to_string());
    checked_base_url(&raw)
}

/// Accepts a plain-http address on this computer or on the local network.
/// Loopback (127.x.x.x, ::1), localhost, and RFC 1918 private ranges are allowed:
/// - 10.0.0.0/8 (10.x.x.x)
/// - 172.16.0.0/12 (172.16.x.x through 172.31.x.x)
/// - 192.168.0.0/16 (192.168.x.x)
pub fn checked_base_url(raw: &str) -> Result<String, String> {
    let refusal = || {
        format!(
            "The engine address must be on this computer or your local network (for example {DEFAULT_BASE_URL})."
        )
    };
    let url = reqwest::Url::parse(raw.trim()).map_err(|_| refusal())?;
    if url.scheme() != "http"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(refusal());
    }
    let private = url
        .host_str()
        .and_then(|host| host.parse::<std::net::Ipv4Addr>().ok())
        .is_some_and(|ip| ip.is_private());
    if !loopback(&url) && !private {
        return Err(refusal());
    }
    Ok(url.as_str().trim_end_matches('/').to_string())
}

fn loopback(url: &reqwest::Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    host == "localhost"
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// The base must already have passed the engine address check.
pub(crate) fn is_remote(base: &str) -> bool {
    reqwest::Url::parse(base).is_ok_and(|url| !loopback(&url))
}

pub fn engine_name() -> &'static str {
    engine_name_on(std::env::consts::OS)
}

/// The engine's name on `os`, one of Rust's names for a system ("macos",
/// "windows", "linux"). Taking the system lets the Mac's tests check the
/// words every other system gets.
fn engine_name_on(os: &str) -> &'static str {
    match os {
        "macos" => "MLX",
        "windows" | "linux" => "llama.cpp",
        _ => "Local engine",
    }
}

/// How to start the engine by hand on `os`. Windows and Linux get no hint,
/// and the window shows none: the app starts `llama-server` itself, and no
/// one command would fit every computer, since it needs the app's own models
/// folder.
fn start_hint_on(os: &str) -> &'static str {
    match os {
        "macos" => "mlx_lm.server --port 8080",
        "windows" | "linux" => "",
        _ => "Start an OpenAI-style server on port 8080 of this computer.",
    }
}

pub(crate) fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|error| format!("Could not set up the connection: {error}"))
}

// ---------------------------------------------------------------------------
// Which models are offered
// ---------------------------------------------------------------------------

pub(crate) struct CatalogEntry {
    /// Lowercase text the engine's model id must contain.
    needle: &'static str,
    pub(crate) name: &'static str,
    pub(crate) maker: &'static str,
    pub(crate) license: &'static str,
    pub(crate) context: u32,
    /// True for a model that reads pictures as well as words. It runs on the
    /// picture engine (`vision.rs`), never on the chat engine.
    pub(crate) pictures: bool,
}

/// The allow-list. A model the engine holds that is not here is never shown
/// and never accepted. The first one the engine has is the default. The
/// person picks which makers' models they see (`makers.rs`).
const CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        needle: "phi-4",
        name: "Phi-4",
        maker: "Microsoft",
        license: "MIT",
        context: 16_384,
        pictures: false,
    },
    CatalogEntry {
        needle: "phi-3.5-vision",
        name: "Phi-3.5 Vision",
        maker: "Microsoft",
        license: "MIT",
        context: 131_072,
        pictures: true,
    },
    CatalogEntry {
        needle: "gpt-oss-20b",
        name: "gpt-oss 20B",
        maker: "OpenAI",
        license: "Apache 2.0",
        context: 131_072,
        pictures: false,
    },
    CatalogEntry {
        needle: "nemotron-3.5-lightning",
        name: "Nemotron 3.5 Lightning",
        maker: "NVIDIA",
        license: "OpenMDW 1.1",
        context: 262_144,
        pictures: false,
    },
    CatalogEntry {
        needle: "gemma-4-26b-a4b",
        name: "Gemma 4 26B",
        maker: "Google",
        license: "Apache 2.0",
        context: 262_144,
        pictures: false,
    },
    CatalogEntry {
        needle: "gemma-4-31b",
        name: "Gemma 4 31B",
        maker: "Google",
        license: "Apache 2.0",
        context: 262_144,
        pictures: false,
    },
    CatalogEntry {
        needle: "llama-3.1-8b-instruct",
        name: "Llama 3.1 8B",
        maker: "Meta",
        license: "Llama 3.1 Community License",
        context: 131_072,
        pictures: false,
    },
    CatalogEntry {
        needle: "qwen3.8-27b",
        name: "Qwen3.8 27B",
        maker: "Alibaba",
        license: "Apache 2.0",
        context: 262_144,
        pictures: false,
    },
    CatalogEntry {
        needle: "glm-4.7-flash",
        name: "GLM-4.7 Flash",
        maker: "Z.ai",
        license: "MIT",
        context: 202_752,
        pictures: false,
    },
    CatalogEntry {
        needle: "ministral-3-14b-instruct",
        name: "Ministral 3 14B",
        maker: "Mistral AI",
        license: "Apache 2.0",
        context: 262_144,
        pictures: false,
    },
];

/// The next-step models: ten bigger models for a computer with more memory,
/// makers based in the United States first. Brad, 2026-12-01: "I want RB to
/// add some \"next step\" models, in app it would show \"you are missing the
/// following capabilities to run this\" and pick the next 10, us first but not
/// exclusive". They are on the list like any other model, so one that is on
/// the disk answers in a chat, and `nextsteps.rs` says what each needs.
const NEXT_STEPS: &[CatalogEntry] = &[
    CatalogEntry {
        needle: "gpt-oss-120b",
        name: "gpt-oss 120B",
        maker: "OpenAI",
        license: "Apache 2.0",
        context: 131_072,
        pictures: false,
    },
    CatalogEntry {
        needle: "llama-4-scout",
        name: "Llama 4 Scout",
        maker: "Meta",
        license: "Llama 4 Community License",
        context: 10_485_760,
        pictures: false,
    },
    CatalogEntry {
        needle: "nemotron-3.5-bolt-74b",
        name: "Nemotron 3.5 Bolt 74B",
        maker: "NVIDIA",
        license: "OpenMDW 1.1",
        context: 262_144,
        pictures: false,
    },
    CatalogEntry {
        needle: "nemotron-3.5-super-vl-120b",
        name: "Nemotron 3.5 Super VL 120B",
        maker: "NVIDIA",
        license: "OpenMDW 1.1",
        context: 1_048_576,
        pictures: false,
    },
    CatalogEntry {
        needle: "inkling-2-mini",
        name: "Inkling 2 Mini",
        maker: "Thinking Machines Lab",
        license: "Apache 2.0",
        context: 1_048_576,
        pictures: false,
    },
    CatalogEntry {
        needle: "hermes-4-70b",
        name: "Hermes 4 70B",
        maker: "Nous Research",
        license: "Llama 3.1 Community License",
        context: 131_072,
        pictures: false,
    },
    CatalogEntry {
        needle: "qwen3.8-flash-next",
        name: "Qwen3.8 Flash Next",
        maker: "Alibaba",
        license: "Qwen Community License 1.0",
        context: 262_144,
        pictures: false,
    },
    CatalogEntry {
        needle: "glm-4.5-air",
        name: "GLM-4.5 Air",
        maker: "Z.ai",
        license: "MIT",
        context: 131_072,
        pictures: false,
    },
    CatalogEntry {
        needle: "devstral-2-123b",
        name: "Devstral 2 123B",
        maker: "Mistral AI",
        license: "Modified MIT License",
        context: 262_144,
        pictures: false,
    },
    CatalogEntry {
        needle: "falcon-h1-34b",
        name: "Falcon-H1 34B",
        maker: "TII",
        license: "Falcon LLM License",
        context: 262_144,
        pictures: false,
    },
];

/// Where each maker on the list is based, which the page shows beside it and
/// lets the person filter by. Brad, 2026-11-25: "put in the country of origin
/// and it's filterable", so the "user can easily see what is us and what is
/// not".
const COUNTRIES: &[(&str, &str)] = &[
    ("Microsoft", "United States"),
    ("OpenAI", "United States"),
    ("NVIDIA", "United States"),
    ("Google", "United States"),
    ("Meta", "United States"),
    ("Alibaba", "China"),
    ("Z.ai", "China"),
    ("Mistral AI", "France"),
    ("Thinking Machines Lab", "United States"),
    ("Nous Research", "United States"),
    ("TII", "United Arab Emirates"),
];

/// Where a maker on the list is based, or nothing for a maker not on it.
pub fn country_of(maker: &str) -> Option<&'static str> {
    COUNTRIES
        .iter()
        .find(|(name, _)| *name == maker)
        .map(|(_, country)| *country)
}

/// Every model on the list: the first models, then the next-step models.
fn entries() -> impl Iterator<Item = &'static CatalogEntry> {
    CATALOG.iter().chain(NEXT_STEPS)
}

/// The next-step models, in the list's order.
pub(crate) fn next_steps() -> &'static [CatalogEntry] {
    NEXT_STEPS
}

/// True for a next-step model, by its name on the list.
pub fn is_next_step(name: &str) -> bool {
    NEXT_STEPS.iter().any(|entry| entry.name == name)
}

/// The makers on the list, in the list's order, each once.
pub fn makers() -> Vec<&'static str> {
    let mut makers: Vec<&'static str> = Vec::new();
    for entry in entries() {
        if !makers.contains(&entry.maker) {
            makers.push(entry.maker);
        }
    }
    makers
}

/// A maker's models on the list, each with its license.
pub fn models_by(maker: &str) -> Vec<(&'static str, &'static str)> {
    entries()
        .filter(|entry| entry.maker == maker)
        .map(|entry| (entry.name, entry.license))
        .collect()
}

/// The license of a model on the list, by its name.
pub fn license_of(name: &str) -> Option<&'static str> {
    entries()
        .find(|entry| entry.name == name)
        .map(|entry| entry.license)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub maker: String,
    pub context: u32,
}

/// True when the model, by its id, reads pictures.
pub fn reads_pictures(id: &str) -> bool {
    catalog_entry(id).is_some_and(|entry| entry.pictures)
}

/// True when the model, by its name on the list, reads pictures.
pub fn reads_pictures_by_name(name: &str) -> bool {
    entries().any(|entry| entry.name == name && entry.pictures)
}

pub(crate) fn catalog_entry(id: &str) -> Option<&'static CatalogEntry> {
    let lower = id.to_lowercase();
    entries().find(|entry| lower.contains(entry.needle))
}

/// The engine's models that are on the list, in the list's order.
pub fn allowed_models(ids: &[String]) -> Vec<ModelInfo> {
    let mut found = Vec::new();
    for entry in entries() {
        for id in ids {
            if id.to_lowercase().contains(entry.needle)
                && !found.iter().any(|model: &ModelInfo| &model.id == id)
            {
                found.push(ModelInfo {
                    id: id.clone(),
                    name: entry.name.to_string(),
                    maker: entry.maker.to_string(),
                    context: entry.context,
                });
            }
        }
    }
    found
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub name: String,
    pub url: String,
    pub reachable: bool,
    pub remote: bool,
    pub models: Vec<ModelInfo>,
    /// Models the engine holds from makers the person did not pick. The page
    /// never offers them, but a saved chat still names the model that wrote it.
    pub set_aside: Vec<ModelInfo>,
    /// Models the engine holds that are not on the list.
    pub hidden: usize,
    /// Models on the list that are on this computer's disk, whether or not
    /// the engine is answering.
    pub on_disk: Vec<ModelInfo>,
    /// Models on the list that are on this computer's disk and that the
    /// engine answering does not list, so no question can be put to them.
    pub unseen: Vec<ModelInfo>,
    /// True when this window started the engine that answers. An engine
    /// that was already running is used as it is, and never stopped.
    pub ours: bool,
    /// Models the app can download, with their sizes. The page shows them
    /// only while none of the app's models is on the disk.
    pub offers: Vec<crate::downloads::Offer>,
    pub error: Option<String>,
    pub start_hint: String,
}

#[derive(Deserialize)]
pub(crate) struct ModelList {
    #[serde(default)]
    pub data: Vec<ModelRow>,
}

#[derive(Deserialize)]
pub(crate) struct ModelRow {
    pub id: String,
    #[serde(default)]
    pub status: serde_json::Value,
}

impl ModelRow {
    pub fn status(&self) -> &str {
        self.status["value"].as_str().unwrap_or_default()
    }

    pub fn available(&self) -> bool {
        !matches!(self.status(), "downloading" | "downloaded" | "incomplete")
    }
}

/// Where the engine lists its models. With `reload`, `llama-server` reads its
/// models folder again first, so a model just downloaded is listed.
fn models_url(base: &str, reload: bool) -> String {
    if reload {
        format!("{base}/models?reload=1")
    } else {
        format!("{base}/models")
    }
}

/// Asks `llama-server` to read its models folder again, after a download.
/// Nothing is lost when no engine answers: one started later reads the folder
/// when it starts.
pub(crate) async fn reload_models(base: &str) {
    if let Ok(client) = client() {
        let _ = client
            .get(models_url(base, true))
            .timeout(Duration::from_secs(30))
            .send()
            .await;
    }
}

pub(crate) async fn fetch_model_ids(base: &str) -> Result<Vec<String>, String> {
    let response = client()?
        .get(models_url(base, false))
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|_| "The engine is not answering.".to_string())?;
    if !response.status().is_success() {
        return Err(format!(
            "The engine answered {}.",
            response.status().as_u16()
        ));
    }
    let list: ModelList = response
        .json()
        .await
        .map_err(|_| "The engine's model list could not be read.".to_string())?;
    Ok(list
        .data
        .into_iter()
        .filter(ModelRow::available)
        .map(|row| row.id)
        .collect())
}

/// What the page is told before the engine is asked: the app's models on
/// this computer's disk, and the ones it can download.
fn first_status() -> EngineStatus {
    EngineStatus {
        name: engine_name().to_string(),
        url: DEFAULT_BASE_URL.to_string(),
        reachable: false,
        remote: false,
        models: Vec::new(),
        set_aside: Vec::new(),
        hidden: 0,
        on_disk: crate::models::on_disk(),
        unseen: Vec::new(),
        ours: false,
        offers: crate::downloads::offers(),
        error: None,
        start_hint: start_hint_on(std::env::consts::OS).to_string(),
    }
}

/// Leaves in only the models of the makers the person picked: on the
/// engine, on the disk, and offered. A model of a maker not picked is still
/// on the list, so it is not counted as hidden; the engine's are set aside.
fn for_makers(mut status: EngineStatus, makers: &Makers) -> EngineStatus {
    let served = status.models.clone();
    makers.keep_picked(&mut status.models, |model| &model.maker);
    status.set_aside = served
        .into_iter()
        .filter(|model| !status.models.contains(model))
        .collect();
    makers.keep_picked(&mut status.on_disk, |model| &model.maker);
    makers.keep_picked(&mut status.unseen, |model| &model.maker);
    makers.keep_picked(&mut status.offers, |offer| &offer.maker);
    status
}

/// The models on the disk that the engine answering does not list. They are
/// matched by the list's name, because an engine may give a model another id
/// than its folder has. A model that reads pictures runs on the picture
/// engine, so the chat engine leaving it out is not reported.
pub fn unseen(on_disk: &[ModelInfo], served: &[ModelInfo]) -> Vec<ModelInfo> {
    on_disk
        .iter()
        .filter(|model| !reads_pictures_by_name(&model.name))
        .filter(|model| !served.iter().any(|other| other.name == model.name))
        .cloned()
        .collect()
}

/// True when the engine that answers is one this window started: it is on
/// this computer, it answers, and the engine this window started is still
/// running. One port has one listener, so that engine is the one answering.
pub fn started_here(status: &EngineStatus, running: bool) -> bool {
    status.reachable && !status.remote && running
}

#[tauri::command]
pub async fn engine_status(
    makers: tauri::State<'_, Makers>,
    lan: tauri::State<'_, LanGate>,
    starter: tauri::State<'_, crate::starter::Starter>,
) -> Result<EngineStatus, String> {
    let mut status = for_makers(status_at(base_url(), &lan).await, &makers);
    status.ours = started_here(&status, starter.running());
    Ok(status)
}

async fn status_at(base: Result<String, String>, lan: &LanGate) -> EngineStatus {
    let mut status = first_status();
    let base = match base {
        Ok(base) => base,
        Err(error) => {
            status.error = Some(error);
            return status;
        }
    };
    status.url = base.clone();
    status.remote = is_remote(&base);
    if status.remote {
        status.name = "llama.cpp".to_string();
        status.start_hint.clear();
        status.on_disk.clear();
        status.offers = crate::downloads::remote_offers();
    }
    let result = if status.remote {
        lan.run(async {
            fetch_model_ids(&base).await.map_err(|error| {
                format!("The LAN server at {base} did not return a model list. {error}")
            })
        })
        .await
    } else {
        fetch_model_ids(&base).await
    };
    match result {
        Ok(ids) => answered(&mut status, &ids),
        Err(error) => status.error = Some(error),
    }
    status
}

/// Fills in the report once the engine has given its list of ids: the
/// models on the app's list, how many others it serves, and the models on
/// the disk that it leaves out.
fn answered(status: &mut EngineStatus, ids: &[String]) {
    status.reachable = true;
    // A model that reads pictures runs on the picture engine, so the chat
    // engine never lists it, even when it finds it in the same folder.
    status.models = allowed_models(ids)
        .into_iter()
        .filter(|model| !reads_pictures(&model.id))
        .collect();
    status.hidden = ids.len().saturating_sub(status.models.len());
    status.unseen = unseen(&status.on_disk, &status.models);
}

// ---------------------------------------------------------------------------
// Thinking and answer, kept apart
// ---------------------------------------------------------------------------

const CHANNEL: &str = "<|channel|>";
const MESSAGE: &str = "<|message|>";
const THINK_OPEN: &str = "<think>";
const THINK_CLOSE: &str = "</think>";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Split {
    pub thinking: String,
    pub answer: String,
}

/// While a reply is still arriving, a marker can be cut in half at the end
/// of what has come so far. Leave that half out until the rest arrives.
fn hold_back(raw: &str) -> &str {
    let Some(position) = raw.rfind('<') else {
        return raw;
    };
    let tail = &raw[position..];
    if tail.len() > 24 || tail.contains('>') {
        return raw;
    }
    let half_think = THINK_OPEN.starts_with(tail) || THINK_CLOSE.starts_with(tail);
    if half_think || tail.starts_with("<|") {
        &raw[..position]
    } else {
        raw
    }
}

/// Channel markers (gpt-oss): `<|channel|>NAME<|message|>TEXT<|end|>`, where
/// the channel named `final` is the answer and every other one is thinking.
fn split_channels(raw: &str) -> Split {
    let mut split = Split::default();
    let first = raw.find(CHANNEL).unwrap_or(raw.len());
    let before = &raw[..first];
    if !before.contains("<|") {
        split.answer.push_str(before.trim_start());
    }
    let mut rest = &raw[first..];
    while let Some(position) = rest.find(CHANNEL) {
        let after = &rest[position + CHANNEL.len()..];
        let Some(message_at) = after.find(MESSAGE) else {
            break;
        };
        let name = after[..message_at].trim();
        let body_onward = &after[message_at + MESSAGE.len()..];
        let end = body_onward.find("<|").unwrap_or(body_onward.len());
        let body = &body_onward[..end];
        if name.starts_with("final") {
            split.answer.push_str(body);
        } else if !body.is_empty() {
            if !split.thinking.is_empty() {
                split.thinking.push_str("\n\n");
            }
            split.thinking.push_str(body);
        }
        rest = &body_onward[end..];
    }
    split
}

/// Think tags: `<think>…</think>` before the answer. Some models leave the
/// opening tag out, so a closing tag alone still marks the thinking's end.
fn split_think_tags(raw: &str) -> Split {
    if let Some(close) = raw.find(THINK_CLOSE) {
        let before = raw[..close].trim_start();
        let thinking = before.strip_prefix(THINK_OPEN).unwrap_or(before);
        return Split {
            thinking: thinking.trim().to_string(),
            answer: raw[close + THINK_CLOSE.len()..].trim_start().to_string(),
        };
    }
    let trimmed = raw.trim_start();
    if let Some(thinking) = trimmed.strip_prefix(THINK_OPEN) {
        return Split {
            thinking: thinking.trim_start().to_string(),
            answer: String::new(),
        };
    }
    Split {
        thinking: String::new(),
        answer: trimmed.to_string(),
    }
}

/// Splits everything a model has written so far. `done` means no more is
/// coming, so nothing is held back.
pub fn split_reply(raw: &str, done: bool) -> Split {
    let raw = if done { raw } else { hold_back(raw) };
    if raw.contains(CHANNEL) {
        split_channels(raw)
    } else {
        split_think_tags(raw)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ChatEvent {
    /// More thinking text.
    Thinking { text: String },
    /// More answer text.
    Answer { text: String },
    /// What was sent so far was wrong (a late marker changed the split):
    /// replace it with this.
    Reset { thinking: String, answer: String },
}

/// Turns the engine's raw pieces into thinking and answer pieces.
#[derive(Default)]
pub struct ReplyStream {
    raw: String,
    reasoning: String,
    sent: Split,
}

impl ReplyStream {
    pub fn push_content(&mut self, text: &str) -> Vec<ChatEvent> {
        self.raw.push_str(text);
        self.changes(false)
    }

    /// Engines that separate thinking themselves send it in its own field.
    pub fn push_reasoning(&mut self, text: &str) -> Vec<ChatEvent> {
        self.reasoning.push_str(text);
        self.changes(false)
    }

    pub fn finish(&mut self) -> Vec<ChatEvent> {
        self.changes(true)
    }

    pub fn split(&self) -> &Split {
        &self.sent
    }

    fn changes(&mut self, done: bool) -> Vec<ChatEvent> {
        let mut now = split_reply(&self.raw, done);
        if !self.reasoning.is_empty() {
            now.thinking = if now.thinking.is_empty() {
                self.reasoning.clone()
            } else {
                format!("{}\n\n{}", self.reasoning, now.thinking)
            };
        }
        let mut events = Vec::new();
        match (
            now.thinking.strip_prefix(self.sent.thinking.as_str()),
            now.answer.strip_prefix(self.sent.answer.as_str()),
        ) {
            (Some(more_thinking), Some(more_answer)) => {
                if !more_thinking.is_empty() {
                    events.push(ChatEvent::Thinking {
                        text: more_thinking.to_string(),
                    });
                }
                if !more_answer.is_empty() {
                    events.push(ChatEvent::Answer {
                        text: more_answer.to_string(),
                    });
                }
            }
            _ => events.push(ChatEvent::Reset {
                thinking: now.thinking.clone(),
                answer: now.answer.clone(),
            }),
        }
        self.sent = now;
        events
    }
}

// ---------------------------------------------------------------------------
// Reading the stream
// ---------------------------------------------------------------------------

/// Collects bytes and hands back each complete `data:` line's payload. Bytes
/// are kept until a whole line is in, so a character cut across two network
/// pieces is never decoded in halves.
#[derive(Default)]
pub struct SseLines {
    buffer: Vec<u8>,
}

impl SseLines {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(bytes);
        let mut payloads = Vec::new();
        while let Some(newline) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=newline).collect();
            let line = String::from_utf8_lossy(&line);
            if let Some(payload) = line.trim().strip_prefix("data:") {
                payloads.push(payload.trim().to_string());
            }
        }
        payloads
    }
}

#[derive(Deserialize)]
struct Chunk {
    #[serde(default)]
    choices: Vec<Choice>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Choice {
    #[serde(default)]
    delta: Delta,
    finish_reason: Option<String>,
}

#[derive(Default, Deserialize)]
struct Delta {
    content: Option<String>,
    reasoning: Option<String>,
    reasoning_content: Option<String>,
}

#[derive(Deserialize)]
struct Usage {
    prompt_tokens: Option<u32>,
    completion_tokens: Option<u32>,
}

// ---------------------------------------------------------------------------
// One chat turn
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    /// Pictures with the message, each a `data:` URL. Only a model on this
    /// computer that reads pictures is ever sent one (`vision.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub max_tokens: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatDone {
    pub thinking: String,
    pub answer: String,
    pub prompt_tokens: Option<u32>,
    pub completion_tokens: Option<u32>,
    pub finish_reason: Option<String>,
    /// True when the person pressed Stop.
    pub stopped: bool,
    /// Seconds from the first piece of the reply to the last.
    pub seconds: f64,
}

/// Chats in flight, so one can be stopped by its id, and the turn they wait
/// for.
#[derive(Default)]
pub struct Chats {
    stops: Mutex<HashMap<String, watch::Sender<bool>>>,
    /// One model on this computer answers at a time. The engine holds one
    /// model and loads another in its place, so models here take turns.
    turn: tokio::sync::Mutex<()>,
}

/// Waits until no other model on this computer is answering. `None` when the
/// chat is stopped first, so a stopped chat never takes its turn.
async fn wait_for_turn<'a>(
    turn: &'a tokio::sync::Mutex<()>,
    cancel: &mut watch::Receiver<bool>,
) -> Option<tokio::sync::MutexGuard<'a, ()>> {
    tokio::select! {
        held = turn.lock() => Some(held),
        _ = cancel.changed() => None,
    }
}

fn checked_request(request: &ChatRequest) -> Result<(), String> {
    if catalog_entry(&request.model).is_none() {
        return Err("That model is not on this app's list.".to_string());
    }
    checked_messages(&request.messages)?;
    vision::checked_pictures(&request.model, &request.messages)
}

/// The messages any engine is sent: at least one, each in a role an engine
/// takes.
pub(crate) fn checked_messages(messages: &[ChatMessage]) -> Result<(), String> {
    if messages.is_empty() {
        return Err("There is nothing to send.".to_string());
    }
    for message in messages {
        if !matches!(message.role.as_str(), "system" | "user" | "assistant") {
            return Err("A message has a role the engine does not take.".to_string());
        }
    }
    Ok(())
}

async fn run_chat(
    base: &str,
    request: &ChatRequest,
    cancel: &mut watch::Receiver<bool>,
    emit: impl FnMut(ChatEvent),
) -> Result<ChatDone, String> {
    run_chat_keyed(base, request, None, cancel, emit).await
}

/// One chat on an engine at `base`, with the key a server on the rig asks
/// for (`rig.rs`) sent as a Bearer header when there is one.
pub(crate) async fn run_chat_keyed(
    base: &str,
    request: &ChatRequest,
    key: Option<&str>,
    cancel: &mut watch::Receiver<bool>,
    emit: impl FnMut(ChatEvent),
) -> Result<ChatDone, String> {
    checked_request(request)?;
    let body = serde_json::json!({
        "model": request.model,
        "messages": vision::body_messages(&request.messages),
        "stream": true,
        "stream_options": { "include_usage": true },
        "max_tokens": request.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS),
    });
    let mut sending = client()?
        .post(format!("{base}/chat/completions"))
        .json(&body);
    if let Some(key) = key {
        sending = sending.bearer_auth(key);
    }
    let sending = sending.send();
    let response = tokio::select! {
        _ = cancel.changed() => return Ok(ChatDone { stopped: true, ..ChatDone::default() }),
        response = sending => response.map_err(|_| "The engine is not answering.".to_string())?,
    };
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let detail: String = response
            .text()
            .await
            .unwrap_or_default()
            .chars()
            .take(300)
            .collect();
        return Err(format!("The engine answered {status}. {detail}")
            .trim()
            .to_string());
    }
    read_reply(
        response.bytes_stream(),
        cancel,
        std::future::pending(),
        emit,
        "The engine stopped answering part way through.",
    )
    .await
}

async fn chat_on_engine(
    base: &str,
    lan: &LanGate,
    chats: &Chats,
    request: &ChatRequest,
    stopped: &mut watch::Receiver<bool>,
    emit: impl FnMut(ChatEvent),
) -> Result<ChatDone, String> {
    let chat = async {
        // Keep the turn until the answer or the LAN connection ends.
        let Some(_turn) = wait_for_turn(&chats.turn, stopped).await else {
            return Ok(ChatDone {
                stopped: true,
                ..ChatDone::default()
            });
        };
        run_chat(base, request, stopped, emit).await
    };
    if is_remote(base) {
        lan.run(chat).await
    } else {
        chat.await
    }
}

/// Reads a streamed answer into thinking and answer pieces, for the engine on
/// this computer and for engines outside it alike. Stop keeps what came;
/// `halt` ending stops the answer with its reason; a broken stream says
/// `broke`.
pub(crate) async fn read_reply<B: AsRef<[u8]>, E>(
    bytes: impl Stream<Item = Result<B, E>>,
    cancel: &mut watch::Receiver<bool>,
    halt: impl Future<Output = String>,
    emit: impl FnMut(ChatEvent),
    broke: &str,
) -> Result<ChatDone, String> {
    read_stream(bytes, cancel, halt, emit, broke, chunk_payload).await
}

/// What one piece of a stream gave: the events it makes, and true when the
/// stream says it has ended.
pub(crate) type Taken = Result<(Vec<ChatEvent>, bool), String>;

/// One piece of the stream the engine on this computer, Grok, and GPT send:
/// pieces of the reply, then `[DONE]`.
fn chunk_payload(payload: &str, reply: &mut ReplyStream, done: &mut ChatDone) -> Taken {
    if payload == "[DONE]" {
        return Ok((Vec::new(), true));
    }
    let Ok(chunk) = serde_json::from_str::<Chunk>(payload) else {
        return Ok((Vec::new(), false));
    };
    if let Some(usage) = chunk.usage {
        done.prompt_tokens = usage.prompt_tokens.or(done.prompt_tokens);
        done.completion_tokens = usage.completion_tokens.or(done.completion_tokens);
    }
    let mut events = Vec::new();
    for choice in chunk.choices {
        if choice.finish_reason.is_some() {
            done.finish_reason = choice.finish_reason;
        }
        if let Some(text) = choice.delta.reasoning.or(choice.delta.reasoning_content) {
            events.extend(reply.push_reasoning(&text));
        }
        if let Some(text) = choice.delta.content {
            events.extend(reply.push_content(&text));
        }
    }
    Ok((events, false))
}

/// Reads a streamed answer whose pieces `take` reads, as `read_reply` does.
/// A piece `take` refuses ends the answer with its reason.
pub(crate) async fn read_stream<B: AsRef<[u8]>, E>(
    bytes: impl Stream<Item = Result<B, E>>,
    cancel: &mut watch::Receiver<bool>,
    halt: impl Future<Output = String>,
    mut emit: impl FnMut(ChatEvent),
    broke: &str,
    mut take: impl FnMut(&str, &mut ReplyStream, &mut ChatDone) -> Taken,
) -> Result<ChatDone, String> {
    let mut bytes = std::pin::pin!(bytes);
    let mut halt = std::pin::pin!(halt);
    let mut lines = SseLines::default();
    let mut reply = ReplyStream::default();
    let mut done = ChatDone::default();
    let mut first_piece: Option<Instant> = None;
    let mut last_piece = Instant::now();

    'stream: loop {
        let next = tokio::select! {
            _ = cancel.changed() => {
                done.stopped = true;
                break 'stream;
            }
            reason = &mut halt => return Err(reason),
            next = bytes.next() => next,
        };
        let piece = match next {
            None => break 'stream,
            Some(Err(_)) => return Err(broke.to_string()),
            Some(Ok(piece)) => piece,
        };
        for payload in lines.push(piece.as_ref()) {
            let (events, ended) = take(&payload, &mut reply, &mut done)?;
            if !events.is_empty() {
                first_piece.get_or_insert_with(Instant::now);
                last_piece = Instant::now();
            }
            events.into_iter().for_each(&mut emit);
            if ended {
                break 'stream;
            }
        }
    }

    reply.finish().into_iter().for_each(&mut emit);
    let split = reply.split();
    done.thinking = split.thinking.trim().to_string();
    done.answer = split.answer.trim().to_string();
    done.seconds = first_piece
        .map(|first| last_piece.duration_since(first).as_secs_f64())
        .unwrap_or(0.0);
    Ok(done)
}

/// The models a courier app may ask (`courier.rs`): on the chat engine, from
/// the makers picked, not switched off, and none that reads pictures, since a
/// courier app sends words only.
pub(crate) async fn courier_models(
    lan: &LanGate,
    makers: &Makers,
    off: &[String],
) -> Result<Vec<String>, String> {
    let status = for_makers(status_at(base_url(), lan).await, makers);
    if !status.reachable {
        return Err(status
            .error
            .unwrap_or_else(|| "The engine is not answering.".to_string()));
    }
    Ok(status
        .models
        .into_iter()
        .filter(|model| !off.contains(&model.id) && !reads_pictures(&model.id))
        .map(|model| model.id)
        .collect())
}

/// A courier app's question, put to the chat engine on this computer or on
/// the LAN, in its turn like any other. It never goes to an engine outside.
pub(crate) async fn courier_ask(
    lan: &LanGate,
    chats: &Chats,
    model: &str,
    before: &[(String, String)],
    question: &str,
    stopped: &mut watch::Receiver<bool>,
    emit: impl FnMut(ChatEvent),
) -> Result<ChatDone, String> {
    let base = base_url()?;
    let request = courier_request(model, before, question);
    chat_on_engine(&base, lan, chats, &request, stopped, emit).await
}

/// A courier app's question as a chat: the turns before it, then the
/// question, all in words.
pub(crate) fn courier_request(
    model: &str,
    before: &[(String, String)],
    question: &str,
) -> ChatRequest {
    let words = |role: &str, content: &str| ChatMessage {
        role: role.to_string(),
        content: content.to_string(),
        images: Vec::new(),
    };
    let mut messages: Vec<ChatMessage> = before
        .iter()
        .map(|(role, content)| words(role, content))
        .collect();
    messages.push(words("user", question));
    ChatRequest {
        model: model.to_string(),
        messages,
        max_tokens: None,
    }
}

/// A runner's slice, put to the chat engine on this computer or on the LAN.
/// The runner's clock starts only once it holds the turn, so time spent
/// waiting behind another model never counts against it (`runners.rs`).
pub(crate) async fn runner_ask(
    lan: &LanGate,
    chats: &Chats,
    request: &ChatRequest,
    cut_off: Option<Duration>,
    stopped: &mut watch::Receiver<bool>,
    emit: impl FnMut(ChatEvent),
) -> Result<crate::runners::Timed, String> {
    let base = base_url()?;
    let ask = async {
        let Some(_turn) = wait_for_turn(&chats.turn, stopped).await else {
            return Ok(crate::runners::Timed::stopped());
        };
        crate::runners::timed(cut_off, run_chat(&base, request, stopped, emit)).await
    };
    if is_remote(&base) {
        lan.run(ask).await
    } else {
        ask.await
    }
}

/// The installs paired, and the circuit breaker they go behind.
pub(crate) struct Others<'a> {
    pub installs: &'a Installs,
    pub breaker: Gate,
}

/// Where a chat goes: an engine outside this computer, a server on the rig,
/// another install, or the engine here or on the LAN in its turn.
#[allow(clippy::too_many_arguments)]
async fn route(
    chats: &Chats,
    gate: &Gate,
    lan: &LanGate,
    outside: &Outside,
    rig: &Rig,
    others: &Others<'_>,
    request: &ChatRequest,
    stopped: &mut watch::Receiver<bool>,
    emit: impl FnMut(ChatEvent),
) -> Result<ChatDone, String> {
    if outside::is_outside(&request.model) && vision::has_pictures(&request.messages) {
        // A picture never leaves this computer.
        Err(vision::STAYS_HERE.to_string())
    } else if outside::is_outside(&request.model) {
        // An engine outside this computer waits for no turn here.
        outside::run_chat(gate, outside, request, stopped, emit).await
    } else if rig::is_rig(&request.model) {
        // A server on the rig holds its own model, so it waits for no turn
        // here either, and many answer at once.
        rig::run_chat(lan, rig, request, stopped, emit).await
    } else if installs::is_install(&request.model) {
        // Another install answers with its own engine, so it waits for no
        // turn here; it takes its turn there.
        installs::run_chat(
            lan,
            &others.breaker,
            others.installs,
            request,
            stopped,
            emit,
        )
        .await
    } else {
        // A model that reads pictures answers on the picture engine, on this
        // computer, and takes its turn with the chat engine's models.
        let base = if reads_pictures(&request.model) {
            Ok(vision::PICTURE_BASE_URL.to_string())
        } else {
            base_url()
        };
        match base {
            Ok(base) => chat_on_engine(&base, lan, chats, request, stopped, emit).await,
            Err(error) => Err(error),
        }
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn chat_stream(
    chats: tauri::State<'_, Chats>,
    gate: tauri::State<'_, Gate>,
    lan: tauri::State<'_, LanGate>,
    outside: tauri::State<'_, Outside>,
    rig: tauri::State<'_, Rig>,
    installs: tauri::State<'_, Installs>,
    courier: tauri::State<'_, Courier>,
    chat_id: String,
    request: ChatRequest,
    on_event: Channel<ChatEvent>,
) -> Result<ChatDone, String> {
    let (stop, mut stopped) = watch::channel(false);
    chats
        .stops
        .lock()
        .map_err(|_| "Could not start the chat.".to_string())?
        .insert(chat_id.clone(), stop);
    let result = route(
        &chats,
        &gate,
        &lan,
        &outside,
        &rig,
        &Others {
            installs: &installs,
            breaker: courier.breaker(),
        },
        &request,
        &mut stopped,
        |event| {
            let _ = on_event.send(event);
        },
    )
    .await;
    if let Ok(mut map) = chats.stops.lock() {
        map.remove(&chat_id);
    }
    result
}

#[tauri::command]
pub fn stop_chat(chats: tauri::State<'_, Chats>, chat_id: String) {
    if let Ok(map) = chats.stops.lock()
        && let Some(stop) = map.get(&chat_id)
    {
        let _ = stop.send(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_lan_gate_hides_models_and_refuses_chat() {
        tauri::async_runtime::block_on(async {
            let lan = LanGate::new(std::path::PathBuf::new());
            // The test passes a non-loopback documentation address to the
            // engine worker. Production passes only validated addresses.
            let base = "http://192.0.2.1:1/v1";
            let status = status_at(Ok(base.to_string()), &lan).await;
            assert!(status.remote);
            assert!(!status.reachable);
            assert!(status.models.is_empty());
            let error = status.error.unwrap();
            assert!(error.contains("The LAN gate is off"));

            let chats = Chats::default();
            let (_stop, mut stopped) = watch::channel(false);
            let request = ChatRequest {
                model: "microsoft/phi-4-gguf:Q4_K".to_string(),
                messages: vec![ChatMessage {
                    role: "user".to_string(),
                    content: "Hello".to_string(),
                    images: Vec::new(),
                }],
                max_tokens: Some(8),
            };
            let result = chat_on_engine(base, &lan, &chats, &request, &mut stopped, |_| {}).await;
            assert_eq!(result.unwrap_err(), error);
        });
    }

    // What gpt-oss really sent for "What is 2+2? One short sentence."
    const GPT_OSS_REPLY: &str = "<|channel|>analysis<|message|>The user asks: \"What is 2+2?\" So answer: \"2+2 equals 4.\"<|end|><|start|>assistant<|channel|>final<|message|>2\u{202f}+\u{202f}2 equals 4.";

    fn replay(pieces: impl IntoIterator<Item = String>) -> (Vec<ChatEvent>, Split) {
        let mut reply = ReplyStream::default();
        let mut events = Vec::new();
        for piece in pieces {
            events.extend(reply.push_content(&piece));
        }
        events.extend(reply.finish());
        (events, reply.split().clone())
    }

    fn rebuilt(events: &[ChatEvent]) -> Split {
        let mut split = Split::default();
        for event in events {
            match event {
                ChatEvent::Thinking { text } => split.thinking.push_str(text),
                ChatEvent::Answer { text } => split.answer.push_str(text),
                ChatEvent::Reset { thinking, answer } => {
                    split.thinking = thinking.clone();
                    split.answer = answer.clone();
                }
            }
        }
        split
    }

    #[test]
    fn channel_markers_split_thinking_from_the_answer() {
        let split = split_reply(GPT_OSS_REPLY, true);
        assert_eq!(split.answer, "2\u{202f}+\u{202f}2 equals 4.");
        assert_eq!(
            split.thinking,
            "The user asks: \"What is 2+2?\" So answer: \"2+2 equals 4.\""
        );
    }

    #[test]
    fn a_reply_arriving_one_character_at_a_time_never_shows_a_marker() {
        let (events, split) = replay(GPT_OSS_REPLY.chars().map(String::from));
        for event in &events {
            let shown = match event {
                ChatEvent::Thinking { text } | ChatEvent::Answer { text } => text.clone(),
                ChatEvent::Reset { thinking, answer } => format!("{thinking}{answer}"),
            };
            assert!(
                !shown.contains("<|") && !shown.contains("|>"),
                "a marker reached the window: {shown:?}"
            );
        }
        assert_eq!(rebuilt(&events), split);
        assert_eq!(split.answer, "2\u{202f}+\u{202f}2 equals 4.");
    }

    #[test]
    fn think_tags_split_thinking_from_the_answer() {
        let (events, split) = replay(
            "<think>\nAdd them.\n</think>\n\n4."
                .chars()
                .map(String::from),
        );
        assert_eq!(
            split,
            Split {
                thinking: "Add them.".to_string(),
                answer: "4.".to_string()
            }
        );
        assert_eq!(rebuilt(&events), split);
    }

    #[test]
    fn a_closing_think_tag_alone_corrects_what_was_shown() {
        let (events, split) = replay(["Add them.".to_string(), "</think>4.".to_string()]);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ChatEvent::Reset { .. }))
        );
        assert_eq!(
            split,
            Split {
                thinking: "Add them.".to_string(),
                answer: "4.".to_string()
            }
        );
        assert_eq!(rebuilt(&events), split);
    }

    #[test]
    fn the_reasoning_field_is_thinking() {
        let mut reply = ReplyStream::default();
        let mut events = reply.push_reasoning("Add ");
        events.extend(reply.push_reasoning("them."));
        events.extend(reply.push_content("4."));
        events.extend(reply.finish());
        assert_eq!(
            reply.split(),
            &Split {
                thinking: "Add them.".to_string(),
                answer: "4.".to_string()
            }
        );
        assert_eq!(rebuilt(&events), *reply.split());
    }

    #[test]
    fn plain_text_with_angle_brackets_passes_through() {
        let text = "1 < 2, 3 > 2, and a <div> is a tag.";
        let (events, split) = replay(text.chars().map(String::from));
        assert_eq!(split.answer, text);
        assert_eq!(split.thinking, "");
        assert_eq!(rebuilt(&events), split);
    }

    #[test]
    fn only_listed_models_are_offered() {
        let ids: Vec<String> = [
            "mlx-community/NVIDIA-Nemotron-3.5-Lightning-30B-A3B-4bit",
            "mlx-community/phi-4-4bit",
            "mlx-community/gemma-3-27b-it-qat-4bit",
            "mlx-community/gpt-oss-20b-MXFP4-Q8",
            "mlx-community/Llama-3.1-8B-Instruct-4bit",
            "mlx-community/Qwen3-30B-A3B-4bit",
            "mlx-community/gemma-4-26b-a4b-it-4bit",
            "mlx-community/Mistral-Small-3.2-24B-Instruct-2506-4bit",
            "mlx-community/Qwen3.8-27B-4bit",
        ]
        .iter()
        .map(|id| id.to_string())
        .collect();
        let models = allowed_models(&ids);
        let makers: Vec<&str> = models.iter().map(|model| model.maker.as_str()).collect();
        assert_eq!(
            makers,
            ["Microsoft", "OpenAI", "NVIDIA", "Google", "Meta", "Alibaba"]
        );
        let names: Vec<&str> = models.iter().map(|model| model.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Phi-4",
                "gpt-oss 20B",
                "Nemotron 3.5 Lightning",
                "Gemma 4 26B",
                "Llama 3.1 8B",
                "Qwen3.8 27B"
            ]
        );
        // Only the model named on the list: not an older Gemma or Qwen, and
        // not another model of a maker on it.
        assert!(models.iter().all(|model| !model.id.contains("gemma-3")
            && !model.id.contains("Qwen3-30B")
            && !model.id.contains("Mistral-Small")));
    }

    // Brad, 2026-11-17: "user can pick google, gemini, meta from the app if
    // they want those instead." Gemma is Google's model that runs here; its
    // hosted one comes with the outside engines.
    #[test]
    fn the_list_names_each_maker_once_with_each_models_license() {
        assert_eq!(
            makers(),
            [
                "Microsoft",
                "OpenAI",
                "NVIDIA",
                "Google",
                "Meta",
                "Alibaba",
                "Z.ai",
                "Mistral AI",
                "Thinking Machines Lab",
                "Nous Research",
                "TII"
            ]
        );
        assert_eq!(
            models_by("Microsoft"),
            [("Phi-4", "MIT"), ("Phi-3.5 Vision", "MIT")]
        );
        assert_eq!(
            models_by("OpenAI"),
            [
                ("gpt-oss 20B", "Apache 2.0"),
                ("gpt-oss 120B", "Apache 2.0")
            ]
        );
        assert_eq!(
            models_by("NVIDIA"),
            [
                ("Nemotron 3.5 Lightning", "OpenMDW 1.1"),
                ("Nemotron 3.5 Bolt 74B", "OpenMDW 1.1"),
                ("Nemotron 3.5 Super VL 120B", "OpenMDW 1.1")
            ]
        );
        assert_eq!(
            models_by("Google"),
            [("Gemma 4 26B", "Apache 2.0"), ("Gemma 4 31B", "Apache 2.0")]
        );
        assert_eq!(
            models_by("Meta"),
            [
                ("Llama 3.1 8B", "Llama 3.1 Community License"),
                ("Llama 4 Scout", "Llama 4 Community License")
            ]
        );
        assert_eq!(
            models_by("Alibaba"),
            [
                ("Qwen3.8 27B", "Apache 2.0"),
                ("Qwen3.8 Flash Next", "Qwen Community License 1.0")
            ]
        );
        assert_eq!(
            models_by("Z.ai"),
            [("GLM-4.7 Flash", "MIT"), ("GLM-4.5 Air", "MIT")]
        );
        assert_eq!(
            models_by("Mistral AI"),
            [
                ("Ministral 3 14B", "Apache 2.0"),
                ("Devstral 2 123B", "Modified MIT License")
            ]
        );
        assert_eq!(
            models_by("Thinking Machines Lab"),
            [("Inkling 2 Mini", "Apache 2.0")]
        );
        assert_eq!(
            models_by("Nous Research"),
            [("Hermes 4 70B", "Llama 3.1 Community License")]
        );
        assert_eq!(models_by("TII"), [("Falcon-H1 34B", "Falcon LLM License")]);
        assert_eq!(models_by("Acme"), []);
        assert_eq!(license_of("Gemma 4 26B"), Some("Apache 2.0"));
        assert_eq!(license_of("Gemma 3 27B"), None);
    }

    // Brad, 2026-11-25: "8.5 brings it, who makes it (country of origin)",
    // "put in the country of origin and it's filterable", and "user can
    // easily see what is us and what is not". Then, 2026-11-28, the country
    // is "Where it's based (Recommended)".
    #[test]
    fn every_maker_on_the_list_says_where_it_is_based() {
        for maker in makers() {
            assert!(
                country_of(maker).is_some(),
                "{maker} says where it is based"
            );
        }
        let named: Vec<&str> = COUNTRIES.iter().map(|(maker, _)| *maker).collect();
        assert_eq!(named, makers(), "each maker on the list once, and no other");
        for maker in [
            "Microsoft",
            "OpenAI",
            "NVIDIA",
            "Google",
            "Meta",
            "Thinking Machines Lab",
            "Nous Research",
        ] {
            assert_eq!(country_of(maker), Some("United States"), "{maker}");
        }
        assert_eq!(country_of("TII"), Some("United Arab Emirates"));
        assert_eq!(country_of("Alibaba"), Some("China"));
        assert_eq!(country_of("Z.ai"), Some("China"));
        assert_eq!(country_of("Mistral AI"), Some("France"));
        assert_eq!(country_of("Acme"), None);
    }

    #[test]
    fn a_model_off_the_list_is_refused() {
        let request = ChatRequest {
            model: "mlx-community/gemma-3-27b-it-qat-4bit".to_string(),
            messages: vec![ChatMessage {
                role: "user".to_string(),
                content: "hi".to_string(),
                images: Vec::new(),
            }],
            max_tokens: None,
        };
        assert!(checked_request(&request).is_err());
    }

    #[test]
    fn windows_and_linux_name_llama_cpp_and_get_no_command_to_type() {
        // Brad, 2026-11-16: "I should be able to just pull the .dmg or .exe
        // from read me and install and go, one click ready." The roadmap, of
        // the .exe: "Until Windows has an engine, the window opens and says
        // so." Brad, 2026-11-17, to a request for Linux downloads: "I got
        // you in coming build". Then, 2026-11-19: "add an engine to linux
        // and windows distro's". The app starts llama-server there itself,
        // so Windows and Linux still get no command to type; the Mac keeps
        // its own.
        assert_eq!(start_hint_on("windows"), "");
        assert_eq!(start_hint_on("linux"), "");
        assert_eq!(start_hint_on("macos"), "mlx_lm.server --port 8080");
        assert_eq!(
            start_hint_on("freebsd"),
            "Start an OpenAI-style server on port 8080 of this computer."
        );
        assert_eq!(engine_name_on("macos"), "MLX");
        assert_eq!(engine_name_on("windows"), "llama.cpp");
        assert_eq!(engine_name_on("linux"), "llama.cpp");
        assert_eq!(engine_name_on("freebsd"), "Local engine");
        let first = first_status();
        assert_eq!(first.start_hint, start_hint_on(std::env::consts::OS));
        assert_eq!(first.name, engine_name_on(std::env::consts::OS));
    }

    #[test]
    fn llama_server_is_asked_to_read_its_folder_again_only_when_told_to() {
        let base = "http://127.0.0.1:8080/v1";
        assert_eq!(models_url(base, false), "http://127.0.0.1:8080/v1/models");
        assert_eq!(
            models_url(base, true),
            "http://127.0.0.1:8080/v1/models?reload=1"
        );
    }

    #[test]
    fn the_report_carries_the_models_the_app_can_download() {
        let offered = first_status().offers;
        assert_eq!(offered, crate::downloads::offers());
        // Every system, now that Windows and Linux have GGUF models.
        let names: Vec<&str> = offered.iter().map(|offer| offer.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Phi-4",
                "gpt-oss 20B",
                "Nemotron 3.5 Lightning",
                "Gemma 4 26B",
                "Gemma 4 31B",
                "Llama 3.1 8B",
                "Qwen3.8 27B",
                "GLM-4.7 Flash",
                "Ministral 3 14B"
            ]
        );
    }

    #[test]
    fn only_the_picked_makers_models_are_reported() {
        // Brad, 2026-11-17: "user can pick google, gemini, meta from the app
        // if they want those instead."
        let folder =
            std::env::temp_dir().join(format!("rusty-engine-makers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let makers = Makers::new(folder.join("makers"), &[]);
        makers
            .set(&["Google".to_string(), "Meta".to_string()])
            .unwrap();
        let model = |name: &str, maker: &str| ModelInfo {
            id: format!("someone/{name}"),
            name: name.to_string(),
            maker: maker.to_string(),
            context: 8,
        };
        let offer = |name: &str, maker: &str| crate::downloads::Offer {
            id: format!("someone/{name}"),
            name: name.to_string(),
            maker: maker.to_string(),
            license: "MIT".to_string(),
            bytes: 1,
        };
        let mut status = first_status();
        status.models = vec![model("Phi-4", "Microsoft"), model("Gemma 4 26B", "Google")];
        status.hidden = 2;
        status.on_disk = vec![model("Phi-4", "Microsoft"), model("Llama 3.1 8B", "Meta")];
        status.offers = vec![
            offer("Gemma 4 26B", "Google"),
            offer("gpt-oss 20B", "OpenAI"),
            offer("Llama 3.1 8B", "Meta"),
        ];
        let shown = for_makers(status, &makers);
        let names = |models: &[ModelInfo]| {
            models
                .iter()
                .map(|model| model.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&shown.models), ["Gemma 4 26B"]);
        assert_eq!(
            names(&shown.set_aside),
            ["Phi-4"],
            "a saved chat still names the model that wrote it"
        );
        assert_eq!(names(&shown.on_disk), ["Llama 3.1 8B"]);
        let offered: Vec<&str> = shown
            .offers
            .iter()
            .map(|offer| offer.name.as_str())
            .collect();
        assert_eq!(offered, ["Gemma 4 26B", "Llama 3.1 8B"]);
        assert_eq!(
            shown.hidden, 2,
            "a model of a maker not picked is on the list, so it is not hidden"
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    fn listed(name: &str, maker: &str, id: &str) -> ModelInfo {
        ModelInfo {
            id: id.to_string(),
            name: name.to_string(),
            maker: maker.to_string(),
            context: 8,
        }
    }

    #[test]
    fn a_model_on_the_disk_that_the_engine_does_not_list_is_named() {
        // Brad, 2026-11-20: "why can't I pick the 2 missing but installed
        // models?  I only have 3/5 when I ask questions". An engine left
        // running from before listed three of the five on his disk.
        let on_disk = [
            listed("gpt-oss 20B", "OpenAI", "a/gpt-oss-20b"),
            listed("Phi-4", "Microsoft", "a/phi-4"),
            listed("Nemotron 3.5 Lightning", "NVIDIA", "a/nemotron"),
            listed("Gemma 4 26B", "Google", "a/gemma-4-26b"),
            listed("Llama 3.1 8B", "Meta", "a/llama-3.1-8b"),
        ];
        let served = &on_disk[..3];
        let names: Vec<String> = unseen(&on_disk, served)
            .into_iter()
            .map(|model| model.name)
            .collect();
        assert_eq!(names, ["Gemma 4 26B", "Llama 3.1 8B"]);
        assert!(unseen(&on_disk, &on_disk).is_empty());
        assert!(unseen(&[], served).is_empty());
        assert_eq!(unseen(&on_disk, &[]).len(), 5);
    }

    #[test]
    fn a_model_that_reads_pictures_is_not_reported_as_left_out() {
        // The chat engine never lists a picture model, even when it serves
        // one from the same folder, so naming it as left out is wrong.
        let ids = vec![
            "mlx-community/phi-4-4bit".to_string(),
            "mlx-community/Phi-3.5-vision-instruct-4bit".to_string(),
        ];
        let mut status = first_status();
        status.on_disk = allowed_models(&ids);
        answered(&mut status, &ids);
        assert!(status.unseen.is_empty());
    }

    #[test]
    fn a_model_the_engine_lists_under_another_id_is_not_left_out() {
        // The engine may give a model the path of its folder, so the match
        // is the list's name, never the id.
        let on_disk = [listed("Phi-4", "Microsoft", "mlx-community/phi-4-4bit")];
        let served = [listed("Phi-4", "Microsoft", "/models/phi-4-4bit")];
        assert!(unseen(&on_disk, &served).is_empty());
    }

    #[test]
    fn only_a_picked_makers_model_is_reported_as_left_out() {
        let folder =
            std::env::temp_dir().join(format!("rusty-engine-unseen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let makers = Makers::new(folder.join("makers"), &[]);
        makers.set(&["Google".to_string()]).unwrap();
        let mut status = first_status();
        status.models = Vec::new();
        status.on_disk = Vec::new();
        status.unseen = vec![
            listed("Gemma 4 26B", "Google", "a/gemma-4-26b"),
            listed("Llama 3.1 8B", "Meta", "a/llama-3.1-8b"),
        ];
        let shown = for_makers(status, &makers);
        let names: Vec<&str> = shown
            .unseen
            .iter()
            .map(|model| model.name.as_str())
            .collect();
        assert_eq!(names, ["Gemma 4 26B"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn an_engine_is_this_windows_only_when_this_window_started_the_one_answering() {
        let mut status = first_status();
        status.reachable = true;
        status.remote = false;
        assert!(started_here(&status, true));
        assert!(
            !started_here(&status, false),
            "an engine that was already answering is not this window's"
        );
        status.remote = true;
        assert!(
            !started_here(&status, true),
            "a LAN server is never this window's"
        );
        status.remote = false;
        status.reachable = false;
        assert!(
            !started_here(&status, true),
            "nothing answers yet, so nothing is claimed"
        );
    }

    #[test]
    fn the_engines_answer_is_set_against_the_disk() {
        // The engine's list is read first, then the disk's models it does
        // not hold are worked out from it, in the one report the page gets.
        let mut status = first_status();
        status.on_disk = vec![
            listed("Phi-4", "Microsoft", "a/phi-4"),
            listed("Gemma 4 26B", "Google", "a/gemma-4-26b-a4b"),
        ];
        let ids = ["b/phi-4-4bit".to_string(), "b/another-model".to_string()];
        answered(&mut status, &ids);
        assert!(status.reachable);
        assert_eq!(status.models.len(), 1);
        assert_eq!(status.hidden, 1);
        let names: Vec<&str> = status.unseen.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["Gemma 4 26B"]);
    }

    #[test]
    fn the_page_is_told_which_models_are_left_out_and_whose_engine_it_is() {
        let mut status = first_status();
        status.unseen = vec![listed("Phi-4", "Microsoft", "a/phi-4")];
        status.ours = true;
        let told = serde_json::to_value(&status).unwrap();
        assert_eq!(told["unseen"][0]["name"], "Phi-4");
        assert_eq!(told["ours"], true);
    }

    #[test]
    fn the_engine_address_stays_on_the_private_network() {
        for good in [
            "http://127.0.0.1:8080/v1",
            "http://localhost:8080/v1/",
            "http://[::1]:9000/v1",
            "http://192.168.1.50:8080/v1",
            "http://10.0.0.5:8080/v1",
            "http://172.31.0.1/v1",
        ] {
            assert!(checked_base_url(good).is_ok(), "{good} should be accepted");
        }
        for bad in [
            "https://127.0.0.1:8080/v1",
            "http://example.com/v1",
            "http://172.32.0.5:8080/v1",
            "http://127.0.0.1/v1?other=1",
            "http://127.0.0.1/v1#other",
            "http://127.0.0.1.example.com/v1",
            "http://user:pass@127.0.0.1:8080/v1",
            "file:///etc/hosts",
            "not an address",
        ] {
            assert!(checked_base_url(bad).is_err(), "{bad} should be refused");
        }
        assert_eq!(
            checked_base_url("http://localhost:8080/v1/").unwrap(),
            "http://localhost:8080/v1"
        );
    }

    #[test]
    fn stream_lines_survive_being_cut_anywhere() {
        let stream =
            ": keepalive 1/1\n\ndata: {\"text\": \"2\u{202f}+\u{202f}2\"}\n\ndata: [DONE]\n\n"
                .as_bytes();
        for cut in 1..stream.len() {
            let mut lines = SseLines::default();
            let mut payloads = lines.push(&stream[..cut]);
            payloads.extend(lines.push(&stream[cut..]));
            assert_eq!(
                payloads,
                ["{\"text\": \"2\u{202f}+\u{202f}2\"}", "[DONE]"],
                "cut at {cut}"
            );
        }
    }

    #[test]
    fn events_carry_their_kind() {
        let json = serde_json::to_value(ChatEvent::Answer {
            text: "4".to_string(),
        })
        .unwrap();
        assert_eq!(json, serde_json::json!({ "kind": "answer", "text": "4" }));
    }

    // Brad, 2026-11-17: "if they can't run asychronos then the models can
    // iterate on the question." The engine here holds one model at a time,
    // so the models on this computer take turns.
    #[test]
    fn models_on_this_computer_take_turns() {
        tauri::async_runtime::block_on(async {
            let turn = tokio::sync::Mutex::new(());
            let (_first_stop, mut first) = watch::channel(false);
            let answering = wait_for_turn(&turn, &mut first)
                .await
                .expect("the first model gets its turn");

            let (second_stop, mut second) = watch::channel(false);
            let waited =
                tokio::time::timeout(Duration::from_millis(50), wait_for_turn(&turn, &mut second))
                    .await;
            assert!(
                waited.is_err(),
                "a second model answered while the first still was"
            );

            drop(answering);
            let next =
                tokio::time::timeout(Duration::from_secs(1), wait_for_turn(&turn, &mut second))
                    .await;
            assert!(
                matches!(next, Ok(Some(_))),
                "the next model gets its turn once the first is done"
            );
            drop(next);

            let _held = turn.lock().await;
            let (third_stop, mut third) = watch::channel(false);
            third_stop.send(true).unwrap();
            let stopped =
                tokio::time::timeout(Duration::from_secs(1), wait_for_turn(&turn, &mut third))
                    .await;
            assert!(
                matches!(stopped, Ok(None)),
                "a model stopped while it waits never takes its turn"
            );
            drop(second_stop);
        });
    }

    // Brad, 2026-11-24: "many models at once on the LAN". Each server on the
    // rig holds its own model, so a rig model waits for no turn here.
    #[test]
    fn a_rig_model_answers_while_a_model_here_holds_the_turn() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            while let Ok(read) = stream.read(&mut buffer) {
                if read == 0 {
                    return;
                }
                request.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&request).to_lowercase();
                let Some(end) = text.find("\r\n\r\n") else {
                    continue;
                };
                let length = text[..end]
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if request.len() >= end + 4 + length {
                    break;
                }
            }
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
                  data: {\"choices\":[{\"delta\":{\"content\":\"from the rig\"}}]}\n\n\
                  data: [DONE]\n\n",
            );
        });

        let place = std::env::temp_dir().join(format!("rusty-engine-rig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(&place).unwrap();
        let lan = LanGate::new(place.join("lan-gate"));
        lan.gate().set(true).unwrap();
        let outside = Outside::new(place.join("outside.json"));
        let rig = Rig::new(place.join("rig.json"));
        rig.save(&rig::Plan {
            cards: vec![rig::Card {
                name: "Card one".to_string(),
                memory_gb: 96.0,
                ..rig::Card::default()
            }],
            helper: None,
            models: vec![rig::RigModel {
                name: "Phi".to_string(),
                address,
                model: "phi-4-q4".to_string(),
                shares: vec![rig::Share {
                    card: 0,
                    percent: 50,
                }],
                ..rig::RigModel::default()
            }],
        })
        .unwrap();
        let chats = Chats::default();
        let request = ChatRequest {
            model: "rig:m1".to_string(),
            messages: vec![ChatMessage {
                role: "user".to_string(),
                content: "Hello?".to_string(),
                images: Vec::new(),
            }],
            max_tokens: None,
        };
        let done = tauri::async_runtime::block_on(async {
            let _held = chats.turn.lock().await;
            let (_stop, mut stopped) = watch::channel(false);
            tokio::time::timeout(
                Duration::from_secs(5),
                route(
                    &chats,
                    &Gate::at(false),
                    &lan,
                    &outside,
                    &rig,
                    &Others {
                        installs: &crate::installs::Installs::new(place.join("installs.json")),
                        breaker: Gate::at(false),
                    },
                    &request,
                    &mut stopped,
                    |_| {},
                ),
            )
            .await
            .expect("the rig model waited for the turn here")
        });
        assert_eq!(done.unwrap().answer, "from the rig");
        std::fs::remove_dir_all(&place).unwrap();
    }

    /// Needs the engine running with Phi-4 on hand: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn live_two_plus_two() {
        let base = base_url().unwrap();
        let ids = tauri::async_runtime::block_on(fetch_model_ids(&base))
            .expect("the engine is not answering");
        let model = allowed_models(&ids)
            .into_iter()
            .next()
            .expect("no listed model on the engine");
        let request = ChatRequest {
            model: model.id,
            messages: vec![ChatMessage {
                role: "user".to_string(),
                content: "What is 2+2? One short sentence.".to_string(),
                images: Vec::new(),
            }],
            max_tokens: Some(200),
        };
        let (_stop, mut stopped) = watch::channel(false);
        let mut events = Vec::new();
        let done =
            tauri::async_runtime::block_on(run_chat(&base, &request, &mut stopped, |event| {
                events.push(event)
            }))
            .unwrap();
        assert!(done.answer.contains('4'), "answer was {:?}", done.answer);
        assert!(!done.answer.contains("<|"));
        assert_eq!(rebuilt(&events).answer.trim(), done.answer);
        assert!(done.completion_tokens.unwrap_or(0) > 0);
    }
}
