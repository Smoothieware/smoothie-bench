// External
import { computed, ref } from 'vue';

// Ours
import type { Item } from '@shared-types/generated';
import type { use_workshop_store } from '../stores/workshop';
import { hands_off_message } from './hands_off';
import { mount_for } from './machine_work';
import { nudge_command, placement_sentence, step_to } from './placement';
import type { PlacementStep } from './placement';

/** One thing fitted to a machine, as the item panel lists it. */
export type FittedThing = { item_id: string; name: string; place: string; is_stock: boolean; hold: string };

/** A spot on a bed, from its centre, and the turn there. */
export type Place = { x_mm: number; y_mm: number; turn_deg: number; slot?: number };

/** Fitting things to machines and working with what is on them, with the sentence each action leaves behind. */
export function use_machine_fitting(store: ReturnType<typeof use_workshop_store>) {
    const message = ref<string | null>(null);
    let operation = 0;
    // Changing views or starting another action supersedes a slow machine's response.
    const work_note = computed({
        get: () => message.value,
        set: (text: string | null) => { operation++; message.value = text; },
    });
    /** Only the latest action may change the shared status line. */
    function report(ticket: number, text: string | null): void {
        if (ticket === operation) message.value = text;
    }
    const height_reading = ref<{ item_id: string; text: string } | null>(null);
    const is_machine = (item: Item): boolean => typeof item.kind !== 'string' && 'machine' in item.kind;

    async function check_height(machine: Item): Promise<void> {
        const text = await store.check_height(machine);
        height_reading.value = text === null ? null : { item_id: machine.item_id, text };
    }
    async function measure(machine: Item): Promise<void> {
        const text = await store.measure_stock(machine);
        height_reading.value = text === null ? null : { item_id: machine.item_id, text };
    }
    async function read_temperature(machine: Item): Promise<void> {
        const text = await store.read_temperature(machine);
        height_reading.value = text === null ? null : { item_id: machine.item_id, text };
    }
    async function save_shape(machine: Item): Promise<void> {
        const note = await store.save_shape(machine);
        if (note !== null) work_note.value = note;
    }
    /** Stock, workholding and tools can be fitted to a machine. */
    function fits_machine(item: Item): boolean {
        const entry = store.catalogue.find(candidate => candidate.id === item.catalogue_id);
        return entry !== undefined && mount_for(entry.kind, [400, 300, 300], entry.compat, entry.tags) !== null;
    }
    const host_choices = computed(() => store.items.filter(item => item.location !== 'trash' && is_machine(item)));
    function work_contents(machine: Item): { item_id: string; name: string; place: string; is_stock: boolean; hold: string; is_tight: boolean; placed: Item['state']['table_placement'] }[] {
        return store.items.filter(item => typeof item.location !== 'string' && 'on_machine' in item.location && item.location.on_machine.machine === machine.item_id).map(item => ({
            item_id: item.item_id, name: item.name, is_stock: item.kind === 'stock', hold: item.state.hold, is_tight: item.state.tight, placed: item.state.table_placement,
            place: mount_place(item),
        }));
    }
    function mount_place(item: Item): string {
        const mount = typeof item.location !== 'string' && 'on_machine' in item.location ? item.location.on_machine.mount : null;
        return mount === 'tool_mount' ? 'in the tool holder' : mount === 'spool' ? 'on the spool holder' : typeof mount === 'object' && mount !== null && 'feeder' in mount ? `in feeder lane ${mount.feeder.lane + 1}` : typeof mount === 'object' && mount !== null && 'changer_slot' in mount ? `in rack slot ${mount.changer_slot.n}` : 'on the work area';
    }
    /** The lowest feeder lane (0 to 7) with nothing in it on this machine. */
    function free_lane_of(machine_id: string): number {
        const used = new Set(store.items.flatMap(item => (typeof item.location !== 'string' && 'on_machine' in item.location && item.location.on_machine.machine === machine_id && typeof item.location.on_machine.mount === 'object' && 'feeder' in item.location.on_machine.mount ? [item.location.on_machine.mount.feeder.lane] : [])));
        for (let lane = 0; lane < 8; lane += 1) if (!used.has(lane)) return lane;
        return 8;
    }
    /** Refuses a hand action on a machine whose spindle is turning, and says why. */
    async function hands_off(machine: Item, ticket = ++operation): Promise<boolean> {
        const refusal = store.sync_refusal(machine);
        if (refusal) { report(ticket, refusal); return true; }
        if (!await store.spindle_turning(machine)) return false;
        report(ticket, hands_off_message(machine.name));
        return true;
    }
    async function put_on_machine(item: Item, machine_id: string, place?: Place): Promise<void> {
        const machine = store.workshop?.items[machine_id];
        const entry = store.catalogue.find(candidate => candidate.id === item.catalogue_id);
        const host_entry = machine === undefined ? undefined : store.catalogue.find(candidate => candidate.id === machine.catalogue_id);
        if (machine === undefined || entry === undefined || host_entry === undefined) return;
        const is_setter = entry.tags.includes('tool_setter');
        const fitted = mount_for(entry.kind, host_entry.size_mm, entry.compat, entry.tags, free_lane_of(machine_id));
        // A cutter dropped on a rack slot goes there; the height sensor stands where it was put down.
        const mount = place?.slot !== undefined && entry.kind === 'tool' && !is_setter ? { changer_slot: { n: place.slot } }
            : is_setter && place !== undefined && fitted !== null && typeof fitted === 'object' && 'work_area' in fitted
                ? { work_area: { ...fitted.work_area, x_mm: fitted.work_area.x_mm + place.x_mm, y_mm: fitted.work_area.y_mm + place.y_mm } }
                : fitted;
        const ticket = ++operation;
        if (mount === null || await hands_off(machine, ticket)) return;
        // The player's spot goes with the move, so a running simulator creates the workpiece there.
        const placed = place !== undefined && (item.kind === 'stock' || item.kind === 'workholding') ? [nudge_command(item.item_id, { kind: 'by', x_mm: place.x_mm, y_mm: place.y_mm, deg: place.turn_deg })] : [];
        const accepted = await store.send([{ move_item: { item_id: item.item_id, to: { on_machine: { machine: machine_id, mount } } } }, ...placed]);
        if (accepted.is_ok && item.kind === 'stock' && machine.state.powered) report(ticket, await store.create_workpiece(machine, item));
        if (accepted.is_ok && mount === 'spool' && machine.state.powered) report(ticket, await store.load_spool(machine));
        const moved = store.workshop?.items[item.item_id];
        if (accepted.is_ok && moved !== undefined && (mount === 'tool_mount' || mount === 'spool' || is_setter || (typeof mount === 'object' && 'changer_slot' in mount))) {
            const note = await store.fit_to_definition(machine, moved);
            if (note !== null) report(ticket, note);
        }
        if (accepted.is_ok && mount === 'tool_mount' && machine.state.powered) report(ticket, await store.sync_spindle(machine));
    }
    async function take_off(item_id: string): Promise<void> {
        const item = store.workshop?.items[item_id];
        const machine = item !== undefined && typeof item.location !== 'string' && 'on_machine' in item.location ? store.workshop?.items[item.location.on_machine.machine] : undefined;
        if (machine !== undefined && await hands_off(machine)) return;
        const is_running_part = item !== undefined && machine !== undefined && item.kind === 'stock' && machine.state.powered;
        if (is_running_part && !await store.keep_part(machine, item)) return;
        if (!await release_tool(item_id)) return;
        const is_running_spool = machine !== undefined && machine.state.powered && item !== undefined && typeof item.location !== 'string'
            && 'on_machine' in item.location && item.location.on_machine.mount === 'spool';
        if (is_running_spool && !await store.keep_spool(machine)) return;
        const was = item !== undefined && typeof item.location !== 'string' && 'on_machine' in item.location ? item.location.on_machine.mount : null;
        const accepted = await store.send([{ take_off: { item_id } }]);
        if (accepted.is_ok && machine !== undefined && item !== undefined && was !== null) await store.fit_to_definition(machine, item, was);
        if (accepted.is_ok && is_running_part) await store.remove_workpiece(machine, item);
    }
    /** Empties a running machine's spindle before its tool item leaves; false when the spindle refuses, so the tool stays. */
    async function release_tool(item_id: string): Promise<boolean> {
        const location = store.workshop?.items[item_id]?.location;
        if (location === undefined || typeof location === 'string' || !('on_machine' in location) || location.on_machine.mount !== 'tool_mount') return true;
        const machine = store.workshop?.items[location.on_machine.machine];
        if (machine === undefined || !machine.state.powered) return true;
        if (await hands_off(machine)) return false;
        const note = await store.sync_spindle(machine, item_id);
        if (note !== null) work_note.value = note;
        return note !== null;
    }
    async function save_drawing(machine: Item): Promise<void> {
        const note = await store.save_drawing(machine);
        if (note !== null) work_note.value = note;
    }
    async function remove_print(machine: Item): Promise<void> {
        const note = await store.remove_print(machine);
        if (note !== null) work_note.value = note;
    }
    async function adjust_stock(item_id: string, step: PlacementStep, ticket = ++operation): Promise<void> {
        const accepted = await store.send([nudge_command(item_id, step)]);
        const stock = store.workshop?.items[item_id];
        report(ticket, accepted.is_ok && stock !== undefined ? placement_sentence(stock) : null);
    }
    /** Slides and turns a thing already on a bed to where the player put it down. */
    async function move_on_bed(item_id: string, place: Place): Promise<void> {
        const item = store.workshop?.items[item_id];
        const machine = item !== undefined && typeof item.location !== 'string' && 'on_machine' in item.location ? store.workshop?.items[item.location.on_machine.machine] : undefined;
        const ticket = ++operation;
        if (item === undefined || machine === undefined || await hands_off(machine, ticket)) return;
        const step = step_to(item.state.table_placement, place.x_mm, place.y_mm, place.turn_deg);
        if (step !== null) await adjust_stock(item_id, step, ticket);
    }
    return { work_note, height_reading, check_height, measure, read_temperature, save_shape, fits_machine, host_choices, work_contents, put_on_machine, take_off, release_tool, save_drawing, remove_print, adjust_stock, move_on_bed };
}
