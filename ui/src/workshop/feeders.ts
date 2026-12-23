// Ours
import type { Item, MachineDefinition, PeripheralDefinition } from '@shared-types/generated';
import type { Services } from '../services';
import { fail, ok } from '../services/result';
import type { ServiceResult } from '../services/result';

/** A feeder item sitting in a lane of a pick and place machine. */
export interface MountedFeeder { lane: number; name: string; is_tray: boolean }

/** Parts a feeder delivered by the shop starts with (synthetic: the shop has no reel sizes). */
export const PARTS_PER_FEEDER = 20;

const ID_PREFIX = 'workshop_lane_';
const LANE_SPACING_MM = 16;
const LANE_INTERVALS = 7;

/** The feeders mounted on this machine item, ordered by lane. */
export function mounted_feeders(machine_item_id: string, items: readonly Item[], is_tray: (item: Item) => boolean): MountedFeeder[] {
    const found: MountedFeeder[] = [];
    for (const item of items) {
        if (typeof item.location === 'string' || !('on_machine' in item.location) || item.location.on_machine.machine !== machine_item_id) continue;
        const mount = item.location.on_machine.mount;
        if (typeof mount === 'string' || !('feeder' in mount)) continue;
        found.push({ lane: mount.feeder.lane, name: item.name, is_tray: is_tray(item) });
    }
    return found.sort((a, b) => a.lane - b.lane);
}

/** Limits for a pickup away from the travel stops, including machines with very short travel. */
function pickup_limits(axis: MachineDefinition['axes'][number]): [number, number] {
    const inset = Math.min(1, (axis.max - axis.min) / 4);
    return [axis.min + inset, axis.max - inset];
}

/** Pick point in the machine frame. Shift the whole row so adjacent lanes remain distinct. */
export function pick_position(lane: number, axes: MachineDefinition['axes']): [number, number, number] {
    const x = axes.find(axis => axis.axis_id === 'x' && axis.kind === 'linear');
    const [left, right] = x === undefined ? [-56, 56] : pickup_limits(x);
    const spacing = Math.min(LANE_SPACING_MM, (right - left) / LANE_INTERVALS);
    const first = Math.max(left, Math.min(-56, right - spacing * LANE_INTERVALS));
    const coordinate = (id: 'y' | 'z', preferred: number): number => {
        const axis = axes.find(candidate => candidate.axis_id === id && candidate.kind === 'linear');
        if (axis === undefined) return preferred;
        const [min, max] = pickup_limits(axis);
        return Math.max(min, Math.min(max, preferred));
    };
    return [first + lane * spacing, coordinate('y', 40), coordinate('z', -45)];
}

/** Converts a fitted item to the simulator's feeder definition. */
function feeder_peripheral(feeder: MountedFeeder, axes: MachineDefinition['axes']): PeripheralDefinition {
    return {
        type: 'feeder', peripheral_id: `${ID_PREFIX}${feeder.lane}`, name: `${feeder.name} (lane ${feeder.lane + 1})`, attached_to: 'frame',
        kind: feeder.is_tray ? 'tray' : 'tape', pick_position_mm: pick_position(feeder.lane, axes), part_count: PARTS_PER_FEEDER,
        advance_pin: null, advance_s: 0, part_width_mm: null,
    };
}

/** Makes the definition's lane feeders match the mounted items; the machine's own feeders are left alone. True when it changed. */
export function apply_feeders(definition: MachineDefinition, feeders: readonly MountedFeeder[]): boolean {
    const describe_lanes = (list: readonly PeripheralDefinition[]): string => list.flatMap(entry => entry.type === 'feeder' && entry.peripheral_id.startsWith(ID_PREFIX)
        ? [`${entry.peripheral_id}|${entry.name}|${entry.kind}|${entry.pick_position_mm.join(',')}`] : []).sort().join('\n');
    const wanted = feeders.map(feeder => feeder_peripheral(feeder, definition.axes));
    if (describe_lanes(definition.peripherals) === describe_lanes(wanted)) return false;
    definition.peripherals = [...definition.peripherals.filter(entry => !(entry.type === 'feeder' && entry.peripheral_id.startsWith(ID_PREFIX))), ...wanted];
    return true;
}

/** Writes the mounted feeders into the machine's definition before it is switched on; returns a one-line outcome or null. */
export async function sync_feeders(services: Services, machine: Item, feeders: readonly MountedFeeder[]): Promise<ServiceResult<string | null>> {
    if (typeof machine.kind === 'string' || !('machine' in machine.kind) || machine.kind.machine.machine_id === null) return ok(null);
    const stored = await services.definitions.get(machine.kind.machine.machine_id);
    if (!stored.is_ok) return fail(stored.error);
    const { definition, revision } = stored.value;
    if (!apply_feeders(definition, feeders)) return ok(null);
    const saved = await services.definitions.save({ definition, revision });
    if (!saved.is_ok) return fail(saved.error);
    return ok(feeders.length === 0 ? 'No feeders in the lanes: the machine keeps only its own.' : `${feeders.length} feeder lane${feeders.length === 1 ? '' : 's'} written into the machine definition.`);
}
