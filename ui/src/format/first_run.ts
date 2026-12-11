// External
import type { BoardView, ProcessStatus, SetupStatus } from '@shared-types/generated';

/** The four steps, in order. */
export type FirstRunStep = 'firmware' | 'machine' | 'board' | 'start';

/** Which steps are already met. */
export function done_steps(status: SetupStatus): Record<FirstRunStep, boolean> {
    const firmware = status.firmware_state === 'ok' || status.firmware_state === 'unpinned_allowed';
    return { firmware, machine: status.machine_count > 0, board: status.board_count > 0, start: status.next_step === 'none' };
}

/** The first step with something left to do; the last one when nothing is. */
export function first_open_step(status: SetupStatus): FirstRunStep {
    const done = done_steps(status);
    return (['firmware', 'machine', 'board'] as const).find(step => !done[step]) ?? 'start';
}

/** One line of the start checklist. */
export interface StartCheck {
    /** Words. */
    label: string;
    /** Met. */
    is_met: boolean;
}

/** What has happened since the board was asked to start, as far as the server tells. */
export function start_checks(board: BoardView | null, processes: readonly ProcessStatus[], records = 0, is_network_ready = false): StartCheck[] {
    const state = board?.status.state ?? 'stopped';
    const simulator = processes.find(item => item.kind === 'simulator' && item.subject === board?.definition.machine_id);
    return [
        { label: 'Firmware process started', is_met: board !== null && board.status.pid !== null },
        { label: 'Network ready', is_met: state === 'running' && is_network_ready },
        { label: 'Firmware answered and runs', is_met: state === 'running' },
        { label: 'First message received from the firmware', is_met: state === 'running' && records > 0 },
        { label: 'Simulator running', is_met: simulator?.state === 'running' },
        { label: 'Session ready for motion', is_met: state === 'running' && board !== null && board.session_id !== null },
    ];
}
