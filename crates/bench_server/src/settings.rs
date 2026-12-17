//! The server configuration file (spec 01 section 1.16, spec 06 section 6.19): built-in defaults, then the TOML
//! file, then `SMOOTHIE_BENCH__SECTION__KEY` variables. A key is listed here once something reads it; any other
//! key is refused, so that no setting is ever accepted without taking effect.
use bench_types::system::{
    ApiDefaults, BoardsDefaults, PathsDefaults, RenderDefaults, PaceDefaults, RecorderDefaults, ResolutionDefaults, ServerSettingsView, SessionDefaults,
    ShutdownDeadlines, WorkpieceDefaults,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

const ENV_PREFIX: &str = "SMOOTHIE_BENCH__";
const AUTO_START: &str = "recorder.auto_start";
const STRICT_COMPATIBILITY: &str = "session.strict_compatibility";
const ON_BOARD_RESTART: &str = "session.on_board_restart";
const RESTART_POLICIES: [&str; 3] = ["keep_workpiece", "reset_workpiece", "ask"];
const DEFAULT_PITCH: &str = "workpiece.default_pitch_mm";
const RES_MODE: &str = "resolution.default_mode";
const RES_PIXELS: &str = "resolution.target_pixels_per_cell";
const RES_BUDGET: &str = "resolution.memory_budget_mb";
const RES_PROBE_PITCH: &str = "resolution.probe_pitch_mm";
const PACE_WINDOW: &str = "pace.window_us";
const PACE_PROBE_WINDOW: &str = "pace.probe_window_us";
const PACE_AUTO_RESUME: &str = "pace.is_auto_resume";
const PACE_LAG_ENGAGE: &str = "pace.lag_engage_us";
const PACE_LAG_RELEASE: &str = "pace.lag_release_us";
/// The hold mark of the flow controller, µs (not configurable).
const LAG_HOLD_US: u64 = 500_000;
const ALLOW_SHUTDOWN: &str = "api.allow_shutdown_endpoint";
const API_BIND: &str = "api.bind";
const API_PORT: &str = "api.port";
const SERVE_UI: &str = "api.serve_ui";
const UI_DIR: &str = "api.ui_dir";
const AUTOSTART: &str = "boards.autostart";
const DATA_DIR: &str = "paths.data_dir";
const PORT_BASE: &str = "boards.port_base";
const FIRMWARE: &str = "boards.firmware";
const ALLOW_UNPINNED: &str = "boards.allow_unpinned_firmware";
const EMULATION: &str = "boards.emulation";
const FASTBOARD: &str = "boards.fastboard";
const RENDER_BACKEND: &str = "render.backend";
const RENDER_PROCESSES: &str = "render.processes";
const BOARD_SHUTDOWN: &str = "shutdown.board_ms";
const SIMULATOR_SHUTDOWN: &str = "shutdown.simulator_ms";

/// Every key with its default and whether it may change while the server runs.
fn defaults() -> [(&'static str, Value, bool); 29] {
    [
        (AUTO_START, Value::Bool(false), true),
        (STRICT_COMPATIBILITY, Value::Bool(false), true),
        (ON_BOARD_RESTART, Value::from("keep_workpiece"), true),
        (DEFAULT_PITCH, Value::from(0.1), true),
        (RES_MODE, Value::from("optimized"), true),
        (RES_PIXELS, Value::from(1.5), true),
        (RES_BUDGET, Value::from(1024), true),
        (RES_PROBE_PITCH, Value::from(0.005), true),
        (PACE_WINDOW, Value::from(100_000), true),
        (PACE_PROBE_WINDOW, Value::from(50), true),
        (PACE_AUTO_RESUME, Value::Bool(true), true),
        (PACE_LAG_ENGAGE, Value::from(250_000), true),
        (PACE_LAG_RELEASE, Value::from(100_000), true),
        (ALLOW_SHUTDOWN, Value::Bool(false), false),
        (API_BIND, Value::from("127.0.0.1"), false),
        (API_PORT, Value::from(9000), false),
        (SERVE_UI, Value::Bool(true), false),
        (UI_DIR, Value::from(""), false),
        (AUTOSTART, Value::Bool(true), false),
        (DATA_DIR, Value::from(""), false),
        (PORT_BASE, Value::from(9014), false),
        (FIRMWARE, Value::from(""), false),
        (ALLOW_UNPINNED, Value::Bool(false), false),
        (EMULATION, Value::from("exact"), true),
        (FASTBOARD, Value::from(""), false),
        (RENDER_BACKEND, Value::from("auto"), false),
        (RENDER_PROCESSES, Value::from(1), false),
        (BOARD_SHUTDOWN, Value::from(3000), false),
        (SIMULATOR_SHUTDOWN, Value::from(5000), false),
    ]
}

/// Why a value is out of range for a resolution key; `None` for other keys and valid values.
fn resolution_problem(key: &str, value: &Value) -> Option<&'static str> {
    match key {
        EMULATION if !matches!(value.as_str(), Some("exact" | "fast")) => Some("must be exact or fast"),
        RES_MODE if !matches!(value.as_str(), Some("optimized" | "full")) => {
            Some("must be optimized or full")
        }
        RES_PIXELS if !value.as_f64().is_some_and(|v| (0.25..=16.0).contains(&v)) => {
            Some("must be between 0.25 and 16")
        }
        RES_BUDGET
            if !value.as_u64().is_some_and(|mb| mb == 0 || (64..=u64::from(u32::MAX)).contains(&mb)) =>
        {
            Some("must be 0 (unlimited) or at least 64 MB")
        }
        RES_PROBE_PITCH if !value.as_f64().is_some_and(|v| v > 0.0 && v <= 1.0) => {
            Some("must be above 0 and at most 1 mm")
        }
        _ => None,
    }
}

/// Why a value is out of range for a startup key; `None` for other keys and valid values.
fn startup_problem(key: &str, value: &Value) -> Option<&'static str> {
    let within = |range: std::ops::RangeInclusive<u64>| value.as_u64().is_some_and(|v| range.contains(&v));
    match key {
        API_PORT | PORT_BASE if !within(1..=65_535) => Some("must be between 1 and 65535"),
        RENDER_BACKEND if !matches!(value.as_str(), Some("auto" | "gpu" | "software" | "off")) => {
            Some("must be auto, gpu, software or off")
        }
        RENDER_PROCESSES if !within(1..=8) => Some("must be between 1 and 8"),
        _ => None,
    }
}

