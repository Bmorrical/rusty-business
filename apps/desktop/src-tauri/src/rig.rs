//! The rig: many models at once on servers on the private network.
//!
//! It answers Brad's ask, 2026-11-24: "many models at once on the LAN, a pie
//! per card, a slider per model, shares can span cards".
//!
//! The person lays out a plan: the rig's cards (up to four, each with its
//! memory), and the models served on it, each at its own address with a share
//! of one or more cards. The plan is kept in the app's own folder, readable by
//! this account alone. The app shows each card as a pie and each model's
//! share, and works out the split a server would be started with.
//!
//! A model on the rig is asked like the engine on the LAN: only while the LAN
//! gate is on, at a private address with no proxy or redirects, and only a
//! model on the app's list. Each server holds its own model, so rig models
//! wait for no turn here and many answer at once. A picture never goes to the
//! rig. A server that asks for a key gets it from the person's own file, read
//! for one chat and never shown.
//!
//! The split goes to the rig too. Brad, 2026-11-25: "I can assign a model to
//! a worker node, or logically split it's resource parts. this requires
//! containerization, and heavy orchistration". His answers, 2026-11-28: what
//! takes the split is "Own helper + Compose", a card is split "Both" ways,
//! "You pick the cards" for each model, and "Split yes, models if set".
//!
//! A card is split in shares, each model's server capped at its part of the
//! card's compute and memory, or cut into two, three, four, or seven hardware
//! slices, a model to each. The rig helper, `scripts/rig-helper.mjs`, runs on
//! the rig and starts one server per model with Docker Compose. The app sends
//! it the split signed with the helper's key, the way one install asks
//! another, and shows its answer only once it proves it came from the helper.
//! The split names cards, shares, model files, and ports, never a key.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::engine::{self, ChatDone, ChatEvent, ChatRequest};
use crate::gate::LanGate;
use crate::{courier, handshake, outside, vision};

/// What a rig model's chat id starts with.
const PREFIX: &str = "rig:";
/// The most cards a rig plan holds.
const CARDS_MOST: usize = 4;
/// The most models a rig plan holds.
const MODELS_MOST: usize = 16;
/// The longest name for a card or a model.
const NAME_MOST: usize = 40;
/// The longest id a server's model may have.
const MODEL_ID_MOST: usize = 200;
/// The most memory, in GB, a card or a model may say.
const MEMORY_MOST: f64 = 4096.0;

const GONE: &str = "That model is no longer on your rig plan.";

/// How many even hardware slices a card may be cut into.
pub const SLICE_COUNTS: [u8; 4] = [2, 3, 4, 7];
/// The longest model file name.
const FILE_MOST: usize = 200;
/// The id the app signs a split with.
const SPLIT_ID: &str = "rusty-business";
/// How long the helper may take to start a split: Docker may fetch an image.
const SPLIT_WAIT: Duration = Duration::from_secs(600);
const NO_HELPER: &str = "Give the rig helper's address and key file first.";
const HELPER_SILENT: &str = "The rig helper is not answering.";
const HELPER_REFUSED: &str =
    "The rig helper turned the split away. Check it holds the same key as your key file.";
const HELPER_UNPROVEN: &str =
    "The answer did not prove it came from the rig helper, so it was not shown.";

// ---------------------------------------------------------------------------
// The plan
// ---------------------------------------------------------------------------

/// How a card is split between its models.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Each model's server gets its share of the card's compute and memory.
    #[default]
    Shares,
    /// The card is cut into even hardware slices, one model to each.
    Slices,
}

/// One card on the rig.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub name: String,
    pub memory_gb: f64,
    #[serde(default)]
    pub mode: Mode,
    /// How many slices, for a card in slices; 0 for a card in shares.
    #[serde(default)]
    pub slices: u8,
}

/// A model's share of one card, by the card's place in the plan.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Share {
    pub card: usize,
    pub percent: u8,
}

/// One model served on the rig.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RigModel {
    /// The plan's own id for it, `m1`, `m2`, and so on. Empty for a new one.
    #[serde(default)]
    pub id: String,
    /// What the person calls it.
    pub name: String,
    /// The server's address, such as 192.168.1.20:8091.
    pub address: String,
    /// The model's id on that server. It must be on the app's list.
    pub model: String,
    /// The path to the file that holds the server's key, if it asks for one.
    #[serde(default)]
    pub key_file: Option<String>,
    /// The memory the model needs, in GB, if the person knows it.
    #[serde(default)]
    pub needs_gb: Option<f64>,
    /// The model's file in the rig's models folder, for the rig helper.
    #[serde(default)]
    pub file: Option<String>,
    pub shares: Vec<Share>,
}

/// The rig helper: where it listens, and the file that holds its key.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Helper {
    pub address: String,
    #[serde(default)]
    pub key_file: String,
}

/// The rig as the person laid it out.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub cards: Vec<Card>,
    pub models: Vec<RigModel>,
    #[serde(default)]
    pub helper: Option<Helper>,
}

/// A name the window can show: trimmed, not empty, not too long, and with no
/// control characters.
fn checked_name(name: &str, what: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(format!("Give {what} a name."));
    }
    if name.chars().count() > NAME_MOST || name.chars().any(char::is_control) {
        return Err(format!(
            "Keep {what}'s name to {NAME_MOST} letters, on one line."
        ));
    }
    Ok(name.to_string())
}

fn checked_memory(memory: f64, what: &str) -> Result<f64, String> {
    if !memory.is_finite() || memory <= 0.0 || memory > MEMORY_MOST {
        return Err(format!(
            "Give {what}'s memory in GB, more than 0 and at most {MEMORY_MOST}."
        ));
    }
    Ok(memory)
}

/// A server's address, made whole: `http://` when none is given, and `/v1`
/// when no path is. It must be on this computer or the private network.
pub(crate) fn checked_address(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    let whole = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("http://{raw}")
    };
    let mut url = reqwest::Url::parse(&whole).map_err(|_| {
        "Give the server's address on your private network, such as 192.168.1.20:8091.".to_string()
    })?;
    if url.path() == "/" || url.path().is_empty() {
        url.set_path("/v1");
    }
    engine::checked_base_url(url.as_str())
}

/// A model file's name: a plain `.gguf` name, with no folder in it.
fn checked_file(file: &str, name: &str) -> Result<String, String> {
    let file = file.trim();
    let plain = file.len() <= FILE_MOST
        && file.ends_with(".gguf")
        && file.len() > ".gguf".len()
        && file
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && !file.contains("..");
    if !plain {
        return Err(format!(
            "Give {name}'s file as a plain .gguf name in the rig's models folder, such as phi-4-q4.gguf."
        ));
    }
    Ok(file.to_string())
}

/// The rig helper, checked: a private address, and a file that holds a key.
fn checked_helper(helper: Option<&Helper>) -> Result<Option<Helper>, String> {
    let Some(helper) = helper else {
        return Ok(None);
    };
    let address = helper.address.trim();
    let key_file = helper.key_file.trim();
    if address.is_empty() && key_file.is_empty() {
        return Ok(None);
    }
    let address = checked_address(address).map_err(|error| format!("The rig helper: {error}"))?;
    if key_file.is_empty() {
        return Err("Give the rig helper's key file: a split is always signed.".to_string());
    }
    // Read once, so a path that holds no key is refused now. The key is
    // dropped at once.
    outside::lan_key(key_file).map_err(|error| format!("The rig helper: {error}"))?;
    Ok(Some(Helper {
        address,
        key_file: key_file.to_string(),
    }))
}

