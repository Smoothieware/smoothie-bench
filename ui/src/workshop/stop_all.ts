// Ours
import type { BoardView, Item } from '@shared-types/generated';
import type { BoardControlService } from '../services/BoardControlService';
import { ABORT, HOLD, RESUME } from './control_commands';

/** How long a board gets to accept the connection. */
const TIMEOUT_MS = 15_000;
const ATTEMPTS = 5;
const RETRY_MS = 1_000;

/** The boards of the machines that are switched on. */
export function powered_boards(items: readonly Item[], boards: readonly BoardView[]): BoardView[] {
    const wanted = new Set(items.flatMap(item => item.state.powered && typeof item.kind !== 'string' && 'machine' in item.kind ? item.kind.machine.board_ids : []));
    return boards.filter(board => wanted.has(board.definition.board_id));
}

/** Tries once; false when the board did not take the connection. */
function try_send(control: BoardControlService, url: string, character: string): Promise<boolean> {
    return new Promise(resolve => {
        let is_sent = false;
        const timer = setTimeout(() => finish(false), TIMEOUT_MS);
        const connection = control.connect(url, {
            on_open: () => { connection.send(character); is_sent = true; setTimeout(() => finish(true), 500); },
            on_text: () => undefined,
            on_close: () => finish(is_sent),
        });
        function finish(result: boolean): void { clearTimeout(timer); connection.close(); resolve(result); }
    });
}

/** Sends one realtime character to one board, retrying a board that refuses (it may be starting or busy). */
async function send_realtime(control: BoardControlService, board: BoardView, character: string): Promise<boolean> {
    const url = (board.urls.find(entry => /ws|websocket/i.test(entry.name)) ?? board.urls[1])?.url;
    if (url === undefined) return false;
    for (let attempt = 1; attempt <= ATTEMPTS; attempt += 1) {
        if (await try_send(control, url, character)) return true;
        if (attempt < ATTEMPTS) await new Promise(resolve => setTimeout(resolve, RETRY_MS));
    }
    return false;
}

/** Halts every given board at once; returns a sentence saying what happened. */
export async function stop_all(control: BoardControlService, boards: readonly BoardView[]): Promise<string> {
    const results = await Promise.all(boards.map(board => send_realtime(control, board, ABORT)));
    const missed = boards.filter((_, index) => results[index] !== true).map(board => board.definition.board_id);
    if (missed.length > 0) return `Could not reach ${missed.join(', ')}. Switch the machine off to stop it.`;
    return `Halted ${boards.length} machine${boards.length === 1 ? '' : 's'}. Unlock each one in Machine control before moving again.`;
}

/** The pedal: pauses (or resumes) the given boards; returns a sentence saying what happened. */
export async function pause_all(control: BoardControlService, boards: readonly BoardView[], is_pause: boolean): Promise<string> {
    const results = await Promise.all(boards.map(board => send_realtime(control, board, is_pause ? HOLD : RESUME)));
    const missed = boards.filter((_, index) => results[index] !== true).map(board => board.definition.board_id);
    if (missed.length > 0) return `Could not reach ${missed.join(', ')}.`;
    return `${is_pause ? 'Paused' : 'Resumed'} ${boards.length} machine${boards.length === 1 ? '' : 's'}.`;
}

/** The slot an item stands in or hangs on, or null (drawer, floor, trash). */
function slot_of(item: Item): string | null {
    if (typeof item.location === 'string') return null;
    if ('surface' in item.location) return item.location.surface.slot;
    return 'wall' in item.location ? item.location.wall.slot : null;
}

/**
 * The switched-on machines a stop box or pedal reaches: those of the nearest slot of the row that has one
 * (its own bench first, so a machine on its own table next door is reached too).
 */
export function reached_by(items: readonly Item[], slot_ids: readonly string[], device: Item): Item[] {
    const from = slot_ids.indexOf(slot_of(device) ?? '');
    if (from < 0) return [];
    const machines = items.filter(item => item.state.powered && typeof item.kind !== 'string' && 'machine' in item.kind);
    const distance = (item: Item): number => {
        const at = slot_ids.indexOf(slot_of(item) ?? '');
        return at < 0 ? Number.POSITIVE_INFINITY : Math.abs(at - from);
    };
    const nearest = Math.min(...machines.map(distance));
    return machines.filter(item => distance(item) === nearest && nearest !== Number.POSITIVE_INFINITY);
}

/** A strip or main switch: the catalogue says switching it off cuts the power of the machines on it. */
export function is_power_strip(item: Item): boolean {
    return /power_strip|main_power_switch/.test(item.catalogue_id);
}
