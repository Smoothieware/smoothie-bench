// Ours
import type { Item, MachineMount } from '@shared-types/generated';
import { download_drawing, lay_out_drawing } from './drawing_png';
import { height_sentence, tops_under } from './height_check';
import { session_of_machine, type MachineAccess } from './machine_contents';
import { pocket_note, tooling_change } from './machine_tooling';
import { workpiece_id_of } from './machine_work';

/** g/cm³ of the filaments the shop sells, as in the material table. */
const FILAMENT_DENSITY: Readonly<Record<string, number>> = { pla: 1.24, petg: 1.27, abs: 1.04 };

/** What calipers read across a box of material: its overall size, not the size of a pocket or a groove. */
/** Cell level of a saved shape: at the finest level a small block is hundreds of megabytes. */
const SHAPE_LEVEL = 2;

export function caliper_sentence(min_mm: readonly number[], max_mm: readonly number[]): string {
    const size = max_mm.map((value, axis) => (value - (min_mm[axis] ?? 0)).toFixed(2));
    return `Calipers, overall: ${size.join(' x ')} mm.`;
}

/** What an IR thermometer reads on a printer: the simulator's hot end and bed temperatures. */
export function thermometer_sentence(extruders: readonly { hotend_c: number | null; bed_c: number | null }[]): string {
    const show = (value: number | null): string => value === null ? 'no reading' : `${value.toFixed(1)} °C`;
    const first = extruders[0];
    return first === undefined ? 'IR thermometer: nothing hot to point at.' : `IR thermometer: hot end ${show(first.hotend_c)}, bed ${show(first.bed_c)}.`;
}