/// Why the pace values do not fit together; `get` gives each key's effective value.
fn pace_problem(get: &dyn Fn(&str) -> u64) -> Option<String> {
    let (window, probe) = (get(PACE_WINDOW), get(PACE_PROBE_WINDOW));
    let (engage, release) = (get(PACE_LAG_ENGAGE), get(PACE_LAG_RELEASE));
    if !(250..=1_000_000).contains(&window) {
        return Some(format!("{PACE_WINDOW} must be between 250 and 1000000"));
    }
    if probe == 0 || probe > window {
        return Some(format!("{PACE_PROBE_WINDOW} must be above 0 and at most {PACE_WINDOW}"));
    }
    if !(0 < release && release < engage && engage < LAG_HOLD_US) {
        return Some(format!(
            "{PACE_LAG_RELEASE} must be above 0 and below {PACE_LAG_ENGAGE}, which must be below {LAG_HOLD_US}"
        ));
    }
    None
}

/// Why a patch was refused: the dotted key, a stable code and the reason.
#[derive(Debug)]
pub enum PatchError {
    /// The change is not allowed or not valid.
    Refused {
        /// Dotted key.
        key: String,
        /// Violation code of spec 06 section 6.19.
        code: &'static str,
        /// Human-readable reason.
        reason: String,
    },
    /// The file could not be read or written.
    File(String),
}

#[derive(Debug, Clone)]
struct Entry {
    value: Value,
    source: &'static str,
}

/// The effective configuration.
#[derive(Debug)]
pub struct Settings {
    path: Option<PathBuf>,
    entries: Mutex<BTreeMap<&'static str, Entry>>,
}

impl Default for Settings {
    /// Built-in defaults with no file: nothing can be saved.
    fn default() -> Self {
        let entries = defaults().into_iter().map(|(k, value, _)| (k, Entry { value, source: "default" }));
        Self { path: None, entries: Mutex::new(entries.collect()) }
    }
}