/// The plan, checked before it is kept. Each model keeps its id, and a new
/// one is given the next free one.
pub(crate) fn checked_plan(plan: &Plan) -> Result<Plan, String> {
    if plan.cards.len() > CARDS_MOST {
        return Err(format!("A rig plan holds at most {CARDS_MOST} cards."));
    }
    if plan.models.len() > MODELS_MOST {
        return Err(format!("A rig plan holds at most {MODELS_MOST} models."));
    }
    if !plan.models.is_empty() && plan.cards.is_empty() {
        return Err("Add a card before you add a model.".to_string());
    }
    let mut cards = Vec::new();
    for (place, card) in plan.cards.iter().enumerate() {
        let what = format!("card {}", place + 1);
        let name = checked_name(&card.name, &what)?;
        let slices = match card.mode {
            Mode::Shares => 0,
            Mode::Slices if SLICE_COUNTS.contains(&card.slices) => card.slices,
            Mode::Slices => {
                return Err(format!("Cut {name} into 2, 3, 4, or 7 slices."));
            }
        };
        cards.push(Card {
            memory_gb: checked_memory(card.memory_gb, &what)?,
            name,
            mode: card.mode,
            slices,
        });
    }

    let mut taken = vec![0u32; cards.len()];
    let mut models: Vec<RigModel> = Vec::new();
    for model in &plan.models {
        let name = checked_name(&model.name, "each model")?;
        let address = checked_address(&model.address)?;
        let id = model.model.trim();
        if id.is_empty() || id.chars().count() > MODEL_ID_MOST {
            return Err(format!("Give {name}'s model id as its server names it."));
        }
        let Some(entry) = engine::catalog_entry(id) else {
            return Err(format!("{name}: that model is not on this app's list."));
        };
        if entry.pictures {
            return Err(format!(
                "{name}: a model that reads pictures stays on this computer."
            ));
        }
        let key_file = match model.key_file.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(given) => {
                // Read once, so a path that holds no key is refused now. The
                // key is dropped at once.
                outside::lan_key(given).map_err(|error| format!("{name}: {error}"))?;
                Some(given.to_string())
            }
        };
        let needs_gb = match model.needs_gb {
            None => None,
            Some(needs) => Some(checked_memory(needs, &name)?),
        };
        let file = match model.file.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(given) => Some(checked_file(given, &name)?),
        };
        if model.shares.is_empty() {
            return Err(format!("Give {name} a share of at least one card."));
        }
        let mut shares = Vec::new();
        for share in &model.shares {
            if share.card >= cards.len() {
                return Err(format!(
                    "{name} has a share of a card that is not on the plan."
                ));
            }
            if !(1..=100).contains(&share.percent) {
                return Err(format!(
                    "{name}'s share of a card is from 1 to 100 percent."
                ));
            }
            let card = &cards[share.card];
            if card.mode == Mode::Slices {
                if model.shares.len() != 1 {
                    return Err(format!(
                        "{name} is in a slice of {}, so it has no share of another card.",
                        card.name
                    ));
                }
                let slice = 100 / card.slices;
                if share.percent != slice {
                    return Err(format!(
                        "{name}'s share of {} is one slice, {slice} percent.",
                        card.name
                    ));
                }
            }
            if shares.iter().any(|kept: &Share| kept.card == share.card) {
                return Err(format!(
                    "{name} has two shares of {}.",
                    cards[share.card].name
                ));
            }
            taken[share.card] += u32::from(share.percent);
            if taken[share.card] > 100 {
                return Err(format!(
                    "{} is shared past 100 percent.",
                    cards[share.card].name
                ));
            }
            shares.push(share.clone());
        }
        shares.sort_by_key(|share| share.card);
        models.push(RigModel {
            id: model.id.trim().to_string(),
            name,
            address,
            model: id.to_string(),
            key_file,
            needs_gb,
            file,
            shares,
        });
    }

    // Keep each id that is well formed and not taken twice; give the rest
    // the next free one.
    let well_formed = |id: &str| {
        id.strip_prefix('m').is_some_and(|number| {
            (1..=3).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit())
        })
    };
    let mut kept: Vec<String> = Vec::new();
    for model in &mut models {
        if well_formed(&model.id) && !kept.contains(&model.id) {
            kept.push(model.id.clone());
        } else {
            model.id.clear();
        }
    }
    let mut next = 1;
    for model in &mut models {
        if model.id.is_empty() {
            while kept.contains(&format!("m{next}")) {
                next += 1;
            }
            model.id = format!("m{next}");
            kept.push(model.id.clone());
        }
    }
    Ok(Plan {
        cards,
        models,
        helper: checked_helper(plan.helper.as_ref())?,
    })
}

// ---------------------------------------------------------------------------
// What the window shows
// ---------------------------------------------------------------------------

/// One model's slice of a card's pie.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Slice {
    pub id: String,
    pub name: String,
    pub percent: u8,
}

/// One card, as a pie: its slices and what is free.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardView {
    pub name: String,
    pub memory_gb: f64,
    pub slices: Vec<Slice>,
    pub free: u8,
}

/// One model, as the window shows it and the chat finds it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelView {
    pub id: String,
    /// The id the page chats with, `rig:m1`.
    pub chat_id: String,
    pub name: String,
    /// The model's name on the app's list.
    pub listed_as: String,
    /// The server, as host and port.
    pub place: String,
    /// How many cards its shares come to, such as 1.5.
    pub cards: f64,
    /// The memory its shares come to, in GB.
    pub memory_gb: f64,
    /// Whether that is enough, when the person said what it needs.
    pub room: Option<bool>,
    /// The split across the plan's cards, in their order, such as "2,2,1",
    /// for the server's --tensor-split.
    pub split: String,
    pub context: u32,
}

