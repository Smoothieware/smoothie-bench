// External
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';

// Ours
import type { InspectionSection, PartTracePage, PartTraceRecord, WarningJournal } from '@shared-types/generated';
import { SbibError, decode_sbib } from '../format/sbib';
import { decode_material_ids, is_inspection_section, is_part_trace_page } from '../services/inspection_guards';
import {
    axis_of_normal, create_part_inspection, merge_collisions, merge_trace, record_speed_mm_min, trace_breaks,
} from '../workshop/use_part_inspection';
import type { Clock, InspectionPort, InspectionPresentation } from '../workshop/use_part_inspection';
import { inspection_readout, collision_text } from '../workshop/room_inspection';
import { cap_matches, section_pixels, speed_color } from '../three/workshop/part_inspection';
import { closest_on_axis } from '../three/workshop/inspection_hands';
import { span_text } from '../three/workshop/surface_calipers';
import { ok, fail } from '../services/result';
import { make_summary } from './fixtures';

/** SYNTHETIC SBIB body: one triangle, odd metadata length, optional tampering. */
function sbib(options: { meta?: string; extra?: number; index?: number; nan?: boolean } = {}): ArrayBuffer {
    const meta = new TextEncoder().encode(options.meta ?? '{"vertex_count":3,"index_count":3,"x":1 }');
    const size = 12 + meta.length + 3 * 25 + 3 * 4 + (options.extra ?? 0);
    const view = new DataView(new ArrayBuffer(size));
    [...'SBIB'].forEach((c, i) => view.setUint8(i, c.charCodeAt(0)));
    view.setUint32(4, 1, true);
    view.setUint32(8, meta.length, true);
    meta.forEach((b, i) => view.setUint8(12 + i, b));
    let at = 12 + meta.length;
    const positions = [0, 0, 0, 1, 0, 0, 0, 1, 0];
    for (const value of positions) { view.setFloat32(at, value, true); at += 4; }
    for (let i = 0; i < 9; i += 1) { view.setFloat32(at, options.nan && i === 4 ? NaN : i % 3 === 2 ? 1 : 0, true); at += 4; }
    for (let i = 0; i < 3; i += 1) view.setUint8(at++, 7);
    for (const value of [0, 1, options.index ?? 2]) { view.setUint32(at, value, true); at += 4; }
    return view.buffer;
}

/** SYNTHETIC section answer. */
function section(coordinate: number, ids: number[] = [1, 0, 1, 1], quality = 'settled'): InspectionSection {
    return {
        piece_id: 'wp_main', generation: 1, epoch: 1, version: 3, axis: 'z', source: 'current', quality, exact: true,
        coordinate_mm: coordinate, reset_op: '0', cutoff_op: '12', u_axis: [1, 0, 0], v_axis: [0, 1, 0],
        first_center_mm: [0.05, 0.05, coordinate], step_u_mm: [0.1, 0, 0], step_v_mm: [0, 0.1, 0], spacing_mm: 0.1, stride: 1,
        width: 2, height: 2, material_ids_b64: btoa(String.fromCharCode(...ids)), empty: false,
        bounds_min_mm: [0, 0, 0], bounds_max_mm: [10, 10, 5],
    } as InspectionSection;
}

function record(sequence: number, t0: number, t1: number, from: [number, number, number], to: [number, number, number], category = 'cutting'): PartTraceRecord {
    return { sequence, segment_id: sequence, t0_us: t0, t1_us: t1, from_mm: from, to_mm: to, category, dwell: false } as PartTraceRecord;
}

/** Manual clock: timers fire only when advanced. */
function manual_clock() {
    let now = 0;
    const timers = new Map<number, { at: number; run: () => void }>();
    let next = 1;
    const clock: Clock = {
        set: (run, ms) => { const id = next++; timers.set(id, { at: now + ms, run }); return id; },
        clear: handle => { timers.delete(handle as number); },
    };
    const advance = async (to: number): Promise<void> => {
        for (;;) {
            const due = [...timers.entries()].filter(([, t]) => t.at <= to).sort((a, b) => a[1].at - b[1].at)[0];
            if (!due) break;
            timers.delete(due[0]);
            now = due[1].at;
            due[1].run();
            await Promise.resolve();
        }
        now = to;
    };
    return { clock, advance };
}

