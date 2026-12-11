// External
import { describe, expect, it, vi } from 'vitest';

// Ours
import { ApiService, GET_RETRY_DELAYS_MS } from '../services/ApiService';
import type { FetchImpl } from '../services/ApiService';
import { SystemService } from '../services/SystemService';
import { make_snapshot } from './fixtures';

/** A JSON response with the API version header. */
function json_response(status: number, body: unknown, version = '1'): Response {
    return new Response(JSON.stringify(body), {
        status, headers: { 'Content-Type': 'application/json', 'X-Bench-Api-Version': version },
    });
}

/** A service over a scripted fetch; records the sleeps between retries. */
function service(responses: (Response | Error)[]): { api: ApiService; calls: string[]; sleeps: number[]; inits: RequestInit[] } {
    const calls: string[] = [];
    const sleeps: number[] = [];
    const inits: RequestInit[] = [];
    const fetch_impl: FetchImpl = (input, init) => {
        calls.push(input);
        inits.push(init ?? {});
        const next = responses.shift();
        if (next === undefined || next instanceof Error) {
            return Promise.reject(next ?? new Error('no scripted response'));
        }
        return Promise.resolve(next);
    };
    const api = new ApiService({ base_url: '/api/v1/', fetch_impl, sleep: ms => { sleeps.push(ms); return Promise.resolve(); } });
    return { api, calls, sleeps, inits };
}

