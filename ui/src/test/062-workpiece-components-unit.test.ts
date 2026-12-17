// External
import { mount } from '@vue/test-utils';
import PrimeVue from 'primevue/config';
import InputNumber from 'primevue/inputnumber';
import { Group, Mesh, MeshBasicMaterial, Vector3 } from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// Ours
import StockForm from '../components/StockForm.vue';
import WorkpiecePanel from '../components/WorkpiecePanel.vue';
import { ESTIMATE_DEBOUNCE_MS, default_form, format_bytes, format_volume, validate_form } from '../format/stock_form';
import type { TileColumn } from '../format/tile_columns';
import { ApiService } from '../services/ApiService';
import type { FetchImpl } from '../services/ApiService';
import { SyncHeightfieldLoader, WorkerHeightfieldLoader } from '../services/heightfields';
import type { HeightfieldRequest, HeightfieldResponse, WorkerLike } from '../services/heightfield_protocol';
import { WebSocketService } from '../services/WebSocketService';
import type { SocketLike } from '../services/WebSocketService';
import { WorkpieceService } from '../services/WorkpieceService';
import { make_palette, surface_color } from '../three/tile_surface';
import { TileMesh } from '../three/heightfield_mesh';
import { MachineView } from '../three/MachineView';
import { NO_NEIGHBORS } from '../three/tile_seams';
import { WorkpieceView, material_color } from '../three/WorkpieceView';
import { RoomParts } from '../three/workshop/room_parts';
import { MILL_DEFINITION, make_sbhf, make_summary } from './fixtures';

/** SYNTHETIC column of `width` x `height` samples all at `top`. */
function column(u: number, v: number, top: number, width = 2, height = 2): TileColumn {
    return {
        u, v, width, height, pitch_mm: 1, origin_x_mm: u * width, origin_y_mm: v * height,
        top: new Float32Array(width * height).fill(top), bottom: new Float32Array(width * height).fill(0), version: 1,
    };
}

describe('stock form validation', () => {
    it('should accept the default box and build the request with the default material and pitch', () => {
        const result = validate_form(default_form());
        expect(result.is_valid).toBe(true);
        expect(result.create).toMatchObject({
            id: 'wp_main', material: 'aluminium_6061', pitch_mm: 0.1, shape: { kind: 'box', size_mm: [100, 100, 20] },
            origin_in_machine_mm: [0, 0, 0], resolution_mode: 'inherit',
        });
    });

    it('should reject a pitch outside 0.01 to 1.0, a non-positive size, a bad id and an empty field', () => {
        const form = default_form();
        form.pitch_mm = 0.005;
        expect(validate_form(form).errors.pitch).toBeDefined();
        form.pitch_mm = 1.5;
        expect(validate_form(form).is_valid).toBe(false);
        form.pitch_mm = 0.01;
        expect(validate_form(form).is_valid).toBe(true);
        form.pitch_mm = 1.0;
        expect(validate_form(form).is_valid).toBe(true);
        form.size_mm = [100, 0, 20];
        expect(validate_form(form).errors.size).toBeDefined();
        form.size_mm = [100, null, 20];
        expect(validate_form(form).is_valid).toBe(false);
        form.size_mm = [1, 1, 1];
        form.id = 'bad id';
        expect(validate_form(form).errors.id).toBeDefined();
        form.id = 'wp_ok';
        form.origin_mm = [0, null, 0];
        expect(validate_form(form).errors.origin).toBeDefined();
    });

    it('should validate cylinders and empty lattices', () => {
        const form = default_form();
        form.kind = 'cylinder';
        form.diameter_mm = 30;
        form.length_mm = 80;
        form.axis = 'x';
        expect(validate_form(form).create?.shape).toEqual({ kind: 'cylinder', diameter_mm: 30, length_mm: 80, axis: 'x' });
        form.axis = 'w';
        expect(validate_form(form).errors.axis).toBeDefined();
        form.axis = 'z';
        form.diameter_mm = -1;
        expect(validate_form(form).errors.diameter).toBeDefined();
        const empty = default_form();
        empty.kind = 'empty';
        expect(validate_form(empty).create?.shape).toEqual({ kind: 'empty', size_mm: [100, 100, 20] });
    });

    it('should format bytes and volumes', () => {
        expect(format_bytes(512)).toBe('512 B');
        expect(format_bytes(3 * 1024 * 1024)).toBe('3.0 MiB');
        expect(format_volume(12.34)).toBe('12.3 mm³');
        expect(format_volume(2500)).toBe('2.50 cm³');
    });
});

