// External
import type {
    HeaterDefaults, InputDefinition, MachineDefinition, PeripheralDefinition, ProbeDefinition,
} from '@shared-types/generated';

// Ours
import type { DefinitionPatch } from '../../../stores/definition_patch';
import { add_extruder_motor, free_actuator } from '../axes/axis_patches';
import { new_camera } from './camera_fields';
import type { DEVICE_FIELDS } from './device_fields';
import { add_head } from '../kinematics/heads';

export type DeviceKind = keyof typeof DEVICE_FIELDS;
type PeripheralKind = Exclude<DeviceKind, 'extruder' | 'probe' | 'camera' | 'fixture'>;

/** A device of one kind, with where it is in the definition. */
export interface DeviceEntry {
    id: string;
    path: string;
    value: Record<string, unknown>;
}

/** The kinds that are their own list in the definition, not peripherals. */
const OWN_LISTS = {
    probe: { member: 'probes', key: 'probe_id' }, camera: { member: 'cameras', key: 'id' },
    fixture: { member: 'workholding', key: 'workholding_id' },
} as const;

/** The entries of a list kind, or null for a peripheral kind. */
function own_list(definition: MachineDefinition, kind: DeviceKind): DeviceEntry[] | null {
    if (kind !== 'probe' && kind !== 'camera' && kind !== 'fixture') return null;
    const { member, key } = OWN_LISTS[kind];
    return (definition[member] as readonly object[]).map((item, index) => {
        const value = { ...item } as Record<string, unknown>;
        return { id: String(value[key]), path: `/${member}/${index}`, value };
    });
}

/** The devices of a kind, in definition order. */
export function devices_of(definition: MachineDefinition, kind: DeviceKind): DeviceEntry[] {
    return own_list(definition, kind) ?? definition.peripherals.flatMap((item, index) =>
        item.type === kind ? [{ id: item.peripheral_id, path: `/peripherals/${index}`, value: { ...item } }] : []);
}

/** `base`, or `base_2`, `base_3` ... until no device or input has it. */
export function free_id(definition: MachineDefinition, base: string): string {
    const taken = new Set([
        ...definition.peripherals.map(item => item.peripheral_id), ...definition.probes.map(item => item.probe_id),
        ...definition.inputs.map(item => item.input_id), ...definition.cameras.map(item => item.id),
        ...definition.workholding.map(item => item.workholding_id),
    ]);
    let candidate = base;
    for (let number = 2; taken.has(candidate); number += 1) candidate = `${base}_${number}`;
    return candidate;
}

/** The first mount that accepts a tool of the kind, or empty for the check to report. */
function mount_for(definition: MachineDefinition, accepted: string): string {
    return definition.tools.find(item => (item.accepts as readonly string[]).includes(accepted))?.mount_id ?? '';
}

/** A new peripheral of a kind with usable numbers and empty pins. */
function default_peripheral(
    definition: MachineDefinition, kind: PeripheralKind, defaults: readonly HeaterDefaults[],
): PeripheralDefinition | null {
    const base = { peripheral_id: free_id(definition, kind), name: '', attached_to: null };
    switch (kind) {
        case 'spindle': return {
            ...base, type: 'spindle', enable_pin: null, direction_pin: null, max_rpm: 24000, min_rpm: 0, power_watts: null,
            speed_source: { pwm: { pin: '', rpm_at_full_duty: 24000, min_duty: 0, curve: 'linear' } },
            spin_up_time_constant_ms: 1000, tool_mount: mount_for(definition, 'endmill'),
        };
        case 'laser': return {
            ...base, type: 'laser', enable_pin: null, power_source: { pwm: { pin: '', frequency_hz_hint: null } }, max_power_w: 5,
            spot_diameter_mm: 0.1, wavelength_nm: 450, tool_mount: mount_for(definition, 'laser'), focus_distance_mm: null, safety_interlock: null, fall_policy: 'keep',
        };
        case 'fan': return { ...base, type: 'fan', pwm_pin: '', max_rpm: 6000 };
        case 'relay': return { ...base, type: 'relay', output_pin: '', purpose: 'other' };
        case 'servo': return { ...base, type: 'servo', pwm_pin: '', angle_at_duty: [[2.5, 0], [12.5, 180]], purpose: 'other', pen_down_range_deg: null };
        case 'feeder': return { ...base, type: 'feeder', kind: 'tape', pick_position_mm: [0, 0, 0], part_count: 100, advance_pin: null, advance_s: 0.5, part_width_mm: null };
        case 'gripper': return { ...base, type: 'gripper', vacuum_pin: null, valve_pin: null, nozzle_diameter_mm: 1, max_part_mass_g: 10, tool_mount: mount_for(definition, 'gripper'), place_targets_mm: [], jaw_range_mm: null, place_tolerance_mm: 0.1, max_drop_mm: 2, place_target_yaws_deg: [], place_yaw_tolerance_deg: 2 };
        case 'tool_changer': return {
            ...base, type: 'tool_changer', kind: 'manual_pause', slots: [], drawbar_pin: null, tool_present_input: null,
            spindle: definition.peripherals.find(item => item.type === 'spindle')?.peripheral_id ?? '', sequence_hint: 'tool_change_record',
            slot_tolerance_mm: null, release_move_tolerance_mm: null, tool_present_timeout_s: null,
        };
        case 'heater': {
            const thermal = defaults.find(item => item.kind === 'hotend')?.thermal;
            return thermal ? {
                ...base, type: 'heater', config_name: base.peripheral_id, kind: 'hotend', designator: 'T', tool_id: null,
                heater_pin: '', sensor_channel: '', max_temp_c: 280, thermal,
            } : null;
        }
    }
}

