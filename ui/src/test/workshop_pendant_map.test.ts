import { describe, expect, it } from 'vitest';
import { PENDANT_BUTTONS, TickMerger, display_of, load_map, press, save_map } from '../workshop/pendant_map';
import type { PendantContext } from '../workshop/pendant_map';

const CONTEXT: PendantContext = { feed: 100, spindle: 100, spindle_on: false, state: 'idle', play_line: null };

describe('pendant map', () => {
    it('gives every key a result and never throws', () => {
        for (const button of PENDANT_BUTTONS) {
            for (const fn of [false, true]) expect(() => press(button.id, fn, CONTEXT, {})).not.toThrow();
        }
    });
    it('stops, resets and unlocks by state', () => {
        expect(press('stop', false, CONTEXT, {}).lines).toEqual(['\x18']);
        expect(press('reset', false, { ...CONTEXT, state: 'alarm' }, {}).lines).toEqual(['$X']);
        expect(press('reset', false, CONTEXT, {}).lines).toEqual(['\x18']);
    });
    it('start pauses a run, resumes a hold and plays the chosen file otherwise', () => {
        expect(press('start_pause', false, { ...CONTEXT, state: 'run' }, {}).lines).toEqual(['!']);
        expect(press('start_pause', false, { ...CONTEXT, state: 'hold' }, {}).lines).toEqual(['~']);
        expect(press('start_pause', false, CONTEXT, {}).lines).toEqual([]);
        expect(press('start_pause', false, { ...CONTEXT, play_line: 'play /sd/a.gcode' }, {}).lines).toEqual(['play /sd/a.gcode']);
    });
    it('steps feed within range and never uses extrusion or laser scaling for spindle speed', () => {
        expect(press('feed_up', false, CONTEXT, {}).context.feed).toBe(110);
        expect(press('feed_down', false, { ...CONTEXT, feed: 10 }, {}).context.feed).toBe(10);
        expect(press('spindle_up', false, CONTEXT, {}).lines).toEqual([]);
        expect(press('spindle_down', false, CONTEXT, {}).lines).toEqual([]);
        expect(press('feed_up', false, CONTEXT, {}).lines).toEqual(['M220 S110']);
    });
    it('toggles the spindle and switches the wheel mode', () => {
        const on = press('spindle_toggle', false, CONTEXT, {});
        expect(on.lines).toEqual(['M3 S10000']);
        expect(press('spindle_toggle', false, on.context, {}).lines).toEqual(['M5']);
        expect(press('continuous', false, CONTEXT, {}).mode).toBe('continuous');
        expect(press('step', false, CONTEXT, {}).mode).toBe('step');
    });
    it('uses the second function with Fn and lets the user edit both', () => {
        expect(press('safe_z', true, CONTEXT, {}).lines).toEqual([]);
        expect(press('safe_z', true, CONTEXT, { 'fn:safe_z': 'M7\nM8' }).lines).toEqual(['M7', 'M8']);
        expect(press('machine_home', false, CONTEXT, { machine_home: 'G28' }).lines).toEqual(['G28']);
        expect(press('machine_home', false, CONTEXT, {}).lines).toEqual(['$H']);
    });
    it('merges wheel clicks and never queues more than two jogs', () => {
        const merger = new TickMerger();
        expect([1, 1, 1, 1].map(d => merger.add(d))).toEqual([true, true, false, false]);
        expect(merger.size).toBe(2);
        expect(merger.take()).toBe(1);
        expect(merger.take()).toBe(3);
        expect(merger.take()).toBeNull();
    });
    it('shows three coordinates, feed, spindle and the mode', () => {
        expect(display_of([1, 2, 3], CONTEXT, 'step')).toEqual({ x: '1.000', y: '2.000', z: '3.000', feed: '100', spindle: '100', mode: 'STEP' });
        expect(display_of(null, CONTEXT, 'continuous').x).toBe('--');
    });
    it('keeps an edited map per machine and survives unreadable storage', () => {
        const store = new Map<string, string>();
        const storage = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v) };
        save_map(storage, 'a', { safe_z: 'G0 Z5' });
        expect(load_map(storage, 'a')).toEqual({ safe_z: 'G0 Z5' });
        expect(load_map(storage, 'b')).toEqual({});
        store.set('smoothie-bench.workshop.pendant-map.c', '{{');
        expect(load_map(storage, 'c')).toEqual({});
    });
});
