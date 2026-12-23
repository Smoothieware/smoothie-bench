//! Pin and board checks (spec 03 3.2.0, 3.8): `def.pin_syntax`, `def.unknown_board`, `def.board_ambiguous`,
//! `def.pin_conflict` and `def.pin_board_split`, over one list of every pin use.
use crate::board::BoardDefinition;
use crate::definition::{InputKind, MachineDefinition, PinRef};
use crate::finding::{
    DefinitionFinding, DEF_BOARD_AMBIGUOUS, DEF_PIN_BOARD_SPLIT, DEF_PIN_CONFLICT, DEF_PIN_SYNTAX,
    DEF_UNKNOWN_BOARD,
};
use bench_types::BoardId;
use std::collections::{BTreeMap, BTreeSet};

/// One use of a pin by a definition element.
struct PinUse<'a> {
    path: String,
    pin: &'a PinRef,
    /// Element owning the pin (`peripheral:spindle`, `input:x_min`); `None` for pin bindings, which only
    /// describe pins.
    owner: Option<String>,
    /// Peripheral id, for the board-split rule.
    peripheral: Option<&'a str>,
}

/// The boards of this machine and how a pin reference resolves.
struct Boards<'a> {
    own: Vec<&'a BoardId>,
}

impl Boards<'_> {
    /// Board key of a reference: its board, else the only board, else empty.
    fn resolve(&self, board: Option<&BoardId>) -> String {
        match (board, self.own.as_slice()) {
            (Some(board), _) => board.as_str().to_owned(),
            (None, [only]) => only.as_str().to_owned(),
            (None, _) => String::new(),
        }
    }

    /// `def.unknown_board` / `def.board_ambiguous` for one reference.
    fn check(&self, board: Option<&BoardId>, path: &str, out: &mut Vec<DefinitionFinding>) {
        match board {
            Some(board) if !self.own.contains(&board) => out.push(
                DefinitionFinding::new(
                    DEF_UNKNOWN_BOARD,
                    path,
                    format!("board {} does not exist or drives another machine", board.as_str()),
                )
                .with_suggestion("create the board or set its machine_id to this machine"),
            ),
            None if self.own.len() >= 2 => out.push(
                DefinitionFinding::new(
                    DEF_BOARD_AMBIGUOUS,
                    path,
                    format!("this machine has {} boards and the reference does not name one", self.own.len()),
                )
                .with_suggestion("prefix the pin with its board (`board1:PD0`) or set `board`"),
            ),
            _ => {}
        }
    }
}

pub(super) fn check(
    definition: &MachineDefinition,
    boards: &[BoardDefinition],
    out: &mut Vec<DefinitionFinding>,
) {
    let boards = Boards {
        own: boards.iter().filter(|b| b.machine_id == definition.machine_id).map(|b| &b.board_id).collect(),
    };
    for (index, binding) in definition.actuators.iter().enumerate() {
        boards.check(binding.board.as_ref(), &format!("/actuators/{index}/board"), out);
    }
    let uses = collect_uses(definition);
    for used in &uses {
        boards.check(used.pin.board.as_ref(), &used.path, out);
        if let Err(reason) = used.pin.parse_name() {
            out.push(
                DefinitionFinding::new(
                    DEF_PIN_SYNTAX,
                    used.path.as_str(),
                    if used.pin.pin.is_empty() {
                        "No pin is chosen.".to_owned()
                    } else {
                        format!("{reason}.")
                    },
                )
                .with_suggestion("Use a SmoothieV2 name such as PD0, PWM1_2 or ADC1_1."),
            );
        }
    }
    let shared: BTreeSet<(String, String)> = definition
        .pin_bindings
        .iter()
        .filter(|b| b.shared)
        .filter_map(|b| identity(&boards, &b.pin))
        .collect();
    check_conflicts(&boards, &uses, &shared, out);
    check_board_split(&boards, &uses, &shared, out);
}

/// (board key, normalized pin) of a parsable, connected pin.
fn identity(boards: &Boards<'_>, pin: &PinRef) -> Option<(String, String)> {
    let parsed = pin.parse_name().ok()?;
    let name = parsed.identity();
    (name != "nc").then(|| (boards.resolve(pin.board.as_ref()), name))
}

