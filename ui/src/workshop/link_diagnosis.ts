/** What the laptop can say about its connection to a board, from evidence alone. */

// Ours
import type { MachineState } from './control_commands';

/** What happened to a line handed to the board link. Accepted means the socket took it, not that the firmware did it. */
export type SendResult = { kind: 'accepted' } | { kind: 'rejected' | 'disconnected'; reason: string };

/** What the connection itself knows. */
export interface LinkEvidence {
    state: 'idle' | 'connecting' | 'connected' | 'closed';
    endpoint: string | null;
    attempt: number;
    /** When the present attempt began. */
    attempt_at_ms: number | null;
    /** When the next attempt starts by itself; null when none will. */
    retry_at_ms: number | null;
    /** When the last status report arrived on any connection to this board. */
    report_at_ms: number | null;
    /** Whether the present connection has brought a status report. */
    has_report: boolean;
    error: string;
}

/** What the workshop knows about the machine at the other end. */
export interface TargetEvidence {
    name: string | null;
    bench: string | null;
    is_powered: boolean;
    has_board: boolean;
    /** When the list of boards was last read. */
    directory_at_ms: number | null;
    /** The board list could not be read the last time. */
    is_directory_stale: boolean;
    held: string | null;
    machine_state: MachineState | null;
    /** The newest reply that looks like the reason of an alarm. */
    alarm_reply: string | null;
}

/** One finding. `kind` decides what is offered beside it. */
export interface LinkDiagnosis {
    kind: 'unlinked' | 'off' | 'no_board' | 'opening' | 'silent' | 'held' | 'lost' | 'alarm' | 'ready';
    text: string;
}

/** An age in words, counted in whole seconds. */
export function age_text(at_ms: number | null, now_ms: number): string {
    if (at_ms === null) return 'never';
    const seconds = Math.max(0, Math.floor((now_ms - at_ms) / 1000));
    if (seconds < 1) return 'just now';
    return seconds < 90 ? `${seconds} s ago` : `${Math.floor(seconds / 60)} min ago`;
}

/** Explains the connection. An open socket alone is never called ready. */
export function diagnose_link(link: LinkEvidence, target: TargetEvidence, now_ms: number): LinkDiagnosis {
    const name = target.name ?? 'the machine';
    if (target.name === null) return { kind: 'unlinked', text: 'Choose a machine.' };
    if (!target.is_powered) return { kind: 'off', text: `Switch on ${name}${target.bench === null ? '' : ` at ${target.bench}`}.` };
    if (!target.has_board) {
        const list = target.is_directory_stale ? 'The board list could not be read' : 'Board list read';
        return { kind: 'no_board', text: `Waiting for board startup of ${name}. ${list} ${age_text(target.directory_at_ms, now_ms)}.` };
    }
    if (link.state === 'closed') {
        const good = link.report_at_ms === null ? 'No status report yet' : `Last status ${age_text(link.report_at_ms, now_ms)}`;
        const next = link.retry_at_ms === null ? 'No more automatic attempts'
            : `Attempt ${link.attempt + 1} in ${Math.max(0, Math.ceil((link.retry_at_ms - now_ms) / 1000))} s`;
        return { kind: 'lost', text: `${link.error || 'The connection was lost'}. ${good}. ${next}.` };
    }
    if (target.held !== null) return { kind: 'held', text: target.held };
    if (link.state !== 'connected') {
        const elapsed = link.attempt_at_ms === null ? 0 : Math.max(0, Math.floor((now_ms - link.attempt_at_ms) / 1000));
        return { kind: 'opening', text: `Opening ${link.endpoint ?? 'the board connection'} (${elapsed} s).${link.error === '' ? '' : ` ${link.error}`}` };
    }
    if (!link.has_report) return { kind: 'silent', text: `Connected, waiting for firmware status.${link.error === '' ? '' : ` ${link.error}`}` };
    if (target.machine_state === 'alarm') {
        return { kind: 'alarm', text: `${name} reports an alarm${target.alarm_reply === null ? '' : `: ${target.alarm_reply}`}. Make it safe, then Unlock.` };
    }
    return { kind: 'ready', text: link.error };
}

/** The newest console reply that names an alarm, an error or a halt. */
export function alarm_reply_of(log: readonly string[]): string | null {
    for (let index = log.length - 1; index >= 0; index--) {
        const line = log[index] ?? '';
        if (!line.startsWith('>') && !line.startsWith('(') && /alarm|error|halt|limit/i.test(line)) return line.trim();
    }
    return null;
}
