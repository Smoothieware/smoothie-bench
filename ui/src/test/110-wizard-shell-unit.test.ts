// External
import 'fake-indexeddb/auto';
import { flushPromises, shallowMount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createApp } from 'vue';

// Ours
import type { DesignAxisOption, DesignEvaluation, DesignRequest } from '@shared-types/generated';
import MachineCanvas from '../components/MachineCanvas.vue';
import WizardMergeReview from '../components/wizard/WizardMergeReview.vue';
import WizardPreviewPanel from '../components/wizard/WizardPreviewPanel.vue';
import { create_services, services_key } from '../services';
import type { FetchImpl } from '../services/ApiService';
import { NEW_DESIGN, use_wizard_design } from '../stores/wizard_design';
import { use_wizard_evaluation } from '../stores/wizard_evaluation';
import { MILL_DEFINITION, MILL_TREE } from './fixtures';

/** Synthetic answer fixture for the editor transport tests. */
function request(name: string): DesignRequest {
    return {
        name,
        design: {
            design_version: 1, catalogue_version: 'fixture', tools: [], heads: [], axes: [], accessories: [],
            architecture: null, frame_class: null, acknowledgements: [], generated_fields: {},
            purpose: {
                processes: ['milling'], materials: [], part_size_mm: [100, 100, 50], part_mass_kg: 0,
                tolerance_mm: 0.1, priority: 'balanced', footprint_limit_mm: null, mains_power_w: null, enclosed: null,
            },
            electronics: { board_ids: [], pin_assignments: {}, auto_assign: true },
            progress: { current_step: 'purpose', completed_steps: [] },
        },
    };
}

/** A response resulting from the synthetic stand preview. */
function evaluation(): DesignEvaluation {
    return {
        ready: false, definition_preview: null, kinematic_tree: MILL_TREE, capability: null, wiring: null, axis_choices: [], estimates: [],
        findings: [], definition_findings: [], plate_outlines: [], reach_areas: [], charts: [],
    };
}

/** A store scope with real browser draft storage and an injected transport. */
function setup(fetch_impl: FetchImpl) {
    const pinia = createPinia();
    const app = createApp({});
    app.use(pinia);
    app.provide(services_key, create_services({
        base_url: '', ws_url: 'ws://localhost', fetch_impl, socket_factory: () => { throw new Error('No socket in this test'); },
    }));
    setActivePinia(pinia);
    return { design: use_wizard_design(), preview: use_wizard_evaluation() };
}

afterEach(() => vi.useRealTimers());

