//! The next-step models: ten bigger models, and what this computer is
//! missing to run each.
//!
//! Brad, 2026-12-01: "I want RB to add some "next step" models, in app it
//! would show "you are missing the following capabilities to run this" and
//! pick the next 10, us first but not exclusive".
//!
//! The ten are on the app's list (`engine.rs`), so one on the disk answers in
//! a chat like any other. For each, the app checks three things on this
//! computer: whether this system's engine runs it, from a copy someone has
//! published for that engine; whether there is memory enough to hold it; and
//! whether the disk has room for the download. A model with nothing missing
//! installs like any other model. The rest say what is missing, one plain
//! sentence each. Nothing here leaves the computer: the memory and the free
//! space are read from the system, and the sizes are built into the app.

use std::path::Path;

use serde::Serialize;

use crate::downloads::{self, Downloads, Offer, Pinned};
use crate::engine::{self, ModelInfo};
use crate::models::Layout;

/// The engine this app runs models on, on a Mac: the version pinned in
/// `engine/requirements.in`.
pub const MLX_LM: &str = "0.32.2";

/// The llama.cpp build this app is built and checked with on Windows and
/// Linux: the build `scripts/linux-app.sh` pins.
pub const LLAMA_CPP: &str = "b12590";

/// The next-step models whose published copy this system's engine cannot
/// run: the copy declares a design the pinned engine does not know. A newer
/// engine runs them, and moving the pin is Brad's call.
const ENGINE_LACKS: &[(&str, Layout)] = &[
    // Its GGUF declares `inkling2_loop`, which llama.cpp b12590 does not
    // know, and mlx-lm 0.32.2 has no module for it.
    ("Inkling 2 Mini", Layout::Hub),
    ("Inkling 2 Mini", Layout::Gguf),
    // Its MLX copy needs mlx-lm's `qwen4` module, which 0.32.2 does not have.
    // llama.cpp b12590 runs its GGUF.
    ("Qwen3.8 Flash Next", Layout::Hub),
];

/// What the app knows about this computer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Computer {
    pub layout: Layout,
    /// The memory a model can be given, in bytes, when the app could find out.
    pub memory: Option<u64>,
    /// The free space beside the models folder, when the app could find out.
    pub free: Option<u64>,
}

/// Something this computer is missing to run a next-step model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Missing {
    /// No one has published a copy for this system's engine.
    Copy,
    /// The copy for this system's engine needs a newer engine.
    Engine,
    /// The memory the model needs, and the memory there is.
    Memory { needs: u64, has: u64 },
    /// The free space the download needs, and the free space there is.
    Disk { needs: u64, free: u64 },
}

/// The memory a model takes to run: its files, and a quarter more for the
/// engine and the conversation it holds.
pub fn memory_for(bytes: u64) -> u64 {
    bytes.saturating_add(bytes / 4)
}

/// What this computer is missing to run the model called `name`, whose copy
/// for this system's engine is `pin`, if there is one. Empty when nothing is.
pub fn missing(name: &str, pin: Option<&Pinned>, computer: &Computer) -> Vec<Missing> {
    if ENGINE_LACKS.contains(&(name, computer.layout)) {
        return vec![Missing::Engine];
    }
    let Some(pin) = pin else {
        return vec![Missing::Copy];
    };
    let bytes = pin.bytes();
    let mut missing = Vec::new();
    let needs = memory_for(bytes);
    if let Some(has) = computer.memory.filter(|has| *has < needs) {
        missing.push(Missing::Memory { needs, has });
    }
    let needs = bytes.saturating_add(downloads::ROOM);
    if let Some(free) = computer.free.filter(|free| *free < needs) {
        missing.push(Missing::Disk { needs, free });
    }
    missing
}

/// The engine of the system laid out this way, by name and version.
fn engine_named(layout: Layout) -> String {
    match layout {
        Layout::Hub => format!("mlx-lm {MLX_LM}"),
        Layout::Gguf => format!("llama.cpp {LLAMA_CPP}"),
    }
}

/// One thing missing, in one sentence the page shows as it is.
pub fn sentence(missing: Missing, name: &str, layout: Layout) -> String {
    let copy = match layout {
        Layout::Hub => "an MLX model",
        Layout::Gguf => "a GGUF file",
    };
    let computer = match layout {
        Layout::Hub => "this Mac can give a model",
        Layout::Gguf => "this computer has",
    };
    match missing {
        Missing::Copy => {
            format!("A copy for this computer's engine: no one has published {name} as {copy}.")
        }
        Missing::Engine => format!(
            "An engine that runs it: {name} needs a newer engine than {}, the one this app is checked with.",
            engine_named(layout)
        ),
        Missing::Memory { needs, has } => format!(
            "Memory: {name} needs about {} to run, and {computer} {}.",
            downloads::size(needs),
            downloads::size(has)
        ),
        Missing::Disk { needs, free } => format!(
            "Disk space: {name} needs {} free beside the models folder, and there is {}.",
            downloads::size(needs),
            downloads::size(free)
        ),
    }
}

