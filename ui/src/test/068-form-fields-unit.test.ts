// External
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import PrimeVue from 'primevue/config';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createApp, defineComponent, h, ref } from 'vue';
import type { Component } from 'vue';
import { createMemoryHistory, createRouter } from 'vue-router';

// Ours
import ConfigChip from '../components/configuration/fields/ConfigChip.vue';
import FieldRow from '../components/configuration/fields/FieldRow.vue';
import ListEditor from '../components/configuration/fields/ListEditor.vue';
import { read_number } from '../components/configuration/fields/number_text';
import PinSelect from '../components/configuration/fields/PinSelect.vue';
import { pin_options, pin_uses_of } from '../components/configuration/fields/pin_options';
import UnitInput from '../components/configuration/fields/UnitInput.vue';
import VectorInput from '../components/configuration/fields/VectorInput.vue';
import { builder_read_only_key } from '../components/configuration/builder_keys';
import { COMMIT_DELAY_MS, use_field_commit } from '../composables/use_field_commit';
import type { CommitKind } from '../composables/use_field_commit';
import FieldsPlaygroundPage from '../pages/FieldsPlaygroundPage.vue';
import { ApiService } from '../services/ApiService';
import { LibraryService } from '../services/LibraryService';
import { services_key } from '../services';
import type { Services } from '../services';
import { parse_config, setting_id } from '../stores/config_text';
import { use_definition_editor_store } from '../stores/definition_editor';

/** SYNTHETIC pin catalogue. */
const catalog = {
    board_id: 'board0', pins: [
        { name: 'PD0', gpio: null, function: 'endstop', capability: 'gpio', uses: [{ section: 'endstops', key: 'minx.pin' }] },
        { name: 'PWM1_1', gpio: 'PE9', function: 'heater', capability: 'pwm', uses: [] },
    ],
};
const config_text = '# c\n[actuator]\nalpha.steps_per_mm = 80 # x\nbeta.steps_per_mm = 100\n';

/** Fake services answering the picker routes. */
function fake_services(): Services {
    const api = new ApiService({
        base_url: '', sleep: () => Promise.resolve(),
        fetch_impl: url => {
            const body = url.startsWith('/machines/pin_catalog') ? catalog
                : url === '/boards/board0/config' ? { text: config_text, etag: 'e' }
                    : { items: [], next_cursor: null };
            return Promise.resolve(new Response(JSON.stringify(body)));
        },
    });
    return { api, library: new LibraryService(api) } as unknown as Services;
}

/** Mounts a component with Pinia, PrimeVue, a router and the fake services. */
function show(component: Component, props: Record<string, unknown> = {}, provide: Record<symbol, unknown> = {}) {
    const services = fake_services();
    const pinia = createPinia();
    const app = createApp({});
    app.provide(services_key, services);
    app.use(pinia);
    setActivePinia(pinia);
    const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/:any(.*)', component: { render: () => null } }] });
    return mount(component, {
        props, attachTo: document.body,
        global: { plugins: [pinia, PrimeVue, router], provide: { [services_key as symbol]: services, ...provide } },
    });
}

beforeEach(() => { document.body.innerHTML = ''; });
afterEach(() => vi.useRealTimers());

describe('field commit', () => {
    it.each(Object.entries(COMMIT_DELAY_MS) as [CommitKind, number][])('should commit %s after %i ms', async (kind, delay) => {
        vi.useFakeTimers();
        const committed: string[] = [];
        let set: (value: string) => void = () => {};
        const wrapper = mount(defineComponent({
            setup() {
                set = use_field_commit<string>({ kind, model: () => '', on_commit: v => committed.push(v) }).set;
                return () => h('div');
            },
        }));
        set('a');
        if (delay > 0) {
            set('ab');
            await vi.advanceTimersByTimeAsync(delay - 1);
            expect(committed).toEqual([]);
            await vi.advanceTimersByTimeAsync(1);
        }
        expect(committed).toEqual([delay > 0 ? 'ab' : 'a']);
        set('last');
        wrapper.unmount();
        expect(committed.at(-1)).toBe('last');
    });

    it('should commit a number on blur and keep a refused text with its reason', async () => {
        const wrapper = show(UnitInput, { model_value: 5, unit: 'mm', max: 10, label: 'Travel' });
        const input = wrapper.find('input');
        await input.setValue('7,5');
        await input.trigger('blur');
        expect(wrapper.emitted('commit')).toEqual([[7.5]]);
        await input.setValue('99');
        await input.trigger('keydown.enter');
        expect(wrapper.emitted('commit')).toHaveLength(1);
        expect(wrapper.find('[role="alert"]').text()).toBe('At most 10.');
        expect(input.element.value).toBe('99');
        expect(read_number({ text: '', is_nullable: true })).toEqual({ is_ok: true, value: null });
        expect(read_number({ text: 'x' }).is_ok).toBe(false);
    });

    it('should show that a typed number is not committed yet', async () => {
        const wrapper = show(UnitInput, { model_value: 5, label: 'Travel' });
        await wrapper.find('input').setValue('7');
        expect(wrapper.find('[role="status"]').text()).toBe('saving');
        await wrapper.find('input').trigger('blur');
        expect(wrapper.find('[role="status"]').exists()).toBe(false);
    });

    it('should replace one component of a vector', async () => {
        const wrapper = show(VectorInput, { model_value: [1, 2, 3], label: 'Offset' });
        const input = wrapper.findAll('input')[1];
        await input?.setValue('9');
        await input?.trigger('blur');
        expect(wrapper.emitted('commit')).toEqual([[[1, 9, 3]]]);
    });
});

