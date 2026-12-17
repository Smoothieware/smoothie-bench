// External
import 'fake-indexeddb/auto';
import { mount } from '@vue/test-utils';
import { createPinia } from 'pinia';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { defineComponent } from 'vue';
import type { Component } from 'vue';
import PrimeVue from 'primevue/config';

// Ours
import ControlConsole from '../components/workshop/ControlConsole.vue';
import ControlJog from '../components/workshop/ControlJog.vue';
import { services_key } from '../services';
import { UNASSIGNED, use_workshop_programs } from '../stores/workshop_programs';
import { diagnose_link } from '../workshop/link_diagnosis';
import type { LinkEvidence, SendResult, TargetEvidence } from '../workshop/link_diagnosis';
import { MachineMonitorFeed, current_row, monitor_order, needs_attention, state_words } from '../workshop/machine_monitor';
import type { MonitorRow } from '../workshop/machine_monitor';
import { read_offer } from '../workshop/program_import';
import { loses_first_command } from '../workshop/program_text';
import { reveal } from '../workshop/reveal';
import { use_program_drop } from '../workshop/use_program_drop';
import type { DropTarget } from '../workshop/use_program_drop';
import { FakeCard, card_services } from './workshop_fake_card';

const file = (name: string, body: BlobPart = 'G0 X1\n'): File => new File([body], name);

describe('checking an offered file', () => {
    it.each([
        ['a folder', { files: [file('a.nc')], has_folder: true }, 'folder'],
        ['two files', { files: [file('a.nc'), file('b.nc')], has_folder: false }, 'one G-code file at a time'],
        ['another type', { files: [file('a.pdf')], has_folder: false }, 'not a G-code program'],
        ['an empty file', { files: [file('a.nc', '')], has_folder: false }, 'empty'],
        ['binary', { files: [file('a.nc', new Uint8Array([71, 0, 1]))], has_folder: false }, 'UTF-8'],
        ['bad UTF-8', { files: [file('a.nc', new Uint8Array([0xff, 0xfe]))], has_folder: false }, 'UTF-8'],
        ['over 4 MiB', { files: [file('a.nc', new Uint8Array(4 * 1024 * 1024 + 1).fill(71))], has_folder: false }, '4 MiB'],
    ])('refuses %s', async (_what, offer, words) => {
        const result = await read_offer(offer);
        expect(result.is_ok ? '' : result.message).toContain(words);
    });
    it('takes exactly 4 MiB and keeps the characters', async () => {
        expect((await read_offer({ files: [file('a.nc', new Uint8Array(4 * 1024 * 1024).fill(71))], has_folder: false })).is_ok).toBe(true);
        expect(await read_offer({ files: [file('a.gcode', '﻿G0\r\n')], has_folder: false })).toEqual({ is_ok: true, name: 'a.gcode', raw: '﻿G0\r\n' });
    });
});

