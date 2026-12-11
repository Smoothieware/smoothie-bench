// External
import type { Finding, MachineDefinition } from '@shared-types/generated';

// Ours
import { section_of_subject } from '../section_registry';

/** An address inside the machine builder. */
export interface BuilderLink {
    path: string;
    query: Record<string, string>;
}

/** The part of the machine a finding is about, or null when it is only about a card file. */
export function machine_link(finding: Finding, definition: MachineDefinition): BuilderLink | null {
    const section = section_of_subject(finding.subject, definition);
    if (section === 'board-config') return null;
    const subject = finding.subject;
    const query: Record<string, string> = subject.kind === 'peripheral' ? { device: subject.id } : {};
    const index = subject.kind === 'peripheral' ? definition.peripherals?.findIndex(item => item.peripheral_id === subject.id) ?? -1
        : subject.kind === 'axis' ? definition.axes?.findIndex(item => item.axis_id === subject.id) ?? -1 : -1;
    if (index >= 0) query.focus = `/${subject.kind === 'axis' ? 'axes' : 'peripherals'}/${index}`;
    return { path: `/configuration/${section}`, query };
}

/** The `config.ini` line a finding points at, or null when it names none. */
export function file_link(finding: Finding, selected_board: string | null): BuilderLink | null {
    const location = finding.config_location;
    const board = finding.board_id ?? selected_board;
    if (location === null || location.file !== 'config.ini' || location.line === null || board === null) return null;
    return { path: '/configuration/board-config', query: { board, line: String(location.line) } };
}