describe('field blocks', () => {
    it('should show the findings of its path and wire them to the control', async () => {
        const wrapper = show(defineComponent({
            setup: () => () => h(FieldRow, { label: 'Travel', path: '/axes/0', help: 'h' }, {
                default: (slot: { id: string; describedby: string; is_disabled: boolean }) =>
                    h('input', { id: slot.id, 'aria-describedby': slot.describedby, disabled: slot.is_disabled }),
            }),
        }), {}, { [builder_read_only_key as symbol]: ref(true) });
        const editor = use_definition_editor_store();
        editor.report = {
            errors: [{ code: 'DEF_E001', severity: 'error', path: '/axes/0/max', message: 'too far', suggestion: null }],
            warnings: [{ code: 'DEF_W001', severity: 'warning', path: '/axes/1', message: 'other axis', suggestion: null }],
            compatibility: null,
        };
        await flushPromises();
        const input = wrapper.find('input');
        const ids = input.attributes('aria-describedby')?.split(' ') ?? [];
        expect(ids).toHaveLength(2);
        expect(document.getElementById(ids[1] ?? '')?.textContent).toContain('too far');
        expect(wrapper.text()).not.toContain('other axis');
        expect([input.attributes('disabled'), wrapper.find('label').attributes('for')]).toEqual(['', input.attributes('id')]);
    });

    it('should emit item patches and reorder from the keyboard', async () => {
        const wrapper = show(ListEditor as Component, { items: ['a', 'b'], path: '/l', label: 'L', new_item: () => 'n' });
        await wrapper.find('[data-testid="list-add"]').trigger('click');
        await wrapper.find('[data-testid="row-1"]').trigger('keydown', { key: 'ArrowUp', altKey: true });
        await wrapper.find('[data-testid="row-0"]').trigger('keydown', { key: 'ArrowUp', altKey: true });
        await wrapper.find('[data-testid="row-0"]').trigger('keydown', { key: 'ArrowDown' });
        await wrapper.find('[aria-label="Move item 1 down"]').trigger('click');
        await wrapper.find('[aria-label="Remove item 2"]').trigger('click');
        expect(wrapper.emitted('patch')?.map(args => (args as unknown[])[0])).toEqual([
            [{ op: 'add', path: '/l/-', value: 'n' }],
            [{ op: 'move', from: '/l/1', path: '/l/0' }],
            [{ op: 'move', from: '/l/0', path: '/l/1' }],
            [{ op: 'remove', path: '/l/1' }],
        ]);
    });

    it('should filter pins by capability and say who else uses one', async () => {
        expect(pin_options(catalog, 'pwm').map(p => p.name)).toEqual(['PWM1_1']);
        expect(pin_uses_of(catalog, 'pd0!')).toHaveLength(1);
        const wrapper = show(PinSelect, { model_value: 'PD0', board_id: 'board0' });
        await flushPromises();
        expect(wrapper.text()).toContain('also used by: [endstops] minx.pin');
    });

    it.each([['alpha.steps_per_mm', 80, 'match'], ['beta.steps_per_mm', 80, 'mismatch'], ['gamma.steps_per_mm', 80, 'absent']])(
        'should show %s against %d as %s', async (setting, expected, state) => {
            const wrapper = show(ConfigChip, { board_id: 'board0', section: 'actuator', setting, expected });
            await flushPromises();
            expect(wrapper.find('a').attributes('data-state')).toBe(state);
        });

    it('should read config lines with their numbers', () => {
        expect(parse_config(config_text).get(setting_id('actuator', 'alpha.steps_per_mm'))).toMatchObject({ value: '80', line: 3 });
    });

    it('should give every control of the playground an accessible name', async () => {
        const wrapper = show(FieldsPlaygroundPage);
        await flushPromises();
        const page = wrapper.element as HTMLElement;
        const controls = Array.from(page.querySelectorAll<HTMLElement>('input:not([type="hidden"]), button, [role="combobox"], a[href]'))
            .filter(element => element.getAttribute('aria-hidden') !== 'true' && element.getAttribute('tabindex') !== '-1');
        const unnamed = controls.filter(element => !(element.getAttribute('aria-label') || element.getAttribute('aria-labelledby')
            || element.textContent?.trim() || page.querySelector(`label[for="${element.id}"]`)));
        expect(controls.length).toBeGreaterThan(10);
        expect(unnamed.map(element => element.outerHTML)).toEqual([]);
        wrapper.unmount();
    });
});