describe('dropping on the laptop', () => {
    const wrappers: { unmount: () => void }[] = [];
    afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()); });
    function desk(start: DropTarget | null, is_open = true) {
        const card = new FakeCard();
        const said: string[] = [];
        const state = { target: start, opened: 0 };
        const screen = document.createElement('div');
        screen.getBoundingClientRect = () => ({ left: 10, top: 10, right: 110, bottom: 110 }) as DOMRect;
        let programs!: ReturnType<typeof use_workshop_programs>;
        let drop!: ReturnType<typeof use_program_drop>;
        wrappers.push(mount(defineComponent({ setup() {
            programs = use_workshop_programs();
            drop = use_program_drop({ screen: () => is_open ? screen : null, target: () => state.target, opened: () => { state.opened++; }, say: text => said.push(text) });
            return () => null;
        } }), { global: { plugins: [createPinia()], provide: { [services_key as symbol]: card_services(card, `drop-${Math.random()}`) } } }));
        const fire = (type: string, types: string[], files: File[] = [], x = 50): Event => {
            const event = new Event(type, { bubbles: true, cancelable: true });
            Object.assign(event, { dataTransfer: { types, files, items: [], dropEffect: 'none' }, clientX: x, clientY: 50, relatedTarget: null });
            window.dispatchEvent(event);
            return event;
        };
        return { card, said, state, programs, drop, fire };
    }
    const mill = { board_id: 'b1', label: 'Mill at Bench 1', serial: 's1' };

    it('opens a draft for the machine in use, writes nothing and starts nothing', async () => {
        const { card, state, programs, drop, fire } = desk(mill);
        fire('dragenter', ['Files']);
        expect(drop.is_dragging.value).toBe(true);
        expect(fire('drop', ['Files'], [file('a.nc')]).defaultPrevented).toBe(true);
        expect(drop.is_dragging.value).toBe(false);
        await vi.waitFor(() => expect(state.opened).toBe(1));
        expect([programs.card('b1').drafts.size, card.changes]).toEqual([1, []]);
    });
    it('does not move a program to a machine chosen while it was read', async () => {
        const { state, programs, fire } = desk(mill);
        fire('drop', ['Files'], [file('a.nc')]);
        state.target = { board_id: 'b2', label: 'Other', serial: 's2' };
        await vi.waitFor(() => expect(programs.card(UNASSIGNED).drafts.size).toBe(1));
        expect([programs.card('b1').drafts.size, programs.card('b2').drafts.size]).toEqual([0, 0]);
    });
    it('only gives a hint beside the screen or with the lid closed', async () => {
        for (const { is_open, x } of [{ is_open: true, x: 500 }, { is_open: false, x: 50 }]) {
            const place = desk(mill, is_open);
            expect(place.fire('drop', ['Files'], [file('a.nc')], x).defaultPrevented).toBe(true);
            await Promise.resolve();
            expect([place.said.length, place.programs.card('b1').drafts.size]).toEqual([1, 0]);
            wrappers.splice(0).forEach(wrapper => wrapper.unmount());
        }
    });
    it('leaves text and room drags alone', () => {
        const { drop, fire } = desk(mill);
        expect([fire('dragenter', ['text/plain']).defaultPrevented, fire('drop', ['text/plain']).defaultPrevented, drop.is_dragging.value]).toEqual([false, false, false]);
    });
});

describe('the console', () => {
    function console_with(result: SendResult, board_id = `c-${Math.random()}`) {
        const sent: string[] = [];
        const props = {
            board_id, log: ['a'], reply_count: 1, is_connected: true, is_halted: false, status_text: '', send: (line: string) => { sent.push(line); return result; },
        };
        const wrapper = mount(ControlConsole as Component, { attachTo: document.body, props, global: { plugins: [PrimeVue] } });
        return { wrapper, sent, input: wrapper.get<HTMLInputElement>('[data-testid=control-input]') };
    }
    it('sends once and keeps a refused line out of the history', async () => {
        const refused = console_with({ kind: 'disconnected', reason: 'Not sent: gone.' }, 'shared');
        await refused.input.setValue('G0 X1');
        await refused.wrapper.get('form').trigger('submit');
        expect([refused.sent, refused.input.element.value, refused.wrapper.text().includes('Not sent: gone.')]).toEqual([['G0 X1'], 'G0 X1', true]);
        refused.wrapper.unmount();
        const good = console_with({ kind: 'accepted' }, 'shared');
        await good.input.trigger('keydown', { key: 'ArrowUp' });
        expect(good.input.element.value).toBe('G0 X1');
        await good.input.setValue('G0 X2');
        await good.wrapper.get('form').trigger('submit');
        expect([good.sent, good.input.element.value]).toEqual([['G0 X2'], '']);
        await good.input.setValue('G1 unfin');
        await good.input.trigger('keydown', { key: 'ArrowUp' });
        expect(good.input.element.value).toBe('G0 X2');
        await good.input.trigger('keydown', { key: 'Escape' });
        expect([good.input.element.value, good.sent.length]).toEqual(['G1 unfin', 1]);
        good.wrapper.unmount();
    });
    it('keeps the typed line when a restart of the board rebuilds it, answers Enter while disconnected and sends nothing by itself', async () => {
        const board_id = `c-${Math.random()}`;
        const before = console_with({ kind: 'accepted' }, board_id);
        await before.input.setValue('G0 X3');
        before.wrapper.unmount();
        const after = console_with({ kind: 'disconnected', reason: 'Not sent: no connection.' }, board_id);
        await after.wrapper.setProps({ is_connected: false });
        expect([after.input.element.value, after.sent]).toEqual(['G0 X3', []]);
        await after.input.trigger('keydown', { key: 'Enter' });
        expect([after.input.element.value, after.sent.length, after.wrapper.get('[data-testid=control-refusal]').text()]).toEqual(['G0 X3', 1, 'Not sent: no connection.']);
        after.wrapper.unmount();
    });
    it('does not send while a composition is open', async () => {
        const { wrapper, sent, input } = console_with({ kind: 'accepted' });
        await input.setValue('G0');
        await input.trigger('compositionstart');
        await wrapper.get('form').trigger('submit');
        expect(sent).toEqual([]);
        await input.trigger('compositionend');
        await wrapper.get('form').trigger('submit');
        expect(sent).toEqual(['G0']);
        wrapper.unmount();
    });
    it('holds still and counts newer replies while the reader is scrolled up', async () => {
        const { wrapper } = console_with({ kind: 'accepted' });
        const pane = wrapper.get<HTMLElement>('[data-testid=control-console]');
        Object.defineProperties(pane.element, { scrollHeight: { value: 500, configurable: true }, clientHeight: { value: 100, configurable: true } });
        pane.element.scrollTop = 10;
        await pane.trigger('scroll');
        await wrapper.setProps({ log: ['a', 'b', 'ok'], reply_count: 2 });
        expect([pane.text(), wrapper.get('[data-testid=control-newer]').text()]).toEqual(['a', '1 newer reply']);
        await wrapper.get('[data-testid=control-newer]').trigger('click');
        expect(pane.text()).toContain('b');
        wrapper.unmount();
    });
});

