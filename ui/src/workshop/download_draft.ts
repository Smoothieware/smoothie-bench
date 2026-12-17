// Ours
import { draft_content, raw_text } from './program_draft';
import type { ProgramDraft } from './program_draft';
import { program_bytes } from './program_text';

/** Hands text to the browser as a download, with the same bytes Save would write. */
function download(name: string, text: string): void {
    const url = URL.createObjectURL(new Blob([program_bytes(text)], { type: 'text/plain' }));
    const anchor = document.createElement('a');
    anchor.download = name;
    anchor.href = url;
    anchor.click();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** Recover the current text even if the simulator cannot write to its card. */
export function download_draft(draft: ProgramDraft): void { download(draft.name, draft_content(draft)); }

/** The file exactly as it was read, before any edit. */
export function download_original(draft: ProgramDraft): void {
    const raw = raw_text(draft);
    if (raw !== null) download(draft.name, raw);
}
