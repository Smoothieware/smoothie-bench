// Ours
import type { Item, MachineMount } from '@shared-types/generated';

/** One line of the setup list. */
export interface CheckLine {
    /** Short key for tests. */
    key: 'stock' | 'tool' | 'zero';
    /** True when this is in order. */
    is_ok: boolean;
    /** What the player reads. */
    text: string;
}

/** Items fitted to a machine at a kind of mount. */
function fitted(items: readonly Item[], machine_id: string, wants: (mount: MachineMount) => boolean): Item[] {
    return items.filter(item => typeof item.location !== 'string' && 'on_machine' in item.location && item.location.on_machine.machine === machine_id && wants(item.location.on_machine.mount));
}

/**
 * The advisory list before a job (plan 21, 9: stock held, tool loaded, zero set). It never blocks anything. A 3D printer
 * needs no tool and a plotter's pen is its tool; the game models no door, so there is no door line.
 */
export function job_checklist(items: readonly Item[], machine_id: string, is_zero_set: boolean, is_printer: boolean): CheckLine[] {
    const stock = fitted(items, machine_id, mount => typeof mount !== 'string' && 'work_area' in mount).filter(item => item.kind === 'stock');
    const tools = fitted(items, machine_id, mount => mount === 'tool_mount');
    const lines: CheckLine[] = [];
    if (!is_printer) {
        const loose = stock.filter(item => item.state.hold === 'resting');
        lines.push({
            key: 'stock', is_ok: stock.length > 0 && loose.length === 0,
            text: stock.length === 0 ? 'No stock on the machine.' : loose.length > 0 ? `${loose[0]?.name ?? 'The stock'} only rests on the table: clamp, glue or tape it, or the cutter can push it away.` : 'Stock is held down.',
        });
        lines.push({ key: 'tool', is_ok: tools.length > 0, text: tools.length > 0 ? `Tool loaded: ${tools[0]?.name ?? ''}.` : 'No tool in the machine.' });
    }
    lines.push({ key: 'zero', is_ok: is_zero_set, text: is_zero_set ? 'Work zero set in this session.' : 'Work zero not set in this session: set it, or be sure the program does not need it.' });
    return lines;
}
