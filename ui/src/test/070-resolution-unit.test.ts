// External
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import PrimeVue from 'primevue/config';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createMemoryHistory, createRouter } from 'vue-router';

// Ours
import type { FlowStatus, ViewCamera, ViewHint } from '@shared-types/generated';
import FlowBanner from '../components/FlowBanner.vue';
import ResolutionPill from '../components/ResolutionPill.vue';
import { combine_layers } from '../format/tile_columns';
import { ApiService } from '../services/ApiService';
import type { FetchImpl } from '../services/ApiService';
import type { LoadedTile } from '../services/heightfield_protocol';
import { ResolutionService } from '../services/ResolutionService';
import { is_flow_status, is_resolution_stats, is_server_message } from '../services/guards';
import { ViewService, camera_changed } from '../services/ViewService';
import type { TimerApi } from '../services/WebSocketService';
import {
    QUALITY_PRESETS,
    SLIDER_SAVE_DELAY_MS,
    is_resolution_preferences,
    quality_of,
    serialize_preferences,
    use_resolution_store,
} from '../stores/resolution';
import { use_machine_store } from '../stores/machine';
import { make_flow, make_resolution_stats, make_snapshot } from './fixtures';

/** A fake clock driving `TimerApi` by hand. */
class FakeTimers implements TimerApi {
    public now_ms = 1000;
    private queue: { at: number; callback: () => void; id: number }[] = [];
    private next = 1;
    public set_timeout(callback: () => void, ms: number): unknown {
        const id = this.next;
        this.next += 1;
        this.queue.push({ at: this.now_ms + ms, callback, id });
        return id;
    }
    public clear_timeout(handle: unknown): void {
        this.queue = this.queue.filter(entry => entry.id !== handle);
    }
    public now(): number {
        return this.now_ms;
    }
    public random(): number {
        return 0.5;
    }
    /** Advances the clock, running due callbacks in order. */
    public advance(ms: number): void {
        const end = this.now_ms + ms;
        for (;;) {
            this.queue.sort((a, b) => a.at - b.at);
            const due = this.queue[0];
            if (due === undefined || due.at > end) {
                break;
            }
            this.queue.shift();
            this.now_ms = due.at;
            due.callback();
        }
        this.now_ms = end;
    }
}

/** SYNTHETIC perspective camera at `x` looking at the origin. */
function camera(x: number, fov = 45): ViewCamera {
    return { kind: 'perspective', position: [x, -200, 200], target: [0, 0, 0], up: [0, 0, 1], fov_y_deg: fov };
}

const VIEWPORT = { width: 800, height: 600 };