describe('a byte order mark', () => {
    it.each([
        ['\uFEFFG91\nG1 X2\n', true], ['\uFEFF  (note) G91\n', true], ['\uFEFF; part\r\nG91\r\n', false], ['\uFEFF\nG91\n', false], ['G91\n', false],
    ])('%j makes the board skip a command: %s', (raw, is_lost) => { expect(loses_first_command(raw)).toBe(is_lost); });
});

describe('bringing a thing into view', () => {
    it('scrolls its own window and nothing further out', () => {
        const [outer, pane, thing] = [document.createElement('div'), document.createElement('div'), document.createElement('p')];
        outer.style.overflowY = 'hidden';
        pane.style.overflowY = 'auto';
        pane.getBoundingClientRect = () => ({ top: 100, bottom: 300 }) as DOMRect;
        thing.getBoundingClientRect = () => ({ top: 350, bottom: 400 }) as DOMRect;
        pane.append(thing);
        outer.append(pane);
        document.body.append(outer);
        reveal(thing);
        expect([outer.scrollTop, pane.scrollTop]).toEqual([0, 100]);
        outer.remove();
    });
});

describe('connection diagnosis', () => {
    const link: LinkEvidence = { state: 'connected', endpoint: 'ws://x', attempt: 1, attempt_at_ms: 0, retry_at_ms: null, report_at_ms: null, has_report: false, error: '' };
    const target: TargetEvidence = { name: 'Mill', bench: 'Bench 2', is_powered: true, has_board: true, directory_at_ms: 0, is_directory_stale: false, held: null, machine_state: null, alarm_reply: null };
    it.each<[string, Partial<LinkEvidence>, Partial<TargetEvidence>, string, string]>([
        ['no machine', {}, { name: null }, 'unlinked', 'Choose a machine'],
        ['machine off', {}, { is_powered: false }, 'off', 'Switch on Mill at Bench 2'],
        ['no board', {}, { has_board: false, is_directory_stale: true }, 'no_board', 'could not be read'],
        ['opening', { state: 'connecting' }, {}, 'opening', 'ws://x (5 s)'],
        ['an open socket alone', {}, {}, 'silent', 'waiting for firmware status'],
        ['a lost link', { state: 'closed', retry_at_ms: 9000, report_at_ms: 2000, error: 'Gone' }, {}, 'lost', 'Last status 3 s ago. Attempt 2 in 4 s'],
        ['an alarm', { has_report: true }, { machine_state: 'alarm', alarm_reply: 'ALARM: Hard limit' }, 'alarm', 'Hard limit'],
        ['a live link', { has_report: true }, { machine_state: 'idle' }, 'ready', ''],
    ])('explains %s', (_what, link_part, target_part, kind, words) => {
        const found = diagnose_link({ ...link, ...link_part }, { ...target, ...target_part }, 5000);
        expect(found.kind).toBe(kind);
        expect(found.text).toContain(words);
    });
});

