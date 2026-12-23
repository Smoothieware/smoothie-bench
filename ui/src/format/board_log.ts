// External
import type { FirmwareLogLine } from '@shared-types/generated';

/** Lines kept in the browser. */
export const LOG_LIMIT = 2000;

/** A log sequence can start again when the firmware process restarts. */
export function has_log_restarted(kept: readonly FirmwareLogLine[], incoming: readonly FirmwareLogLine[]): boolean {
    const last = kept.at(-1);
    const first = incoming[0];
    if (last === undefined || first === undefined || first.seq > last.seq) return false;
    const overlap = kept.find(line => line.seq === first.seq);
    return Date.parse(first.at) > Date.parse((overlap ?? last).at);
}

/** Checks that a batch can be appended without sorting or resolving duplicate sequence numbers. */
function increasing(lines: readonly FirmwareLogLine[], previous = -Infinity): boolean {
    for (const line of lines) {
        if (!(line.seq > previous)) return false;
        previous = line.seq;
    }
    return true;
}

/** Adds newer lines to the kept ones, in order and without repeats, keeping the newest `LOG_LIMIT`. */
export function merge_lines(kept: readonly FirmwareLogLine[], more: readonly FirmwareLogLine[]): FirmwareLogLine[] {
    if (increasing(more, kept.at(-1)?.seq) && increasing(kept)) {
        if (more.length >= LOG_LIMIT) return more.slice(-LOG_LIMIT);
        const lines = kept.slice(more.length - LOG_LIMIT);
        for (const line of more) lines.push(line);
        return lines;
    }
    const by_seq = new Map(kept.map(line => [line.seq, line]));
    for (const line of more) by_seq.set(line.seq, line);
    return [...by_seq.values()].sort((a, b) => a.seq - b.seq).slice(-LOG_LIMIT);
}

/** Lines that contain the filter, ignoring case. */
export function filtered_lines(lines: readonly FirmwareLogLine[], filter: string): readonly FirmwareLogLine[] {
    const wanted = filter.trim().toLowerCase();
    return wanted === '' ? lines : lines.filter(line => line.text.toLowerCase().includes(wanted));
}

/** Whether a line reports trouble. */
export function is_trouble(text: string): boolean {
    return /error|panic|assert/i.test(text);
}
