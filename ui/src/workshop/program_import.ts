// Ours
import { MAX_EDITOR_BYTES, decode_program, is_program_name, name_problem } from './program_text';

/** A checked program from the player's computer, or the reason it was not taken. */
export type ImportedProgram = { is_ok: true; name: string; raw: string } | { is_ok: false; message: string };

/** What was offered: the files, and whether one of them is a folder (a browser lists a folder as a file without a type). */
export interface Offer { files: readonly File[]; has_folder: boolean }

/** What a drop carries. It has to be asked during the event: afterwards the browser empties the transfer. */
export function offer_of(transfer: DataTransfer): Offer {
    const has_folder = Array.from(transfer.items ?? []).some(item => item.webkitGetAsEntry?.()?.isDirectory === true);
    return { files: Array.from(transfer.files), has_folder };
}

/** Whether a drag carries files from outside the browser, and not selected text or a thing of the room. */
export function carries_files(transfer: DataTransfer | null): boolean {
    return transfer !== null && Array.from(transfer.types).includes('Files');
}

/** Checks one offered program and reads it. The size is checked before anything is read; nothing is ever written. */
export async function read_offer(offer: Offer): Promise<ImportedProgram> {
    const refuse = (message: string): ImportedProgram => ({ is_ok: false, message });
    if (offer.has_folder) return refuse('That is a folder. Drop one G-code file.');
    if (offer.files.length > 1) return refuse(`${offer.files.length} files were dropped. Drop one G-code file at a time.`);
    const file = offer.files[0];
    if (file === undefined) return refuse('No file arrived. Drop one G-code file.');
    if (!is_program_name(file.name)) return refuse(`${file.name} is not a G-code program. Use a .gcode, .gc, .gco, .nc or .ngc file.`);
    const problem = name_problem(file.name);
    if (problem !== null) return refuse(`${file.name} cannot be used: ${problem}`);
    if (file.size > MAX_EDITOR_BYTES) {
        return refuse(`${file.name} is ${(file.size / 1024 / 1024).toFixed(1)} MiB. The editor takes up to 4 MiB; use Upload to put it straight on the card.`);
    }
    if (file.size === 0) return refuse(`${file.name} is empty.`);
    try {
        const raw = decode_program(new Uint8Array(await file.arrayBuffer()));
        return raw === null ? refuse(`${file.name} is not a UTF-8 text file, so it was not opened.`) : { is_ok: true, name: file.name, raw };
    } catch {
        return refuse(`${file.name} could not be read.`);
    }
}