/** Adds a device; empty when it cannot be made (no free motor, or the server's defaults are not loaded). */
export function add_device(
    definition: MachineDefinition, parameters: { kind: DeviceKind; defaults: readonly HeaterDefaults[]; board: string | null },
): DefinitionPatch[] {
    const { kind, defaults, board } = parameters;
    if (kind === 'extruder') {
        return free_actuator(definition, board) === null ? [] : add_extruder_motor(definition, { board, with_device: true });
    }
    if (kind === 'probe') {
        const id = free_id(definition, 'probe');
        const input: InputDefinition = { input_id: id, pin: '', active_level: true, latency_us: null, kind: { probe: { probe_id: id } } };
        const probe: ProbeDefinition = {
            probe_id: id, kind: 'mechanical', input: id, tip: { sphere: { radius: 1 } }, attached_to: definition.tools[0]?.mount_id ?? '',
            trigger_travel_mm: 0, deploy_pin: null, repeatability_mm: 0, overtravel_mm: 2, debounce_us: 0,
        };
        return [{ op: 'add', path: '/inputs/-', value: input }, { op: 'add', path: '/probes/-', value: probe }];
    }
    const first_link = definition.tree.links[0]?.link_id ?? '';
    if (kind === 'camera') {
        return [{ op: 'add', path: '/cameras/-', value: new_camera(free_id(definition, 'camera'), definition.tree.root) }];
    }
    if (kind === 'fixture') {
        const id = free_id(definition, 'fixture');
        const mount_offset = { translation: [0, 0, 0], rotation_euler_deg: [0, 0, 0] };
        return [{ op: 'add', path: '/workholding/-', value: { workholding_id: id, kind: 'fixture', attached_to: first_link, footprint: { box: { size: [100, 100, 20] } }, mount_offset } }];
    }
    const device = default_peripheral(definition, kind, defaults);
    if (!device) return [];
    const add: DefinitionPatch = { op: 'add', path: '/peripherals/-', value: device };
    if (!('tool_mount' in device) || device.tool_mount !== '') return [add];
    // No mount takes this tool yet: make one beside the first mount (or on the last link) and put the device on it.
    const link = definition.tools[0]?.attached_to ?? definition.tree.links.at(-1)?.link_id ?? '';
    const grown = { ...definition, peripherals: [...definition.peripherals, device] };
    return [add, ...add_head(grown, link, device.peripheral_id)];
}