describe('the machine monitor', () => {
    it('says what is known of a machine nobody listens to, and that a caution does not stop it', () => {
        const ready = { phase: 'ready', label: 'Ready', detail: null, is_moving: false, is_status_fresh: true } as const;
        expect(state_words(ready)).toEqual({ label: 'Ready', detail: null });
        expect(state_words({ ...ready, is_status_fresh: false })).toMatchObject({ label: 'Standing still', detail: expect.stringContaining('on hold is not known') as string });
        expect(state_words({ ...ready, phase: 'caution', label: 'Caution', detail: 'no pen', is_moving: true })).toEqual({ label: 'Caution · moving', detail: 'no pen' });
    });
    const row = (part: Partial<MonitorRow>): MonitorRow => ({
        item_id: 'm1', name: 'Mill', bench: 'Bench 1', bench_index: 0, phase: 'running', label: 'Running', detail: null, updated_at_ms: 1000, tool: null,
        quantity: '8000 rpm', job_percent: 20, board_id: 'b1', board_state: 'running', session_id: 's1', ...part,
    });
    it('stops calling a silent machine running', () => {
        expect(current_row(row({}), 2500).phase).toBe('running');
        expect(current_row(row({}), 3500)).toMatchObject({ phase: 'no_data', job_percent: null, quantity: null });
        expect(current_row(row({ phase: 'off', updated_at_ms: null }), 99999).phase).toBe('off');
    });
    it('keeps rows in place and limits updates, but never delays a change of state', () => {
        let now = 0;
        const feed = new MachineMonitorFeed(() => now);
        feed.publish(row({}));
        now = 100;
        feed.publish(row({ quantity: '8100 rpm' }));
        expect(feed.rows.get('m1')?.quantity).toBe('8000 rpm');
        feed.publish(row({ phase: 'fault', label: 'Alarm' }));
        expect(feed.rows.get('m1')?.phase).toBe('fault');
        now = 5000;
        expect(feed.is_silent('m1')).toBe(true);
        feed.keep(new Set());
        expect(feed.rows.size).toBe(0);
        expect([row({ item_id: 'b', bench_index: 1 }), row({ item_id: 'z' }), row({ item_id: 'a' })].sort(monitor_order).map(one => one.item_id)).toEqual(['a', 'z', 'b']);
    });
    it('asks for attention on faults and missing data, not on a paused job', () => {
        expect([row({ phase: 'fault' }), row({ phase: 'no_data' }), row({ phase: 'paused' }), row({ phase: 'starting', board_state: 'crashed' })].map(needs_attention)).toEqual([true, true, false, true]);
    });
});

describe('a held jog button', () => {
    afterEach(() => { vi.useRealTimers(); });
    /** Holds X+ until it runs and the machine reports its motion. */
    async function held_jog() {
        vi.useFakeTimers();
        const wrapper = mount(ControlJog, { props: { is_linked: true, is_enabled: true, can_home: true, is_grbl: false, machine_state: 'idle' as const }, global: { plugins: [[PrimeVue, { unstyled: true }]] } });
        await wrapper.get('[data-testid=jog-x-plus]').trigger('pointerdown', { button: 0, pointerId: 1 });
        vi.advanceTimersByTime(400);
        const moving = { ...wrapper.props(), is_enabled: false, machine_state: 'run' as const };
        await wrapper.setProps(moving);
        vi.advanceTimersByTime(1000);
        const lines = (): string[] => (wrapper.emitted<[string]>('send') ?? []).map(([line]) => line.slice(0, 5));
        return { wrapper, lines };
    }
    it('keeps running while the machine reports that it moves', async () => {
        const { wrapper, lines } = await held_jog();
        expect(lines()).toEqual(['$J -c']);
        window.dispatchEvent(new PointerEvent('pointerup', { pointerId: 1 }));
        expect(lines()).toEqual(['$J -c', '\x19']);
        wrapper.unmount();
    });
    it('ends once when the link is lost', async () => {
        const { wrapper, lines } = await held_jog();
        const disconnected = { ...wrapper.props(), is_linked: false };
        await wrapper.setProps(disconnected);
        vi.advanceTimersByTime(500);
        expect(lines()).toEqual(['$J -c', '\x19']);
        wrapper.unmount();
    });
});
