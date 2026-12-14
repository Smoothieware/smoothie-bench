// External
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';

// Ours
import { part_of } from '../three/workshop/part_role';
import { bed_half_mm, clamp_to_bed, is_over_bed, offset_of, point_of } from '../three/workshop/work_area';
import { CLOSED_LID_RAD, Lids, has_lid } from '../three/workshop/laptop_lid';
import { tray_row } from '../three/workshop/machine_view';
import { ParcelOpening, cut_progress } from '../three/workshop/parcel_opening';
import { build_item_visual } from '../three/workshop/item_visual';
import { unbox_plan } from '../workshop/unbox_plan';

describe('frame and core', () => {
    it('goes in through the bed or the screen and selects by anything else', () => {
        expect(part_of('machine', 'bed', true)).toBe('core');
        expect(part_of('machine', 'gantry', true)).toBe('core');
        expect(part_of('machine', 'gantry', false)).toBe('frame');
        expect(part_of('machine', 'gantry', false, true)).toBe('core');
        expect(part_of('machine', null, true)).toBe('core');
        expect(part_of('machine', null, false)).toBe('frame');
        expect(part_of('laptop', 'display', false)).toBe('core');
        expect(part_of('laptop', 'base', false)).toBe('frame');
    });
});

describe('the bed', () => {
    const host: [number, number, number] = [600, 600, 400];
    it('keeps a thing where it was pointed, and on the bed', () => {
        expect(bed_half_mm(host)).toEqual({ x_mm: 210, y_mm: 210 });
        expect(clamp_to_bed({ x_mm: 37.26, y_mm: -12 }, host, [100, 100, 20])).toEqual({ x_mm: 37.3, y_mm: -12 });
        expect(clamp_to_bed({ x_mm: 900, y_mm: -900 }, host, [100, 100, 20])).toEqual({ x_mm: 160, y_mm: -160 });
        expect(is_over_bed({ x_mm: 0, y_mm: 220 }, host)).toBe(false);
    });
    it('reads world points back as offsets on a turned machine', () => {
        const at = { x: 1, z: 2 };
        const back = offset_of(point_of({ x_mm: 50, y_mm: 20 }, at, Math.PI / 2), at, Math.PI / 2);
        expect(back.x_mm).toBeCloseTo(50);
        expect(back.y_mm).toBeCloseTo(20);
        expect(point_of({ x_mm: 0, y_mm: 100 }, at, 0).z).toBeCloseTo(1.9);
    });
});

describe('the tray', () => {
    it('lays things in a centred row', () => {
        const row = tray_row([0.1, 0.1]);
        expect(row[0]).toBeCloseTo(-0.065);
        expect(row[1]).toBeCloseTo(0.065);
    });
});

describe('the laptop lid', () => {
    it('shuts and swings open only on laptops', () => {
        expect(has_lid('laptop_thin')).toBe(true);
        expect(has_lid('pc_all_in_one')).toBe(false);
        const group = build_item_visual({ size_mm: [340, 240, 220], visual: { shape: 'laptop', color: '#336699', accent: '#cc9933' } });
        const lids = new Lids();
        lids.pose('a', 'laptop', group);
        const lid = group.getObjectByName('lid');
        expect(lid?.rotation.x).toBe(CLOSED_LID_RAD);
        lids.set('a', true);
        expect(lids.step(new Map([['a', group]]), true)).toBe(true);
        expect(lid?.rotation.x).toBe(0);
        expect(lids.step(new Map([['a', group]]), true)).toBe(false);
    });
});

describe('opening a parcel on the box itself', () => {
    it('cuts only along the tape, from its end, without jumps', () => {
        expect(cut_progress(0, 0.1, 0, 1)).toBe(0.1);
        expect(cut_progress(0, 0.9, 0, 1)).toBe(0);
        expect(cut_progress(0.2, 0.3, 0.9, 1)).toBe(0.2);
        expect(cut_progress(0.5, 0.2, 0, 1)).toBe(0.5);
    });
    it('is open once the blade has slid the whole way', () => {
        const sounds: string[] = [];
        const opening = new ParcelOpening('p', unbox_plan('parcel_small'), [0.3, 0.2, 0.1], sound => sounds.push(sound));
        opening.attach(new THREE.Group());
        const above = (z: number): THREE.Ray => new THREE.Ray(new THREE.Vector3(0, 1, z), new THREE.Vector3(0, -1, 0));
        let is_open = opening.down(above(0.1));
        for (let step = 0; step <= 10; step += 1) is_open = opening.move(above(0.1 - step * 0.02)) || is_open;
        expect(is_open).toBe(true);
        expect(sounds).toEqual(['tape']);
    });
});

describe('standing screens', () => {
    it('stay up when the lids move', () => {
        const lids = new Lids();
        const screen = new THREE.Group();
        const part = new THREE.Group();
        part.name = 'lid';
        screen.add(part);
        lids.pose('item_9', 'pc_all_in_one', screen);
        expect(lids.step(new Map([['item_9', screen]]), true)).toBe(false);
        expect(part.rotation.x).toBe(0);
    });
});
