import { describe, expect, it } from 'vitest';
import type { MachineStateView, PeripheralView, Workshop } from '@shared-types/generated';
import { cue_for_commands } from '../sound/command_cues';
import { CUES, SOUND_GROUPS } from '../sound/cues';
import { machine_events, machine_loops } from '../sound/machine_sounds';
import { SoundPlayer } from '../sound/player';
import { MICROSTEPS, STEPPER_PARTIALS, STEPS_PER_CYCLE } from '../sound/stepper_voice';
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
    it('lets a burst end by itself while the same reading is repeated', () => {
        const { audio, targets } = recording_audio();
        const player = new SoundPlayer(() => audio);
        const motor = { id: 'm', group: 'motors' as const, hz: 2, wave: 'sine' as const, gain: 0.01, hiss_hz: null, hiss_gain: 0, onset: { hz: 30, gain: 0.02, seconds: 0.1 } };
        player.set_loops([motor]);
        expect(targets).toEqual([[0.02, 1], [0, 1.1]]);
        player.set_loops([motor]);
        expect(targets).toHaveLength(2);
        player.set_loops([{ ...motor }]);
        expect(targets.at(-1)).toEqual([0.01, 1]);
    });
    it('starts a loop once, keeps it while wanted and stops it afterwards', () => {
        const { audio, starts, stops } = recording_audio();
        const player = new SoundPlayer(() => audio);
        const spindle = { id: 'spindle', group: 'motors' as const, hz: 300, wave: 'sawtooth' as const, gain: 0.02, hiss_hz: 2000, hiss_gain: 0.02 };
        player.set_loops([spindle]);
        player.set_loops([spindle]);
        expect(starts).toHaveLength(2);
        expect(stops).toEqual([]);
        player.set_loops([]);
        expect(stops).toHaveLength(2);
    });
    it('releases the stereo branch after each of 50 changes', () => {
        const { audio, stops } = recording_audio();
        const create = audio.createOscillator;
        const sources: ReturnType<typeof create>[] = [];
        let branches = 0;
        audio.createOscillator = () => {
            const source = create();
            sources.push(source);
            return source;
        };
        audio.createStereoPanner = () => ({
            pan: audio.createGain().gain,
            connect: () => { branches++; },
            disconnect: () => { branches--; },
        });
        const player = new SoundPlayer(() => audio);
        for (let index = 0; index < 50; index++) {
            player.set_loops([{ id: String(index), group: 'motors', hz: 300, wave: 'sine', gain: 0.02, hiss_hz: null, hiss_gain: 0, pan: 0.5 }]);
            expect(branches).toBe(1);
            player.set_loops([]);
            expect(stops.at(-1)).toBeCloseTo(audio.currentTime + 0.12);
            sources.at(-1)?.onended?.();
            expect(branches).toBe(0);
        }
    });
    it('keeps at most 12 stereo branches even when every loop changes at once', () => {
        const { audio } = recording_audio();
        let branches = 0;
        audio.createStereoPanner = () => ({
            pan: audio.createGain().gain,
            connect: () => { branches++; },
            disconnect: () => { branches--; },
        });
        const player = new SoundPlayer(() => audio);
        for (let generation = 0; generation < 4; generation++) {
            player.set_loops(Array.from({ length: 12 }, (_, slot) => ({
                id: `${generation}/${slot}`, group: 'motors', hz: 300, wave: 'sine',
                gain: 0.02, hiss_hz: null, hiss_gain: 0, pan: 0.5,
            })));
            expect(branches).toBe(12);
        }
    });
    it('does not start any sound after denied browser activation', async () => {
        const { audio, starts } = recording_audio();
        audio.state = 'suspended';
        audio.resume = () => Promise.reject(new Error('activation denied'));
        const player = new SoundPlayer(() => audio);
        player.unlock();
        player.set_loops([{ id: 'm', group: 'motors', hz: 300, wave: 'sine', gain: 0.02, hiss_hz: null, hiss_gain: 0 }]);
        expect(player.play('refuse')).toBe(false);
        await Promise.resolve();
        expect(starts).toEqual([]);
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
    it('buzzes at the frame even when position is frozen, then releases', () => {
        const stalled = machine(100, []);
        stalled.frame_impact_us = 10;
        expect(machine_loops(null, { machine: stalled, sim_time_us: 50 }).map(l => l.id)).toEqual(['frame-knock', 'frame-ring', 'frame-rattle', 'frame-buzz']);
        const sample = { machine: stalled, sim_time_us: 50 };
        const pitch = machine_loops(null, sample)[0]!.hz;
        stalled.peripherals = [peripheral('spindle', false, 0)];
        expect(machine_loops(null, sample)[0]!.hz).toBeLessThan(pitch);
        stalled.impact_servo = true;
        expect(machine_loops(null, sample).map(l => l.id)).toEqual(['frame-knock', 'frame-ring']);
        expect(machine_loops(null, { machine: stalled, sim_time_us: 500_000 })).toEqual([]);
    });
    const motors = (...totals: [forward: number, backward: number][]): MachineStateView => ({
        ...machine(0, []),
        actuators: totals.map(([forward_total, backward_total], actuator) => ({ board_id: 'b', actuator, steps: forward_total - backward_total, position: 0, forward_total, backward_total })),
    });
    it('gives each moving motor its own voice, pitched by its full-step rate', () => {
        const before = { machine: motors([1000, 0], [50, 0], [0, 0]), sim_time_us: 0 };
        // 80 steps per mm at 100 mm/s, and a motor that went out and back.
        const after = { machine: motors([1000 + 2000, 0], [50, 0], [500, 500]), sim_time_us: 250_000 };
        const loops = machine_loops(before, after);
        expect(loops.map(loop => loop.id)).toEqual(['motor-b:0', 'motor-b:2']);
        expect(loops.map(loop => loop.hz * STEPS_PER_CYCLE)).toEqual([8000 / MICROSTEPS, 4000 / MICROSTEPS]);
    });
    it('plays a short step from rest as a burst at jog speed that lasts as long as its steps need', () => {
        const before = { machine: motors([0, 0]), sim_time_us: 0 };
        const [step] = machine_loops(before, { machine: motors([400, 0]), sim_time_us: 250_000 });
        expect(step!.onset!.hz * STEPS_PER_CYCLE).toBe(250);
        expect(step!.onset!.seconds).toBeCloseTo(400 / MICROSTEPS / 250, 9);
        expect(machine_loops(before, { machine: motors([4000, 0]), sim_time_us: 250_000 })[0]!.onset).toBeUndefined();
    });
    it('is silent for motors at rest, after a counter reset and without a previous sample', () => {
        const at = (forward: number, sim_time_us: number): { machine: MachineStateView; sim_time_us: number } => ({ machine: motors([forward, 0]), sim_time_us });
        expect(machine_loops(at(10, 0), at(10, 250_000))).toEqual([]);
        expect(machine_loops(at(9000, 0), at(0, 250_000))).toEqual([]);
        expect(machine_loops(null, at(9000, 0))).toEqual([]);
        expect(machine_loops(at(0, 5), at(9000, 5))).toEqual([]);
    });
    it('keeps the stepper waveform at unit loudness on whole harmonics', () => {
        expect(STEPPER_PARTIALS.reduce((sum, { amplitude }) => sum + amplitude ** 2 / 2, 0)).toBeCloseTo(1, 9);
        expect(STEPPER_PARTIALS.every(({ order }) => Number.isInteger(order) && order > 0)).toBe(true);
    });
    it('hums for working peripherals', () => {
        const still = { machine: machine(0, [peripheral('spindle', true, 12000), peripheral('fan', false, 0)]), sim_time_us: 0 };
        expect(machine_loops(null, still).map(loop => loop.id)).toEqual(['spindle']);
    });
    it('fades a coasting spindle to silence despite the simulator RPM taper', () => {
        const at = (rpm: number) => machine_loops(null, { machine: machine(0, [peripheral('spindle', false, rpm)]), sim_time_us: 0 });
        expect(at(300)[0]?.gain).toBeCloseTo(0.0125);
        expect(at(0.999)).toEqual([]);
    });
    it('reports an endstop and a relay once, when they change', () => {
        const first = { machine: machine(0, [peripheral('relay', false, 0)]), sim_time_us: 0 };
        const second = { machine: machine(0, [peripheral('relay', true, 1)], true), sim_time_us: 1 };
        expect(machine_events(first, second)).toEqual(['endstop', 'relay']);
        expect(machine_events(second, second)).toEqual([]);
    });
});