fn unknown(key: &str) -> String {
    let distance = |known: &str| known.bytes().zip(key.bytes()).take_while(|(a, b)| a == b).count();
    let closest = defaults().into_iter().map(|(k, _, _)| k).max_by_key(|k| distance(k)).unwrap_or_default();
    format!("unknown key {key}; the closest valid key is {closest}")
}

fn read_table(path: &Path) -> Result<toml::Table, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => text.parse().map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(toml::Table::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

impl Settings {
    /// Loads `path` (a missing file means defaults) and applies the variables of `env`.
    ///
    /// # Errors
    /// An unreadable file, an unknown key or a value of the wrong type, naming the key.
    pub fn load(path: &Path, env: &[(String, String)]) -> Result<Self, String> {
        let mut me = Self { path: Some(path.to_owned()), ..Self::default() };
        let entries = me.entries.get_mut().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut set = |key: &str, value: Value, source: &'static str| {
            let entry = entries.get_mut(key).ok_or_else(|| unknown(key))?;
            if std::mem::discriminant(&entry.value) != std::mem::discriminant(&value) {
                return Err(format!("{key} = {value} has the wrong type (default {})", entry.value));
            }
            if key == ON_BOARD_RESTART
                && !value.as_str().is_some_and(|policy| RESTART_POLICIES.contains(&policy))
            {
                return Err(format!("{key} must be one of {}", RESTART_POLICIES.join(", ")));
            }
            if let Some(reason) = resolution_problem(key, &value).or_else(|| startup_problem(key, &value)) {
                return Err(format!("{key} {reason}"));
            }
            if key == DEFAULT_PITCH && !value.as_f64().is_some_and(|mm| (0.01..=1.0).contains(&mm)) {
                return Err(format!("{key} must be between 0.01 and 1.0 mm"));
            }
            if matches!(key, BOARD_SHUTDOWN | SIMULATOR_SHUTDOWN)
                && !value.as_u64().is_some_and(|ms| (1..=i32::MAX as u64).contains(&ms))
            {
                return Err(format!("{key} must be a positive integer no greater than {}", i32::MAX));
            }
            *entry = Entry { value, source };
            Ok(())
        };
        for (section, keys) in read_table(path)? {
            let toml::Value::Table(keys) = keys else { return Err(unknown(&section)) };
            for (key, value) in keys {
                let value = serde_json::to_value(value).map_err(|e| e.to_string())?;
                set(&format!("{section}.{key}"), value, "file")?;
            }
        }
        for (name, text) in env {
            if let Some(rest) = name.strip_prefix(ENV_PREFIX) {
                let key = rest.to_ascii_lowercase().replace("__", ".");
                let value = serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.clone()));
                set(&key, value, "env")?;
            }
        }
        let effective = |key: &str| me.entries().get(key).and_then(|e| e.value.as_u64()).unwrap_or(0);
        if let Some(problem) = pace_problem(&effective) {
            return Err(problem);
        }
        Ok(me)
    }

    fn entries(&self) -> MutexGuard<'_, BTreeMap<&'static str, Entry>> {
        self.entries.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Records a command-line flag, which wins over the file and the environment. Unknown keys are ignored.
    pub fn flag(&mut self, key: &str, value: Value) {
        let entries = self.entries.get_mut().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = entries.get_mut(key) {
            *entry = Entry { value, source: "flag" };
        }
    }

    /// The text of a key; empty if it is not text.
    #[must_use]
    pub fn text(&self, key: &str) -> String {
        self.entries().get(key).and_then(|e| e.value.as_str().map(str::to_owned)).unwrap_or_default()
    }

    /// The number of a key; 0 if it is not a number.
    #[must_use]
    pub fn number(&self, key: &str) -> u16 {
        self.entries().get(key).and_then(|e| e.value.as_u64()).and_then(|v| u16::try_from(v).ok()).unwrap_or(0)
    }

    /// Whether a switch is on.
    #[must_use]
    pub fn is_on(&self, key: &str) -> bool {
        self.entries().get(key).is_some_and(|e| e.value == Value::Bool(true))
    }

    /// `recorder.auto_start`: record every new session.
    #[must_use]
    pub fn recorder_auto_start(&self) -> bool {
        self.entries().get(AUTO_START).is_some_and(|e| e.value == Value::Bool(true))
    }

    /// Holds new live sessions while their firmware boot configuration conflicts with the machine.
    pub fn strict_compatibility(&self) -> bool {
        self.entries().get(STRICT_COMPATIBILITY).is_some_and(|e| e.value == Value::Bool(true))
    }

    /// The `resolution` section as a `SetPolicy` command for a simulator (JSON).
    #[must_use]
    pub fn resolution_command(&self) -> String {
        use bench_types::resolution::{ResolutionCommand, ResolutionMode, ResolutionPolicyPatch};
        let entries = self.entries();
        let number = |key: &str| entries.get(key).and_then(|e| e.value.as_f64());
        let patch = ResolutionPolicyPatch {
            mode: Some(match entries.get(RES_MODE).and_then(|e| e.value.as_str()) {
                Some("full") => ResolutionMode::Full,
                _ => ResolutionMode::Optimized,
            }),
            memory_budget_mb: entries
                .get(RES_BUDGET)
                .and_then(|e| e.value.as_u64())
                .and_then(|v| u32::try_from(v).ok()),
            target_pixels_per_cell: number(RES_PIXELS),
            probe_pitch_mm: number(RES_PROBE_PITCH),
            ..ResolutionPolicyPatch::default()
        };
        serde_json::to_string(&ResolutionCommand::SetPolicy { patch }).unwrap_or_default()
    }

    /// The `pace` section as a `SetFlow` command for a simulator (JSON).
    #[must_use]
    pub fn flow_command(&self) -> String {
        use bench_types::resolution::{FlowSettingsPatch, ResolutionCommand};
        let entries = self.entries();
        let number = |key: &str| entries.get(key).and_then(|e| e.value.as_u64());
        let patch = FlowSettingsPatch {
            window_us: number(PACE_WINDOW),
            probe_window_us: number(PACE_PROBE_WINDOW),
            is_auto_resume: entries.get(PACE_AUTO_RESUME).map(|e| e.value == Value::Bool(true)),
            lag_engage_us: number(PACE_LAG_ENGAGE),
            lag_release_us: number(PACE_LAG_RELEASE),
        };
        serde_json::to_string(&ResolutionCommand::SetFlow { patch }).unwrap_or_default()
    }

    /// `workpiece.default_pitch_mm`: the pitch of a workpiece created without one.
    pub fn default_pitch_mm(&self) -> f64 {
        self.entries().get(DEFAULT_PITCH).and_then(|e| e.value.as_f64()).unwrap_or(0.1)
    }

    /// `session.on_board_restart`: what a live session does with the workpiece when a board restarts.
    pub fn on_board_restart(&self) -> String {
        self.entries()
            .get(ON_BOARD_RESTART)
            .and_then(|e| e.value.as_str().map(str::to_owned))
            .unwrap_or_default()
    }

    /// Whether startup configuration enabled HTTP shutdown.
    pub fn allows_shutdown_endpoint(&self) -> bool {
        self.entries()[ALLOW_SHUTDOWN].value == Value::Bool(true)
    }

    /// Effective firmware and simulator shutdown deadlines.
    pub fn shutdown_deadlines(&self) -> ShutdownDeadlines {
        deadlines(&self.entries())
    }

    /// How boards start: `boards.emulation` (plan 31).
    #[must_use]
    pub fn emulation(&self) -> bench_types::firmware::BoardEmulation {
        bench_types::firmware::BoardEmulation::parse(&self.text(EMULATION)).unwrap_or_default()
    }

    /// The body of `GET /settings`: sections with their keys, plus `sources`.
    #[must_use]
    pub fn view(&self) -> ServerSettingsView {
        let entries = self.entries();
        let enabled = |key: &str| entries.get(key).is_some_and(|entry| entry.value == Value::Bool(true));
        let text = |key: &str| entries[key].value.as_str().unwrap_or_default().to_owned();
        let number = |key: &str| entries[key].value.as_u64().and_then(|v| u16::try_from(v).ok()).unwrap_or(0);
        ServerSettingsView {
            api: ApiDefaults {
                bind: text(API_BIND),
                port: number(API_PORT),
                allow_shutdown_endpoint: enabled(ALLOW_SHUTDOWN),
                serve_ui: enabled(SERVE_UI),
                ui_dir: text(UI_DIR),
            },
            paths: PathsDefaults { data_dir: text(DATA_DIR) },
            boards: BoardsDefaults {
                port_base: number(PORT_BASE),
                firmware: text(FIRMWARE),
                allow_unpinned_firmware: enabled(ALLOW_UNPINNED),
                autostart: enabled(AUTOSTART),
                emulation: text(EMULATION),
                fastboard: text(FASTBOARD),
            },
            render: RenderDefaults {
                backend: text(RENDER_BACKEND),
                processes: u8::try_from(number(RENDER_PROCESSES)).unwrap_or(1),
            },
            shutdown: deadlines(&entries),
            session: SessionDefaults {
                strict_compatibility: enabled(STRICT_COMPATIBILITY),
                on_board_restart: entries
                    .get(ON_BOARD_RESTART)
                    .and_then(|entry| entry.value.as_str().map(str::to_owned))
                    .unwrap_or_default(),
            },
            recorder: RecorderDefaults { auto_start: enabled(AUTO_START) },
            pace: PaceDefaults {
                window_us: entries[PACE_WINDOW].value.as_u64().unwrap_or(100_000),
                probe_window_us: entries[PACE_PROBE_WINDOW].value.as_u64().unwrap_or(50),
                is_auto_resume: enabled(PACE_AUTO_RESUME),
                lag_engage_us: entries[PACE_LAG_ENGAGE].value.as_u64().unwrap_or(250_000),
                lag_release_us: entries[PACE_LAG_RELEASE].value.as_u64().unwrap_or(100_000),
            },
            resolution: ResolutionDefaults {
                default_mode: entries
                    .get(RES_MODE)
                    .and_then(|e| e.value.as_str())
                    .unwrap_or("optimized")
                    .to_owned(),
                target_pixels_per_cell: entries.get(RES_PIXELS).and_then(|e| e.value.as_f64()).unwrap_or(1.5),
                memory_budget_mb: entries
                    .get(RES_BUDGET)
                    .and_then(|e| e.value.as_u64())
                    .and_then(|v| u32::try_from(v).ok())
                    .unwrap_or(1024),
                probe_pitch_mm: entries.get(RES_PROBE_PITCH).and_then(|e| e.value.as_f64()).unwrap_or(0.005),
            },
            workpiece: WorkpieceDefaults {
                default_pitch_mm: entries.get(DEFAULT_PITCH).and_then(|e| e.value.as_f64()).unwrap_or(0.1),
            },
            sources: entries.iter().map(|(key, entry)| ((*key).into(), entry.source.into())).collect(),
        }
    }

    /// Applies a JSON merge patch of runtime keys, saving the file first (atomically). All or nothing.
    ///
    /// # Errors
    /// [`PatchError`]; nothing changes.
    pub fn patch(&self, patch: &Value) -> Result<(), PatchError> {
        let refuse = |key: &str, code, reason: &str| {
            Err(PatchError::Refused { key: key.to_owned(), code, reason: reason.to_owned() })
        };
        let Value::Object(sections) = patch else {
            return refuse("", "invalid_type", "the patch is not an object");
        };
        let mut entries = self.entries();
        let mut changes = Vec::new();
        for (section, keys) in sections {
            let Value::Object(keys) = keys else {
                return refuse(section, "invalid_type", "a section is an object");
            };
            for (name, value) in keys {
                let key = format!("{section}.{name}");
                let runtime = defaults().into_iter().find(|(k, _, runtime)| *k == key && *runtime);
                let Some((known, default, _)) = runtime else {
                    return refuse(
                        &key,
                        "setting_not_runtime",
                        "this key cannot change while the server runs",
                    );
                };
                if entries.get(known).is_some_and(|e| e.source == "env") {
                    return refuse(&key, "setting_overridden", "an environment variable sets this key");
                }
                if std::mem::discriminant(&default) != std::mem::discriminant(value) {
                    return refuse(&key, "invalid_type", "the value has the wrong type");
                }
                if let Some(reason) = resolution_problem(known, value) {
                    return refuse(&key, "out_of_range", reason);
                }
                if known == DEFAULT_PITCH && !value.as_f64().is_some_and(|mm| (0.01..=1.0).contains(&mm)) {
                    return refuse(&key, "out_of_range", "must be between 0.01 and 1.0 mm");
                }
                if known == ON_BOARD_RESTART && !value.as_str().is_some_and(|p| RESTART_POLICIES.contains(&p))
                {
                    return refuse(&key, "out_of_range", "must be keep_workpiece, reset_workpiece or ask");
                }
                changes.push((known, section.clone(), name.clone(), value.clone()));
            }
        }
        let effective = |key: &str| {
            changes
                .iter()
                .rev()
                .find(|(known, ..)| *known == key)
                .map(|(.., value)| value)
                .or_else(|| entries.get(key).map(|e| &e.value))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        if changes.iter().any(|(key, ..)| key.starts_with("pace.")) {
            if let Some(problem) = pace_problem(&effective) {
                return refuse("pace", "out_of_range", &problem);
            }
        }
        self.save(&changes).map_err(PatchError::File)?;
        for (key, _, _, value) in changes {
            entries.insert(key, Entry { value, source: "file" });
        }
        Ok(())
    }

    fn save(&self, changes: &[(&str, String, String, Value)]) -> Result<(), String> {
        let path = self.path.as_deref().ok_or("the server runs without a configuration file")?;
        let mut table = read_table(path)?;
        for (_, section, name, value) in changes {
            let section = table.entry(section.clone()).or_insert_with(|| toml::Table::new().into());
            let section = section.as_table_mut().ok_or("a section of the file is not a table")?;
            section.insert(name.clone(), toml::Value::try_from(value).map_err(|e| e.to_string())?);
        }
        let text = toml::to_string(&table).map_err(|e| e.to_string())?;
        let temporary = path.with_extension("toml.new");
        let write = || {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            let mut file = std::fs::File::create(&temporary)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            std::fs::rename(&temporary, path)
        };
        write().map_err(|e| format!("{}: {e}", path.display()))
    }
}

fn deadlines(entries: &BTreeMap<&str, Entry>) -> ShutdownDeadlines {
    let ms = |key| entries[key].value.as_u64().and_then(|ms| u32::try_from(ms).ok()).unwrap();
    ShutdownDeadlines { board_ms: ms(BOARD_SHUTDOWN), simulator_ms: ms(SIMULATOR_SHUTDOWN) }
}

#[cfg(test)]
mod startup_key_tests {
    use super::*;

    #[test]
    fn startup_keys_come_from_the_file_and_a_flag_wins_over_it() {
        let folder = std::env::temp_dir().join(format!("bench-startup-keys-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let path = folder.join("smoothie-bench.toml");
        std::fs::write(&path, "[api]\nport = 9100\n[boards]\nport_base = 9200\n").expect("write");
        let mut settings = Settings::load(&path, &[]).expect("load");
        assert_eq!(settings.number("api.port"), 9100);
        settings.flag("api.port", Value::from(9300));
        let view = settings.view();
        assert_eq!((view.api.port, view.boards.port_base), (9300, 9200));
        assert_eq!(view.sources["api.port"], "flag");
        assert!(settings.patch(&serde_json::json!({"api": {"port": 9400}})).is_err(), "restart only");
        assert!(settings.is_on("api.serve_ui") && settings.is_on("boards.autostart"));
        std::fs::write(&path, "[api]\nserve_ui = false\n[boards]\nautostart = false\n").expect("write");
        let off = Settings::load(&path, &[]).expect("load");
        assert!(!off.is_on("api.serve_ui") && !off.view().boards.autostart);
        std::fs::write(&path, "[api]\nport = 70000\n").expect("write");
        assert!(Settings::load(&path, &[]).is_err());
        std::fs::remove_dir_all(&folder).expect("cleanup");
    }
}