/// The rig plan and what it comes to.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RigView {
    pub plan: Plan,
    pub cards: Vec<CardView>,
    pub models: Vec<ModelView>,
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// A model's shares as the smallest whole proportions, one per card.
fn split_of(shares: &[Share], cards: usize) -> String {
    let mut parts = vec![0u32; cards];
    for share in shares {
        if let Some(part) = parts.get_mut(share.card) {
            *part = u32::from(share.percent);
        }
    }
    let common = parts.iter().copied().fold(0, gcd).max(1);
    parts
        .iter()
        .map(|part| (part / common).to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn place_of(address: &str) -> String {
    reqwest::Url::parse(address)
        .ok()
        .and_then(|url| {
            let host = url.host_str()?.to_string();
            Some(match url.port() {
                Some(port) => format!("{host}:{port}"),
                None => host,
            })
        })
        .unwrap_or_default()
}

fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// What a checked plan comes to.
pub(crate) fn view_of(plan: &Plan) -> RigView {
    let cards = plan
        .cards
        .iter()
        .enumerate()
        .map(|(place, card)| {
            let slices: Vec<Slice> = plan
                .models
                .iter()
                .filter_map(|model| {
                    let share = model.shares.iter().find(|share| share.card == place)?;
                    Some(Slice {
                        id: model.id.clone(),
                        name: model.name.clone(),
                        percent: share.percent,
                    })
                })
                .collect();
            let used: u32 = slices.iter().map(|slice| u32::from(slice.percent)).sum();
            CardView {
                name: card.name.clone(),
                memory_gb: card.memory_gb,
                slices,
                free: u8::try_from(100u32.saturating_sub(used)).unwrap_or(0),
            }
        })
        .collect();
    let models = plan
        .models
        .iter()
        .map(|model| {
            let cards: f64 = model
                .shares
                .iter()
                .map(|share| f64::from(share.percent) / 100.0)
                .sum();
            let memory: f64 = model
                .shares
                .iter()
                .filter_map(|share| {
                    let card = plan.cards.get(share.card)?;
                    Some(card.memory_gb * f64::from(share.percent) / 100.0)
                })
                .sum();
            let entry = engine::catalog_entry(&model.model);
            ModelView {
                id: model.id.clone(),
                chat_id: format!("{PREFIX}{}", model.id),
                name: model.name.clone(),
                listed_as: entry
                    .map(|entry| entry.name.to_string())
                    .unwrap_or_default(),
                place: place_of(&model.address),
                cards: round(cards),
                memory_gb: round(memory),
                room: model.needs_gb.map(|needs| memory + 1e-9 >= needs),
                split: split_of(&model.shares, plan.cards.len()),
                context: entry.map_or(0, |entry| entry.context),
            }
        })
        .collect();
    RigView {
        plan: plan.clone(),
        cards,
        models,
    }
}

// ---------------------------------------------------------------------------
// Keeping it
// ---------------------------------------------------------------------------

/// The rig plan, kept in the app's own folder.
pub struct Rig {
    file: PathBuf,
    plan: Mutex<Plan>,
}

impl Rig {
    /// The plan as last kept. A file that cannot be read, or a plan that no
    /// longer passes its checks, is an empty plan.
    pub fn new(file: PathBuf) -> Self {
        let plan = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<Plan>(&text).ok())
            .and_then(|plan| checked_plan(&plan).ok())
            .unwrap_or_default();
        Self {
            file,
            plan: Mutex::new(plan),
        }
    }

    pub fn view(&self) -> RigView {
        view_of(
            &self
                .plan
                .lock()
                .map(|plan| plan.clone())
                .unwrap_or_default(),
        )
    }

    /// Checks the plan, keeps it, and uses it from the next chat on.
    pub fn save(&self, plan: &Plan) -> Result<RigView, String> {
        let plan = checked_plan(plan)?;
        keep(&self.file, &plan)?;
        let view = view_of(&plan);
        *self
            .plan
            .lock()
            .map_err(|_| "The app could not take the rig plan.".to_string())? = plan;
        Ok(view)
    }

    /// The model on the plan with this chat id.
    fn find(&self, chat_id: &str) -> Option<RigModel> {
        let id = chat_id.strip_prefix(PREFIX)?;
        let plan = self.plan.lock().ok()?;
        plan.models.iter().find(|model| model.id == id).cloned()
    }
}

/// Writes the plan readable by this account alone, whole or not at all.
fn keep(file: &Path, plan: &Plan) -> Result<(), String> {
    let unkept = |error: std::io::Error| format!("The app could not keep the rig plan: {error}.");
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(unkept)?;
    }
    let text = serde_json::to_string_pretty(plan).map_err(|error| error.to_string())?;
    let part = file.with_extension("part");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = options.open(&part).map_err(unkept)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&part, fs::Permissions::from_mode(0o600)).map_err(unkept)?;
    }
    out.write_all(text.as_bytes())
        .and_then(|()| out.sync_all())
        .map_err(unkept)?;
    drop(out);
    fs::rename(&part, file).map_err(unkept)
}

// ---------------------------------------------------------------------------
// Asking it
// ---------------------------------------------------------------------------

/// True for a chat id of a model on the rig.
pub fn is_rig(id: &str) -> bool {
    id.starts_with(PREFIX)
}

/// One chat with a model on the rig. It runs only while the LAN gate is on,
/// stops when the gate is turned off, and waits for no turn: each server
/// holds its own model.
pub(crate) async fn run_chat(
    lan: &LanGate,
    rig: &Rig,
    request: &ChatRequest,
    stopped: &mut watch::Receiver<bool>,
    emit: impl FnMut(ChatEvent),
) -> Result<ChatDone, String> {
    if vision::has_pictures(&request.messages) {
        return Err(vision::STAYS_HERE.to_string());
    }
    let Some(model) = rig.find(&request.model) else {
        return Err(GONE.to_string());
    };
    let asked = ChatRequest {
        model: model.model.clone(),
        ..request.clone()
    };
    lan.run(async {
        let key = match model.key_file.as_deref() {
            Some(path) => Some(outside::lan_key(path)?),
            None => None,
        };
        engine::run_chat_keyed(
            &model.address,
            &asked,
            key.as_ref().map(outside::Key::text),
            stopped,
            emit,
        )
        .await
    })
    .await
}

// ---------------------------------------------------------------------------
// Handing the split to the rig
// ---------------------------------------------------------------------------

