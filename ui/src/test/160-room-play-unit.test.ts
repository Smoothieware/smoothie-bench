// External
import { describe, expect, it } from 'vitest';
import { Group, Scene } from 'three';

// Ours
import type { Item, Workshop } from '@shared-types/generated';
import { Juice, bounce_height, squash } from '../three/workshop/juice';
import { has_switch } from '../three/workshop/power_rocker';
import { clock_angles, room_span } from '../three/workshop/room_shell';
import { instruments_for, use_tool } from '../three/workshop/tool_rail';
import { build_mug, build_trophies, fill_mug, show_cups } from '../three/workshop/room_life';
import { earned } from '../workshop/achievements';
import { item_hint } from '../workshop/item_hint';

const item = (kind: unknown, powered = false, location: unknown = 'trash'): Item => ({ item_id: 'a', name: 'Mill', kind, location, state: { powered } }) as unknown as Item;
const machine = { machine: { board_ids: [] } };

describe('room game feel', () => {
    it('lands: a drop ends on the surface and a squash ends at rest', () => {
        expect(bounce_height(0)).toBeCloseTo(1);
        expect(bounce_height(1)).toBeCloseTo(0);
        expect(squash(1, 0.2)).toEqual(squash(0, 0));
    });

    it('draws a metal rebound without moving its resting or picking transform', () => {
        let now = 0;
        const scene = new Scene();
        const tool = new Group();
        scene.add(tool);
        tool.position.y = 1;
        const juice = new Juice(scene, () => now);
        juice.land(tool, 'metal_contact');
        now = 37.5;
        expect(juice.step()).toBe(true);
        juice.draw(() => expect(tool.position.y).toBeCloseTo(1.001, 6));
        expect(tool.position.y).toBe(1);
        expect(tool.matrixWorld.elements[13]).toBe(1);
        juice.is_reduced_motion = true;
        expect(juice.step()).toBe(false);
    });

    it('builds a room wider than its bench row', () => {
        const span = room_span(-1, 1, 0.7);
        expect(span.left).toBeLessThan(-1);
        expect(span.right).toBeGreaterThan(1);
        expect([span.bench_left, span.bench_right]).toEqual([-1, 1]);
    });

    it('shows the real time on the wall clock', () => {
        expect(clock_angles(3, 0)).toEqual(clock_angles(15, 0));
    });

    it('puts a switch on machines and computers only, and says what it does', () => {
        expect([has_switch(item(machine)), has_switch(item('computer')), has_switch(item('parcel'))]).toEqual([true, false, false]);
        expect(item_hint(item(machine), false, true)).toBe('Switch Mill on');
        expect(item_hint(item(machine, true), false, true)).toBe('Switch Mill off');
        expect(item_hint(item(machine), true)).toBe('Mill: step up to it');
    });

    it('celebrates milestones from the workshop state', () => {
        const workshop = { orders: [], slots: [{}], items: { a: item(machine, true) } } as unknown as Workshop;
        expect(earned(workshop).map(entry => entry.id)).toEqual(['first_machine', 'first_power', 'binned']);
    });
});

describe('the tool rail', () => {
    const block = (hold: string): Item => ({ item_id: 'b', kind: 'stock', location: 'trash', state: { hold } }) as unknown as Item;
    it('holds a block with the tool, and takes the hold off when used again', () => {
        const tape = [{ catalogue_id: 'tape', location: { surface: {} } }] as unknown as Item[];
        expect(use_tool('taped', block('resting'), [], 'm')).toHaveProperty('refusal');
        expect(use_tool('taped', block('resting'), tape, 'm')).toEqual({ hold: { item_id: 'b', hold: 'taped' } });
        expect(use_tool('taped', block('taped'), [], 'm')).toEqual({ hold: { item_id: 'b', hold: 'resting' } });
    });

    it('turns the nut of the tool in this collet, and says when there is none', () => {
        const cutter = { item_id: 'c', kind: 'tool', location: { on_machine: { machine: 'm', mount: 'tool_mount' } }, state: { tight: false } } as unknown as Item;
        expect(use_tool('wrench', block('resting'), [cutter], 'm')).toEqual({ tight: { item_id: 'c', tight: true } });
        expect(use_tool('wrench', block('resting'), [], 'm')).toHaveProperty('refusal');
        expect(use_tool('wrench', undefined, [cutter], 'm')).toEqual({ tight: { item_id: 'c', tight: true } });
        expect(use_tool('taped', undefined, [], 'm')).toHaveProperty('refusal');
        const vised = { ...block('vised'), item_id: 'b', state: { hold: 'vised', tight: false } } as unknown as Item;
        expect(use_tool('wrench', vised, [], 'm')).toEqual({ tight: { item_id: 'b', tight: true } });
        const snug = { ...vised, state: { hold: 'vised', tight: true } } as unknown as Item;
        expect(use_tool('wrench', snug, [cutter], 'm')).toEqual({ tight: { item_id: 'c', tight: true } });
        expect(use_tool('glued', cutter, [], 'm')).toHaveProperty('refusal');
    });
});

describe('instruments on the rail', () => {
    const machine = (powered: boolean): Item => ({ item_id: 'm', catalogue_id: 'mill', location: 'trash', state: { powered } }) as unknown as Item;
    const owned = [{ catalogue_id: 'caliper_150', location: { surface: {} } }] as unknown as Item[];
    it('offers only what is owned and can work now', () => {
        expect(instruments_for(machine(false), owned, false)).toEqual([]);
        expect(instruments_for(machine(true), owned, false)).toEqual(['height', 'calipers']);
        expect(instruments_for(machine(true), [], true)).toEqual(['height', 'spatula']);
    });
});

describe('room life', () => {
    it('shows one cup per achievement and an emptying mug', () => {
        const shelf = build_trophies(8);
        show_cups(shelf, 3);
        expect(shelf.children.filter(child => child.name === 'cup' && child.visible)).toHaveLength(3);
        const mug = build_mug();
        fill_mug(mug, 0);
        expect(mug.getObjectByName('coffee')?.visible).toBe(false);
    });
});
