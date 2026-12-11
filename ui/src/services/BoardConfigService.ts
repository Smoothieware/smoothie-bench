// External
import type {
    BackupEntry, BoardFileView, BoardFileWritten, CompatibilityReport, FixApplied, FixPreview, FixRequest, GeneratedFile, ListPage,
} from '@shared-types/generated';

// Ours
import type { ApiService } from './ApiService';
import {
    is_anything, is_backup_page, is_card_file, is_compatibility_report, is_file_written, is_fix_applied, is_fix_preview,
    is_generated_file,
} from './board_config_guards';
import { is_board_list } from './guards';
import { ok } from './result';
import type { ServiceResult } from './result';

/** The files on a board's card, what the checker says about them, and the changes it proposes. */
export class BoardConfigService {
    private readonly api: ApiService;

    /** @param api the HTTP client. */
    public constructor(api: ApiService) {
        this.api = api;
    }

    /** `GET /boards`: the boards of one machine. */
    public async boards_of(machine_id: string): Promise<ServiceResult<string[]>> {
        const result = await this.api.request({ method: 'GET', path: '/boards', guard: is_board_list });
        if (!result.is_ok) return result;
        return ok(result.value.items.filter(item => item.definition.machine_id === machine_id).map(item => item.definition.board_id));
    }

    /** `GET /boards/{id}/config` or `/simulation_ini`. */
    public file(board_id: string, file: 'config' | 'simulation_ini'): Promise<ServiceResult<BoardFileView>> {
        return this.api.request({ method: 'GET', path: this.path(board_id, file), guard: is_card_file });
    }

    /** `PUT /boards/{id}/config` or `/simulation_ini`: refused (`stale_config`) when the file changed since `base_etag`. */
    public save(parameters: { board_id: string; file: 'config' | 'simulation_ini'; text: string; base_etag: string }): Promise<ServiceResult<BoardFileWritten>> {
        const { board_id, file, text, base_etag } = parameters;
        return this.api.request({ method: 'PUT', path: this.path(board_id, file), guard: is_file_written, body: { text, base_etag } });
    }

    /** `GET /boards/{id}/compatibility`: the stored machine against the card. */
    public report(board_id: string): Promise<ServiceResult<CompatibilityReport>> {
        return this.api.request({ method: 'GET', path: this.path(board_id, 'compatibility'), guard: is_compatibility_report });
    }

    /** `POST .../compatibility/preview_fix`. */
    public preview_fix(board_id: string, request: FixRequest): Promise<ServiceResult<FixPreview>> {
        return this.api.request({ method: 'POST', path: this.path(board_id, 'compatibility/preview_fix'), guard: is_fix_preview, body: request });
    }

    /** `POST .../compatibility/apply_fix`: writes, after a backup. */
    public apply_fix(board_id: string, request: FixRequest): Promise<ServiceResult<FixApplied>> {
        return this.api.request({ method: 'POST', path: this.path(board_id, 'compatibility/apply_fix'), guard: is_fix_applied, body: request });
    }

    /** `POST .../compatibility/acknowledge`. */
    public acknowledge(board_id: string, codes: string[]): Promise<ServiceResult<CompatibilityReport>> {
        return this.api.request({
            method: 'POST', path: this.path(board_id, 'compatibility/acknowledge'), guard: is_compatibility_report, body: { codes },
        });
    }

    /** `GET .../config/backups`: backups of both card files. */
    public backups(board_id: string): Promise<ServiceResult<ListPage<BackupEntry>>> {
        return this.api.request({ method: 'GET', path: this.path(board_id, 'config/backups'), guard: is_backup_page });
    }

    /** `POST .../config/restore`. */
    public restore(board_id: string, name: string, base_etag: string | null): Promise<ServiceResult<BoardFileWritten>> {
        return this.api.request({
            method: 'POST', path: this.path(board_id, 'config/restore'), guard: is_file_written, body: { name, base_etag },
        });
    }

    /** `POST .../generate`: a whole file from the machine; stored only with `write`. */
    public generate(parameters: {
        board_id: string; file: 'config' | 'simulation_ini'; definition: unknown; base_etag: string | null; write: boolean;
    }): Promise<ServiceResult<GeneratedFile>> {
        const { board_id, file, definition, base_etag, write } = parameters;
        return this.api.request({
            method: 'POST', path: `${this.path(board_id, `${file}/generate`)}${write ? '?write=true' : ''}`, guard: is_generated_file,
            body: { definition, variant: null, base_etag },
        });
    }

    /** `POST /boards/{id}/restart`. */
    public restart(board_id: string): Promise<ServiceResult<unknown>> {
        return this.api.request({ method: 'POST', path: this.path(board_id, 'restart'), guard: is_anything, body: {} });
    }

    /** A route of one board. */
    private path(board_id: string, tail: string): string {
        return `/boards/${encodeURIComponent(board_id)}/${tail}`;
    }
}