/// A next-step model, as the page shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NextStep {
    pub name: String,
    pub maker: String,
    /// Where the maker is based.
    pub country: String,
    pub license: String,
    /// The most words the model reads at once, in tokens.
    pub context: u32,
    /// The size of the download for this system's engine, when there is one.
    pub bytes: Option<u64>,
    /// What this computer is missing to run it, one sentence each. Empty
    /// when nothing is.
    pub missing: Vec<String>,
    pub on_disk: bool,
    /// The download, when nothing is missing and the model is not on the
    /// disk already.
    pub offer: Option<Offer>,
}

/// The copy of the model called `name` for the engine of a system laid out
/// this way, when it is pinned and usable.
fn pin_of(name: &str, layout: Layout) -> Option<&'static Pinned> {
    downloads::next_pins_for(layout).iter().find(|pin| {
        engine::allowed_models(std::slice::from_ref(&pin.id))
            .first()
            .is_some_and(|model| model.name == name)
            && downloads::usable(pin)
    })
}

/// The ten, in the list's order, with what this computer is missing to run
/// each.
pub fn list(computer: &Computer, on_disk: &[ModelInfo]) -> Vec<NextStep> {
    engine::next_steps()
        .iter()
        .map(|entry| {
            let pin = pin_of(entry.name, computer.layout);
            let missing = missing(entry.name, pin, computer);
            let on_disk = on_disk.iter().any(|model| model.name == entry.name);
            let offer = pin
                .filter(|_| missing.is_empty() && !on_disk)
                .map(|pin| Offer {
                    id: pin.id.clone(),
                    name: entry.name.to_string(),
                    maker: entry.maker.to_string(),
                    license: entry.license.to_string(),
                    bytes: pin.bytes(),
                });
            NextStep {
                name: entry.name.to_string(),
                maker: entry.maker.to_string(),
                country: engine::country_of(entry.maker)
                    .unwrap_or_default()
                    .to_string(),
                license: entry.license.to_string(),
                context: entry.context,
                bytes: pin.map(Pinned::bytes),
                missing: missing
                    .into_iter()
                    .map(|missing| sentence(missing, entry.name, computer.layout))
                    .collect(),
                on_disk,
                offer,
            }
        })
        .collect()
}

/// Why the app does not download the next-step model with this id here, or
/// nothing when it can. The page offers Install only when nothing is
/// missing, and the download command asks again.
pub fn refusal(id: &str, computer: &Computer) -> Option<String> {
    let model = engine::allowed_models(&[id.to_string()])
        .into_iter()
        .next()?;
    let pin = downloads::next_pins_for(computer.layout)
        .iter()
        .find(|pin| pin.id == id);
    missing(&model.name, pin, computer)
        .into_iter()
        .next()
        .map(|first| sentence(first, &model.name, computer.layout))
}

/// This computer, as the app finds it, with the free space on the disk that
/// holds `staging`, the folder a download goes to first.
pub fn this_computer(staging: &Path) -> Computer {
    let layout = Layout::here();
    Computer {
        layout,
        memory: memory().map(|total| for_a_model(layout, total)),
        free: downloads::free_bytes(staging),
    }
}

/// The memory a model can be given. A Mac lets its graphics use about
/// three-quarters of its memory, and the engine runs a model there.
fn for_a_model(layout: Layout, total: u64) -> u64 {
    match layout {
        Layout::Hub => total / 4 * 3,
        Layout::Gguf => total,
    }
}

/// This computer's memory, in bytes, when the app can find out.
#[cfg(target_os = "macos")]
fn memory() -> Option<u64> {
    let mut bytes: u64 = 0;
    let mut length = std::mem::size_of::<u64>();
    // SAFETY: the name is a C string that lives through the call, `bytes` is
    // space for the one 64-bit number hw.memsize holds, and `length` says so.
    let done = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&raw mut bytes).cast(),
            &raw mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    (done == 0 && length == std::mem::size_of::<u64>() && bytes > 0).then_some(bytes)
}

