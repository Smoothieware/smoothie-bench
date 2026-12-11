// External
import type { ProcessStatus } from '@shared-types/generated';

/** Memory in the unit that reads best; a process that is not running has none. */
export function memory_text(bytes: number): string {
    if (bytes <= 0) return '-';
    return bytes < 1024 * 1024 * 1024 ? `${(bytes / 1024 / 1024).toFixed(1)} MiB` : `${(bytes / 1024 / 1024 / 1024).toFixed(2)} GiB`;
}

/** What a process is, with the board or machine it belongs to. */
export function process_label(process: ProcessStatus): string {
    return process.subject === null ? process.kind : `${process.kind} ${process.subject}`;
}

/** Only these can be restarted from here; boards have their own buttons. */
export function is_restartable(process: ProcessStatus): boolean {
    return process.kind === 'simulator' || process.kind === 'renderer';
}