describe('view hint service', () => {
    let timers: FakeTimers;
    let sent: { session_id: string; hint: ViewHint }[];
    let service: ViewService;
    beforeEach(() => {
        timers = new FakeTimers();
        sent = [];
        service = new ViewService({
            sink: { send_view_hint: (session_id, hint) => sent.push({ session_id, hint }) }, client_id: 'ui_1', timers,
        });
    });

    it('should send the first camera at once with seq 1', () => {
        service.submit_camera('s1', camera(0), VIEWPORT, 'machine');
        expect(sent).toHaveLength(1);
        expect(sent[0]?.hint).toMatchObject({ client_id: 'ui_1', seq: 1, frame: 'machine', viewport_px: VIEWPORT });
    });

    it('should ignore moves below 0.5% of the viewing distance and turns below 0.5 degrees', () => {
        service.submit_camera('s1', camera(0), VIEWPORT, 'machine');
        timers.advance(500);
        service.submit_camera('s1', camera(0.5), VIEWPORT, 'machine');
        timers.advance(500);
        expect(sent).toHaveLength(1);
        service.submit_camera('s1', camera(5), VIEWPORT, 'machine');
        expect(sent).toHaveLength(2);
    });

    it('renews a stationary view while visible and lets it expire after leaving', () => {
        const look = () => service.submit_camera('s1', camera(0), VIEWPORT, 'machine');
        look();
        timers.advance(4999);
        look();
        expect(sent).toHaveLength(1);
        timers.advance(1);
        look();
        expect(sent[1]?.hint.seq).toBe(2);
        service.dispose();
        timers.advance(15000);
        expect(sent).toHaveLength(2);
    });

    it('should send at most 10 hints per second and the final pose within 100 ms', () => {
        for (let i = 1; i <= 20; i += 1) {
            service.submit_camera('s1', camera(i * 10), VIEWPORT, 'machine');
            timers.advance(10);
        }
        // 200 ms of interaction: the first at once, then one per 100 ms.
        expect(sent.length).toBeLessThanOrEqual(3);
        timers.advance(100);
        const last = sent[sent.length - 1]?.hint;
        expect(last?.camera).toMatchObject({ position: [200, -200, 200] });
        const seqs = sent.map(entry => entry.hint.seq);
        expect(seqs).toEqual([...seqs].sort((a, b) => a - b));
    });

    it('should not send for a zero-size viewport', () => {
        service.submit_camera('s1', camera(0), { width: 0, height: 600 }, 'machine');
        expect(sent).toHaveLength(0);
    });

    it('should treat a viewport, zoom or kind change as a change', () => {
        const base: ViewHint = { client_id: 'a', camera: camera(0), viewport_px: VIEWPORT, frame: 'machine', focus_point: null, seq: 1 };
        expect(camera_changed(base, { ...base, viewport_px: { width: 801, height: 600 } })).toBe(true);
        expect(camera_changed(base, { ...base, camera: camera(0, 40) })).toBe(true);
        expect(camera_changed(base, { ...base, camera: { ...camera(0), kind: 'orthographic', height_mm: 100 } as ViewCamera })).toBe(true);
        expect(camera_changed(base, { ...base })).toBe(false);
    });
});

describe('resolution guards and service', () => {
    it('should accept the fixture statistics and flow, and the resolution server message', () => {
        const stats = make_resolution_stats();
        expect(is_resolution_stats(stats)).toBe(true);
        expect(is_flow_status(make_flow('held'))).toBe(true);
        expect(is_resolution_stats({ ...stats, policy: null })).toBe(false);
        expect(is_server_message({ type: 'resolution', subscription_id: 'c1s1', seq: 1, session_id: 's1', flow: make_flow('running'), stats })).toBe(true);
    });

    it('should PUT a partial policy and POST the flow commands', async () => {
        const calls: { url: string; init?: RequestInit }[] = [];
        const fetch_impl: FetchImpl = (url, init) => {
            calls.push({ url, init });
            const body = url.endsWith('/flow') ? make_flow('running') : make_resolution_stats();
            return Promise.resolve(new Response(JSON.stringify(body), { status: 200, headers: { 'Content-Type': 'application/json' } }));
        };
        const service = new ResolutionService(new ApiService({ base_url: '/api/v1', fetch_impl }));
        const put = await service.set_policy('s 1', 'wp', { mode: 'full' });
        expect(put.is_ok).toBe(true);
        expect(calls[0]?.url).toBe('/api/v1/sessions/s%201/workpieces/wp/resolution');
        expect(calls[0]?.init?.method).toBe('PUT');
        expect(JSON.parse(String(calls[0]?.init?.body))).toEqual({ mode: 'full' });
        const resume = await service.resume_now('s1');
        expect(resume.is_ok).toBe(true);
        expect(JSON.parse(String(calls[1]?.init?.body))).toEqual({ action: 'resume_now' });
    });
});