describe('stock form and workpiece panel', () => {
    beforeEach(() => vi.useFakeTimers());
    afterEach(() => vi.useRealTimers());

    const dialog_props = { estimate: null, is_estimating: false, is_busy: false, problem: null };
    const global = { plugins: [PrimeVue], stubs: { StockDialog: true } };

    it('should emit a debounced draft for the estimate and submit the validated request', async () => {
        const wrapper = mount(StockForm, { props: dialog_props, global });
        expect(wrapper.emitted('draft')).toBeUndefined();
        vi.advanceTimersByTime(ESTIMATE_DEBOUNCE_MS + 1);
        expect(wrapper.emitted('draft')).toHaveLength(1);
        await wrapper.find('form').trigger('submit');
        const submitted = wrapper.emitted('submit');
        expect(submitted).toHaveLength(1);
        expect(submitted?.[0]?.[0]).toMatchObject({ pitch_mm: 0.1, material: 'aluminium_6061' });
        wrapper.unmount();
    });

    it('should show a pitch error, disable Create and send no draft while the pitch is out of range', async () => {
        const wrapper = mount(StockForm, { props: dialog_props, global });
        vi.advanceTimersByTime(ESTIMATE_DEBOUNCE_MS + 1);
        const pitch = wrapper.findAllComponents(InputNumber).find(field => field.attributes('data-testid') === 'stock-pitch');
        pitch?.vm.$emit('update:modelValue', 5);
        await wrapper.vm.$nextTick();
        expect(wrapper.find('[data-testid="error-pitch"]').exists()).toBe(true);
        expect(wrapper.find('[data-testid="stock-submit"]').attributes('disabled')).toBeDefined();
        vi.advanceTimersByTime(ESTIMATE_DEBOUNCE_MS + 1);
        expect(wrapper.emitted('draft')).toHaveLength(1);
        wrapper.unmount();
    });

    it('should show the estimate and its warnings', () => {
        const estimate = {
            cells: 1000, rays_total: 3000, full_resolution_bytes: 2 * 1024 * 1024, optimized_estimate_bytes: 1024 * 1024,
            fits_budget_full: false, warnings: ['very fine pitch'], suggested_pitch_mm: 0.2,
        };
        const wrapper = mount(StockForm, { props: { ...dialog_props, estimate }, global });
        expect(wrapper.find('[data-testid="stock-estimate"]').text()).toContain('2.0 MiB at full resolution');
        expect(wrapper.find('[data-testid="stock-warnings"]').text()).toContain('very fine pitch');
        expect(wrapper.find('[data-testid="stock-warnings"]').text()).toContain('0.2 mm');
        wrapper.unmount();
    });

    it('should show the status line, emit reset and ask for a second click before delete', async () => {
        const urls = { stl: '/x/export?format=stl', sbwp: '/x/export?format=sbwp', heightmap_png: null };
        const wrapper = mount(WorkpiecePanel, {
            props: {
                summary: make_summary({ volume_mm3: 2500, removed_mm3: 12.34, version: 42, tile_count_allocated: 3, memory_bytes: 3 * 1024 * 1024 }),
                estimate: null, is_estimating: false, is_busy: false, problem: null, export_urls: urls,
            },
            global: { plugins: [PrimeVue], stubs: { StockDialog: true } },
        });
        expect(wrapper.find('[data-testid="wp-volume"]').text()).toContain('2.50 cm³');
        expect(wrapper.find('[data-testid="wp-removed"]').text()).toContain('12.3 mm³');
        expect(wrapper.find('[data-testid="wp-version"]').text()).toContain('42');
        expect(wrapper.find('[data-testid="wp-tiles"]').text()).toContain('3 tiles, 3.0 MiB');
        expect(wrapper.find('[data-testid="export-stl"]').attributes('href')).toBe('/x/export?format=stl');
        expect(wrapper.find('[data-testid="export-heightmap_png"]').exists()).toBe(false);
        await wrapper.find('[data-testid="wp-reset"]').trigger('click');
        expect(wrapper.emitted('reset')).toHaveLength(1);
        await wrapper.find('[data-testid="wp-delete"]').trigger('click');
        expect(wrapper.emitted('remove')).toBeUndefined();
        await wrapper.find('[data-testid="wp-delete-confirm"]').trigger('click');
        expect(wrapper.emitted('remove')).toHaveLength(1);
    });

    it('should offer New stock only without a workpiece', () => {
        const wrapper = mount(WorkpiecePanel, {
            props: {
                summary: null, estimate: null, is_estimating: false, is_busy: false,
                problem: { code: 'x', message: 'refused' }, export_urls: { stl: null, sbwp: null, heightmap_png: null },
            },
            global: { plugins: [PrimeVue], stubs: { StockDialog: true } },
        });
        expect(wrapper.find('[data-testid="wp-new"]').exists()).toBe(true);
        expect(wrapper.find('[data-testid="wp-reset"]').exists()).toBe(false);
        expect(wrapper.find('[data-testid="wp-problem"]').text()).toBe('refused');
    });
});

