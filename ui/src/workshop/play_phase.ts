import type { MachineState } from './control_commands';

/** Where a played file is: not started, started but the machine not yet seen moving, or running. */
export type PlayPhase = 'none' | 'armed' | 'running';

/** What the control app saw. */
export type PlayEvent =
    | { kind: 'play' }
    | { kind: 'job_seen' }
    | { kind: 'state'; state: MachineState | null; has_job: boolean }
    | { kind: 'timeout' };

/**
 * Follows one played file. The firmware reads a short file into its queue in an instant, so the job field alone can be missed;
 * the end is the machine going from running back to idle with no job. An alarm, or a timeout without any movement,
 * abandons the file, and that never announces an end; a hold only pauses it.
 */
export function next_play_phase(phase: PlayPhase, event: PlayEvent): { phase: PlayPhase; ended: boolean } {
    if (event.kind === 'play') return { phase: 'armed', ended: false };
    if (phase === 'none') return { phase, ended: false };
    if (event.kind === 'timeout') return { phase: phase === 'armed' ? 'none' : phase, ended: false };
    if (event.kind === 'job_seen') return { phase: 'running', ended: false };
    if (event.state === 'alarm') return { phase: 'none', ended: false };
    if (event.state === 'hold') return { phase, ended: false };
    if (phase === 'armed') return { phase: event.state === 'run' ? 'running' : 'armed', ended: false };
    if (event.state === 'idle' && !event.has_job) return { phase: 'none', ended: true };
    return { phase, ended: false };
}