/** A port whose section answers resolve only when the test says so. */
function deferred_port() {
    const pending: { coordinate: number; quality: string; resolve: () => void }[] = [];
    const empty_journal: WarningJournal = { items: [], next_index: 0, end_index: 0 } as unknown as WarningJournal;
    const port: InspectionPort = {
        section: (_s, _p, request) => new Promise(resolve => {
            pending.push({ coordinate: request.coordinate_mm, quality: request.quality, resolve: () => resolve(ok(section(request.coordinate_mm, undefined, request.quality))) });
        }),
        baseline: () => Promise.resolve(fail({ code: 'inspection_baseline_unavailable', message: 'x' } as never)),
        trace: () => new Promise(() => {}),
        decode: decode_material_ids,
        warnings: () => Promise.resolve(ok(empty_journal)),
    };
    return { port, pending };
}

const flush = async () => { for (let i = 0; i < 6; i += 1) await Promise.resolve(); };

describe('inspection geometry and guards', () => {
    it('decodes SBIB with odd metadata and rejects tampering', () => {
        const geometry = decode_sbib(sbib());
        expect(geometry.indices).toEqual(new Uint32Array([0, 1, 2]));
        expect(geometry.materials).toEqual(new Uint8Array([7, 7, 7]));
        expect(() => decode_sbib(sbib({ extra: 1 }))).toThrow(SbibError);
        expect(() => decode_sbib(sbib({ index: 3 }))).toThrow(/index outside/);
        expect(() => decode_sbib(sbib({ nan: true }))).toThrow(/non-finite/);
        expect(() => decode_sbib(sbib({ meta: '{"vertex_count":3,"index_count":2}' }))).toThrow(SbibError);
        expect(() => decode_sbib(new ArrayBuffer(8))).toThrow(SbibError);
    });

    it('checks section id length before decoding and validates pages', () => {
        const good = section(4);
        expect(is_inspection_section(good)).toBe(true);
        expect(decode_material_ids(good)).toEqual(new Uint8Array([1, 0, 1, 1]));
        expect(decode_material_ids({ ...good, width: 3 })).toBeNull();
        expect(is_inspection_section({ ...good, reset_op: 12 })).toBe(false);
        const page = { generation: 1, trace_epoch: 2, oldest_sequence: 0, next_sequence: 1, gap: false, partial_reason: null, records: [record(0, 0, 1000, [0, 0, 0], [1, 0, 0])], elapsed_us: 1000, total_tip_mm: 1 } as PartTracePage;
        expect(is_part_trace_page(page)).toBe(true);
        expect(is_part_trace_page({ ...page, records: [{ ...page.records[0], t1_us: -1 }] })).toBe(false);
    });

    it('picks the plane axis from the largest normal component, ties X then Y then Z', () => {
        expect(axis_of_normal([0, 0, 1])).toBe('z');
        expect(axis_of_normal([0.7071, 0.7071, 0])).toBe('x');
        expect(axis_of_normal([0, -0.6, 0.6])).toBe('y');
    });
});

describe('trace', () => {
    it('computes average speed and never joins a zero-time jump or a sequence gap', () => {
        expect(record_speed_mm_min(record(0, 0, 1_000_000, [0, 0, 0], [10, 0, 0]))).toBeCloseTo(600);
        expect(record_speed_mm_min(record(1, 5, 5, [0, 0, 0], [10, 0, 0]))).toBeNull();
        const records = merge_trace([record(0, 0, 1, [0, 0, 0], [1, 0, 0]), record(1, 1, 2, [1, 0, 0], [2, 0, 0])], [record(1, 1, 2, [1, 0, 0], [2, 0, 0]), record(4, 9, 10, [5, 0, 0], [6, 0, 0])]);
        expect(records.map(r => r.sequence)).toEqual([0, 1, 4]);
        expect(trace_breaks(records)).toEqual([2]);
    });

    it('colours the fixed speed scale and unknown speed', () => {
        expect(speed_color(0).getHex()).toBe(0x3355ff);
        expect(speed_color(9000).getHex()).toBe(0xe8452c);
        expect(speed_color(null).getHex()).toBe(0xd040d0);
    });
});