describe('three.js workpiece view', () => {
    it('should build a top surface and a skirt, reuse the buffers on update and skip no-material samples', () => {
        const mesh = new TileMesh(new MeshBasicMaterial());
        mesh.update(column(0, 0, 3), NO_NEIGHBORS, -5);
        // a 2 x 2 tile alone has one complete cell: 2 top triangles, 4 skirt quads = 8 triangles
        expect(mesh.top.drawRange.count / 3).toBe(2);
        expect(mesh.walls.drawRange.count / 3).toBe(8);
        expect(mesh.group.children.map(child => child.visible)).toEqual([true, true, false]);
        mesh.top.computeBoundingBox();
        expect(mesh.top.boundingBox?.max.toArray().every(Number.isFinite)).toBe(true);
        const positions = mesh.top.getAttribute('position').array;
        const first = positions[2];
        expect(first).toBe(3);
        const skirt = mesh.walls.getAttribute('position').array;
        expect(Math.min(...Array.from(skirt).filter((_, i) => i % 3 === 2).slice(0, 16))).toBe(-5);
        const changed = column(0, 0, 1);
        mesh.update(changed, NO_NEIGHBORS, -5);
        expect(mesh.top.getAttribute('position').array).toBe(positions);
        expect(mesh.top.getAttribute('position').array[2]).toBe(1);
        const holed = column(0, 0, 1);
        holed.top[3] = Number.NaN;
        mesh.update(holed, NO_NEIGHBORS, -5);
        expect(mesh.top.drawRange.count).toBe(0);
        expect(mesh.group.children.map(child => child.visible)).toEqual([false, false, false]);
        // no walls left: the bounding spheres are still finite (Three.js would compute NaN from empty buffers)
        for (const geometry of [mesh.top, mesh.walls]) {
            expect(Number.isFinite(geometry.boundingSphere?.radius)).toBe(true);
            expect(geometry.boundingSphere?.center.toArray().every(Number.isFinite)).toBe(true);
        }
        mesh.dispose();
    });

    it('should join neighbouring tiles without a seam and dispose geometries on clear', () => {
        const view = new WorkpieceView();
        view.set_layout(make_summary({ bounds_min_mm: [0, 0, -5] }), [10, 20, 30]);
        expect(view.root.position.toArray()).toEqual([10, 20, 30]);
        view.apply({ is_cleared: false, columns: new Map([['0/0', column(0, 0, 3)]]) });
        const alone = view.root.children[0]!.children[0] as Mesh;
        expect(alone.geometry.drawRange.count / 3).toBe(2);
        view.apply({ is_cleared: false, columns: new Map([['1/0', column(1, 0, 3)]]) });
        // the first tile now borrows the first column of its right neighbour: one more cell (two triangles per cell)
        expect(alone.geometry.drawRange.count / 3).toBe(4);
        expect(view.tile_count).toBe(2);
        let disposed = 0;
        alone.geometry.addEventListener('dispose', () => { disposed += 1; });
        view.apply({ is_cleared: true, columns: new Map() });
        expect(disposed).toBe(1);
        expect(view.tile_count).toBe(0);
        view.dispose();
    });

    it('should hang the workpiece on the part frame so it moves with the table', () => {
        const machine = new MachineView(MILL_DEFINITION);
        const view = new WorkpieceView();
        machine.part_frame.add(view.root);
        view.set_layout(make_summary({ origin_in_machine_mm: [150, -156, 4] }), [150, -156, 4]);
        expect(machine.part_frame.parent?.name).toBe('link:y_carriage');
        machine.update([120, 0, 0]); // joint order: y, x, z
        machine.root.updateMatrixWorld(true);
        // y_carriage moved 120 along Y, the table mount is 100 below it, the stock corner is at its origin
        expect(view.root.getWorldPosition(new Vector3()).toArray()).toEqual([150, -36, -96]);
        machine.dispose();
        view.dispose();
    });

    it('should release a hidden blank when it leaves the machine before the next snapshot', () => {
        const group = new Group();
        const blank = new Mesh();
        blank.name = 'visual:stock';
        group.add(blank);
        const parts = new RoomParts(new Map([['wood', group]]));
        parts.empty('mill', 'wood');
        parts.reconcile_mounts(() => 'mill');
        expect(blank.visible).toBe(false);
        parts.reconcile_mounts(() => null);
        expect(blank.visible).toBe(true);
        parts.dispose();
    });

    it('should expose lighter fibres below the original face of oak', () => {
        const oak = material_color(['hardwood_oak']);
        expect(oak).toBe(0xc59a63);
        const palette = make_palette([], oak);
        palette.wood_top = 20;
        expect(surface_color(palette, 0, 19.7).g).toBeGreaterThan(surface_color(palette, 0, 20).g);
        expect(surface_color(palette, 0, 20).getHex()).toBe(oak);
    });

    it('should colour the stock by material', () => {
        expect(material_color(['aluminium_6061'])).toBe(0xb8c0c8);
        expect(material_color(['unobtainium'])).toBe(0xa9b4bf);
        expect(material_color([])).toBe(0xa9b4bf);
    });
});

