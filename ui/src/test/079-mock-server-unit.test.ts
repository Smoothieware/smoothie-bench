// @vitest-environment node
// External
import { spawn } from 'node:child_process';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';

// Ours
import { ApiService } from '../services/ApiService';
import { BoardConfigService } from '../services/BoardConfigService';
import { DefinitionService } from '../services/DefinitionService';

/** Starts the mock on a free port and reads the port from its first line. */
function start(flags: string[]): Promise<{ base: string; stop: () => void }> {
    const child = spawn('bun', [new URL('../../../tools/mock_server/main.ts', import.meta.url).pathname, '--port', '0', ...flags]);
    return new Promise((resolve, reject) => {
        child.on('error', reject);
        child.on('exit', code => reject(new Error(`mock server exited with ${String(code)}`)));
        child.stdout.on('data', chunk => {
            const line = JSON.parse(chunk.toString()) as { event: string; port: number };
            if (line.event === 'listening') resolve({ base: `http://127.0.0.1:${line.port}/api/v1`, stop: () => child.kill() });
        });
    });
}

const api_of = (base_url: string) => new ApiService({ base_url, fetch_impl: (url, init) => fetch(url, init), sleep: async () => undefined });

describe('mock server', () => {
    let mock: Awaited<ReturnType<typeof start>>;
    beforeAll(async () => { mock = await start([]); });
    afterAll(() => mock.stop());

    it('checks the laser against the card, applies the fix once and reports a stale card', async () => {
        const api = api_of(mock.base);
        const definitions = new DefinitionService(api);
        const boards = new BoardConfigService(api);
        const stored = await definitions.get('mill_3axis_300');
        if (!stored.is_ok) throw new Error(stored.error.message);
        const definition = { ...stored.value.definition, peripherals: [...stored.value.definition.peripherals, { type: 'laser' }] };
        const check = async () => (await fetch(`${mock.base}/boards/board0/compatibility/check`, { method: 'POST', body: JSON.stringify({ definition }) })).json() as Promise<{ findings: { code: string }[] }>;
        expect((await check()).findings.map(item => item.code)).toContain('CFG_E001');
        const file = await boards.file('board0', 'config');
        if (!file.is_ok) throw new Error(file.error.message);
        const request = { finding_id: 'CFG_E001:peripheral:laser', suggestion_index: 0, base_definition_revision: null, base_config_etag: file.value.etag };
        const applied = await boards.apply_fix('board0', request);
        expect(applied.is_ok && applied.value.is_restart_required).toBe(true);
        const again = await boards.apply_fix('board0', request);
        expect(!again.is_ok && again.error.code).toBe('stale_config');
        expect((await check()).findings.map(item => item.code)).not.toContain('CFG_E001');
    });

    it('refuses a save over an old revision', async () => {
        const definitions = new DefinitionService(api_of(mock.base));
        const stored = await definitions.get('delta_spindle');
        if (!stored.is_ok) throw new Error(stored.error.message);
        expect((await definitions.save(stored.value)).is_ok).toBe(true);
        const late = await definitions.save(stored.value);
        expect(!late.is_ok && late.error.code).toBe('stale_revision');
    });

    it('makes GET retry through synthetic failures', async () => {
        const flaky = await start(['--fail-rate', '0.5', '--seed', '3']);
        try {
            const api = api_of(flaky.base);
            let good = 0;
            for (let index = 0; index < 20; index += 1) {
                if ((await new DefinitionService(api).get('mill_3axis_300')).is_ok) good += 1;
            }
            // Half of single requests fail; with three retries nearly all succeed.
            expect(good).toBeGreaterThan(15);
        } finally {
            flaky.stop();
        }
    });
});
