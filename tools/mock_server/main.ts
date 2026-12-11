/**
 * Mock of the smoothie-bench API for developing the machine builder without the Rust server. All data is synthetic.
 * Usage: bun tools/mock_server/main.ts [--port N] [--fixtures-dir DIR] [--latency-ms N] [--fail-rate 0..1] [--seed N]
 * The first output line names the port: {"type":"result","event":"listening","port":N}.
 */
import { parseArgs } from 'node:util';

import { board_routes } from './routes_board_files';
import { definition_routes } from './routes_definitions';
import { machine_routes } from './routes_machine';
import { failure, load_state } from './state';

const { values } = parseArgs({
    options: {
        port: { type: 'string', default: process.env.MOCK_PORT ?? '0' }, 'fixtures-dir': { type: 'string', default: `${import.meta.dir}/fixtures` },
        'latency-ms': { type: 'string', default: '0' }, 'fail-rate': { type: 'string', default: '0' }, seed: { type: 'string', default: '1' },
    },
});
const number = (name: 'port' | 'latency-ms' | 'fail-rate' | 'seed', max: number): number => {
    const value = Number(values[name]);
    if (!Number.isFinite(value) || value < 0 || value > max) throw new Error(`--${name} must be a number from 0 to ${max}`);
    return value;
};
const latency_ms = number('latency-ms', 60_000);
const fail_rate = number('fail-rate', 1);
let seed = number('seed', 2 ** 32);

/** Repeatable pseudo-random numbers (mulberry32). */
function random(): number {
    seed = (seed + 0x6D2B79F5) >>> 0;
    let x = Math.imul(seed ^ (seed >>> 15), seed | 1);
    x ^= x + Math.imul(x ^ (x >>> 7), x | 61);
    return ((x ^ (x >>> 14)) >>> 0) / 4294967296;
}

const state = load_state(values['fixtures-dir']);
const server = Bun.serve({
    hostname: '127.0.0.1',
    port: number('port', 65_535),
    async fetch(request) {
        if (latency_ms > 0) await Bun.sleep(latency_ms);
        if (random() < fail_rate) return failure(503, 'unavailable', 'synthetic failure (--fail-rate)');
        const { pathname } = new URL(request.url);
        const text = await request.text();
        let body: unknown = null;
        try {
            body = text ? JSON.parse(text) : null;
        } catch {
            return failure(400, 'bad_request', 'the body is not JSON');
        }
        const context = { method: request.method, path: pathname.replace(/^\/api\/v1/, ''), headers: request.headers, body, state };
        for (const route of [machine_routes, board_routes, definition_routes]) {
            const answer = route(context);
            if (answer) return answer;
        }
        return failure(404, 'not_found', `the mock has no route ${request.method} ${pathname}`);
    },
});
console.log(JSON.stringify({ type: 'result', event: 'listening', port: server.port }));
