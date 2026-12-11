// External
import { mount } from '@vue/test-utils';
import PrimeVue from 'primevue/config';
import { afterEach, describe, expect, it, vi } from 'vitest';

// Ours
import StockForm from '../components/StockForm.vue';
import { ESTIMATE_DEBOUNCE_MS, default_form, form_from_create, validate_form } from '../format/stock_form';
import { ApiService } from '../services/ApiService';
import type { FetchImpl } from '../services/ApiService';
import { WorkpieceService } from '../services/WorkpieceService';

/** SYNTHETIC mesh file; the page never reads its content. */
const MESH = new File(['solid part'], 'part.stl');

describe('mesh stock', () => {
    afterEach(() => vi.useRealTimers());

    it('should need a file and leave the size to the server', () => {
        const form = { ...default_form(), kind: 'import_mesh' as const };
        expect(validate_form(form).errors.file).toBeDefined();
        expect(validate_form({ ...form, stock_file: MESH }).create?.shape).toEqual({
            kind: 'import_mesh', file: '', size_mm: [0, 0, 0],
        });
    });

    it('should offer a saved workpiece the same way', () => {
        const form = { ...default_form(), kind: 'from_sbwp' as const };
        expect(validate_form(form).errors.file).toBeDefined();
        const hidden = { ...form, stock_file: MESH, pitch_mm: null, material: '' };
        expect(validate_form(hidden).is_valid).toBe(true);
        expect(validate_form({ ...form, stock_file: MESH }).create?.shape).toEqual({
            kind: 'from_sbwp', file: '', size_mm: [0, 0, 0],
        });
    });

    it('should build tubes, extrusions and turned stock', () => {
        const tube = { ...default_form(), kind: 'tube' as const, rotation_deg: [0, 90, 0] };
        expect(validate_form(tube).create).toMatchObject({
            shape: { kind: 'tube', outer_diameter_mm: 50, inner_diameter_mm: 40 }, rotation_deg: [0, 90, 0],
        });
        expect(validate_form({ ...tube, inner_diameter_mm: 50 }).errors.inner).toBeDefined();
        const extrusion = { ...default_form(), kind: 'extrusion' as const, outline: '0, 0\n4 0\n\n0 4', length_mm: 2 };
        const create = validate_form(extrusion).create;
        expect(create?.shape).toEqual({ kind: 'extrusion', points_mm: [[0, 0], [4, 0], [0, 4]], height_mm: 2 });
        if (create === null) throw new Error('the extrusion must be valid');
        expect(form_from_create(create).outline).toBe('0 0\n4 0\n0 4');
        expect(validate_form({ ...extrusion, outline: '0 0\n1 x\n0 4' }).errors.outline).toBeDefined();
    });

    it('should send the file with the estimate and the create request', async () => {
        vi.useFakeTimers();
        const wrapper = mount(StockForm, {
            props: { estimate: null, is_estimating: false, is_busy: false, problem: null },
            global: { plugins: [PrimeVue] },
        });
        wrapper.findComponent({ name: 'SelectButton' }).vm.$emit('update:modelValue', 'import_mesh');
        await wrapper.vm.$nextTick();
        const input = wrapper.find('[data-testid="stock-file"]');
        Object.defineProperty(input.element, 'files', { value: [MESH] });
        await input.trigger('change');
        vi.advanceTimersByTime(ESTIMATE_DEBOUNCE_MS + 1);
        expect(wrapper.emitted('draft')?.at(-1)?.[1]).toBe(MESH);
        await wrapper.find('form').trigger('submit');
        expect(wrapper.emitted('submit')?.[0]?.[1]).toBe(MESH);
        wrapper.unmount();
    });

    it('should post a multipart form for mesh stock and JSON otherwise', async () => {
        const fetch_impl = vi.fn<FetchImpl>(() => Promise.resolve(new Response('{}', { status: 400 })));
        const service = new WorkpieceService(new ApiService({ base_url: 'http://bench.test', fetch_impl }));
        const create = validate_form(default_form()).create;
        if (create === null) throw new Error('the default form must be valid');
        await service.create('s1', create, MESH);
        await service.estimate(create, undefined, MESH);
        await service.estimate(create);
        const bodies = fetch_impl.mock.calls.map(call => call[1]?.body);
        for (const body of bodies.slice(0, 2)) {
            expect(body).toBeInstanceOf(FormData);
            const form = body as FormData;
            expect(JSON.parse(String(form.get('request')))).toEqual(create);
            expect((form.get('file') as File).name).toBe('part.stl');
        }
        expect(typeof bodies[2]).toBe('string');
    });
});