describe('resolution store', () => {
    beforeEach(() => {
        setActivePinia(createPinia());
        vi.useRealTimers();
    });

    it('should derive mode, quality, memory and flow from the snapshot', () => {
        const machine = use_machine_store();
        machine.snapshot = make_snapshot({ resolution: make_resolution_stats(), flow: make_flow('held') });
        const store = use_resolution_store();
        expect(store.mode).toBe('optimized');
        expect(store.quality).toBe('balanced');
        expect(store.is_held).toBe(true);
        expect(store.histogram.map(bar => bar.level)).toEqual([0, 4]);
        expect(store.memory_ratio).toBeCloseTo(0.5);
    });

    it('should map quality values to the nearest preset and round-trip preferences', () => {
        expect(quality_of(QUALITY_PRESETS.sharp)).toBe('sharp');
        expect(quality_of(2.8)).toBe('draft');
        const prefs = serialize_preferences({ show_resolution_map: true });
        expect(is_resolution_preferences(JSON.parse(JSON.stringify(prefs)))).toBe(true);
        expect(is_resolution_preferences({})).toBe(false);
    });

    it('should send the budget once, 600 ms after the last slider move', async () => {
        vi.useFakeTimers();
        const machine = use_machine_store();
        machine.snapshot = make_snapshot({ resolution: make_resolution_stats(), flow: make_flow('running') });
        const set_policy = vi.fn(() => Promise.resolve({ is_ok: true as const, value: make_resolution_stats() }));
        const store = use_resolution_store();
        store.bind({ set_policy } as unknown as ResolutionService, 's1');
        store.set_memory_budget_debounced(256);
        vi.advanceTimersByTime(300);
        store.set_memory_budget_debounced(512);
        vi.advanceTimersByTime(SLIDER_SAVE_DELAY_MS - 1);
        expect(set_policy).not.toHaveBeenCalled();
        vi.advanceTimersByTime(1);
        await Promise.resolve();
        expect(set_policy).toHaveBeenCalledTimes(1);
        expect(set_policy).toHaveBeenCalledWith('s1', 'wp_main', { memory_budget_mb: 512 });
        vi.useRealTimers();
    });
});

describe('flow banner', () => {
    /** Mounts the banner for a flow. */
    function banner(flow: FlowStatus) {
        return mount(FlowBanner, { props: { flow }, global: { plugins: [PrimeVue] } });
    }

    it('should stay hidden while running and throttled', () => {
        expect(banner(make_flow('running')).find('[data-testid="flow-banner"]').exists()).toBe(false);
        expect(banner(make_flow('throttled')).find('[data-testid="flow-banner"]').exists()).toBe(false);
    });

    it('should explain a Held cause in a live region and offer its suggestions', async () => {
        const wrapper = banner(make_flow('held', 'memory_budget', ['raise_memory_budget', 'switch_to_optimized']));
        const root = wrapper.get('[data-testid="flow-banner"]');
        expect(root.attributes('role')).toBe('status');
        expect(wrapper.get('[data-testid="flow-banner-cause"]').text()).toContain('memory');
        await wrapper.get('[data-testid="flow-action-switch_to_optimized"]').trigger('click');
        expect(wrapper.emitted('action')?.[0]).toEqual(['switch_to_optimized']);
    });

    it('should show no actions while the simulator restarts and the first-grant title before any grant', () => {
        const recovering = banner(make_flow('held', 'simulator_recovering', ['resume_now']));
        expect(recovering.findAll('[data-testid^="flow-action-"]')).toHaveLength(0);
        expect(recovering.text()).toContain('restarting');
        const first = banner({ ...make_flow('held', 'queue_high_water', []), first_grant_sent: false });
        expect(first.get('[data-testid="flow-banner-title"]').text()).toBe('Waiting for first grant');
    });

    it('should summarise repeated holds', () => {
        const wrapper = banner({ ...make_flow('held', 'simulation_lag', []), held_entries_last_minute: 12 });
        expect(wrapper.find('[data-testid="flow-banner-repeated"]').exists()).toBe(true);
    });

    it('links the blocking board and machine to their repair pages before any grant', async () => {
        const page = { template: '<div />' };
        const router = createRouter({
            history: createMemoryHistory(),
            routes: [
                { path: '/', component: page },
                { name: 'board_detail', path: '/boards/:board_id', component: page },
                { path: '/configuration/compatibility', component: page },
            ],
        });
        await router.push('/');
        const with_finding = (flow: FlowStatus) => mount(FlowBanner, {
            props: {
                flow,
                machine_id: 'mill_3axis_300',
                warnings: [{
                    code: 'session.config_incompatible', severity: 'problem', subject: 'board0',
                    message: 'CFG_E020: Probe pin does not match',
                }],
            },
            global: { plugins: [PrimeVue, router] },
        });
        const wrapper = with_finding({ ...make_flow('held', 'compatibility_blocked', ['resume_now']), first_grant_sent: false });
        expect(wrapper.text()).toContain('CFG_E020: Probe pin does not match');
        expect(wrapper.findAll('a').map(link => link.attributes('href'))).toEqual([
            '/boards/board0?tab=config',
            '/configuration/compatibility?machine=mill_3axis_300',
        ]);
        expect(wrapper.find('[data-testid="flow-action-resume_now"]').exists()).toBe(false);
        const running = with_finding(make_flow('running'));
        const advisory = running.get('[data-testid="compatibility-banner"]');
        expect(advisory.text()).toContain('CFG_E020: Probe pin does not match');
        expect(advisory.findAll('a')).toHaveLength(2);
        expect(running.find('[data-testid="flow-banner"]').exists()).toBe(false);
        const held = with_finding(make_flow('held', 'memory_budget'));
        expect(held.find('[data-testid="compatibility-banner"]').exists()).toBe(true);
        expect(held.get('[data-testid="flow-banner-cause"]').text()).toContain('memory');
    });
});

