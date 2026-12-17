// Ours
import type { SdEntry } from '@shared-types/generated';
import { DexieProgramDrafts } from '../persistence/program_drafts';
import { DexieWorkshopDesktops } from '../persistence/workshop_desktop';
import type { Services } from '../services';
import type { CardBytes, CardProgram } from '../services/SdCardService';
import { fail, ok } from '../services/result';
import type { ServiceFailure, ServiceResult } from '../services/result';
import { decode_program } from '../workshop/program_text';

const failure = (code: string, http_status?: number): ServiceFailure => fail({ code, message: code, is_retryable: false, http_status });

/** A synthetic board card with the bench API's rules: content tags, conditional changes, no silent overwrite. */
export class FakeCard {
    public readonly files = new Map<string, Uint8Array<ArrayBuffer>>();
    /** Writes and deletes that reached the card. */
    public changes: string[] = [];
    /** Runs right before the next change, as an outside program would. */
    public before_change: (() => void) | null = null;
    /** The next change happens, but its answer never arrives. */
    public is_answer_lost = false;
    public is_offline = false;

    public put(name: string, text: string): void { this.files.set(name, new TextEncoder().encode(text)); }
    public text(name: string): string | undefined { const bytes = this.files.get(name); return bytes && new TextDecoder('utf-8', { ignoreBOM: true }).decode(bytes); }
    public tag(name: string): string { return `"${Array.from(this.files.get(name) ?? []).join('-')}."`; }
    private name_of(path: string): string { return path.replace(/^gcode\//, ''); }
    /** Applies a change, then loses the answer when told to. */
    private changed<T>(what: string, apply: () => ServiceResult<T>): ServiceResult<T> {
        if (this.is_offline) return failure('network_unreachable');
        this.before_change?.();
        this.before_change = null;
        const result = apply();
        if (result.is_ok) this.changes.push(what);
        if (this.is_answer_lost) { this.is_answer_lost = false; return failure('network_unreachable'); }
        return result;
    }

    public async list(_board: string, folder: string) {
        if (this.is_offline) return failure('network_unreachable');
        const entry = (name: string, kind: string): SdEntry => ({ name, path: name, kind, size_bytes: 1, modified_at: 't' }) as unknown as SdEntry;
        return ok({ items: folder === '' ? [entry('gcode', 'directory')] : [...this.files.keys()].map(name => entry(name, 'file')) });
    }
    public async read_bytes(_board: string, path: string): Promise<ServiceResult<CardBytes>> {
        if (this.is_offline) return failure('network_unreachable');
        const bytes = this.files.get(this.name_of(path));
        return bytes === undefined ? failure('sd_file_not_found', 404) : ok({ bytes, etag: this.tag(this.name_of(path)) });
    }
    public async read_program(board: string, path: string): Promise<ServiceResult<CardProgram>> {
        const read = await this.read_bytes(board, path);
        if (!read.is_ok) return read;
        const text = decode_program(read.value.bytes);
        return text === null ? failure('invalid_request') : ok({ text, etag: read.value.etag });
    }
    public async upload(request: { file: File; is_overwrite: boolean }) {
        const bytes = new Uint8Array(await request.file.arrayBuffer());
        return this.changed(`create ${request.file.name}`, () => {
            if (this.files.has(request.file.name)) return failure('file_exists', 409);
            this.files.set(request.file.name, bytes);
            return ok({ items: [] });
        });
    }
    public async replace_program(request: { path: string; content: Blob; etag: string }): Promise<ServiceResult<string | null>> {
        const bytes = new Uint8Array(await request.content.arrayBuffer());
        const name = this.name_of(request.path);
        return this.changed(`replace ${name}`, () => {
            if (!this.files.has(name)) return failure('sd_file_not_found', 404);
            if (this.tag(name) !== request.etag) return failure('stale_file', 412);
            this.files.set(name, bytes);
            return ok(this.tag(name));
        });
    }
    public async remove(_board: string, path: string, etag?: string): Promise<ServiceResult<undefined>> {
        const name = this.name_of(path);
        return this.changed(`delete ${name}`, () => {
            if (etag !== undefined && this.tag(name) !== etag) return failure('stale_file', 412);
            this.files.delete(name);
            return ok(undefined);
        });
    }
}

/** Services with one card for every board, and browser storage under a name of the test's own. */
export function card_services(card: FakeCard, storage: string): Services {
    return { sd_cards: card, program_drafts: new DexieProgramDrafts(`drafts-${storage}`), workshop_desktops: new DexieWorkshopDesktops(`desktop-${storage}`) } as unknown as Services;
}