describe('workpiece services', () => {
    /** A service over a scripted fetch that records URLs and methods. */
    function api_with(responses: Response[]): { api: ApiService; calls: string[] } {
        const calls: string[] = [];
        const fetch_impl: FetchImpl = (input, init) => {
            calls.push(`${init?.method ?? 'GET'} ${input}`);
            return Promise.resolve(responses.shift() ?? new Response('{}', { status: 500 }));
        };
        return { api: new ApiService({ base_url: '/api/v1', fetch_impl, sleep: () => Promise.resolve() }), calls };
    }

    it('should build the tile, journal and export routes and refuse non-Z tiles', async () => {
        const { api, calls } = api_with([
            new Response(JSON.stringify({ workpiece_id: 'wp', epoch: 1, since: 4, version: 5, is_complete: true, reason: null, changes: [] }), { status: 200 }),
            new Response(null, { status: 204 }),
        ]);
        const service = new WorkpieceService(api);
        expect(service.heightfield_path('s 1', 'wp', 'z/0/3/17/0')).toBe('/sessions/s%201/workpieces/wp/tiles/z/0/3/17/0/heightfield');
        expect(service.heightfield_path('s', 'wp', 'z/-4/3/17/0')).toBe('/sessions/s/workpieces/wp/tiles/z/-4/3/17/0/heightfield');
        expect(service.heightfield_path('s', 'wp', 'z/4/-3/17/0')).toBeNull();
        expect(service.heightfield_path('s', 'wp', 'x/0/3/17/0')).toBeNull();
        expect(service.heightfield_path('s', 'wp', 'z/0/3/../0')).toBeNull();
        expect((await service.get_heightfield('s', 'wp', 'x/0/0/0/0')).is_ok).toBe(false);
        expect((await service.get_journal('s', 'wp', 4, 100)).is_ok).toBe(true);
        expect((await service.remove('s', 'wp')).is_ok).toBe(true);
        expect(calls).toEqual(['GET /api/v1/sessions/s/workpieces/wp/journal?since=4&limit=100', 'DELETE /api/v1/sessions/s/workpieces/wp']);
        expect(service.export_url('s', 'wp', 'stl')).toBe('/api/v1/sessions/s/workpieces/wp/export?format=stl');
    });

    it('should decode a heightfield inline and keep the ETag', async () => {
        const body = make_sbhf({ width: 2, height: 1, top: [1, 2] });
        const { api } = api_with([new Response(body, { status: 200, headers: { ETag: '"e1-v7-l0"' } })]);
        const result = await new SyncHeightfieldLoader(api).load('/sessions/s/workpieces/wp/tiles/z/0/0/0/0/heightfield');
        expect(result.is_ok && [...result.value.top]).toEqual([1, 2]);
        expect(result.is_ok && result.value.etag).toBe('"e1-v7-l0"');
        const { api: broken } = api_with([new Response(new ArrayBuffer(8), { status: 200 })]);
        const failed = await new SyncHeightfieldLoader(broken).load('/x');
        expect(failed.is_ok ? null : failed.error.code).toBe('heightfield_bad_magic');
    });

    it('should round-trip a request through the worker loader and fail pending loads on dispose', async () => {
        const posted: HeightfieldRequest[] = [];
        const worker: WorkerLike = {
            onmessage: null, onerror: null, terminate: () => undefined,
            postMessage: request => { posted.push(request); },
        };
        const loader = new WorkerHeightfieldLoader(worker, path => `/api/v1${path}`);
        const first = loader.load('/a');
        const second = loader.load('/b');
        expect(posted.map(request => request.url)).toEqual(['/api/v1/a', '/api/v1/b']);
        const tile = {
            width: 1, height: 1, level: 0, epoch: 1, version: 1, pitch_mm: 1, origin_x_mm: 0, origin_y_mm: 0,
            top: Float32Array.from([2]), bottom: Float32Array.from([0]), etag: null,
        };
        worker.onmessage?.({ data: { id: posted[0]!.id, is_ok: true, tile } satisfies HeightfieldResponse } as MessageEvent<HeightfieldResponse>);
        expect((await first).is_ok).toBe(true);
        const cached = { ...tile, etag: '"e1-v1-l0-hf"' };
        const unchanged = loader.load('/a', cached);
        expect(posted[2]?.if_none_match).toBe(cached.etag);
        worker.onmessage?.({ data: { id: posted[2]!.id, is_ok: true, is_unchanged: true } satisfies HeightfieldResponse } as MessageEvent<HeightfieldResponse>);
        const reused = await unchanged;
        expect(reused.is_ok && reused.value).toBe(cached);
        loader.dispose();
        const failed = await second;
        expect(failed.is_ok ? null : failed.error.code).toBe('aborted');
    });
});

