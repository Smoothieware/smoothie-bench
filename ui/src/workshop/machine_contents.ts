// External
import type { Ref, ShallowRef, ComputedRef } from 'vue';

// Ours
import { spindle_item } from './spindle_contents';
import type { BoardView, Item, ShopEntry, WorkshopCommand } from '@shared-types/generated';
import type { Services } from '../services';
import type { ServiceError } from '../services/result';
import { WKS_RESTORE_FAILED, restore_failure } from './warning_codes';
import { plate_id_of, printed_shape, pen_load, spindle_load, workpiece_id_of, workpiece_request } from './machine_work';
import { DEFAULT_WORKSHOP_ID } from './workshop_id';

/** The workshop opened by the app (plan 20 section 20.3: one by default); defined in `workshop_id`. */
export { DEFAULT_WORKSHOP_ID };

/** Seconds to wait for a starting machine to report its axes. */
const AXES_ATTEMPTS = 600;

/** What the machine workflows need from the workshop store. */
export type MachineAccess = {
    services: Services;
    items: ComputedRef<Item[]>;
    catalogue: ShallowRef<ShopEntry[]>;
    problem: Ref<ServiceError | null>;
    send: (commands: WorkshopCommand[]) => Promise<{ is_ok: boolean; changed: string[] }>;
};

/** The board with this id, or null. */
export async function board_of(services: Pick<Services, 'boards'>, board_id: string): Promise<BoardView | null> {
    const boards = await services.boards.list();
    return boards.is_ok ? boards.value.items.find(board => board.definition.board_id === board_id) ?? null : null;
}

/** The simulator session of a powered machine, or null. */
export async function session_of_machine(services: Pick<Services, 'boards'>, machine: Item): Promise<string | null> {
    const board_id = typeof machine.kind !== 'string' && 'machine' in machine.kind ? machine.kind.machine.board_ids[0] : undefined;
    const board = board_id === undefined ? null : await board_of(services, board_id);
    return board?.session_id ?? null;
}