/// The split the rig helper is sent. It holds no key and no path on this
/// computer: a model's server reads its key from the rig's own keys folder.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Split {
    cards: Vec<SplitCard>,
    models: Vec<SplitModel>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SplitCard {
    mode: Mode,
    #[serde(skip_serializing_if = "is_zero")]
    slices: u8,
    memory_gb: f64,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SplitModel {
    id: String,
    file: String,
    port: u16,
    /// The model id its server answers to.
    alias: String,
    /// Whether its server asks for a key.
    gated: bool,
    shares: Vec<SplitShare>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SplitShare {
    card: usize,
    percent: u8,
    /// Which of the card's slices, for a card in slices.
    #[serde(skip_serializing_if = "Option::is_none")]
    slice: Option<u8>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(value: &u8) -> bool {
    *value == 0
}

fn host_and_port(address: &str) -> Option<(String, Option<u16>)> {
    let url = reqwest::Url::parse(address).ok()?;
    Some((url.host_str()?.to_string(), url.port()))
}

/// A list in words: "A", "A and B", or "A, B, and C".
fn in_words(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

/// What the rig helper is sent for a checked plan. Each model must be on
/// the helper's own computer, at a port of its own, with its file named.
fn split_for(plan: &Plan) -> Result<Split, String> {
    let helper = plan.helper.as_ref().ok_or(NO_HELPER)?;
    let (helper_host, helper_port) = host_and_port(&helper.address).ok_or(NO_HELPER)?;
    let helper_port = helper_port.unwrap_or(80);
    let mut ports: Vec<(u16, &str)> = Vec::new();
    let mut next_slice = vec![0u8; plan.cards.len()];
    let mut models = Vec::new();
    for model in &plan.models {
        let name = &model.name;
        let (host, port) = host_and_port(&model.address).unwrap_or_default();
        if host != helper_host {
            return Err(format!(
                "{name} is at {}, and the rig helper is at {}. A split starts models on the helper's own computer.",
                place_of(&model.address),
                place_of(&helper.address)
            ));
        }
        let Some(port) = port.filter(|port| *port >= 1024) else {
            return Err(format!(
                "Give {name}'s address with a port of its own from 1024 to 65535, such as {helper_host}:8091."
            ));
        };
        if port == helper_port {
            return Err(format!("{name} is at the rig helper's own port."));
        }
        if let Some((_, other)) = ports.iter().find(|(taken, _)| *taken == port) {
            return Err(format!("{other} and {name} are at one port."));
        }
        ports.push((port, name));
        let Some(file) = model.file.clone() else {
            return Err(format!(
                "Give {name}'s file, the .gguf in the rig's models folder."
            ));
        };
        if !model
            .model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'/' | b'-'))
            || !model
                .model
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_alphanumeric())
        {
            return Err(format!(
                "{name}'s model id has letters its server cannot be started with."
            ));
        }
        let shares = model
            .shares
            .iter()
            .map(|share| {
                let sliced = plan.cards[share.card].mode == Mode::Slices;
                SplitShare {
                    card: share.card,
                    percent: share.percent,
                    slice: sliced.then(|| {
                        let slice = next_slice[share.card];
                        next_slice[share.card] += 1;
                        slice
                    }),
                }
            })
            .collect();
        models.push(SplitModel {
            id: model.id.clone(),
            file,
            port,
            alias: model.model.clone(),
            gated: model.key_file.is_some(),
            shares,
        });
    }
    let cards = plan
        .cards
        .iter()
        .map(|card| SplitCard {
            mode: card.mode,
            slices: card.slices,
            memory_gb: card.memory_gb,
        })
        .collect();
    Ok(Split { cards, models })
}

/// What the rig helper says, as the window may show it.
#[derive(Debug, Default, Deserialize)]
struct HelperSaid {
    #[serde(default)]
    started: Vec<String>,
    #[serde(default)]
    error: Option<String>,
}

fn their_words(words: &str) -> String {
    words
        .chars()
        .filter(|letter| !letter.is_control())
        .take(200)
        .collect()
}

/// Sends the kept plan's split to the rig helper, signed, and reads the
/// answer only once it proves it came from the helper. It runs only while
/// the LAN gate is on.
async fn hand_split(lan: &LanGate, rig: &Rig) -> Result<String, String> {
    let plan = rig
        .plan
        .lock()
        .map(|plan| plan.clone())
        .map_err(|_| "The app could not take the rig plan.".to_string())?;
    let split = split_for(&plan)?;
    let helper = plan.helper.clone().ok_or(NO_HELPER)?;
    let body = serde_json::to_vec(&split).map_err(|error| error.to_string())?;
    lan.run(async {
        let key = outside::lan_key(&helper.key_file)?;
        let secret = handshake::secret_of(key.text());
        drop(key);
        let nonce = handshake::hex(&courier::random::<32>()?);
        let said = handshake::sign(&secret, SPLIT_ID, &nonce, courier::seconds_now(), &body);
        let response = engine::client()?
            .post(format!("{}/split", helper.address))
            .timeout(SPLIT_WAIT)
            .header("Content-Type", "application/json")
            .header(handshake::SIGNED, said)
            .body(body.clone())
            .send()
            .await
            .map_err(|_| HELPER_SILENT.to_string())?;
        let proof = response
            .headers()
            .get(handshake::PROOF)
            .and_then(|value| value.to_str().ok());
        if !handshake::proven(&secret, &nonce, proof) {
            return Err(if response.status().as_u16() == 401 {
                HELPER_REFUSED.to_string()
            } else {
                HELPER_UNPROVEN.to_string()
            });
        }
        let status = response.status();
        let answer: HelperSaid = response.json().await.unwrap_or_default();
        if !status.is_success() {
            return Err(match answer.error {
                Some(words) => format!("The rig helper said: {}", their_words(&words)),
                None => format!("The rig helper answered {}.", status.as_u16()),
            });
        }
        let names: Vec<String> = plan
            .models
            .iter()
            .filter(|model| answer.started.contains(&model.id))
            .map(|model| model.name.clone())
            .collect();
        Ok(if plan.models.is_empty() {
            "The rig helper stopped every model.".to_string()
        } else if names.is_empty() {
            "The rig helper started none of the models.".to_string()
        } else {
            format!("The rig helper started {}.", in_words(&names))
        })
    })
    .await
}

#[tauri::command]
pub fn rig_status(rig: tauri::State<'_, Rig>) -> RigView {
    rig.view()
}

#[tauri::command]
pub fn save_rig(rig: tauri::State<'_, Rig>, plan: Plan) -> Result<RigView, String> {
    rig.save(&plan)
}

#[tauri::command]
pub async fn send_split(
    lan: tauri::State<'_, LanGate>,
    rig: tauri::State<'_, Rig>,
) -> Result<String, String> {
    hand_split(&lan, &rig).await
}

#[cfg(test)]
mod tests {
    // Brad, 2026-11-24: "many models at once on the LAN, a pie per card, a
    // slider per model, shares can span cards".
    use super::*;
    use crate::engine::ChatMessage;
    use std::io::Read;
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    use tauri::async_runtime::block_on;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("rusty-rig-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn card(name: &str, memory_gb: f64) -> Card {
        Card {
            mode: Mode::Shares,
            slices: 0,
            name: name.to_string(),
            memory_gb,
        }
    }

    fn model(name: &str, address: &str, shares: &[(usize, u8)]) -> RigModel {
        RigModel {
            name: name.to_string(),
            address: address.to_string(),
            model: "phi-4-q4".to_string(),
            shares: shares
                .iter()
                .map(|&(card, percent)| Share { card, percent })
                .collect(),
            ..RigModel::default()
        }
    }

    fn lan(place: &Path, open: bool) -> LanGate {
        let lan = LanGate::new(place.join("lan-gate"));
        if open {
            lan.gate().set(true).unwrap();
        }
        lan
    }

    fn question() -> ChatRequest {
        ChatRequest {
            model: String::new(),
            messages: vec![ChatMessage {
                role: "user".to_string(),
                content: "Hello?".to_string(),
                images: Vec::new(),
            }],
            max_tokens: None,
        }
    }

    fn ask(lan: &LanGate, rig: &Rig, id: &str) -> Result<ChatDone, String> {
        block_on(asked(lan, rig, id))
    }

    async fn asked(lan: &LanGate, rig: &Rig, id: &str) -> Result<ChatDone, String> {
        let (_stop, mut stopped) = watch::channel(false);
        let request = ChatRequest {
            model: id.to_string(),
            ..question()
        };
        run_chat(lan, rig, &request, &mut stopped, |_| {}).await
    }

    /// How a stand-in llama-server answers.
    #[derive(Clone, Copy)]
    enum Answer {
        /// Waits until this many stand-ins sharing `arrived` have been asked,
        /// then says "together", or "alone" after five seconds.
        Together(usize),
        /// Sends a piece every 50 ms until the app hangs up.
        Endless,
    }

    /// A stand-in llama-server on this computer for one chat. It keeps what
    /// it was sent.
    fn fake(answer: Answer, arrived: Arc<AtomicUsize>) -> (String, Arc<Mutex<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        let seen = Arc::new(Mutex::new(String::new()));
        let kept = seen.clone();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            loop {
                let Ok(read) = stream.read(&mut buffer) else {
                    return;
                };
                if read == 0 {
                    return;
                }
                request.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&request).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())?
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        *kept.lock().unwrap() = text;
                        break;
                    }
                }
            }
            let piece = |text: &str| {
                format!(
                    "data: {}\n\n",
                    serde_json::json!({ "choices": [{ "delta": { "content": text } }] })
                )
            };
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            );
            match answer {
                Answer::Together(count) => {
                    arrived.fetch_add(1, Ordering::SeqCst);
                    let start = Instant::now();
                    while arrived.load(Ordering::SeqCst) < count
                        && start.elapsed() < Duration::from_secs(5)
                    {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    let word = if arrived.load(Ordering::SeqCst) >= count {
                        "together"
                    } else {
                        "alone"
                    };
                    let _ = stream.write_all(piece(word).as_bytes());
                    let _ = stream.write_all(b"data: [DONE]\n\n");
                }
                Answer::Endless => {
                    let start = Instant::now();
                    while start.elapsed() < Duration::from_secs(30) {
                        if stream.write_all(piece("more ").as_bytes()).is_err() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            }
        });
        (address, seen)
    }

    fn rig_with(place: &Path, models: Vec<RigModel>) -> Rig {
        let rig = Rig::new(place.join("rig.json"));
        rig.save(&Plan {
            helper: None,
            cards: vec![card("Card one", 96.0), card("Card two", 96.0)],
            models,
        })
        .unwrap();
        rig
    }

    #[test]
    fn a_plan_is_checked_before_it_is_kept() {
        let cards = vec![card("Card one", 96.0), card("Card two", 48.0)];
        let good = Plan {
            helper: None,
            cards: cards.clone(),
            models: vec![model("Phi", "192.168.1.20:8091", &[(0, 50), (1, 25)])],
        };
        let checked = checked_plan(&good).unwrap();
        assert_eq!(checked.models[0].address, "http://192.168.1.20:8091/v1");
        assert_eq!(checked.models[0].id, "m1");
        assert!(
            checked_plan(&Plan::default()).is_ok(),
            "an empty plan is refused"
        );

        let refused = |plan: Plan, why: &str| {
            assert!(checked_plan(&plan).is_err(), "{why} was let through");
        };
        let mut five = good.clone();
        five.cards = vec![card("A", 8.0); 5];
        refused(five, "a fifth card");
        let mut many = good.clone();
        many.models = vec![model("Phi", "192.168.1.20:8091", &[(0, 1)]); 17];
        refused(many, "a seventeenth model");
        refused(
            Plan {
                helper: None,
                cards: Vec::new(),
                models: good.models.clone(),
            },
            "a model with no card",
        );
        for (name, memory) in [
            ("", 8.0),
            ("A name far longer than forty letters, surely", 8.0),
            ("Two\nlines", 8.0),
            ("A", 0.0),
            ("A", f64::NAN),
            ("A", 5000.0),
        ] {
            let mut bad = good.clone();
            bad.cards[0] = card(name, memory);
            refused(bad, &format!("the card {name:?} at {memory} GB"));
        }
        for address in [
            "8.8.8.8:8091",
            "https://192.168.1.20:8091",
            "http://me:pw@192.168.1.20:8091",
            "api.example.com",
            "",
        ] {
            let mut bad = good.clone();
            bad.models[0].address = address.to_string();
            refused(bad, &format!("the address {address:?}"));
        }
        for id in ["", "qwen-3-8b", "deepseek-r1", "phi-3.5-vision-instruct"] {
            let mut bad = good.clone();
            bad.models[0].model = id.to_string();
            refused(bad, &format!("the model {id:?}"));
        }
        for shares in [
            vec![],
            vec![(0, 0)],
            vec![(0, 101)],
            vec![(2, 50)],
            vec![(0, 30), (0, 30)],
        ] {
            let mut bad = good.clone();
            bad.models[0].shares = shares
                .iter()
                .map(|&(card, percent)| Share { card, percent })
                .collect();
            refused(bad, &format!("the shares {shares:?}"));
        }
        let mut full = good.clone();
        full.models
            .push(model("Gemma", "192.168.1.21:8092", &[(0, 51)]));
        refused(full, "a card shared past 100 percent");
        let mut needs = good.clone();
        needs.models[0].needs_gb = Some(-1.0);
        refused(needs, "a model that needs less than nothing");
        let mut key = good.clone();
        key.models[0].key_file = Some("rig.key".to_string());
        refused(key, "a key file that is not a whole path");
        let mut missing = good;
        missing.models[0].key_file = Some("/nowhere/rig.key".to_string());
        refused(missing, "a key file that is not there");
    }

    #[test]
    fn each_model_keeps_its_id_and_a_new_one_takes_the_next_free() {
        let mut plan = Plan {
            helper: None,
            cards: vec![card("Card one", 96.0)],
            models: vec![
                model("A", "192.168.1.20:8091", &[(0, 10)]),
                model("B", "192.168.1.20:8092", &[(0, 10)]),
                model("C", "192.168.1.20:8093", &[(0, 10)]),
                model("D", "192.168.1.20:8094", &[(0, 10)]),
            ],
        };
        plan.models[0].id = "m2".to_string();
        plan.models[2].id = "m2".to_string();
        plan.models[3].id = "rig:anything".to_string();
        let ids: Vec<String> = checked_plan(&plan)
            .unwrap()
            .models
            .into_iter()
            .map(|model| model.id)
            .collect();
        assert_eq!(ids, ["m2", "m1", "m3", "m4"]);
    }

    #[test]
    fn each_card_is_a_pie_and_a_share_can_span_cards() {
        let mut big = model("Big", "192.168.1.20:8091", &[(0, 50), (1, 50), (2, 25)]);
        big.needs_gb = Some(100.0);
        let mut small = model("Small", "192.168.1.20:8092", &[(1, 30)]);
        small.needs_gb = Some(40.0);
        let plan = checked_plan(&Plan {
            helper: None,
            cards: vec![card("One", 96.0), card("Two", 96.0), card("Three", 48.0)],
            models: vec![big, small],
        })
        .unwrap();
        let view = view_of(&plan);
        let pies: Vec<(Vec<(String, u8)>, u8)> = view
            .cards
            .iter()
            .map(|card| {
                (
                    card.slices
                        .iter()
                        .map(|slice| (slice.name.clone(), slice.percent))
                        .collect(),
                    card.free,
                )
            })
            .collect();
        assert_eq!(
            pies,
            [
                (vec![("Big".to_string(), 50)], 50),
                (vec![("Big".to_string(), 50), ("Small".to_string(), 30)], 20),
                (vec![("Big".to_string(), 25)], 75),
            ]
        );
        let big = &view.models[0];
        assert_eq!(big.chat_id, "rig:m1");
        assert_eq!(big.place, "192.168.1.20:8091");
        assert_eq!(big.listed_as, "Phi-4");
        assert_eq!(big.cards, 1.25);
        assert_eq!(big.memory_gb, 108.0);
        assert_eq!(big.room, Some(true));
        assert_eq!(big.split, "2,2,1");
        assert_eq!(big.context, 16_384);
        let small = &view.models[1];
        assert_eq!(small.split, "0,1,0");
        assert_eq!(small.memory_gb, 28.8);
        assert_eq!(small.room, Some(false), "28.8 GB was taken as room for 40");
    }

    #[test]
    fn the_plan_is_kept_for_this_account_alone_and_read_back() {
        let place = folder("kept");
        let rig = Rig::new(place.join("rig.json"));
        assert_eq!(rig.view().plan, Plan::default(), "a new rig has a plan");
        let view = rig
            .save(&Plan {
                helper: None,
                cards: vec![card("Card one", 96.0)],
                models: vec![model("Phi", "192.168.1.20:8091", &[(0, 40)])],
            })
            .unwrap();
        assert_eq!(
            Rig::new(place.join("rig.json")).view(),
            view,
            "the plan was not kept"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(place.join("rig.json"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "other accounts can read the plan");
        }
        // A refused plan changes nothing.
        assert!(
            rig.save(&Plan {
                helper: None,
                cards: vec![card("", 1.0)],
                models: Vec::new()
            })
            .is_err()
        );
        assert_eq!(rig.view(), view);
        // A kept plan that no longer passes is an empty one.
        fs::write(
            place.join("rig.json"),
            r#"{"cards":[{"name":"","memoryGb":1}],"models":[]}"#,
        )
        .unwrap();
        assert_eq!(
            Rig::new(place.join("rig.json")).view().plan,
            Plan::default()
        );
        fs::remove_dir_all(&place).unwrap();
    }

    #[test]
    fn two_rig_models_answer_at_once() {
        let place = folder("together");
        let arrived = Arc::new(AtomicUsize::new(0));
        let (one, _) = fake(Answer::Together(2), arrived.clone());
        let (two, _) = fake(Answer::Together(2), arrived);
        let rig = rig_with(
            &place,
            vec![
                model("One", &one, &[(0, 50)]),
                model("Two", &two, &[(1, 50)]),
            ],
        );
        let lan = lan(&place, true);
        let (first, second) = block_on(async {
            tokio::join!(asked(&lan, &rig, "rig:m1"), asked(&lan, &rig, "rig:m2"))
        });
        assert_eq!(
            first.unwrap().answer,
            "together",
            "the second waited for the first"
        );
        assert_eq!(second.unwrap().answer, "together");
        fs::remove_dir_all(&place).unwrap();
    }

    #[test]
    fn one_rig_model_that_cannot_be_reached_holds_up_no_other() {
        let place = folder("unreached");
        let (one, _) = fake(Answer::Together(1), Arc::new(AtomicUsize::new(0)));
        let closed = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("127.0.0.1:{}", listener.local_addr().unwrap().port())
        };
        let rig = rig_with(
            &place,
            vec![
                model("Away", &closed, &[(0, 50)]),
                model("Here", &one, &[(1, 50)]),
            ],
        );
        let lan = lan(&place, true);
        let (away, here) = block_on(async {
            tokio::join!(asked(&lan, &rig, "rig:m1"), asked(&lan, &rig, "rig:m2"))
        });
        assert_eq!(away.unwrap_err(), "The engine is not answering.");
        assert_eq!(here.unwrap().answer, "together");
        fs::remove_dir_all(&place).unwrap();
    }

    #[test]
    fn a_rig_model_is_asked_only_while_the_lan_gate_is_on() {
        let place = folder("gate");
        let arrived = Arc::new(AtomicUsize::new(0));
        let (one, seen) = fake(Answer::Together(1), arrived);
        let rig = rig_with(&place, vec![model("One", &one, &[(0, 50)])]);
        let error = ask(&lan(&place, false), &rig, "rig:m1").unwrap_err();
        assert!(error.starts_with("The LAN gate is off."), "{error}");
        assert!(
            seen.lock().unwrap().is_empty(),
            "the server was reached with the gate off"
        );
        assert_eq!(ask(&lan(&place, true), &rig, "rig:m9").unwrap_err(), GONE);
        let asked = ask(&lan(&place, true), &rig, "rig:m1").unwrap();
        assert_eq!(asked.answer, "together");
        // The server is asked for its own model id, on the app's list.
        assert!(seen.lock().unwrap().contains(r#""model":"phi-4-q4""#));
        fs::remove_dir_all(&place).unwrap();
    }

    #[test]
    fn turning_the_lan_gate_off_stops_a_rig_answer() {
        let place = folder("closing");
        let (one, _) = fake(Answer::Endless, Arc::new(AtomicUsize::new(0)));
        let rig = rig_with(&place, vec![model("One", &one, &[(0, 50)])]);
        let lan = lan(&place, true);
        let error = block_on(async {
            let closing = async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                lan.gate().set(false).unwrap();
            };
            let (answer, ()) = tokio::time::timeout(Duration::from_secs(10), async {
                tokio::join!(asked(&lan, &rig, "rig:m1"), closing)
            })
            .await
            .expect("the answer went on after the gate was turned off");
            answer.unwrap_err()
        });
        assert!(error.starts_with("The LAN gate was turned off."), "{error}");
        fs::remove_dir_all(&place).unwrap();
    }

    #[test]
    fn the_key_goes_in_its_header_and_never_to_the_window() {
        let place = folder("key");
        // A made-up key for the test, never a real one.
        let fake_key = "rig-test-key-0000000000000000";
        let key_file = place.join("rig.key");
        fs::write(&key_file, format!("{fake_key}\n")).unwrap();
        let (one, seen) = fake(Answer::Together(1), Arc::new(AtomicUsize::new(0)));
        let mut keyed = model("One", &one, &[(0, 50)]);
        keyed.key_file = Some(key_file.to_string_lossy().into_owned());
        let rig = rig_with(&place, vec![keyed]);
        ask(&lan(&place, true), &rig, "rig:m1").unwrap();
        let sent = seen.lock().unwrap().to_lowercase();
        assert!(
            sent.contains(&format!("authorization: bearer {fake_key}")),
            "{sent}"
        );
        let shown = serde_json::to_string(&rig.view()).unwrap();
        assert!(!shown.contains(fake_key), "the window was sent the key");
        let kept = fs::read_to_string(place.join("rig.json")).unwrap();
        assert!(!kept.contains(fake_key), "the plan keeps the key itself");
        fs::remove_dir_all(&place).unwrap();
    }

    #[test]
    fn a_picture_never_goes_to_the_rig() {
        let place = folder("picture");
        let (one, seen) = fake(Answer::Together(1), Arc::new(AtomicUsize::new(0)));
        let rig = rig_with(&place, vec![model("One", &one, &[(0, 50)])]);
        let mut request = question();
        request.model = "rig:m1".to_string();
        request.messages[0].images = vec!["data:image/png;base64,AAAA".to_string()];
        let (_stop, mut stopped) = watch::channel(false);
        let error = block_on(run_chat(
            &lan(&place, true),
            &rig,
            &request,
            &mut stopped,
            |_| {},
        ))
        .unwrap_err();
        assert_eq!(error, vision::STAYS_HERE);
        assert!(seen.lock().unwrap().is_empty());
        fs::remove_dir_all(&place).unwrap();
    }

    // Brad, 2026-11-25: "I can assign a model to a worker node, or logically
    // split it's resource parts. this requires containerization, and heavy
    // orchistration". His answers, 2026-11-28: "Own helper + Compose",
    // "Both", "You pick the cards", and "Split yes, models if set".

    /// The rig helper's key in these tests, made up.
    const HELPER_KEY: &str = "rig-helper-key-for-a-test-only";

    fn sliced(name: &str, memory_gb: f64, slices: u8) -> Card {
        Card {
            mode: Mode::Slices,
            slices,
            ..card(name, memory_gb)
        }
    }

    fn filed(mut model: RigModel, file: &str) -> RigModel {
        model.file = Some(file.to_string());
        model
    }

    /// A key file for the rig helper, made up for the test.
    fn helper_key(place: &Path) -> String {
        let file = place.join("helper.key");
        fs::write(&file, format!("{HELPER_KEY}\n")).unwrap();
        file.to_string_lossy().into_owned()
    }

    /// A stand-in rig helper for one split. `answer` gets the request's
    /// signed header and body, and gives the status line, the headers, and
    /// the body. It keeps the whole request, and counts the times it is
    /// reached.
    #[allow(clippy::type_complexity)]
    fn fake_helper(
        answer: impl Fn(&str, &[u8]) -> (String, String, String) + Send + 'static,
    ) -> (String, Arc<Mutex<String>>, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        let seen = Arc::new(Mutex::new(String::new()));
        let reached = Arc::new(AtomicUsize::new(0));
        let (kept, count) = (seen.clone(), reached.clone());
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            count.fetch_add(1, Ordering::SeqCst);
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            let (head, body) = loop {
                let Ok(read) = stream.read(&mut buffer) else {
                    return;
                };
                if read == 0 {
                    return;
                }
                request.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&request).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())?
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break (text[..end].to_string(), request[end + 4..].to_vec());
                    }
                }
            };
            *kept.lock().unwrap() = String::from_utf8_lossy(&request).to_string();
            let signed = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case(handshake::SIGNED)
                        .then(|| value.trim().to_string())
                })
                .unwrap_or_default();
            let (status, headers, said) = answer(&signed, &body);
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n{said}",
                    said.len()
                )
                .as_bytes(),
            );
        });
        (address, seen, reached)
    }

    /// The helper as rig-helper.mjs is: it checks the signature, and proves
    /// its answer.
    fn true_helper(signed: &str, body: &[u8]) -> (String, String, String) {
        let secret = handshake::secret_of(HELPER_KEY);
        let Some(read) = handshake::read(signed) else {
            return ("401 Unauthorized".into(), String::new(), "{}".into());
        };
        if read.id != SPLIT_ID || !handshake::holds(&read, &secret, body, courier::seconds_now()) {
            return ("401 Unauthorized".into(), String::new(), "{}".into());
        }
        let split: serde_json::Value = serde_json::from_slice(body).unwrap();
        let started: Vec<_> = split["models"]
            .as_array()
            .unwrap()
            .iter()
            .map(|model| model["id"].clone())
            .collect();
        (
            "200 OK".into(),
            format!(
                "{}: {}\r\n",
                handshake::PROOF,
                handshake::proof(&secret, &read.nonce)
            ),
            serde_json::json!({ "started": started }).to_string(),
        )
    }

    fn rig_split(place: &Path, helper: &str, models: Vec<RigModel>) -> Rig {
        let rig = Rig::new(place.join("rig.json"));
        rig.save(&Plan {
            cards: vec![sliced("Card one", 96.0, 2), card("Card two", 48.0)],
            models,
            helper: Some(Helper {
                address: helper.to_string(),
                key_file: helper_key(place),
            }),
        })
        .unwrap();
        rig
    }

    #[test]
    fn a_card_is_split_in_shares_or_in_slices() {
        let place = folder("modes");
        let plan = |cards: Vec<Card>, models: Vec<RigModel>| {
            checked_plan(&Plan {
                cards,
                models,
                helper: None,
            })
        };
        // A card in shares has no slices, whatever was sent.
        let mut loose = card("Card one", 96.0);
        loose.slices = 4;
        assert_eq!(plan(vec![loose], Vec::new()).unwrap().cards[0].slices, 0);
        for slices in SLICE_COUNTS {
            let share = 100 / slices;
            let models = (0..slices)
                .map(|n| {
                    model(
                        &format!("M{n}"),
                        &format!("192.168.1.20:{}", 8091 + u16::from(n)),
                        &[(0, share)],
                    )
                })
                .collect();
            let kept = plan(vec![sliced("Card one", 96.0, slices)], models).unwrap();
            assert_eq!(kept.cards[0].mode, Mode::Slices);
            assert_eq!(kept.models.len(), usize::from(slices));
        }
        for slices in [0, 1, 5, 6, 8] {
            assert_eq!(
                plan(vec![sliced("Card one", 96.0, slices)], Vec::new()).unwrap_err(),
                "Cut Card one into 2, 3, 4, or 7 slices."
            );
        }
        let two = || vec![sliced("Card one", 96.0, 2), card("Card two", 48.0)];
        assert_eq!(
            plan(two(), vec![model("Phi", "192.168.1.20:8091", &[(0, 40)])]).unwrap_err(),
            "Phi's share of Card one is one slice, 50 percent."
        );
        assert_eq!(
            plan(
                two(),
                vec![model("Phi", "192.168.1.20:8091", &[(0, 50), (1, 25)])]
            )
            .unwrap_err(),
            "Phi is in a slice of Card one, so it has no share of another card."
        );
        // A third model in a card of two slices.
        let three = (0..3)
            .map(|n| model(&format!("M{n}"), "192.168.1.20:8091", &[(0, 50)]))
            .collect();
        assert_eq!(
            plan(two(), three).unwrap_err(),
            "Card one is shared past 100 percent."
        );
        // A model's file is a plain .gguf name.
        let good = plan(
            two(),
            vec![filed(
                model("Phi", "192.168.1.20:8091", &[(1, 25)]),
                " phi-4.Q4_K_M.gguf ",
            )],
        )
        .unwrap();
        assert_eq!(good.models[0].file.as_deref(), Some("phi-4.Q4_K_M.gguf"));
        for bad in [
            "../phi.gguf",
            "/models/phi.gguf",
            "phi.bin",
            ".gguf",
            "-phi.gguf",
            "phi gguf.gguf",
            "a..b.gguf",
        ] {
            assert!(
                plan(
                    two(),
                    vec![filed(model("Phi", "192.168.1.20:8091", &[(1, 25)]), bad)]
                )
                .is_err(),
                "{bad}"
            );
        }
        // The helper: none, or an address on the private network and a key.
        let with = |address: &str, key_file: &str| {
            checked_plan(&Plan {
                helper: Some(Helper {
                    address: address.to_string(),
                    key_file: key_file.to_string(),
                }),
                ..Plan::default()
            })
        };
        let key = helper_key(&place);
        assert_eq!(with(" ", "").unwrap().helper, None);
        assert_eq!(
            with("192.168.1.20:8090", &key)
                .unwrap()
                .helper
                .unwrap()
                .address,
            "http://192.168.1.20:8090/v1"
        );
        assert_eq!(
            with("192.168.1.20:8090", "").unwrap_err(),
            "Give the rig helper's key file: a split is always signed."
        );
        assert!(with("8.8.8.8:8090", &key).is_err());
        assert!(
            with(
                "192.168.1.20:8090",
                &place.join("none.key").to_string_lossy()
            )
            .is_err()
        );
        fs::remove_dir_all(&place).unwrap();
    }

    #[test]
    fn a_split_is_signed_the_way_the_helper_checks_it() {
        // The same numbers scripts/rig-helper.test.mjs pins, so the two sides
        // cannot drift apart by a byte.
        let secret = handshake::secret_of("the rig helper key, for a test only");
        assert_eq!(
            secret,
            "9cda24a66b939c427b299416bd907aa1350fc566377a5ffaf2e3d91b1fbfe060"
        );
        let nonce = "a".repeat(64);
        assert_eq!(
            handshake::sign(
                &secret,
                SPLIT_ID,
                &nonce,
                1000,
                br#"{"cards":[],"models":[]}"#
            ),
            format!(
                "id=rusty-business, nonce={nonce}, time=1000, mac=addd8ad300f590e64b0973319494b0596ec36f0c242e6f19ee0247a4f6d25ddf"
            )
        );
        assert_eq!(
            handshake::proof(&secret, &nonce),
            "7223fa231c8be34226287a0ddb8cf1b3fd6f6c82813da78bf32a710d144d8b5f"
        );
        // The body the helper is sent for an empty plan.
        let empty = split_for(&Plan {
            helper: Some(Helper {
                address: "http://127.0.0.1:8090/v1".to_string(),
                key_file: String::new(),
            }),
            ..Plan::default()
        })
        .unwrap();
        assert_eq!(
            serde_json::to_string(&empty).unwrap(),
            r#"{"cards":[],"models":[]}"#
        );
    }

    #[test]
    fn a_split_goes_signed_to_the_helper_and_its_answer_proves_itself() {
        let place = folder("split");
        let (helper, seen, _) = fake_helper(true_helper);
        let host_port = |port: u16| format!("127.0.0.1:{port}");
        let mut gated = model("Two", &host_port(8092), &[(0, 50)]);
        gated.key_file = Some({
            let file = place.join("model.key");
            fs::write(&file, "model-key-for-a-test-only\n").unwrap();
            file.to_string_lossy().into_owned()
        });
        let rig = rig_split(
            &place,
            &helper,
            vec![
                filed(model("One", &host_port(8091), &[(0, 50)]), "one.gguf"),
                filed(gated, "two.gguf"),
                filed(model("Three", &host_port(8093), &[(1, 100)]), "three.gguf"),
            ],
        );
        assert_eq!(
            block_on(hand_split(&lan(&place, true), &rig)).unwrap(),
            "The rig helper started One, Two, and Three."
        );
        let sent = seen.lock().unwrap().clone();
        assert!(sent.starts_with("POST /v1/split HTTP/1.1\r\n"), "{sent}");
        let body = &sent[sent.find("\r\n\r\n").unwrap() + 4..];
        let split: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(
            split,
            serde_json::json!({
                "cards": [
                    { "mode": "slices", "slices": 2, "memoryGb": 96.0 },
                    { "mode": "shares", "memoryGb": 48.0 },
                ],
                "models": [
                    { "id": "m1", "file": "one.gguf", "port": 8091, "alias": "phi-4-q4", "gated": false,
                      "shares": [{ "card": 0, "percent": 50, "slice": 0 }] },
                    { "id": "m2", "file": "two.gguf", "port": 8092, "alias": "phi-4-q4", "gated": true,
                      "shares": [{ "card": 0, "percent": 50, "slice": 1 }] },
                    { "id": "m3", "file": "three.gguf", "port": 8093, "alias": "phi-4-q4", "gated": false,
                      "shares": [{ "card": 1, "percent": 100 }] },
                ],
            })
        );
        // No key, and no path on this computer, crosses the network.
        for kept in [
            "the rig helper key",
            "a model key",
            "model.key",
            "helper.key",
            "authorization",
        ] {
            assert!(
                !sent.to_lowercase().contains(kept),
                "the split carries {kept}"
            );
        }

        // An answer with no proof, or a wrong one, is never shown.
        for (status, headers) in [
            ("200 OK", String::new()),
            (
                "200 OK",
                format!("{}: {}\r\n", handshake::PROOF, "0".repeat(64)),
            ),
            ("500 Internal Server Error", String::new()),
        ] {
            let (helper, _, _) = fake_helper(move |_, _| {
                (
                    status.into(),
                    headers.clone(),
                    r#"{"started":["m1"],"error":"look here"}"#.into(),
                )
            });
            let rig = rig_split(
                &place,
                &helper,
                vec![filed(
                    model("One", &host_port(8091), &[(0, 50)]),
                    "one.gguf",
                )],
            );
            assert_eq!(
                block_on(hand_split(&lan(&place, true), &rig)).unwrap_err(),
                HELPER_UNPROVEN
            );
        }
        // A proven answer that started none of them says so.
        let (helper, _, _) = fake_helper(|signed, _| {
            let secret = handshake::secret_of(HELPER_KEY);
            let nonce = handshake::read(signed).unwrap().nonce;
            (
                "200 OK".into(),
                format!(
                    "{}: {}\r\n",
                    handshake::PROOF,
                    handshake::proof(&secret, &nonce)
                ),
                r#"{"started":[]}"#.into(),
            )
        });
        let rig = rig_split(
            &place,
            &helper,
            vec![filed(
                model("One", &host_port(8091), &[(0, 50)]),
                "one.gguf",
            )],
        );
        assert_eq!(
            block_on(hand_split(&lan(&place, true), &rig)).unwrap(),
            "The rig helper started none of the models."
        );
        // A split the helper turns away.
        let (helper, _, _) =
            fake_helper(|_, _| ("401 Unauthorized".into(), String::new(), "{}".into()));
        let rig = rig_split(&place, &helper, Vec::new());
        assert_eq!(
            block_on(hand_split(&lan(&place, true), &rig)).unwrap_err(),
            HELPER_REFUSED
        );
        // A proven refusal is shown in the helper's words, cut short.
        let (helper, _, _) = fake_helper(|signed, _| {
            let secret = handshake::secret_of(HELPER_KEY);
            let nonce = handshake::read(signed).unwrap().nonce;
            (
                "400 Bad Request".into(),
                format!("{}: {}\r\n", handshake::PROOF, handshake::proof(&secret, &nonce)),
                serde_json::json!({ "error": format!("m1's file is missing.\u{7}{}", "x".repeat(300)) }).to_string(),
            )
        });
        let rig = rig_split(&place, &helper, Vec::new());
        let error = block_on(hand_split(&lan(&place, true), &rig)).unwrap_err();
        assert!(
            error.starts_with("The rig helper said: m1's file is missing.x"),
            "{error}"
        );
        assert_eq!(error.chars().count(), "The rig helper said: ".len() + 200);
        // A split with no models stops them all.
        let (helper, _, _) = fake_helper(true_helper);
        let rig = rig_split(&place, &helper, Vec::new());
        assert_eq!(
            block_on(hand_split(&lan(&place, true), &rig)).unwrap(),
            "The rig helper stopped every model."
        );
        fs::remove_dir_all(&place).unwrap();
    }

    #[test]
    fn no_split_goes_with_the_lan_gate_off_or_off_the_helpers_computer() {
        let place = folder("split-off");
        let (helper, _, reached) = fake_helper(true_helper);
        let (helper_host, helper_port) = helper.split_once(':').unwrap();
        let one = |address: &str| filed(model("One", address, &[(1, 50)]), "one.gguf");
        let rig = rig_split(&place, &helper, vec![one(&format!("{helper_host}:8091"))]);
        assert_eq!(
            block_on(hand_split(&lan(&place, false), &rig)).unwrap_err(),
            "The LAN gate is off. Turn it on to use your LAN server."
        );
        // No helper on the plan.
        let bare = rig_with(&place, Vec::new());
        assert_eq!(
            block_on(hand_split(&lan(&place, true), &bare)).unwrap_err(),
            NO_HELPER
        );
        for (models, words) in [
            (
                vec![one("192.168.1.21:8091")],
                "A split starts models on the helper's own computer.",
            ),
            (
                vec![one(helper_host)],
                "with a port of its own from 1024 to 65535",
            ),
            (
                vec![one(&format!("{helper_host}:80"))],
                "with a port of its own from 1024 to 65535",
            ),
            (vec![one(&helper)], "is at the rig helper's own port."),
            (
                vec![one(&format!("{helper_host}:8091")), {
                    let mut two = one(&format!("{helper_host}:8091"));
                    two.name = "Two".to_string();
                    two
                }],
                "One and Two are at one port.",
            ),
            (
                vec![model("One", &format!("{helper_host}:8091"), &[(1, 50)])],
                "Give One's file, the .gguf in the rig's models folder.",
            ),
        ] {
            let rig = rig_split(&place, &helper, models);
            let error = block_on(hand_split(&lan(&place, true), &rig)).unwrap_err();
            assert!(error.contains(words), "{error}");
        }
        assert_eq!(reached.load(Ordering::SeqCst), 0, "the helper was reached");
        assert!(helper_port.parse::<u16>().is_ok());
        fs::remove_dir_all(&place).unwrap();
    }
}