describe('ApiService', () => {
    it('can discover the incompatible API version to report it in the shell', async () => {
        const { api } = service([json_response(200, {
            product: 'smoothie-bench', server_version: '2.0.0', api_version: 2,
            build: { commit: null, profile: 'release' },
            firmware: { revision: 'pin', matches_lock: true },
            features: [],
            gpu: { available: false, adapter: null, backend: null, software_fallback: false },
            is_api_lan_exposed: false,
        }, '2')]);
        const answer = await new SystemService(api).version();
        expect(answer.is_ok && answer.value.api_version).toBe(2);
    });

    it('uses the merge-patch content type for settings', async () => {
        const { api, inits } = service([json_response(400, { code: 'invalid_setting', message: 'Test refusal' })]);
        await new SystemService(api).patch_server_settings({ recorder: { auto_start: true } });
        expect(new Headers(inits[0]?.headers).get('Content-Type')).toBe('application/merge-patch+json');
        expect(inits[0]?.body).toBe('{"recorder":{"auto_start":true}}');
    });

    it('should return the validated snapshot when the state endpoint answers 200', async () => {
        const { api, calls } = service([json_response(200, make_snapshot({ snapshot_id: 7 }))]);
        const result = await api.get_state('mill 1');
        expect(result.is_ok && result.value.snapshot_id).toBe(7);
        expect(calls).toEqual(['/api/v1/sessions/mill%201/state']);
    });

    it('should report response_schema_mismatch when the body does not match the contract', async () => {
        const { api } = service([json_response(200, { snapshot_id: 'seven' })]);
        const result = await api.get_state('m');
        expect(result.is_ok ? null : result.error.code).toBe('response_schema_mismatch');
    });

    it('should retry a GET on 503 with the 200/600/1800 ms schedule and then succeed', async () => {
        const unavailable = { code: 'simulator_unavailable', message: 'x', details: null, request_id: 'r', docs: '' };
        const { api, calls, sleeps } = service([
            json_response(503, unavailable), json_response(503, unavailable),
            json_response(200, { items: [], next_cursor: null }),
        ]);
        const result = await api.list_sessions();
        expect(result.is_ok).toBe(true);
        expect(calls).toHaveLength(3);
        expect(sleeps).toEqual(GET_RETRY_DELAYS_MS.slice(0, 2));
    });

    it('should give up after four GET attempts when the network stays down', async () => {
        const { api, calls } = service([new Error('down'), new Error('down'), new Error('down'), new Error('down')]);
        const spy = vi.spyOn(console, 'error').mockImplementation(() => undefined);
        const result = await api.get_health();
        spy.mockRestore();
        expect(calls).toHaveLength(4);
        expect(result.is_ok ? null : result.error).toMatchObject({ code: 'network_unreachable', is_retryable: true });
    });

    it('should never retry a POST and should map the server error body', async () => {
        const body = { code: 'session_state_conflict', message: 'busy', details: { a: 1 }, request_id: 'r', docs: '' };
        const { api, calls, inits } = service([json_response(503, body)]);
        const result = await api.reset('m', { keep_workpieces: false });
        expect(calls).toHaveLength(1);
        expect(inits[0]?.method).toBe('POST');
        expect(inits[0]?.body).toBe('{"keep_workpieces":false}');
        expect(result.is_ok ? null : result.error).toMatchObject({
            code: 'session_state_conflict', message: 'busy', http_status: 503, is_retryable: true,
        });
    });

    it('should not retry a 404 and should map it without a body to http_404', async () => {
        const { api, calls } = service([new Response('', { status: 404, headers: { 'X-Bench-Api-Version': '1' } })]);
        const result = await api.get_session('missing');
        expect(calls).toHaveLength(1);
        expect(result.is_ok ? null : result.error.code).toBe('http_404');
    });

    it('should refuse an answer from another API version', async () => {
        const { api } = service([json_response(200, { status: 'ok', components: [], version: 'x', uptime_s: 1 }, '2')]);
        const result = await api.get_health();
        expect(result.is_ok ? null : result.error.code).toBe('api_version_mismatch');
    });

    it('requests an inclusive range for a session toolpath and validates sampled coordinates', async () => {
        const points = [{ sim_time_us: 10, position_mm: [1, 2, 3], state: 'rapid' }];
        const { api, calls } = service([json_response(200, { points })]);
        const result = await api.get_path({ session_id: 'machine/#2', from_us: 10, to_us: 20, max_points: 5 });
        expect(calls[0]).toContain('/sessions/machine%2F%232/state/path?from_us=10&to_us=20&max_points=5');
        expect(result.is_ok && result.value.points).toEqual(points);
    });

    it('sends and reads maximum-speed replay without converting it to a number', async () => {
        const state = { mode: 'replay', is_paused: false, speed: 'max', speed_capped: false, sim_time_us: 5,
            max_sim_time_us: 5000, wall_to_sim_ratio: 5, can_step: false, can_seek: true };
        const { api, inits } = service([json_response(200, state)]);
        const result = await api.set_playback('replay', { is_paused: null, speed: 'max' });
        expect(JSON.parse(String(inits[0]?.body)).speed).toBe('max');
        expect(result.is_ok && result.value.speed).toBe('max');
    });

    it('reads timeline counts and held intervals from the session route', async () => {
        const sample = { from_us: 0, to_us: 18, bin_us: 9, bins: [{ steps: 2, records: 3 }, { steps: 3, records: 4 }],
            markers: [{ kind: 'held', sim_time_us: 9, until_us: 11, ref: 'user_pause' }] };
        const { api, calls } = service([json_response(200, sample)]);
        const result = await api.get_playback_density('replay/#1');
        expect(calls[0]).toContain('/sessions/replay%2F%231/playback/density');
        expect(result.is_ok && result.value).toEqual(sample);
    });

    it('should reject a non-positive speed without sending anything', async () => {
        const { api, calls } = service([]);
        const result = await api.set_playback('m', { is_paused: null, speed: -1 });
        expect(calls).toHaveLength(0);
        expect(result.is_ok ? null : result.error.code).toBe('invalid_request');
    });

    it('should send pause as is_paused true and accept the playback state answer', async () => {
        const state = { mode: 'live', is_paused: true, speed: 1, speed_capped: false, sim_time_us: 5,
            max_sim_time_us: 5, wall_to_sim_ratio: 0, can_step: true, can_seek: false };
        const { api, inits } = service([json_response(200, state)]);
        const result = await api.set_playback('m', { is_paused: true, speed: null });
        expect(inits[0]?.body).toBe('{"is_paused":true,"speed":null}');
        expect(result.is_ok && result.value.is_paused).toBe(true);
    });
});
