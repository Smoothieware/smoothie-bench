// External
import type { BoardState, BoardView } from '@shared-types/generated';

// Ours
import type { ServiceError } from '../services/result';

/** How a board state is shown: words and a PrimeVue severity (the words always carry the meaning). */
export const STATE_TAGS: Record<BoardState, { label: string; severity: 'secondary' | 'info' | 'success' | 'warn' | 'danger' }> = {
    stopped: { label: 'Stopped', severity: 'secondary' },
    starting: { label: 'Starting', severity: 'info' },
    running: { label: 'Running', severity: 'success' },
    restarting: { label: 'Restarting', severity: 'info' },
    crashed: { label: 'Crashed', severity: 'warn' },
    failed: { label: 'Failed', severity: 'danger' },
};

/** Which lifecycle actions a board in this state takes. */
export function allowed_actions(state: BoardState): { start: boolean; stop: boolean; restart: boolean; remove: boolean } {
    const is_down = state === 'stopped' || state === 'failed';
    return { start: is_down, stop: !is_down, restart: state === 'running' || state === 'crashed', remove: is_down };
}

/** A refused start, stop or restart: what happened, what to do, and whether the config page helps. */
export interface BoardProblem {
    text: string;
    is_config: boolean;
    line: number | null;
}

/** The words for a refusal, by the server's error code. */
export function board_problem(error: ServiceError): BoardProblem {
    const details = (typeof error.details === 'object' && error.details !== null ? error.details : {}) as Record<string, unknown>;
    const plain = (text: string): BoardProblem => ({ text, is_config: false, line: null });
    switch (error.code) {
        case 'multi_board_unsupported': return plain('Another board of this machine is running; stop it first.');
        case 'port_in_use': {
            const owner = (details.owner ?? {}) as { board_id?: string; pid?: number; process_name?: string | null };
            const who = owner.board_id ?? (owner.pid === undefined ? 'another program' : `${owner.process_name ?? 'process'} (pid ${owner.pid})`);
            return plain(`Port ${String(details.port)} is already used by ${who}. Free it or give the board another port.`);
        }
        case 'config_missing': return { text: 'The card has no config.ini. Generate one on the board config page.', is_config: true, line: null };
        case 'config_rejected': return {
            text: `The module ${String(details.module)} is not supported (config.ini line ${String(details.line)}).`,
            is_config: true, line: typeof details.line === 'number' ? details.line : null,
        };
        default: return plain(error.message);
    }
}

/** The address of a board's service, such as `http`, or null when it has none. */
export function url_of(board: BoardView, name: string): string | null {
    return board.urls.find(item => item.name === name)?.url ?? null;
}