fn check_conflicts(
    boards: &Boards<'_>,
    uses: &[PinUse<'_>],
    shared: &BTreeSet<(String, String)>,
    out: &mut Vec<DefinitionFinding>,
) {
    let mut owners: BTreeMap<(String, String), &str> = BTreeMap::new();
    for used in uses {
        let (Some(owner), Some(key)) = (&used.owner, identity(boards, used.pin)) else { continue };
        if shared.contains(&key) {
            continue;
        }
        match owners.get(&key) {
            Some(first) if *first != owner.as_str() => out.push(
                DefinitionFinding::new(
                    DEF_PIN_CONFLICT,
                    used.path.as_str(),
                    format!("pin {} is used by {first} and {owner}", key.1),
                )
                .with_suggestion("pick another pin, or add a pin binding with shared = true"),
            ),
            Some(_) => {}
            None => {
                owners.insert(key, owner);
            }
        }
    }
}

fn check_board_split(
    boards: &Boards<'_>,
    uses: &[PinUse<'_>],
    shared: &BTreeSet<(String, String)>,
    out: &mut Vec<DefinitionFinding>,
) {
    let mut per_peripheral: BTreeMap<&str, (BTreeSet<String>, &str)> = BTreeMap::new();
    for used in uses {
        let Some(peripheral) = used.peripheral else { continue };
        if identity(boards, used.pin).is_some_and(|key| shared.contains(&key)) {
            continue;
        }
        let entry = per_peripheral.entry(peripheral).or_insert_with(|| (BTreeSet::new(), used.path.as_str()));
        entry.0.insert(boards.resolve(used.pin.board.as_ref()));
    }
    for (peripheral, (keys, path)) in per_peripheral {
        if keys.len() > 1 {
            let names: Vec<&str> =
                keys.iter().map(|k| if k.is_empty() { "(unnamed)" } else { k.as_str() }).collect();
            out.push(DefinitionFinding::new(
                DEF_PIN_BOARD_SPLIT,
                path.split('/').take(3).collect::<Vec<_>>().join("/"),
                format!("peripheral {peripheral} has pins on several boards ({})", names.join(", ")),
            ));
        }
    }
}

fn collect_uses(definition: &MachineDefinition) -> Vec<PinUse<'_>> {
    let mut uses = Vec::new();
    for (index, peripheral) in definition.peripherals.iter().enumerate() {
        let id = peripheral.peripheral_id();
        for (field, pin) in peripheral.pins() {
            uses.push(PinUse {
                path: format!("/peripherals/{index}/{field}"),
                pin,
                owner: Some(format!("peripheral {id}")),
                peripheral: Some(id),
            });
        }
    }
    for (index, input) in definition.inputs.iter().enumerate() {
        uses.push(PinUse {
            path: format!("/inputs/{index}/pin"),
            pin: &input.pin,
            owner: Some(format!("input {}", input.input_id.as_str())),
            peripheral: match &input.kind {
                InputKind::ToolPresent { changer_id } | InputKind::ToolClamped { changer_id } => {
                    Some(changer_id.as_str())
                }
                _ => None,
            },
        });
    }
    for (index, probe) in definition.probes.iter().enumerate() {
        if let Some(pin) = &probe.deploy_pin {
            uses.push(PinUse {
                path: format!("/probes/{index}/deploy_pin"),
                pin,
                owner: Some(format!("probe {}", probe.probe_id)),
                peripheral: None,
            });
        }
    }
    for (index, mount) in definition.tools.iter().enumerate() {
        if let Some(selector) = &mount.selected_when {
            uses.push(PinUse {
                path: format!("/tools/{index}/selected_when/pin"),
                pin: &selector.pin,
                // A selector observes a pin another element drives; it does not own it.
                owner: None,
                peripheral: None,
            });
        }
    }
    for (index, binding) in definition.pin_bindings.iter().enumerate() {
        uses.push(PinUse {
            path: format!("/pin_bindings/{index}/pin"),
            pin: &binding.pin,
            owner: None,
            peripheral: None,
        });
    }
    uses
}