describe('guided router working copy', () => {
    it('can compare and apply a shared carriage calibration', async () => {
        const fixture = request('Delta calibration fixture');
        fixture.design.architecture = { catalogue_id: 'linear_delta_tool_moving', params: {} };
        const machine = { ...MILL_DEFINITION, design: fixture.design };
        const component = { catalogue_id: 'fixture', params: {} };
        const option: DesignAxisOption = {
            axis: {
                axis_group: 'towers', drive: component, guide: component, motor: component,
                travel_mm: 500, reduction: 1, motor_count: 1, microsteps: 16,
                endstop_min: 'none', endstop_max: 'mechanical', homing: 'max',
                brake: false, counterbalance: null, encoder: false,
            },
            steps_per_mm: 800, resolution_mm: 0.00125, firmware_ceiling_mm_s: 125, meets_resolution: true,
        };
        const { design } = setup((url, init) => {
            if (url === '/design/catalogue') {
                return Promise.resolve(Response.json({ version: 'fixture', entries: [], warnings: [] }));
            }
            if (url === '/design/solve/axis') {
                expect(JSON.parse(String(init?.body)).axis_group).toBe('towers');
                return Promise.resolve(Response.json({ axis_group: 'towers', basis: 'Shared', current: option, options: [option] }));
            }
            return Promise.resolve(Response.json(machine, { headers: { ETag: '"rev-1"' } }));
        });
        await design.open('delta_calibration_fixture');
        await design.compare_axis('towers');
        const alternative = design.axis_proposal?.options[0];
        expect(alternative).toEqual(option);
        if (alternative !== undefined) design.accept_axis(alternative);
        expect(design.request?.design.axes).toEqual([option.axis]);
        design.close();
    });

    it('should offer the wizard value only for generator-owned fields', async () => {
        const path = '/axes/@axis_id="x"/max_speed';
        const wrapper = shallowMount(WizardMergeReview, {
            props: {
                fields: [
                    { path, saved_value: '23.0', wizard_value: '50.0', can_use_wizard: true },
                    { path: '/description', saved_value: '"Expert description"', wizard_value: '""', can_use_wizard: false },
                ],
                choices: [], error: null, loading: false, disabled: false,
            },
        });
        expect(wrapper.text()).toContain('Keeping saved value');
        expect(wrapper.text()).toContain('Kept outside the wizard');
        expect(wrapper.findAll('input')).toHaveLength(1);
        await wrapper.get('input').setValue(true);
        expect(wrapper.emitted('choose')).toEqual([[path, true]]);
        wrapper.unmount();
    });

    it('should save one selected field against the reviewed revision and clear choices after an edit', async () => {
        const path = '/axes/@axis_id="x"/max_speed';
        const machine = { ...MILL_DEFINITION, design: request('Round-trip fixture').design };
        const saved_bodies: unknown[] = [];
        const { design } = setup((url, init) => {
            if (url === '/design/catalogue') {
                return Promise.resolve(Response.json({ version: 'fixture', entries: [], warnings: [] }));
            }
            if (url.endsWith('/design_merge_preview')) {
                expect(new Headers(init?.headers).get('If-Match')).toBe('"rev-2"');
                return Promise.resolve(Response.json([
                    { path, saved_value: '23.0', wizard_value: '50.0', can_use_wizard: true },
                    { path: '/description', saved_value: '"Expert description"', wizard_value: '""', can_use_wizard: false },
                ]));
            }
            if (url.endsWith('/from_design')) {
                expect(new Headers(init?.headers).get('If-Match')).toBe('"rev-2"');
                saved_bodies.push(JSON.parse(String(init?.body)));
                return Promise.resolve(Response.json({ code: 'stale_revision', message: 'New saved revision' }, { status: 412 }));
            }
            return Promise.resolve(Response.json(machine, { headers: { ETag: '"rev-2"' } }));
        });
        await design.open('roundtrip_fixture');
        await design.review_merge();
        design.choose_merge('/description', true);
        design.choose_merge(path, true);
        design.edit(body => { body.name = 'Edited after review'; });
        expect(design.merge_fields).toBeNull();
        expect(design.merge_choices).toEqual([]);
        await design.review_merge();
        design.choose_merge(path, true);
        expect(await design.save('roundtrip_fixture', false)).toBeNull();
        expect(saved_bodies).toMatchObject([{ use_generated_fields: [path] }]);
        expect(design.merge_error?.code).toBe('stale_revision');
        expect(design.merge_choices).toEqual([]);
        design.close();
    });

    it('should pass the preview origin and joint data as canvas props', () => {
        const wrapper = shallowMount(WizardPreviewPanel, { props: { result: evaluation(), stale: false } });
        const canvas = wrapper.findComponent(MachineCanvas);
        expect(canvas.props()).toMatchObject({
            workpiece_origin_mm: [0, 0, 0],
            joint_values: MILL_TREE.joints.map(() => 0),
            joint_kinds: MILL_TREE.joints.map(joint => joint.kind),
            take_workpiece_updates: expect.any(Function),
        });
        wrapper.unmount();
    });

    it('should retain edits through step navigation and let the user undo and redo a field', async () => {
        const { design } = setup(url => Promise.resolve(Response.json(
            url === '/design/catalogue' ? { version: 'fixture', entries: [], warnings: [] } : request('Starter'),
        )));
        await design.open(NEW_DESIGN);
        expect(design.request?.name).toBe('Starter');
        design.edit(body => { body.name = 'Edited design'; });
        design.visit('tools', 'purpose');
        design.visit('purpose');
        expect(design.request?.name).toBe('Edited design');
        expect(design.request?.design.progress.completed_steps).toContain('purpose');
        design.undo();
        expect(design.request?.name).toBe('Starter');
        design.redo();
        expect(design.request?.name).toBe('Edited design');
        design.close();
        await design.open(NEW_DESIGN);
        expect(design.recovered).toBe(true);
        expect(design.request?.name).toBe('Edited design');
        design.close();
    });

    it('should keep the saved machine when a generated board is refused', async () => {
        const writes: string[] = [];
        const { design } = setup((url, init) => {
            if (init?.method === 'POST') writes.push(url);
            if (url === '/machines/mill_3axis_300/from_design') {
                expect(new Headers(init?.headers).get('If-None-Match')).toBe('*');
                return Promise.resolve(Response.json(MILL_DEFINITION, { status: 201, headers: { ETag: '"rev-1"' } }));
            }
            if (url === '/boards') {
                expect(JSON.parse(String(init?.body))).toMatchObject({
                    machine_id: 'mill_3axis_300', initial_files: 'generate', autostart: false,
                });
                return Promise.resolve(Response.json({ code: 'board.port_busy', message: 'Port is already reserved.' }, { status: 409 }));
            }
            return Promise.resolve(Response.json(
                url === '/design/catalogue' ? { version: 'fixture', entries: [], warnings: [] } : request('Starter'),
            ));
        });
        await design.open(NEW_DESIGN);
        const result = await design.save('mill_3axis_300', true);
        expect(writes).toEqual(['/machines/mill_3axis_300/from_design', '/boards']);
        expect(result).toEqual({ machine_id: 'mill_3axis_300', board_id: null, board_error: 'Port is already reserved.' });
        await design.open(NEW_DESIGN);
        expect(design.recovered).toBe(false);
        design.close();
    });

    it('should abort an old preview and keep the latest response even when the old fetch finishes first', async () => {
        vi.useFakeTimers();
        const calls: Array<{ signal?: AbortSignal | null; resolve: (response: Response) => void }> = [];
        const { preview } = setup((_url, init) => new Promise(resolve => {
            calls.push({ signal: init?.signal, resolve });
        }));
        preview.schedule(request('Old'));
        await vi.advanceTimersByTimeAsync(150);
        preview.schedule(request('New'));
        await vi.advanceTimersByTimeAsync(150);
        expect(calls).toHaveLength(2);
        expect(calls[0]?.signal?.aborted).toBe(true);
        calls[0]?.resolve(Response.json(evaluation()));
        await flushPromises();
        expect(preview.result).toBeNull();
        calls[1]?.resolve(Response.json(evaluation()));
        await flushPromises();
        expect(preview.is_stale).toBe(false);
        expect(preview.result?.kinematic_tree.root).toBe('frame');
        preview.schedule(null);
    });
});
