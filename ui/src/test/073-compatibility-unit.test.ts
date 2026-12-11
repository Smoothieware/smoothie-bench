// External
import { createPinia, setActivePinia } from 'pinia';
import { createApp } from 'vue';
import { describe, expect, it, vi } from 'vitest';

// Ours
import type { CompatibilityReport, Finding } from '@shared-types/generated';
import { diff_lines } from '../components/configuration/compatibility/diff_lines';
import { services_key } from '../services';
import type { Services } from '../services';
import { ok } from '../services/result';
import { finding_key, module_to_offer, use_compatibility_store } from '../stores/compatibility';

/** SYNTHETIC finding: a laser the board's config.ini does not have. */
const LASER = {
    finding_id: 'f1', code: 'CFG_E001', severity: 'error', board_id: 'board0', subject: { kind: 'peripheral', id: 'laser' },
    suggestions: [{ type: 'remove_peripheral', id: 'laser' }, { type: 'edit_config', description: 'Add [laser]', base_hash: null, edits: [] }],
} as unknown as Finding;

const REPORT = { boards: [{ board_id: 'board0', restart_pending: false }], findings: [LASER] } as unknown as CompatibilityReport;
const PREVIEW = { config_proposal: { file: 'config.ini', unified_diff: '+[laser]\n', base_etag: 'sha256:a' }, definition_patch: null, definition: null };

/** The store over a fake board service. */
function open_store(apply_codes: (string | null)[] = [null]) {
    const apply_fix = vi.fn();
    for (const code of apply_codes) {
        apply_fix.mockResolvedValueOnce(code === null
            ? ok({ written: ['config.ini'], definition_revision: null, is_restart_required: true, report: REPORT })
            : { is_ok: false, error: { code, message: code, is_retryable: false } });
    }
    const boards = { list: vi.fn(async () => ({ is_ok: true, value: { items: [{ definition: { board_id: 'board0' }, status: { state: 'running' } }] } })) };
    const board_config = {
        boards_of: vi.fn().mockResolvedValue(ok(['board0'])), report: vi.fn().mockResolvedValue(ok(REPORT)),
        file: vi.fn().mockResolvedValue(ok({ text: '', etag: 'sha256:a', diagnostics: [], module_policy: [] })),
        backups: vi.fn().mockResolvedValue(ok({ items: [] })), preview_fix: vi.fn().mockResolvedValue(ok(PREVIEW)),
        apply_fix, restart: vi.fn().mockResolvedValue(ok({})),
    };
    const app = createApp({});
    const pinia = createPinia();
    app.use(pinia);
    app.provide(services_key, { board_config, boards } as unknown as Services);
    setActivePinia(pinia);
    return { store: app.runWithContext(() => use_compatibility_store()), board_config };
}

describe('compatibility', () => {
    it('offers the config edit of a new error only once', () => {
        expect(module_to_offer(REPORT, new Set())).toMatchObject({ index: 1 });
        expect(module_to_offer(REPORT, new Set([finding_key(LASER)]))).toBeNull();
    });

    it('does not reopen a cancelled popup', async () => {
        const { store, board_config } = open_store();
        await store.refresh('mill');
        await store.offer_module();
        expect(store.proposal).not.toBeNull();
        store.proposal = null;
        await store.refresh('mill');
        await store.offer_module();
        expect(store.proposal).toBeNull();
        expect(board_config.preview_fix).toHaveBeenCalledTimes(1);
    });

    it('applies over the shown version, offers a restart and restarts once', async () => {
        const { store, board_config } = open_store();
        await store.refresh('mill');
        await store.offer_module();
        await store.apply();
        expect(board_config.apply_fix.mock.calls[0]?.[1]).toMatchObject({ base_config_etag: 'sha256:a', suggestion_index: 1 });
        expect(store.restart_offer).toBe('board0');
        await store.restart();
        expect(board_config.restart).toHaveBeenCalledTimes(1);
        expect(store.restart_offer).toBeNull();
    });

    it('reloads the proposal when the file changed meanwhile', async () => {
        const { store, board_config } = open_store(['stale_config']);
        await store.refresh('mill');
        await store.offer_module();
        await store.apply();
        expect(board_config.preview_fix).toHaveBeenCalledTimes(2);
        expect(store.proposal).not.toBeNull();
        expect(store.message).toContain('changed');
    });

    it('tells diff lines apart', () => {
        expect(diff_lines('--- a\n@@ -1 +1 @@\n-old\n+new\n same\n').map(line => line.kind))
            .toEqual(['header', 'header', 'remove', 'add', 'context']);
    });
});
