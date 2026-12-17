/** How a program's line breaks are written on the card. */
export type LineEnding = 'lf' | 'crlf' | 'mixed';

/** What an editor buffer cannot hold but the file must keep. */
export interface ProgramFormat {
    /** The file starts with a UTF-8 byte order mark. */
    has_bom: boolean;
    line_ending: LineEnding;
}

/** New programs are plain UTF-8 with LF. */
export const NEW_PROGRAM_FORMAT: ProgramFormat = { has_bom: false, line_ending: 'lf' };

/** Largest program the laptop's quick editor takes. */
export const MAX_EDITOR_BYTES = 4 * 1024 * 1024;

const BOM = '﻿';
const PROGRAM_EXTENSION = /\.(gcode|gc|gco|nc|ngc)$/i;
/** Names the firmware reads as its configuration. */
const RESERVED_NAMES: ReadonlySet<string> = new Set(['config', 'config.ini', 'config.txt', 'config-override']);

/** The text of UTF-8 bytes with its byte order mark kept, or null for binary or legacy-encoded bytes. */
export function decode_program(bytes: ArrayBuffer | Uint8Array): string | null {
    // A lossy decode followed by Save would silently replace bytes in the file.
    try {
        const text = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
        return text.includes('\0') ? null : text;
    } catch {
        return null;
    }
}

/** The mark and line endings of a decoded file. */
export function program_format(raw: string): ProgramFormat {
    const endings = new Set(raw.match(/\r\n|\r|\n/g) ?? []);
    const line_ending = endings.size === 0 || (endings.size === 1 && endings.has('\n')) ? 'lf'
        : endings.size === 1 && endings.has('\r\n') ? 'crlf' : 'mixed';
    return { has_bom: raw.startsWith(BOM), line_ending };
}

/** Whether the board will skip the program's first command: the firmware reads a byte order mark as part of it. */
export function loses_first_command(raw: string): boolean {
    return /^\uFEFF[^\S\r\n]*[^\s;]/.test(raw);
}

/** The text as an editor shows it: no mark, LF only (a textarea normalises line breaks the same way). */
export function editor_text(raw: string): string {
    return (raw.startsWith(BOM) ? raw.slice(1) : raw).replace(/\r\n?/g, '\n');
}

/** The exact file text of an editor buffer. An unedited buffer gives back the file it came from, character for character. */
export function file_text(text: string, raw: string | null): string {
    if (raw !== null && editor_text(raw) === text) return raw;
    const format = raw === null ? NEW_PROGRAM_FORMAT : program_format(raw);
    return (format.has_bom ? BOM : '') + (format.line_ending === 'crlf' ? text.replace(/\n/g, '\r\n') : text);
}

/** UTF-8 bytes of a file text. */
export function program_bytes(content: string): Uint8Array<ArrayBuffer> {
    return new TextEncoder().encode(content);
}

/** Whether two byte sequences are the same. */
export function same_bytes(left: Uint8Array, right: Uint8Array): boolean {
    return left.length === right.length && left.every((byte, index) => byte === right[index]);
}

/** Why a name cannot be given to a new card file, or null. FAT card images are the strictest case. */
export function name_problem(name: string): string | null {
    if (!name.trim()) return 'Enter a file name.';
    if ([...name].some(character => character.charCodeAt(0) < 32 || character === '\u007f') || /[\\/?"*:<>|]/.test(name)) {
        return 'Use a file name without folders, control characters or any of ? " * : < > |.';
    }
    if (name !== name.trim() || name.endsWith('.')) return 'A card file name cannot start or end with a space, or end with a dot.';
    if (RESERVED_NAMES.has(name.toLowerCase())) return 'That name is reserved for the board configuration.';
    return name.length > 120 ? 'Use a shorter file name.' : null;
}

/** Whether a file name belongs to a program the laptop opens. */
export function is_program_name(name: string): boolean {
    return PROGRAM_EXTENSION.test(name);
}

/** Names that a FAT card would treat as one file. */
export function same_name(left: string, right: string): boolean {
    return left.toLowerCase() === right.toLowerCase();
}

/** `bracket.nc`, then `bracket-2.nc`, `bracket-3.nc`...: the first name that is free. */
export function free_name(name: string, taken: readonly string[]): string {
    const used = new Set(taken.map(entry => entry.toLowerCase()));
    if (!used.has(name.toLowerCase())) return name;
    const dot = name.lastIndexOf('.');
    const [stem, extension] = dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ''];
    const base = stem.replace(/-\d+$/, '');
    for (let number = 2; ; number += 1) {
        const candidate = `${base}-${number}${extension}`;
        if (!used.has(candidate.toLowerCase())) return candidate;
    }
}