/** Reading from and adjusting a machine: drawings, tool height, positions, and parts that change its definition. */
export function use_machine_instruments({ services, items, catalogue, problem }: MachineAccess) {
    const session_of = (machine: Item): Promise<string | null> => session_of_machine(services, machine);

    /** A fitted hot-end nozzle or filament spool changes the printer: its diameter or material goes into the machine definition. */
    async function fit_to_definition(machine: Item, part: Item, taken_from?: MachineMount): Promise<string | null> {
        const entry = catalogue.value.find(candidate => candidate.id === part.catalogue_id);
        const machine_id = typeof machine.kind !== 'string' && 'machine' in machine.kind ? machine.kind.machine.machine_id : null;
        if (entry === undefined || machine_id === null) return null;
        const diameter = entry.subcategory === 'hot_end' && entry.tags.includes('nozzle') ? Number(/(\d+(?:\.\d+)?) mm/.exec(entry.name)?.[1]) : Number.NaN;
        const material = entry.compat.find(tag => tag.startsWith('material:'))?.slice('material:'.length);
        const density = material !== undefined && entry.compat.some(tag => tag.startsWith('spool:')) ? FILAMENT_DENSITY[material] : undefined;
        const mount = taken_from ?? (typeof part.location !== 'string' && 'on_machine' in part.location ? part.location.on_machine.mount : null);
        const pocket = mount !== null && typeof mount === 'object' && 'changer_slot' in mount ? mount.changer_slot.n : null;
        const is_tooling = entry.tags.includes('tool_setter') || pocket !== null;
        if (!Number.isFinite(diameter) && density === undefined && !is_tooling) return null;
        const stored = await services.definitions.get(machine_id);
        if (!stored.is_ok) { problem.value = stored.error; return null; }
        const { definition, revision } = stored.value;
        if (pocket !== null) return pocket_note({ definition, entry, number: pocket });
        if (is_tooling) {
            const host = catalogue.value.find(candidate => candidate.id === machine.catalogue_id);
            const changed = mount === null || host === undefined ? null : tooling_change(definition, entry, mount, host.size_mm, taken_from === undefined);
            if (changed === null) return null;
            const saved = await services.definitions.save({ definition, revision });
            if (!saved.is_ok) { problem.value = saved.error; return null; }
            return machine.state.powered ? `${changed} The running machine takes it at its next power-on.` : changed;
        }
        const extruder = definition.peripherals.find(peripheral => peripheral.type === 'extruder');
        if (extruder === undefined) return null;
        let changed: string;
        if (density !== undefined && material !== undefined) {
            if (extruder.spool.material === material) return null;
            changed = `The machine definition now prints ${material.toUpperCase()} instead of ${extruder.spool.material.toUpperCase()}.`;
            extruder.spool.material = material;
            extruder.spool.density_g_cm3 = density;
        } else {
            if (extruder.nozzle_diameter_mm === diameter) return null;
            changed = `Nozzle changed from ${extruder.nozzle_diameter_mm} mm to ${diameter} mm in the machine definition; set the same in your slicer.`;
            extruder.nozzle_diameter_mm = diameter;
        }
        const saved = await services.definitions.save({ definition, revision });
        if (!saved.is_ok) { problem.value = saved.error; return null; }
        // A running simulator only takes a new definition while it waits for its board, so a powered printer keeps the old one.
        return machine.state.powered ? `${changed} The running printer takes it at its next power-on.` : changed;
    }

    /** Saves what the pen has drawn on the sheet of a running plotter as a PNG; returns a one-line outcome. */
    async function save_drawing(machine: Item): Promise<string | null> {
        const sheet = items.value.find(item => item.kind === 'stock' && typeof item.location !== 'string' && 'on_machine' in item.location && item.location.on_machine.machine === machine.item_id);
        if (sheet === undefined) return 'Put a sheet on the plotter first.';
        const size = sheet.size_mm ?? catalogue.value.find(entry => entry.id === sheet.catalogue_id)?.size_mm;
        const session_id = await session_of(machine);
        if (session_id === null || size === undefined) return null;
        const drawn = await services.workpieces.plotter_strokes(session_id, workpiece_id_of(sheet.item_id));
        if (!drawn.is_ok) { problem.value = drawn.error; return null; }
        if (drawn.value.strokes.length === 0) return 'Nothing is drawn on the sheet yet.';
        const is_saved = await download_drawing(`${sheet.name.replace(/[^A-Za-z0-9]+/g, '_')}.png`, lay_out_drawing([size[0], size[1]], drawn.value.strokes));
        return is_saved ? `Drawing saved: ${drawn.value.strokes.length} pen strokes.` : 'This browser could not make the picture.';
    }

    /** Downloads what is left of each workpiece on a running machine as an STL mesh. */
    async function save_shape(machine: Item): Promise<string | null> {
        const session_id = await session_of(machine);
        if (session_id === null) return null;
        const pieces = await services.workpieces.list(session_id);
        if (!pieces.is_ok) { problem.value = pieces.error; return null; }
        if (pieces.value.items.length === 0) return 'There is no workpiece on this machine yet.';
        for (const piece of pieces.value.items) {
            const link = document.createElement('a');
            link.href = services.workpieces.export_url(session_id, piece.id, 'stl', SHAPE_LEVEL);
            link.download = `${piece.id}.stl`;
            link.click();
        }
        return 'Shape saved as an STL file in your downloads. It is coarser than the simulation (4 times the cell size); the Simulation page exports finer detail.';
    }

    /** The first three axis positions (mm) of a session, or null. */
    async function read_position(session_id: string): Promise<[number, number, number] | null> {
        const answer = await services.api.get_state(session_id);
        const axes = answer.is_ok ? answer.value.machine?.axes ?? [] : [];
        return axes.length >= 3 ? [axes[0]?.position ?? 0, axes[1]?.position ?? 0, axes[2]?.position ?? 0] : null;
    }

    /** Whether a running machine's spindle is turning, which is when hands stay out. */
    async function spindle_turning(machine: Item): Promise<boolean> {
        const session_id = machine.state.powered ? await session_of(machine) : null;
        if (session_id === null) return false;
        let answer = await services.api.get_state(session_id);
        // A busy simulator answers 503 for a moment; only a state that stays unreadable counts as turning.
        for (let attempt = 0; attempt < 6 && !answer.is_ok; attempt += 1) {
            await new Promise(resolve => setTimeout(resolve, 500));
            answer = await services.api.get_state(session_id);
        }
        if (!answer.is_ok) return true;
        return (answer.value.machine?.peripherals ?? []).some(part => part.kind === 'spindle' && part.is_on && part.value > 0);
    }

    /** The zeroing aid: where the tool tip of a running machine is relative to its stock or bed; null when it is off. */
    async function check_height(machine: Item): Promise<string | null> {
        const session_id = await session_of(machine);
        const machine_id = typeof machine.kind !== 'string' && 'machine' in machine.kind ? machine.kind.machine.machine_id : null;
        if (session_id === null || machine_id === null) return null;
        const [state, pieces, definition] = await Promise.all([
            services.api.get_state(session_id), services.workpieces.list(session_id), services.api.get_machine(machine_id),
        ]);
        if (!state.is_ok) { problem.value = state.error; return null; }
        const tip = state.value.machine?.tool.tip_part_mm;
        if (tip === undefined) return null;
        const [tip_x, tip_y, tip_z] = tip;
        const tops = tops_under(pieces.is_ok ? pieces.value.items : [], tip_x, tip_y);
        const laser = definition.is_ok ? definition.value.peripherals.find(peripheral => peripheral.type === 'laser') : undefined;
        const focus_mm = laser !== undefined && 'focus_distance_mm' in laser ? laser.focus_distance_mm ?? null : null;
        return height_sentence({ tip_z, stock_top: tops.length > 0 ? Math.max(...tops) : null, focus_mm });
    }

    async function read_temperature(machine: Item): Promise<string | null> {
        const session_id = await session_of(machine);
        if (session_id === null) return null;
        const state = await services.api.get_state(session_id);
        if (!state.is_ok) { problem.value = state.error; return null; }
        return thermometer_sentence(state.value.extruders ?? []);
    }

    /** Calipers on the stock of a running machine: the overall box of the material left, from the simulator. */
    async function measure_stock(machine: Item): Promise<string | null> {
        const session_id = await session_of(machine);
        if (session_id === null) return null;
        const pieces = await services.workpieces.list(session_id);
        if (!pieces.is_ok) { problem.value = pieces.error; return null; }
        const sizes: string[] = [];
        for (const piece of pieces.value.items) {
            const bounds = await services.workpieces.material_bounds(session_id, piece.id);
            if (!bounds.is_ok) { problem.value = bounds.error; return null; }
            if (bounds.value !== undefined) sizes.push(caliper_sentence(bounds.value.min_mm, bounds.value.max_mm));
        }
        return sizes.length === 0 ? 'Calipers: nothing on the table to measure.' : sizes.join(' ');
    }

    return { spindle_turning, fit_to_definition, save_drawing, read_position, check_height, measure_stock, read_temperature, save_shape };
}