describe('section caps', () => {
    it('tints removed, added and replaced material only while comparing', () => {
        const colour = () => [10, 20, 30] as const;
        const now = new Uint8Array([0, 2, 3, 1]);
        const was = new Uint8Array([1, 0, 1, 1]);
        const plain = section_pixels(now, null, colour);
        expect([...plain.slice(0, 4)]).toEqual([0, 0, 0, 0]);
        expect([...plain.slice(12, 16)]).toEqual([10, 20, 30, 255]);
        const tinted = section_pixels(now, was, colour);
        expect(tinted[3]).toBe(150);
        expect([...tinted.slice(4, 7)]).toEqual([0x3c, 0x8c, 0xe6]);
        expect([...tinted.slice(8, 11)]).toEqual([0x9a, 0x5c, 0xd6]);
        expect([...tinted.slice(12, 15)]).toEqual([10, 20, 30]);
    });

    it('follows the plan timeline: no stale cap on a moved plane, none after the gauge is put back', async () => {
        const { clock, advance } = manual_clock();
        const { port, pending } = deferred_port();
        let shown: InspectionPresentation | null = null;
        const inspection = create_part_inspection(port, state => { shown = state; }, clock);
        inspection.target({ session: 's', generation: 1, piece: make_summary() });
        inspection.place('z', 4.0, false, 'drag');
        await advance(30); inspection.place('z', 4.2, false, 'drag');
        await advance(70); inspection.place('z', 4.8, false, 'drag');
        await advance(120); inspection.place('z', 5.0, false, 'release');
        expect(pending.map(p => p.coordinate)).toEqual([4.0]);
        await advance(130); pending[0].resolve(); await flush();
        const now = shown as unknown as InspectionPresentation;
        expect(now.section?.coordinate_mm).toBe(5.0);
        expect(cap_matches(now.section_image, now.section)).toBe(false);
        // The queued intent collapsed to the newest plane, settled.
        expect(pending.map(p => [p.coordinate, p.quality])).toEqual([[4.0, 'preview'], [5.0, 'settled']]);
        pending[1].resolve(); await flush();
        const settled = shown as unknown as InspectionPresentation;
        expect(cap_matches(settled.section_image, settled.section)).toBe(true);
        expect(settled.section_image?.section.quality).toBe('settled');

        inspection.place('z', 3.0, false, 'release');
        await flush();
        inspection.clear_section();
        pending[2].resolve(); await flush();
        expect((shown as unknown as InspectionPresentation).section_image).toBeNull();
        inspection.dispose();
    });

    it('keeps the newest pending section when an abandoned request finishes', async () => {
        const { clock } = manual_clock();
        const { port, pending } = deferred_port();
        const inspection = create_part_inspection(port, () => {}, clock);
        inspection.target({ session: 's', generation: 1, piece: make_summary() });
        inspection.place('z', 2, false, 'release');
        inspection.clear_section();
        inspection.place('z', 4, false, 'release');
        inspection.place('z', 5, false, 'release');

        pending[0].resolve(); await flush();
        expect(pending.map(request => request.coordinate)).toEqual([2, 4]);
        pending[1].resolve(); await flush();
        expect(pending.map(request => request.coordinate)).toEqual([2, 4, 5]);
        pending[2].resolve(); await flush();
        expect(cap_matches(inspection.state.section_image, inspection.state.section)).toBe(true);
        inspection.dispose();
    });

    it('keeps polling an empty trace and pages from the last delivered record', async () => {
        const { clock, advance } = manual_clock();
        const { port: base } = deferred_port();
        const cursors: Array<{ after?: number; before?: number }> = [];
        const port: InspectionPort = {
            ...base,
            trace: (_session, _piece, { after, before }) => {
                cursors.push({ after, before });
                const sequence = before === 7 ? 6 : cursors.length === 2 ? 7 : undefined;
                const records = sequence === undefined ? [] : [record(sequence, 0, 1000, [0, 0, 0], [1, 0, 0])];
                return Promise.resolve(ok({
                    generation: 1, trace_epoch: 1, oldest_sequence: 0, next_sequence: cursors.length === 1 ? 0 : 9,
                    gap: false, partial_reason: null, records, elapsed_us: 0, total_tip_mm: 0,
                }));
            },
        };
        const inspection = create_part_inspection(port, () => {}, clock);
        inspection.target({ session: 's', generation: 1, piece: make_summary() });
        inspection.show_trace(true);
        await flush();
        await advance(250); await flush();
        expect(inspection.earlier_trace()).toBe(true);
        await flush();
        await advance(500); await flush();
        expect(cursors.map(({ after, before }) => [after, before])).toEqual([[undefined, undefined], [undefined, undefined], [undefined, 7], [7, undefined]]);
        expect(inspection.state.trace_records.map(item => item.sequence)).toEqual([6, 7]);
        inspection.dispose();
    });

    it('stops polling a caught-up paused trace and refreshes after a paused step', async () => {
        const { clock, advance } = manual_clock();
        const { port: base } = deferred_port();
        let calls = 0;
        const port: InspectionPort = {
            ...base,
            trace: () => {
                calls += 1;
                return Promise.resolve(ok({
                    generation: 1, trace_epoch: 1, oldest_sequence: 0, next_sequence: 0,
                    gap: false, partial_reason: null, records: [], elapsed_us: 0, total_tip_mm: 0,
                }));
            },
        };
        const inspection = create_part_inspection(port, () => {}, clock);
        const target = { session: 's', generation: 1, piece: make_summary(), paused: true, time_us: 0 };
        inspection.target(target);
        inspection.show_trace(true);
        await flush();
        await advance(1000);
        expect(calls).toBe(1);
        inspection.target({ ...target, time_us: 1000 });
        await flush();
        await advance(2000);
        expect(calls).toBe(2);
        inspection.dispose();
    });

    it('drops every answer of a previous stock', async () => {
        const { clock } = manual_clock();
        const { port, pending } = deferred_port();
        let shown: InspectionPresentation | null = null;
        const inspection = create_part_inspection(port, state => { shown = state; }, clock);
        inspection.target({ session: 's', generation: 1, piece: make_summary() });
        inspection.place('z', 2, false, 'release');
        inspection.target({ session: 's', generation: 1, piece: make_summary({ epoch: 2 }) });
        pending[0].resolve(); await flush();
        expect((shown as unknown as InspectionPresentation).section_image).toBeNull();
        inspection.dispose();
    });

    it('asks again for a settled section the simulator answered busy, a bounded number of times', async () => {
        const { clock, advance } = manual_clock();
        const { port: base } = deferred_port();
        let calls = 0, busy_left = 2;
        const busy = fail({ code: 'inspection_busy', message: 'busy' } as never);
        const port: InspectionPort = {
            ...base,
            section: (_s, _p, request) => {
                calls += 1;
                if (busy_left > 0) { busy_left -= 1; return Promise.resolve(busy); }
                return Promise.resolve(ok(section(request.coordinate_mm, undefined, request.quality)));
            },
        };
        let shown: InspectionPresentation | null = null;
        const inspection = create_part_inspection(port, state => { shown = state; }, clock);
        inspection.target({ session: 's', generation: 1, piece: make_summary() });
        inspection.place('z', 5.0, false, 'release');
        await flush();
        expect((shown as unknown as InspectionPresentation).problem).toContain('busy');
        await advance(250); await flush();
        await advance(500); await flush();
        const settled = shown as unknown as InspectionPresentation;
        expect(calls).toBe(3);
        expect(cap_matches(settled.section_image, settled.section)).toBe(true);
        expect(settled.problem).toBeNull();

        busy_left = 100;
        inspection.place('z', 6.0, false, 'release');
        for (let t = 750; t < 10_000; t += 250) { await advance(t); await flush(); }
        expect(calls).toBe(3 + 1 + 8);
        inspection.dispose();
    });

    it('asks again for a starting stock the simulator was too slow to send while B is held', async () => {
        const { clock, advance } = manual_clock();
        const { port: base } = deferred_port();
        let calls = 0;
        const geometry = { positions: new Float32Array(9), indices: new Uint32Array([0, 1, 2]), materials: new Uint8Array([1, 1, 1]) };
        const port: InspectionPort = {
            ...base,
            baseline: () => {
                calls += 1;
                return Promise.resolve(calls === 1 ? fail({ code: 'simulator_stalled', message: 'slow' } as never) : ok(geometry as never));
            },
        };
        let shown: InspectionPresentation | null = null;
        const inspection = create_part_inspection(port, state => { shown = state; }, clock);
        inspection.target({ session: 's', generation: 1, piece: make_summary() });
        inspection.compare(true);
        await flush();
        expect((shown as unknown as InspectionPresentation).baseline).toBeNull();
        await advance(500); await flush();
        const state = shown as unknown as InspectionPresentation;
        expect(calls).toBe(2);
        expect(state.baseline).not.toBeNull();
        expect(state.baseline_problem).toBeNull();
        inspection.dispose();
    });

    it('asks the collision journal again from the same place after a busy reply, so nothing is skipped', async () => {
        const { clock, advance } = manual_clock();
        const { port: base } = deferred_port();
        const asked: number[] = [];
        const port: InspectionPort = {
            ...base,
            warnings: (_session, _generation, from_index) => {
                asked.push(from_index);
                return Promise.resolve(asked.length === 2
                    ? fail({ code: 'simulator_stalled', message: 'slow' } as never) : ok({ items: [], next_index: 2, end_index: 2 } as unknown as WarningJournal));
            },
        };
        const inspection = create_part_inspection(port, () => undefined, clock);
        inspection.target({ session: 's', generation: 1, piece: make_summary() });
        await flush();
        await advance(1000); await flush();
        await advance(2000); await flush();
        expect(asked).toEqual([0, 2, 2]);
        inspection.dispose();
    });

    it('reports a missing starting stock without breaking current inspection', async () => {
        const { clock } = manual_clock();
        const { port } = deferred_port();
        let shown: InspectionPresentation | null = null;
        const inspection = create_part_inspection(port, state => { shown = state; }, clock);
        inspection.target({ session: 's', generation: 1, piece: make_summary() });
        inspection.compare(true);
        await flush();
        const state = shown as unknown as InspectionPresentation;
        expect(state.baseline_problem).toBe('Starting stock unavailable for this recording');
        expect(inspection_readout(state, make_summary())).toContain('Starting stock unavailable');
        inspection.dispose();
    });
});