/** A copy of a device under a new id. A probe gets its own input; an extruder its own motor. */
export function duplicate_device(
    definition: MachineDefinition, parameters: { kind: DeviceKind; id: string; board: string | null },
): DefinitionPatch[] {
    const { kind, id, board } = parameters;
    const source = devices_of(definition, kind).find(item => item.id === id)?.value;
    if (!source) return [];
    const copy_id = free_id(definition, `${id}_copy`);
    if (kind === 'probe') {
        const input = definition.inputs.find(item => item.input_id === source.input);
        return [
            ...(input ? [{ op: 'add' as const, path: '/inputs/-', value: { ...input, input_id: copy_id, kind: { probe: { probe_id: copy_id } } } }] : []),
            { op: 'add', path: '/probes/-', value: { ...source, probe_id: copy_id, input: copy_id } },
        ];
    }
    if (kind === 'camera' || kind === 'fixture') {
        const { member, key } = OWN_LISTS[kind];
        return [{ op: 'add', path: `/${member}/-`, value: { ...source, [key]: copy_id } }];
    }
    if (kind !== 'extruder') return [{ op: 'add', path: '/peripherals/-', value: { ...source, peripheral_id: copy_id } }];
    const actuator = free_actuator(definition, board);
    const motor = definition.actuators.find(item => 'extruder' in item.role && item.role.extruder.extruder_id === id);
    if (actuator === null || !motor) return [];
    return [
        { op: 'add', path: '/actuators/-', value: { ...motor, actuator, role: { extruder: { extruder_id: copy_id } } } },
        { op: 'add', path: '/peripherals/-', value: { ...source, peripheral_id: copy_id, actuator } },
    ];
}

/** Removes a device with what only it used: a probe's input, an extruder's motor. */
export function remove_device(definition: MachineDefinition, parameters: { kind: DeviceKind; id: string }): DefinitionPatch[] {
    const { kind, id } = parameters;
    const entry = devices_of(definition, kind).find(item => item.id === id);
    if (!entry) return [];
    const patches: DefinitionPatch[] = [{ op: 'remove', path: entry.path }];
    if (kind === 'probe') {
        const at = definition.inputs.findIndex(item => item.input_id === entry.value.input);
        if (at >= 0) patches.push({ op: 'remove', path: `/inputs/${at}` });
    }
    if (kind === 'extruder') {
        const at = definition.actuators.findIndex(item => 'extruder' in item.role && item.role.extruder.extruder_id === id);
        if (at >= 0) patches.push({ op: 'remove', path: `/actuators/${at}` });
    }
    return patches;
}

/** Tool number of an extruder: moves it to motor `3 + tool`, with its motor binding and its heater. */
export function set_extruder_tool(definition: MachineDefinition, parameters: { id: string; tool: number }): DefinitionPatch[] {
    const { id, tool } = parameters;
    const entry = devices_of(definition, 'extruder').find(item => item.id === id);
    if (!entry || !Number.isInteger(tool) || tool < 0 || tool > 2) return [];
    const patches: DefinitionPatch[] = [{ op: 'set', path: `${entry.path}/actuator`, value: 3 + tool }];
    const motor = definition.actuators.findIndex(item => 'extruder' in item.role && item.role.extruder.extruder_id === id);
    if (motor >= 0) patches.push({ op: 'set', path: `/actuators/${motor}/actuator`, value: 3 + tool });
    const heater = definition.peripherals.findIndex(item => item.type === 'heater' && item.peripheral_id === entry.value.hotend);
    if (heater >= 0) patches.push({ op: 'set', path: `/peripherals/${heater}/tool_id`, value: tool });
    return patches;
}

/** Where the offset of a tool mount is stored, or null when the tree has no such mount. */
export function mount_offset_path(definition: MachineDefinition, mount_id: string): string | null {
    for (const [link, item] of definition.tree.links.entries()) {
        const at = (item.attachments ?? []).findIndex(found => 'tool_mount' in found && found.tool_mount.mount_id === mount_id);
        if (at >= 0) return `/tree/links/${link}/attachments/${at}/tool_mount/offset/translation`;
    }
    return null;
}

/** A few words about a device for its card. */
export function device_summary(entry: DeviceEntry): string[] {
    const text = (label: string, member: string, unit = ''): string[] => {
        const value = entry.value[member];
        return value === null || value === undefined || value === '' || typeof value === 'object' ? [] : [`${label} ${value}${unit}`];
    };
    return [
        ...text('up to', 'max_rpm', ' rpm'), ...text('up to', 'max_power_w', ' W'), ...text('nozzle', 'nozzle_diameter_mm', ' mm'),
        ...text('heater', 'hotend'), ...text('pin', 'heater_pin'), ...text('pin', 'pwm_pin'), ...text('input', 'input'),
    ];
}