describe('WebSocket workpiece_changes routing', () => {
    it('should deliver a workpiece_changes message only to its own subscription', async () => {
        const sent: unknown[] = [];
        const socket: SocketLike = {
            readyState: 1, onopen: null, onmessage: null, onclose: null, onerror: null,
            send: data => { sent.push(JSON.parse(data)); }, close: () => undefined,
        };
        const service = new WebSocketService({ url: 'ws://x', socket_factory: () => socket, request_frame: queueMicrotask });
        service.connect();
        const received: number[] = [];
        service.subscribe({ kind: 'workpiece_changes', session_id: 's', workpiece_id: 'a', since: null }, {
            on_workpiece_changes: message => received.push(message.changes.length),
        });
        service.subscribe({ kind: 'workpiece_changes', session_id: 's', workpiece_id: 'b', since: null }, {
            on_workpiece_changes: () => received.push(-1),
        });
        const deliver = (value: unknown): void => socket.onmessage?.({ data: JSON.stringify(value) } as MessageEvent);
        deliver({ type: 'welcome', connection_id: 'c', api_version: 1, server_time: '' });
        // Subscriptions are acknowledged, then messages are routed by subscription id.
        for (const message of sent as { type: string; id: string; topics: { workpiece_id: string }[] }[]) {
            if (message.type === 'subscribe') {
                deliver({ type: 'subscribed', id: message.id, subscription_id: `sub-${message.topics[0]!.workpiece_id}` });
            }
        }
        deliver({
            type: 'workpiece_changes', subscription_id: 'sub-a', seq: 1, session_id: 's', workpiece_id: 'a', epoch: 1,
            changes: [{ version: 1, kind: 'edit', tiles: ['z/0/0/0/0'], source: 'milling', sim_time_us: 0 }],
        });
        await Promise.resolve();
        expect(received).toEqual([1]);
        expect(sent).toContainEqual(expect.objectContaining({ type: 'subscribe', topics: [expect.objectContaining({ kind: 'workpiece_changes' })] }));
        service.disconnect();
    });
});
