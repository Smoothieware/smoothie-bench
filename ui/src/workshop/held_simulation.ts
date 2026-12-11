/** The stable causes the bench gives when it withholds time from a board, in plain words (spec 12 section 12.11). */
const CAUSES: Readonly<Record<string, string>> = {
    queue_high_water: 'the simulator has too many step records queued',
    simulation_lag: 'the machine simulation cannot keep up',
    memory_budget: 'the workpiece memory budget is used up',
    refinement_backlog: 'the workpiece is still being refined',
    probe_pending: 'a probe contact is being computed exactly',
    user_pause: 'the simulation is paused',
    simulator_recovering: 'the machine simulator is restarting',
    compatibility_blocked: 'the board configuration and the machine do not match',
};

/** The part of the pace answer the workshop reads. */
export interface PaceView { state: string; primary_cause: string | null }

export function is_pace_view(value: unknown): value is PaceView {
    return typeof value === 'object' && value !== null && 'state' in value && typeof value.state === 'string'
        && 'primary_cause' in value && (value.primary_cause === null || typeof value.primary_cause === 'string');
}

/** The line for a held simulation, or null while it runs. A held board may not answer `?`, so this is never "board lost". */
export function held_text(pace: PaceView | null): string | null {
    if (pace === null || pace.state !== 'held') return null;
    const cause = pace.primary_cause === null ? 'the bench is catching up' : (CAUSES[pace.primary_cause] ?? pace.primary_cause);
    return `Simulation held: ${cause}. The board is waiting, not lost; it carries on when the cause clears.`;
}