describe('collisions and readout', () => {
    it('keeps one marker per occurrence and explains its location', () => {
        const item = (id: string, location: 'contact' | 'tool_tip_at_detection') => ({
            warning_id: id, sim_time_us: 2_500_000, message: 'Shank hit the material', context: { tool_id: 'T1', collision: {
                body: 'material', tool_id: 'T1', tool_part: 'shank', segment_id: '9', part_position_mm: [1, 2, 3], location,
            } },
        });
        const journal = { items: [item('w1', 'tool_tip_at_detection'), item('w1', 'tool_tip_at_detection'), item('w2', 'contact')], next_index: 3, end_index: 3 } as unknown as WarningJournal;
        const markers = merge_collisions([], journal);
        expect(markers.map(m => m.warning_id)).toEqual(['w1', 'w2']);
        expect(merge_collisions(markers, journal)).toBe(markers);
        const state = { collisions: markers } as unknown as InspectionPresentation;
        expect(collision_text(state, 'w1')).toContain('tool position at detection');
        expect(collision_text(state, 'w2')).toContain('contact point');
    });

    it('keeps the text and time of a collision without a position, and ignores warnings that are no collision', () => {
        const collision = { body: 'vise', tool_id: 'T1', tool_part: 'tool', segment_id: '9', part_position_mm: null, location: 'tool_tip_at_detection' };
        const journal = { items: [
            { warning_id: 'w1', sim_time_us: 2_500_000, message: 'Hit the vise', context: { tool_id: 'T1', collision } },
            { warning_id: 'w2', sim_time_us: 2_600_000, message: 'Chip load high', context: { tool_id: 'T1', collision: null } },
        ], next_index: 2, end_index: 2 } as unknown as WarningJournal;
        const markers = merge_collisions([], journal);
        expect(markers.map(m => m.warning_id)).toEqual(['w1']);
        expect(collision_text({ collisions: markers } as unknown as InspectionPresentation, 'w1')).toBe('T1 tool hit vise at 2.50 s · tool position at detection (unknown) mm · Hit the vise');
    });

    it('states time, travel and every volume with units, and unrecorded additions honestly', () => {
        const state = { problem: null, comparing: false, section: null, section_image: null, trace: true, totals: { elapsed_us: 12_300_000, total_tip_mm: 230.4 }, trace_gap: 'Earlier motion expired', collisions: [] } as unknown as InspectionPresentation;
        const text = inspection_readout(state, make_summary({ removed_mm3: 1200, volume_mm3: 3800 }));
        expect(text).toContain('Time 12.3 s');
        expect(text).toContain('travel 230.4 mm');
        expect(text).toContain('removed 1.20 cm³');
        expect(text).toContain('added not recorded');
        expect(text).toContain('Earlier motion expired');
        expect(inspection_readout(state, make_summary({ added_mm3: 40 } as never))).toContain('added 40.0 mm³');
    });
});

describe('hands and calipers', () => {
    it('drags along the axis under the pointer and reports end-on', () => {
        const ray = new THREE.Ray(new THREE.Vector3(5, -10, 2), new THREE.Vector3(0, 1, 0));
        expect(closest_on_axis(new THREE.Vector3(0, 0, 0), new THREE.Vector3(0, 0, 1), ray)).toBeCloseTo(2);
        expect(closest_on_axis(new THREE.Vector3(0, 0, 0), new THREE.Vector3(0, 1, 0), ray)).toBeNull();
    });

    it('shows the coarser spacing, tentative values and the normal component', () => {
        const floor = { point: new THREE.Vector3(1, 1, 4), normal: new THREE.Vector3(0, 0, 1), spacing_mm: 0.4, kind: 'Surface' as const, plane: null };
        const base = { point: new THREE.Vector3(4, 1, 0), normal: null, spacing_mm: 0.1, kind: 'Edge' as const, plane: null };
        const text = span_text(floor, base);
        expect(text).toContain('samples 0.4 mm');
        expect(text).toContain('(tentative)');
        expect(text).toContain('normal to the face 4.00 mm');
    });
});