/** Keeps what a running simulator holds (parts, plate, spool, tool) the same as what the workshop shows on the machine. */
export function use_machine_contents({ services, items, catalogue, problem, send }: MachineAccess) {
    const session_of = (machine: Item): Promise<string | null> => session_of_machine(services, machine);
    const find_board = (board_id: string): Promise<BoardView | null> => board_of(services, board_id);

    /** Creates the simulator workpiece for stock fitted to a powered machine; returns a note when the material was substituted. */
    async function create_workpiece(machine: Item, stock: Item, is_recovered = false): Promise<string | null> {
        const board_id = typeof machine.kind !== 'string' && 'machine' in machine.kind ? machine.kind.machine.board_ids[0] : undefined;
        const board = board_id === undefined ? null : await find_board(board_id);
        const entry = catalogue.value.find(candidate => candidate.id === stock.catalogue_id);
        if (board?.session_id === undefined || board.session_id === null || entry === undefined) return null;
        const materials = await services.workpieces.materials();
        // The rotating mount defines part zero. A parked spindle can be outside the platter.
        const definition = await services.api.get_machine(board.definition.machine_id);
        if (!definition.is_ok) { problem.value = definition.error; return null; }
        const centre_on_mount = definition.value.workholding.some(holder => holder.kind === 'tilt_table' || holder.kind === 'chuck');
        const state = await services.api.get_state(board.session_id);
        const reach = state.is_ok ? state.value.machine?.tool.rest_tip_part_mm ?? null : null;
        const print = printed_shape(stock);
        const sized = print === null ? entry : { ...entry, size_mm: print.size_mm, material: print.material };
        const request = workpiece_request(stock.item_id, stock.name, sized, materials.is_ok ? materials.value.items : [], reach, centre_on_mount);
        const corner = request.body.origin_in_machine_mm ?? [0, 0, 0];
        // A print was saved with its whole build plate, so the plate goes where it puts the part on this spot.
        const origin = print === null ? corner : corner.map((value, axis) => value - (print.corner_mm[axis] ?? 0));
        const restored = await services.workpieces.restore_part(DEFAULT_WORKSHOP_ID, stock.item_id, board.session_id, origin, print === null ? null : request.body.material, is_recovered);
        if (!restored.is_ok) { problem.value = restore_failure(restored.error, stock.name); return null; }
        if (restored.value !== undefined) return `${stock.name} is back with the shape it had.`;
        if (is_recovered) return null;
        if (print !== null) { problem.value = { code: 'not_found', message: `${WKS_RESTORE_FAILED}: the saved shape of ${stock.name} is gone, so it cannot be machined.`, is_retryable: false }; return null; }
        const made = await services.workpieces.create(board.session_id, request.body);
        if (!made.is_ok) { problem.value = made.error; return null; }
        const notes = [request.material_note, request.placement_note].filter(note => note !== null);
        return notes.length === 0 ? null : notes.join(' ');
    }


    function is_printer(machine: Item): boolean {
        return catalogue.value.find(entry => entry.id === machine.catalogue_id)?.machine?.has_extruder === true;
    }


    /** Gives a running printer something to print onto: the plate as it was left, else an empty one the size of its travel. */
    async function create_build_plate(machine: Item): Promise<string | null> {
        const session_id = await session_of(machine);
        if (session_id === null) return null;
        const plate = plate_id_of(machine.item_id);
        const existing = await services.workpieces.list(session_id);
        // A machine that prints and cuts prints onto the stock already on its table.
        if (existing.is_ok && existing.value.items.length > 0) return null;
        const box = await plate_box(session_id);
        if (box === null) return 'The printer reports no travel, so there is no build plate.';
        const restored = await services.workpieces.restore_part(DEFAULT_WORKSHOP_ID, plate, session_id, box.origin, 'pla');
        if (!restored.is_ok) { problem.value = restore_failure(restored.error, 'The build plate'); return null; }
        if (restored.value !== undefined) return 'The build plate is as you left it.';
        return await new_build_plate(session_id, plate);
    }

    /** The machine's axes; a board that has just started takes a moment to declare itself, so this waits for them. */
    async function axes_of(session_id: string): Promise<readonly { axis_id: string; min: number; max: number }[]> {
        for (let attempt = 0; attempt < AXES_ATTEMPTS; attempt += 1) {
            // A simulator that is still replaying its journal has no state yet; the session says so without an error.
            const session = await services.api.get_session(session_id);
            const state = session.is_ok && session.value.state === 'starting' ? { is_ok: false as const } : await services.api.get_state(session_id);
            const axes = state.is_ok ? state.value.machine?.axes ?? [] : [];
            if (axes.length > 0) return axes;
            await new Promise(resolve => setTimeout(resolve, 1000));
        }
        return [];
    }

    /** The build plate covers the machine's whole travel; a delta's is centred on zero, so it starts at the axis minimums. */
    async function plate_box(session_id: string): Promise<{ size: [number, number, number]; origin: [number, number, number] } | null> {
        const axes = await axes_of(session_id);
        const [x, y, z] = ['x', 'y', 'z'].map(id => axes.find(candidate => candidate.axis_id.toLowerCase() === id));
        if (x === undefined || y === undefined || z === undefined) return null;
        return { size: [x.max - x.min, y.max - y.min, z.max - z.min], origin: [x.min, y.min, z.min] };
    }

    async function new_build_plate(session_id: string, plate: string): Promise<string | null> {
        const box = await plate_box(session_id);
        if (box === null) return 'The printer reports no travel, so there is no build plate.';
        const made = await services.workpieces.create(session_id, {
            id: workpiece_id_of(plate), name: 'Build plate', shape: { kind: 'empty', size_mm: box.size },
            origin_in_machine_mm: box.origin, material: 'pla', resolution_mode: 'inherit', rotation_deg: [0, 0, 0],
        });
        if (!made.is_ok) { problem.value = made.error; return null; }
        return 'The build plate is ready.';
    }

    /** Takes the print off a running printer: it becomes a part item on the bench and the plate is empty again. */
    async function remove_print(machine: Item): Promise<string | null> {
        const session_id = await session_of(machine);
        if (session_id === null) return null;
        const plate = plate_id_of(machine.item_id);
        const bounds = await services.workpieces.material_bounds(session_id, workpiece_id_of(plate));
        if (!bounds.is_ok) { problem.value = bounds.error; return null; }
        if (bounds.value === undefined) return 'The build plate is empty.';
        const { min_mm, max_mm } = bounds.value;
        const state = await services.api.get_state(session_id);
        const material = state.is_ok ? state.value.extruders[0]?.material ?? 'pla' : 'pla';
        const size_mm: [number, number, number] = [max_mm[0] - min_mm[0], max_mm[1] - min_mm[1], max_mm[2] - min_mm[2]];
        const added = await send([{ add_print: { machine: machine.item_id, size_mm, corner_mm: min_mm, material } }]);
        const part = added.changed[0];
        if (!added.is_ok || part === undefined) return null;
        const kept = await services.workpieces.keep_part(DEFAULT_WORKSHOP_ID, part, session_id, workpiece_id_of(plate));
        if (!kept.is_ok) {
            // Without its shape the item would be a fake, so it goes and the print stays on the plate.
            await send([{ delete_item: { item_id: part } }]);
            problem.value = { ...kept.error, message: `The print stays on the plate, its shape could not be saved: ${kept.error.message}` };
            return null;
        }
        const removed = await services.workpieces.remove(session_id, workpiece_id_of(plate));
        if (!removed.is_ok) { problem.value = removed.error; return null; }
        const fresh = await new_build_plate(session_id, plate);
        // Overwrites a plate saved at an earlier power off, which still held this print.
        await services.workpieces.keep_part(DEFAULT_WORKSHOP_ID, plate, session_id);
        return fresh === null ? null : `The print is on the bench: ${size_mm.map(value => value.toFixed(1)).join(' x ')} mm.`;
    }

    /** Makes the running simulator's spindle hold what the workshop shows; machines without a milling spindle are left alone. */
    async function sync_spindle(machine: Item, removed_item_id: string | null = null): Promise<string | null> {
        const session_id = await session_of(machine);
        const machine_id = typeof machine.kind !== 'string' && 'machine' in machine.kind ? machine.kind.machine.machine_id : null;
        if (session_id === null || machine_id === null) return null;
        const definition = await services.api.get_machine(machine_id);
        const accepts = definition.is_ok ? definition.value.tools[0]?.accepts ?? [] : [];
        const turning = accepts.includes('turning');
        const load = accepts.includes('endmill') || turning ? spindle_load : accepts.includes('pen') ? pen_load : null;
        if (load === null) return null;
        // A tool the changer took from its rack counts: syncing must not empty the spindle again.
        const cutter = spindle_item(items.value.filter(item => item.item_id !== removed_item_id),
            entry_id => catalogue.value.find(entry => entry.id === entry_id), machine.item_id) ?? undefined;
        const wanted = load(cutter === undefined ? null : { name: cutter.name, entry: catalogue.value.find(entry => entry.id === cutter.catalogue_id) }, turning);
        // A recovered run still holds its tool; loading the same one again is refused.
        const current = await services.api.get_state(session_id);
        if (current.is_ok && current.value.machine?.tool.active_tool === wanted.tool_id) return wanted.note;
        const done = await services.api.load_tool(session_id, wanted.tool_id);
        // A timeout does not cancel the original load. Check the spindle before reporting failure, without replaying it.
        if (!done.is_ok && done.error.code === 'simulator_stalled') {
            const after = await services.api.get_state(session_id);
            if (after.is_ok && after.value.machine?.tool.active_tool === wanted.tool_id) return wanted.note;
        }
        if (!done.is_ok) { problem.value = done.error; return null; }
        return wanted.note;
    }

    /** After a machine powers on: creates the workpiece for stock already on it and loads a spool already on it. */
    async function sync_machine_contents(machine: Item): Promise<string[]> {
        const notes: string[] = [];
        const here = items.value.filter(item => typeof item.location !== 'string' && 'on_machine' in item.location && item.location.on_machine.machine === machine.item_id);
        await drop_strays(machine, here);
        for (const item of here) {
            if (item.kind === 'stock') {
                const session_id = await session_of(machine);
                const existing = session_id === null ? null : await services.workpieces.list(session_id);
                // A part already there comes from a recovered run; only a shape saved since (on another machine) replaces it.
                const is_recovered = existing?.is_ok === true && existing.value.items.some(piece => piece.id === workpiece_id_of(item.item_id));
                const note = await create_workpiece(machine, item, is_recovered);
                if (note !== null) notes.push(note);
            } else if (typeof item.location !== 'string' && 'on_machine' in item.location && item.location.on_machine.mount === 'spool') {
                const note = await load_spool(machine);
                if (note !== null) notes.push(note);
            }
        }
        if (is_printer(machine)) {
            const plate = await create_build_plate(machine);
            if (plate !== null) notes.push(plate);
        }
        const spindle = await sync_spindle(machine);
        // The power-on note can outlive a tool exchange made by another workshop client.
        const turning_tool = here.some(item => item.kind === 'tool' && item.catalogue_id.startsWith('lathe_tooling_'));
        if (spindle !== null && !turning_tool) notes.push(spindle);
        return notes;
    }

    /** Removes the simulator workpiece of stock taken off a powered machine. */
    async function remove_workpiece(machine: Item, stock: Item): Promise<void> {
        const session_id = await session_of(machine);
        if (session_id !== null) await services.workpieces.remove(session_id, workpiece_id_of(stock.item_id));
    }

    /** Saves the shape of stock on a running machine; false (with the reason on screen) when it could not be saved. */
    async function keep_part(machine: Item, stock: Item): Promise<boolean> {
        const session_id = await session_of(machine);
        if (session_id === null) return true;
        const existing = await services.workpieces.list(session_id);
        if (!existing.is_ok) { problem.value = existing.error; return false; }
        if (!existing.value.items.some(piece => piece.id === workpiece_id_of(stock.item_id))) return true;
        const kept = await services.workpieces.keep_part(DEFAULT_WORKSHOP_ID, stock.item_id, session_id);
        if (!kept.is_ok) problem.value = { ...kept.error, message: `${stock.name} was left as it is, its shape could not be saved: ${kept.error.message}` };
        return kept.is_ok;
    }

    async function keep_plate(machine: Item): Promise<boolean> {
        const session_id = await session_of(machine);
        if (session_id === null) return true;
        const plate = plate_id_of(machine.item_id);
        const existing = await services.workpieces.list(session_id);
        if (!existing.is_ok) { problem.value = existing.error; return false; }
        if (!existing.value.items.some(piece => piece.id === workpiece_id_of(plate))) return true;
        const kept = await services.workpieces.keep_part(DEFAULT_WORKSHOP_ID, plate, session_id);
        if (!kept.is_ok) problem.value = { ...kept.error, message: `The printer stays on, its build plate could not be saved: ${kept.error.message}` };
        return kept.is_ok;
    }

    /** Saves every part on a running machine before it is switched off. */
    /**
     * Saves every shape on a machine that is about to switch off, then takes it out of the simulator. The next power-on
     * then loads the saved shape; a workpiece the simulator still has at power-on comes from a run that never ended
     * (a crash or a server restart) and is newer than anything saved.
     */
    async function keep_parts_on(machine: Item): Promise<boolean> {
        if (!await keep_spool(machine)) return false;
        const shapes: string[] = [];
        if (is_printer(machine)) {
            if (!await keep_plate(machine)) return false;
            shapes.push(plate_id_of(machine.item_id));
        }
        for (const item of items.value) {
            const on_it = typeof item.location !== 'string' && 'on_machine' in item.location && item.location.on_machine.machine === machine.item_id;
            if (!on_it || item.kind !== 'stock') continue;
            if (!await keep_part(machine, item)) return false;
            shapes.push(item.item_id);
        }
        const session_id = shapes.length === 0 ? null : await session_of(machine);
        if (session_id !== null) for (const id of shapes) await services.workpieces.remove(session_id, workpiece_id_of(id));
        return true;
    }

    /** Takes out workpieces a recovered run left behind for things that are no longer on the machine. */
    async function drop_strays(machine: Item, on_machine: readonly Item[]): Promise<void> {
        const session_id = await session_of(machine);
        if (session_id === null) return;
        // The machine's axes appear once the simulator has finished any recovery, so the list is complete after them.
        await axes_of(session_id);
        const wanted = new Set([...on_machine.filter(item => item.kind === 'stock').map(item => workpiece_id_of(item.item_id)), workpiece_id_of(plate_id_of(machine.item_id))]);
        const existing = await services.workpieces.list(session_id);
        if (!existing.is_ok) return;
        for (const piece of existing.value.items) {
            const is_ours = piece.id.startsWith(workpiece_id_of('item_')) || piece.id.startsWith(workpiece_id_of('build_'));
            if (is_ours && !wanted.has(piece.id)) await services.workpieces.remove(session_id, piece.id);
        }
    }

    /** Loads a fresh spool into the printer's first extruder; returns a one-line outcome, or null when there is no session. */
    async function load_spool(machine: Item): Promise<string | null> {
        const board_id = typeof machine.kind !== 'string' && 'machine' in machine.kind ? machine.kind.machine.board_ids[0] : undefined;
        const board = board_id === undefined ? null : await find_board(board_id);
        if (board?.session_id === undefined || board.session_id === null) return null;
        const state = await services.api.get_state(board.session_id);
        const extruder = state.is_ok ? state.value.extruders[0] : undefined;
        if (extruder === undefined) return 'This machine has no extruder to load.';
        const spool = spool_on(machine);
        const left = spool?.state.remaining ?? null;
        // The simulator takes no empty spool; a hair of filament runs out on the first move instead.
        const done = await services.api.replace_spool(board.session_id, extruder.id, left === null ? undefined : Math.max(left, 0.001));
        if (!done.is_ok) { problem.value = done.error; return null; }
        return left === null ? `Spool loaded into ${extruder.id}.` : `Spool loaded into ${extruder.id}, ${metres(left)} left.`;
    }

    function spool_on(machine: Item): Item | undefined {
        return items.value.find(item => typeof item.location !== 'string' && 'on_machine' in item.location
            && item.location.on_machine.machine === machine.item_id && item.location.on_machine.mount === 'spool');
    }

    function metres(length_mm: number): string { return `${(length_mm / 1000).toFixed(2)} m`; }

    /** Writes what the simulator reports left on a running printer's spool back onto the spool item. */
    async function keep_spool(machine: Item): Promise<boolean> {
        const spool = spool_on(machine);
        if (spool === undefined) return true;
        const session_id = await session_of(machine);
        if (session_id === null) return true;
        const state = await services.api.get_state(session_id);
        if (!state.is_ok) { problem.value = state.error; return false; }
        const extruder = state.value.extruders[0];
        if (extruder === undefined) return true;
        const kept = await send([{ set_item_state: { item_id: spool.item_id, state: { ...spool.state, remaining: extruder.filament_remaining_mm } } }]);
        return kept.is_ok;
    }

    return { is_printer, create_workpiece, remove_print, sync_spindle, sync_machine_contents, remove_workpiece, keep_part, keep_parts_on, load_spool, keep_spool };
}