#[cfg(target_os = "linux")]
#[allow(clippy::unnecessary_cast)] // The two fields are different types on different systems.
fn memory() -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::sysinfo>::zeroed();
    // SAFETY: `info` is space for the one record sysinfo fills in.
    if unsafe { libc::sysinfo(info.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: sysinfo returned 0, so it filled the record in.
    let info = unsafe { info.assume_init() };
    let bytes = (info.totalram as u64).saturating_mul(info.mem_unit as u64);
    (bytes > 0).then_some(bytes)
}

#[cfg(windows)]
fn memory() -> Option<u64> {
    /// Windows' MEMORYSTATUSEX record.
    #[repr(C)]
    struct MemoryStatus {
        length: u32,
        load: u32,
        total_physical: u64,
        available_physical: u64,
        total_page_file: u64,
        available_page_file: u64,
        total_virtual: u64,
        available_virtual: u64,
        available_extended_virtual: u64,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(buffer: *mut MemoryStatus) -> i32;
    }
    let mut status = MemoryStatus {
        length: std::mem::size_of::<MemoryStatus>() as u32,
        load: 0,
        total_physical: 0,
        available_physical: 0,
        total_page_file: 0,
        available_page_file: 0,
        total_virtual: 0,
        available_virtual: 0,
        available_extended_virtual: 0,
    };
    // SAFETY: `status` is a MEMORYSTATUSEX record whose length is set, as the
    // call asks, and it lives through the call.
    if unsafe { GlobalMemoryStatusEx(&raw mut status) } == 0 {
        return None;
    }
    (status.total_physical > 0).then_some(status.total_physical)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn memory() -> Option<u64> {
    None
}

/// The ten next-step models, and what this computer is missing to run each.
#[tauri::command]
pub fn next_step_models(downloads: tauri::State<'_, Downloads>) -> Vec<NextStep> {
    list(
        &this_computer(downloads.staging()),
        &crate::models::on_disk(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    fn roomy(layout: Layout) -> Computer {
        Computer {
            layout,
            memory: Some(1_000 * GB),
            free: Some(1_000 * GB),
        }
    }

    // Brad, 2026-12-01: "I want RB to add some "next step" models, in app it
    // would show "you are missing the following capabilities to run this" and
    // pick the next 10, us first but not exclusive".
    #[test]
    fn ten_next_step_models_makers_in_the_united_states_first_but_not_only() {
        let names: Vec<&str> = engine::next_steps()
            .iter()
            .map(|entry| entry.name)
            .collect();
        assert_eq!(
            names,
            [
                "gpt-oss 120B",
                "Llama 4 Scout",
                "Nemotron 3.5 Bolt 74B",
                "Nemotron 3.5 Super VL 120B",
                "Inkling 2 Mini",
                "Hermes 4 70B",
                "Qwen3.8 Flash Next",
                "GLM-4.5 Air",
                "Devstral 2 123B",
                "Falcon-H1 34B"
            ]
        );
        let us: Vec<bool> = engine::next_steps()
            .iter()
            .map(|entry| engine::country_of(entry.maker) == Some("United States"))
            .collect();
        let first_elsewhere = us.iter().position(|us| !us).expect("not only the US");
        assert!(first_elsewhere > 0, "the US first");
        assert!(
            us[first_elsewhere..].iter().all(|us| !us),
            "every US maker's model before any other: {names:?}"
        );
        for entry in engine::next_steps() {
            assert!(engine::country_of(entry.maker).is_some(), "{}", entry.name);
            assert!(engine::is_next_step(entry.name), "{}", entry.name);
            assert!(!entry.pictures, "{} is a chat model", entry.name);
        }
        for model in ["gpt-oss 20B", "Phi-4", "Gemma 4 31B"] {
            assert!(!engine::is_next_step(model), "{model} is a first model");
        }
    }

    #[test]
    fn the_page_says_brads_words_before_what_is_missing() {
        let page = include_str!("../../src/App.vue");
        assert!(page.contains("You are missing the following capabilities to run this:"));
    }

    #[test]
    fn each_next_step_model_has_a_copy_or_a_reason_on_each_system() {
        let copies = |layout: Layout| -> Vec<&str> {
            engine::next_steps()
                .iter()
                .filter(|entry| pin_of(entry.name, layout).is_some())
                .map(|entry| entry.name)
                .collect()
        };
        assert_eq!(
            copies(Layout::Hub),
            [
                "gpt-oss 120B",
                "Llama 4 Scout",
                "Hermes 4 70B",
                "GLM-4.5 Air",
                "Devstral 2 123B"
            ]
        );
        assert_eq!(
            copies(Layout::Gguf),
            [
                "gpt-oss 120B",
                "Llama 4 Scout",
                "Nemotron 3.5 Bolt 74B",
                "Nemotron 3.5 Super VL 120B",
                "Qwen3.8 Flash Next",
                "GLM-4.5 Air",
                "Devstral 2 123B",
                "Falcon-H1 34B"
            ]
        );
        for layout in [Layout::Hub, Layout::Gguf] {
            // Every pin is usable and names one next-step model, once.
            let pins = downloads::next_pins_for(layout);
            for pin in pins {
                assert!(downloads::usable(pin), "{}", pin.id);
                let named = engine::allowed_models(std::slice::from_ref(&pin.id));
                assert_eq!(named.len(), 1, "{}", pin.id);
                assert!(engine::is_next_step(&named[0].name), "{}", pin.id);
            }
            assert_eq!(pins.len(), copies(layout).len(), "one pin per model");
            // A model the engine cannot run has no pin for it.
            for (name, lacking) in ENGINE_LACKS {
                if *lacking == layout {
                    assert!(pin_of(name, layout).is_none(), "{name}");
                }
            }
        }
    }

    #[test]
    fn each_next_step_download_is_bigger_than_any_first_model() {
        // The first models are each under 20 GB; these are the next step up.
        for layout in [Layout::Hub, Layout::Gguf] {
            for pin in downloads::next_pins_for(layout) {
                assert!(pin.bytes() > 20 * GB, "{}: {}", pin.id, pin.bytes());
            }
        }
    }

    #[test]
    fn the_engines_named_are_the_engines_pinned() {
        let requirements = include_str!("../../engine/requirements.in");
        assert_eq!(requirements.trim(), format!("mlx-lm=={MLX_LM}"));
        let linux = include_str!("../../../../scripts/linux-app.sh");
        assert!(
            linux
                .lines()
                .any(|line| line == format!("LLAMA_TAG={LLAMA_CPP}"))
        );
    }

    #[test]
    fn a_roomy_computer_misses_nothing_but_the_engine_or_a_copy() {
        for layout in [Layout::Hub, Layout::Gguf] {
            for step in list(&roomy(layout), &[]) {
                let lacking = ENGINE_LACKS.contains(&(step.name.as_str(), layout));
                match (&step.offer, step.bytes) {
                    (Some(offer), Some(bytes)) => {
                        assert!(step.missing.is_empty(), "{}", step.name);
                        assert_eq!(offer.bytes, bytes);
                        assert_eq!(offer.name, step.name);
                        assert!(
                            engine::allowed_models(std::slice::from_ref(&offer.id))
                                .iter()
                                .any(|model| model.name == step.name)
                        );
                    }
                    (None, None) => {
                        let why = if lacking {
                            "An engine that runs it:"
                        } else {
                            "A copy for this computer's engine:"
                        };
                        assert_eq!(step.missing.len(), 1, "{}", step.name);
                        assert!(step.missing[0].starts_with(why), "{:?}", step.missing);
                    }
                    other => panic!("{}: {other:?}", step.name),
                }
            }
        }
    }

    #[test]
    fn too_little_memory_or_disk_is_said_with_the_sizes() {
        let pin = pin_of("gpt-oss 120B", Layout::Gguf).unwrap();
        let bytes = pin.bytes();
        let small = Computer {
            layout: Layout::Gguf,
            memory: Some(64 * GB),
            free: Some(10 * GB),
        };
        assert_eq!(
            missing("gpt-oss 120B", Some(pin), &small),
            [
                Missing::Memory {
                    needs: memory_for(bytes),
                    has: 64 * GB
                },
                Missing::Disk {
                    needs: bytes + downloads::ROOM,
                    free: 10 * GB
                }
            ]
        );
        let step = list(&small, &[])
            .into_iter()
            .find(|step| step.name == "gpt-oss 120B")
            .unwrap();
        assert_eq!(
            step.missing,
            [
                "Memory: gpt-oss 120B needs about 79.2 GB to run, and this computer has 64.0 GB.",
                "Disk space: gpt-oss 120B needs 65.4 GB free beside the models folder, and there is 10.0 GB."
            ]
        );
        assert_eq!(step.offer, None, "no Install while anything is missing");
        // Unknown memory or space is never called missing.
        let unknown = Computer {
            layout: Layout::Gguf,
            memory: None,
            free: None,
        };
        assert_eq!(missing("gpt-oss 120B", Some(pin), &unknown), []);
    }

    #[test]
    fn a_mac_gives_a_model_three_quarters_of_its_memory() {
        assert_eq!(for_a_model(Layout::Hub, 128 * GB), 96 * GB);
        assert_eq!(for_a_model(Layout::Gguf, 128 * GB), 128 * GB);
        assert_eq!(
            sentence(
                Missing::Memory {
                    needs: 80 * GB,
                    has: 48 * GB
                },
                "Llama 4 Scout",
                Layout::Hub
            ),
            "Memory: Llama 4 Scout needs about 80.0 GB to run, and this Mac can give a model 48.0 GB."
        );
    }

    #[test]
    fn a_model_the_engine_cannot_run_says_which_engine() {
        assert_eq!(
            missing("Inkling 2 Mini", None, &roomy(Layout::Gguf)),
            [Missing::Engine]
        );
        assert_eq!(
            sentence(Missing::Engine, "Inkling 2 Mini", Layout::Gguf),
            "An engine that runs it: Inkling 2 Mini needs a newer engine than llama.cpp b12590, the one this app is checked with."
        );
        assert_eq!(
            sentence(Missing::Engine, "Qwen3.8 Flash Next", Layout::Hub),
            "An engine that runs it: Qwen3.8 Flash Next needs a newer engine than mlx-lm 0.32.2, the one this app is checked with."
        );
        assert_eq!(
            sentence(Missing::Copy, "Falcon-H1 34B", Layout::Hub),
            "A copy for this computer's engine: no one has published Falcon-H1 34B as an MLX model."
        );
    }

    #[test]
    fn a_next_step_model_on_the_disk_is_not_offered_again() {
        let on_disk = [ModelInfo {
            id: "ggml-org/GLM-4.5-Air-GGUF".to_string(),
            name: "GLM-4.5 Air".to_string(),
            maker: "Z.ai".to_string(),
            context: 131_072,
        }];
        let step = list(&roomy(Layout::Gguf), &on_disk)
            .into_iter()
            .find(|step| step.name == "GLM-4.5 Air")
            .unwrap();
        assert!(step.on_disk);
        assert_eq!(step.offer, None);
    }

    #[test]
    fn the_download_command_asks_again_before_a_next_step_download() {
        let small = Computer {
            layout: Layout::Hub,
            memory: Some(16 * GB),
            free: Some(1_000 * GB),
        };
        let refused = refusal("mlx-community/gpt-oss-120b-MXFP4-Q8", &small).unwrap();
        assert!(
            refused.starts_with("Memory: gpt-oss 120B needs about"),
            "{refused}"
        );
        assert_eq!(
            refusal("mlx-community/gpt-oss-120b-MXFP4-Q8", &roomy(Layout::Hub)),
            None
        );
        let command = include_str!("downloads.rs")
            .split_once("pub async fn download_model(")
            .and_then(|(_, rest)| rest.split_once("\n}\n"))
            .expect("the download command")
            .0;
        assert!(
            command.contains("nextsteps::refusal(&id, &computer)"),
            "{command}"
        );
    }

    #[test]
    fn the_first_run_and_the_lan_never_offer_a_next_step_model() {
        for offer in [downloads::offers(), downloads::remote_offers()].concat() {
            assert!(!engine::is_next_step(&offer.name), "{}", offer.name);
        }
    }

    /// The Mac the pictures show: 96 GB of memory, three quarters of it for a
    /// model, and room on the disk. The pictures' stand-in serves
    /// docs/screenshots/next-steps.json, so this keeps it as the app says it.
    #[test]
    fn the_pictures_show_what_a_mac_with_96_gb_is_told() {
        let mac = Computer {
            layout: Layout::Hub,
            memory: Some(for_a_model(Layout::Hub, 96 * 1024 * 1024 * 1024)),
            free: Some(500 * GB),
        };
        let told = list(&mac, &[]);
        let shown: serde_json::Value =
            serde_json::from_str(include_str!("../../../../docs/screenshots/next-steps.json"))
                .unwrap();
        assert_eq!(
            shown,
            serde_json::to_value(&told).unwrap(),
            "next-steps.json should hold:\n{}",
            serde_json::to_string_pretty(&told).unwrap()
        );
        let offered = told.iter().filter(|next| next.offer.is_some()).count();
        assert!(
            offered > 0 && offered < 10,
            "the picture shows an Install and what is missing"
        );
    }

    #[test]
    fn this_computer_has_memory_the_app_can_read() {
        if cfg!(any(target_os = "macos", target_os = "linux")) {
            assert!(memory().is_some_and(|bytes| bytes > GB));
        }
    }
}
