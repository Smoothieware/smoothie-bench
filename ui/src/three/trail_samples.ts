// Ours
import type { Snapshot, ToolPathPoint, ToolPathState } from '@shared-types/generated';

/** The simulator process may recover without resetting the board or its trajectory. */
export function did_board_restart(previous: Snapshot, next: Snapshot): boolean {
    const old_boards = previous.session.boards;
    return next.session.boards.some(board => old_boards.some(
        old => old.board_id === board.board_id && old.generation !== null
            && board.generation !== null && old.generation !== board.generation,
    ));
}

/** Show the process indicated by actual simulator snapshot values. */
export function trail_point(previous: Snapshot | null, next: Snapshot): ToolPathPoint | null {
    const machine = next.machine;
    if (machine === null || !machine.pose_valid || next.session.state === 'recovering') return null;
    const position_mm = machine.tool.tip_mm;
    if (!position_mm.every(Number.isFinite)) return null;
    let state: ToolPathState = 'rapid';
    const old_peripherals = previous?.machine?.peripherals ?? [];
    if (machine.probes.some(probe => probe.triggered)) state = 'probing';
    else if (machine.peripherals.some(device => device.kind === 'laser' && device.is_on)) state = 'laser_on';
    else if (machine.peripherals.some(device => device.kind === 'extruder' && old_peripherals.some(
        old => old.peripheral_id === device.peripheral_id && device.value > old.value,
    ))) state = 'extruding';
    else if (machine.peripherals.some(device => device.kind === 'spindle' && device.is_on)) state = 'cutting';
    else if (previous?.machine?.tool.tip_mm.every((value, index) => value === position_mm[index])) state = 'other';
    return { position_mm, sim_time_us: next.sim_time_us, state };
}