describe('resolution pill', () => {
    it('should be a labelled button showing mode, memory, queue and flow', () => {
        const wrapper = mount(ResolutionPill, {
            props: {
                mode: 'full', quality: 'balanced', memory_mb: 120, memory_budget_mb: 1024, refine_queue: 3, flow_state: 'throttled',
                pitch_mm: 0.1, histogram: [{ level: 0, count: 10 }], pins: [], stock: null, show_resolution_map: false, saving: false,
            },
            global: { plugins: [PrimeVue] },
        });
        const button = wrapper.get('[data-testid="resolution-pill"]');
        expect(button.element.tagName).toBe('BUTTON');
        expect(button.attributes('aria-label')).toContain('Full');
        expect(wrapper.get('[data-testid="resolution-memory"]').text()).toBe('120 / 1024 MB');
        expect(wrapper.get('[data-testid="resolution-queue"]').text()).toContain('3');
        expect(wrapper.get('[data-testid="resolution-flow"]').text()).toBe('Slowed');
    });
});

describe('mixed-level tile columns', () => {
    it('should upsample a coarser layer onto the finest layer of the column', () => {
        const fine: LoadedTile = {
            width: 4, height: 4, pitch_mm: 0.5, origin_x_mm: 0, origin_y_mm: 0, epoch: 1, version: 2, level: 0, etag: null,
            top: new Float32Array(16).fill(Number.NaN), bottom: new Float32Array(16).fill(Number.NaN),
        };
        const coarse: LoadedTile = {
            width: 2, height: 2, pitch_mm: 1, origin_x_mm: 0, origin_y_mm: 0, epoch: 1, version: 3, level: 1, etag: null,
            top: Float32Array.from([1, 2, 3, 4]), bottom: Float32Array.from([0, 0, 0, 0]),
        };
        const column = combine_layers(0, 0, [coarse, fine]);
        expect(column?.width).toBe(4);
        expect(column?.pitch_mm).toBe(0.5);
        expect(column?.version).toBe(3);
        expect(Array.from(column?.top ?? [])).toEqual([1, 1, 2, 2, 1, 1, 2, 2, 3, 3, 4, 4, 3, 3, 4, 4]);
    });
});
