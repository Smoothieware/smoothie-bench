import { describe, expect, it } from 'vitest';
import type { MachineStateView, PeripheralView, Workshop } from '@shared-types/generated';
import { cue_for_commands } from '../sound/command_cues';
import { CUES, SOUND_GROUPS } from '../sound/cues';
import { machine_events, machine_loops } from '../sound/machine_sounds';
import { SoundPlayer } from '../sound/player';
import { recording_audio } from './sound_recorder';

describe('SoundPlayer', () => {
    it('schedules one source per voice, offset from now', () => {
        const { audio, starts } = recording_audio();
        const player = new SoundPlayer(() => audio);
        expect(player.play('refuse')).toBe(true);
        expect(starts).toEqual(CUES.refuse.voices.map(voice => 1 + voice.at));
        expect(player.played).toBe(1);
    });
    it('is silent when disabled and when there is no audio', () => {
        const { audio, starts } = recording_audio();
        expect(new SoundPlayer(() => audio, false).play('drop')).toBe(false);
        expect(starts).toEqual([]);
        expect(new SoundPlayer(() => null).play('drop')).toBe(false);
    });
    it('starts a loop once, keeps it while wanted and stops it afterwards', () => {
        const { audio, starts, stops } = recording_audio();
        const player = new SoundPlayer(() => audio);
        const spindle = { id: 'spindle', hz: 300, wave: 'sawtooth' as const, gain: 0.02, hiss_hz: 2000, hiss_gain: 0.02 };
        player.set_loops([spindle]);
        player.set_loops([spindle]);
        expect(starts).toHaveLength(2);
        expect(stops).toEqual([]);
        player.set_loops([]);
        expect(stops).toHaveLength(2);
    });
});

describe('cue table', () => {
    it('keeps every voice short and quiet and every cue in a group', () => {
        for (const cue of Object.values(CUES)) {
            expect(Object.keys(SOUND_GROUPS)).toContain(cue.group);
            for (const voice of cue.voices) { expect(voice.length).toBeLessThanOrEqual(0.4); expect(voice.gain).toBeLessThanOrEqual(0.2); }
        }
    });
});

describe('cue_for_commands', () => {
    const before = { items: { s: { kind: 'stock' }, b: { kind: 'computer' } }, basket: [{ catalogue_id: 'a', quantity: 2 }] } as unknown as Workshop;
    const surface = { surface: { slot: 'x', x_mm: 0, y_mm: 0, yaw_deg: 0, stacked_on: null } };
    it('sounds a move by where the item goes and what it is', () => {
        expect(cue_for_commands([{ move_item: { item_id: 's', to: surface } }], before)).toBe('drop_metal');
        expect(cue_for_commands([{ move_item: { item_id: 'b', to: surface } }], before)).toBe('drop');
        expect(cue_for_commands([{ move_item: { item_id: 's', to: 'trash' } }], before)).toBe('trash');
    });
    it('tells adding from removing in the basket and makes one sound per batch', () => {
        expect(cue_for_commands([{ set_basket: { lines: [] } }], before)).toBe('unbasket');
        expect(cue_for_commands([{ place_order: { lines: [], slot_id: null } }, { set_basket: { lines: [] } }], before)).toBe('order');
    });
    it('distinguishes switching on from off and ignores battery drain', () => {
        expect(cue_for_commands([{ set_power: { item_id: 'b', on: false } }], before)).toBe('power_off');
        expect(cue_for_commands([{ set_battery: { item_id: 'b', level: 0.4 } }], before)).toBeNull();
    });
});

describe('machine sounds', () => {
    const peripheral = (kind: string, is_on: boolean, value: number): PeripheralView => ({ peripheral_id: kind, kind, is_on, value, detail: '' });
    const machine = (x: number, peripherals: PeripheralView[], triggered = false): MachineStateView => ({
        axes: [{ axis_id: 'x', position: x, firmware_position: x, homed: false, min: 0, max: 100 }], tool: { active_tool: null },
        endstops: [{ id: 'x_min', triggered }], probes: [], peripherals,
    }) as unknown as MachineStateView;
    it('hums for working peripherals and for motion', () => {
        const still = { machine: machine(0, [peripheral('spindle', true, 12000), peripheral('fan', false, 0)]), sim_time_us: 0 };
        expect(machine_loops(null, still).map(loop => loop.id)).toEqual(['spindle']);
        expect(machine_loops(still, { machine: machine(5, []), sim_time_us: 100_000 }).map(loop => loop.id)).toEqual(['motion']);
    });
    it('reports an endstop and a relay once, when they change', () => {
        const first = { machine: machine(0, [peripheral('relay', false, 0)]), sim_time_us: 0 };
        const second = { machine: machine(0, [peripheral('relay', true, 1)], true), sim_time_us: 1 };
        expect(machine_events(first, second)).toEqual(['endstop', 'relay']);
        expect(machine_events(second, second)).toEqual([]);
    });
});
