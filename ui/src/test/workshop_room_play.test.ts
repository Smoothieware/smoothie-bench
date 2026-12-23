// External
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';

// Ours
import { part_of } from '../three/workshop/part_role';
import { BedGrip, footprint, bed_half_mm, clamp_to_bed, is_over_bed, offset_of, point_of } from '../three/workshop/work_area';
import { CLOSED_LID_RAD, Lids, has_lid } from '../three/workshop/laptop_lid';
import { machine_tray, tray_row } from '../three/workshop/machine_view';
import type { ShopEntry, Workshop } from '@shared-types/generated';
import { ParcelOpening, extend_cut, is_cut_through } from '../three/workshop/parcel_opening';
import { build_parcel_visual } from '../three/workshop/parcel';
import { FLAP_OPEN_RAD } from '../three/workshop/parcel/carton';
import { crate_screws } from '../three/workshop/parcel/others';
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
    it('offers loose matching cutters in machine view and leaves mounted tools in place', () => {
        const machine = { tags: ['mill'], compat: ['collet:er11'], size_mm: [600, 600, 400] };
        const cutter = { category: 'cutting_tools', sim_tool: 'endmill_3mm_2f', compat: ['collet:er11'] };
        const catalogue = new Map<string, ShopEntry>([
            ['mill', machine as ShopEntry], ['bit', cutter as ShopEntry],
            ['large', { ...cutter, compat: ['collet:er20'] } as ShopEntry],
        ]);
        const tool = { kind: 'tool', catalogue_id: 'bit', location: { wall: { slot: 'a' } } };
        const shop = { slots: [], items: {
            host: { catalogue_id: 'mill', kind: 'machine', location: { surface: { slot: 'a' } } },
            loose: tool, wrong: { ...tool, catalogue_id: 'large' }, mounted: { ...tool, location: { on_machine: {} } },
        } } as unknown as Workshop;
        expect(machine_tray(shop, 'host', catalogue)).toEqual([tool]);
    });
    it('offers one of each tool, the probe first, so spares cannot crowd it off the tray', () => {
        const catalogue = new Map<string, ShopEntry>([
            ['mill', { tags: ['mill'], compat: [], size_mm: [600, 600, 400] } as unknown as ShopEntry],
            ['bit', { category: 'cutting_tools', sim_tool: 'endmill_3mm_2f', compat: [], tags: [] } as unknown as ShopEntry],
            ['probe', { category: 'measuring', sim_tool: 'probe_tip_2mm', compat: [], tags: ['tool_probe'] } as unknown as ShopEntry],
        ]);
        const tool = (item_id: string, catalogue_id: string, slot: string) => ({ item_id, kind: 'tool', catalogue_id, location: { wall: { slot } } });
        const spares = Object.fromEntries(Array.from({ length: 9 }, (_, n) => [`bit${n}`, tool(`bit${n}`, 'bit', 'b')]));
        const shop = {
            slots: [{ slot_id: 'a' }, { slot_id: 'b' }],
            items: {
                host: { catalogue_id: 'mill', kind: 'machine', location: { surface: { slot: 'a' } } },
                delivered: tool('delivered', 'bit', 'a'),
                ...spares,
                probe: tool('probe', 'probe', 'a'),
            },
        } as unknown as Workshop;
        expect(machine_tray(shop, 'host', catalogue).map(item => item.item_id)).toEqual(['probe', 'delivered']);
    });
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
    it('reverses from the displayed hinge pose and plays only the completed stop after rebuild', () => {
        const heard: boolean[] = [];
        const lids = new Lids(opened => { heard.push(opened); });
        const build = () => build_item_visual({ size_mm: [340, 240, 220], visual: { shape: 'laptop', color: '#336699', accent: '#cc9933' } });
        const first = build();
        lids.pose('a', 'laptop', first);
        lids.set('a', true);
        let meshes = new Map([['a', first]]);
        const start = performance.now();
        lids.step(meshes, false, start);
        lids.step(meshes, false, start + 130);
        expect(lids.can_use('a')).toBe(false);
        const replacement = build();
        lids.pose('a', 'laptop', replacement);
        const lid = replacement.getObjectByName('lid')!;
        expect(lid.rotation.x).toBeCloseTo(CLOSED_LID_RAD / 2);
        meshes = new Map([['a', replacement]]);
        lids.set('a', false);
        lids.step(meshes, false, start + 130);
        expect(lid.rotation.x).toBeCloseTo(CLOSED_LID_RAD / 2);
        lids.step(meshes, false, start + 261);
        expect(lid.rotation.x).toBe(CLOSED_LID_RAD);
        expect(heard).toEqual([false]);
    });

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
    it('slits the tape from anywhere on the seam, either way, without jumps', () => {
        let cut = extend_cut(null, 0.5, 0, 0.3);
        expect(cut).toEqual({ lo: 0.5, hi: 0.5 });
        cut = extend_cut(cut, 0.6, 0.01, 0.3);
        expect(cut).toEqual({ lo: 0.5, hi: 0.6 });
        expect(extend_cut(cut, 0.9, 0, 0.3)).toBe(cut); // a jump of 90 mm starts nothing
        expect(extend_cut(cut, 0.65, 0.05, 0.3)).toBe(cut); // 50 mm off the seam cuts cardboard, not tape
        cut = extend_cut(extend_cut(cut, 0.45, 0, 0.3), 0.4, 0, 0.3);
        expect(cut?.lo).toBeCloseTo(0.4);
        expect(is_cut_through(extend_cut({ lo: 0.02, hi: 0.99 }, 0.0, 0, 0.3))).toBe(true);
        expect(is_cut_through(extend_cut({ lo: 0, hi: 0.9 }, 0.955, 0, 0.6))).toBe(true); // the last 27 mm tear with the flap
        expect(is_cut_through(extend_cut({ lo: 0, hi: 0.9 }, 0.93, 0, 0.6))).toBe(false);
    });

    const parcel = (catalogue_id: string, size_mm: [number, number, number]): THREE.Group => {
        const group = new THREE.Group();
        group.add(build_parcel_visual({ item_id: 'p1', catalogue_id, size_mm, mass_g: 2000, contents: 1 }));
        return group;
    };
    const above = (x: number, z: number): THREE.Ray => new THREE.Ray(new THREE.Vector3(x, 1, z), new THREE.Vector3(0, -1, 0));
    const settle = (opening: ParcelOpening): void => { for (let frame = 0; frame < 4 && !opening.ready; frame += 1) opening.step(performance.now() + 1e6 + frame); };

    it('opens a carton: knife along the seam, and the top opens by itself', () => {
        const sounds: string[] = [];
        const opening = new ParcelOpening('p1', unbox_plan('parcel_small'), [0.3, 0.25, 0.2], { sound: sound => sounds.push(sound), is_reduced_motion: () => true });
        const group = parcel('parcel_small', [300, 250, 200]);
        opening.attach(group);
        expect(opening.current).toBe('seam');
        expect(opening.cursor).not.toBe('none');
        opening.hover(above(0.1, 0));
        expect(opening.cursor).toBe('none'); // the 3D knife is the pointer
        opening.down(above(0.14, 0));
        for (let x = 0.14; x >= -0.16; x -= 0.02) opening.move(above(x, 0.004));
        opening.up();
        expect(opening.current).toBe('reveal');
        expect(sounds).toContain('tape');
        settle(opening);
        expect(group.getObjectByName('flap:front')!.rotation.x).toBeCloseTo(FLAP_OPEN_RAD);
        expect(group.getObjectByName('flap:back')!.rotation.x).toBeCloseTo(-FLAP_OPEN_RAD);
        expect(group.getObjectByName('flap:left')!.rotation.z).toBeCloseTo(FLAP_OPEN_RAD);
        expect(group.getObjectByName('flap:right')!.rotation.z).toBeCloseTo(-FLAP_OPEN_RAD);
        expect(sounds.filter(sound => sound === 'flap')).toHaveLength(1);
        settle(opening);
        expect(opening.ready).toBe(true);
    });

    it('opens with motion on: a quick stroke cuts, the long flaps swing out then the side ones, then the contents may go', () => {
        const opening = new ParcelOpening('p1', unbox_plan('parcel_small'), [0.3, 0.25, 0.2], { sound: () => undefined, is_reduced_motion: () => false });
        const group = parcel('parcel_small', [300, 250, 200]);
        opening.attach(group);
        opening.down(above(0.149, 0));
        opening.move(above(-0.151, 0.002)); // the whole seam between two pointer samples
        opening.up();
        expect(opening.current).toBe('reveal');
        let now = performance.now();
        const run = (ms: number): void => { for (let t = 0; t < ms; t += 16) { now += 16; opening.step(now); } };
        run(150);
        const front = Math.abs(group.getObjectByName('flap:front')!.rotation.x);
        expect(front).toBeGreaterThan(0);
        expect(group.getObjectByName('flap:left')!.rotation.z).toBe(0); // the side flaps wait for the long ones, never swing inward
        run(620);
        expect(group.getObjectByName('flap:left')!.rotation.z).toBeCloseTo(FLAP_OPEN_RAD);
        expect(opening.ready).toBe(false); // a short look inside
        run(400);
        expect(opening.ready).toBe(true);
    });

    it('cuts a machine carton\'s straps before its tape', () => {
        const opening = new ParcelOpening('p1', unbox_plan('parcel_machine'), [0.6, 0.5, 0.5], { sound: () => undefined, is_reduced_motion: () => true });
        opening.attach(parcel('parcel_machine', [600, 500, 500]));
        expect(opening.current).toBe('straps');
        opening.down(above(-0.18, 0.1)); opening.up();
        opening.down(above(0.15, 0.1)); opening.move(above(0.21, 0.1)); opening.up(); // drawn across the band
        expect(opening.current).toBe('seam');
        opening.down(above(0.33, 0.004)); for (let x = 0.33; x > -0.34; x -= 0.02) opening.move(above(x, 0.004)); opening.up();
        expect(opening.current).toBe('reveal');
    });

    it('cuts to the very end when a slow page reports the stroke in big jumps from past the edge', () => {
        const opening = new ParcelOpening('p1', unbox_plan('parcel_small'), [0.6, 0.5, 0.5], { sound: () => undefined, is_reduced_motion: () => true });
        opening.attach(parcel('parcel_small', [600, 500, 500]));
        opening.down(above(0.38, 0));
        for (const x of [0.36, 0.27, 0.23, 0.19]) opening.move(above(x, 0)); // first sample on the box is 3 cm in
        for (let x = 0.15; x > -0.4; x -= 0.04) opening.move(above(x, 0));
        opening.up();
        expect(opening.current).toBe('reveal');
    });

    it('slits a machine carton\'s tape after its straps with motion on', () => {
        const opening = new ParcelOpening('p1', unbox_plan('parcel_machine'), [0.6, 0.5, 0.5], { sound: () => undefined, is_reduced_motion: () => false });
        opening.attach(parcel('parcel_machine', [600, 500, 500]));
        for (const x of [-0.18, 0.18]) { opening.down(above(x, 0.1)); opening.up(); settle(opening); }
        expect(opening.current).toBe('seam');
        opening.down(above(0.33, 0.004)); for (let x = 0.33; x > -0.34; x -= 0.02) { opening.move(above(x, 0.004)); settle(opening); } opening.up();
        expect(opening.current).toBe('reveal');
    });

    it('keeps the packing paper under the closed flaps of every carton', () => {
        for (let n = 0; n < 12; n += 1) for (const [id, mm] of [['parcel_small', [300, 250, 200]], ['parcel_medium', [400, 300, 300]], ['parcel_small', [420, 160, 90]]] as const) {
            const visual = build_parcel_visual({ item_id: `item_${n}`, catalogue_id: id, size_mm: [...mm], mass_g: 300, contents: 1 });
            visual.updateMatrixWorld(true);
            const paper = new THREE.Box3().setFromObject(visual.getObjectByName('fill')!, true).max.y;
            expect(paper).toBeLessThan(new THREE.Box3().setFromObject(visual.getObjectByName('flap:left')!, true).min.y);
        }
    });

    it('opens the top of a parcel that carries the room\'s name-tag sprite', () => {
        const opening = new ParcelOpening('p1', unbox_plan('parcel_small'), [0.3, 0.25, 0.2], { sound: () => undefined, is_reduced_motion: () => true });
        const group = parcel('parcel_small', [300, 250, 200]);
        const tag = new THREE.Sprite(); tag.name = 'label'; tag.position.y = 0.2; group.add(tag);
        opening.attach(group);
        opening.down(above(0.15, 0)); for (let x = 0.15; x > -0.16; x -= 0.01) opening.move(above(x, 0)); opening.up();
        settle(opening);
        expect(group.getObjectByName('flap:front')!.rotation.x).toBeCloseTo(FLAP_OPEN_RAD);
    });

    it('opens a padded mailer by its tear strip and a tube by pulling off a cap', () => {
        const mailer = new ParcelOpening('p1', unbox_plan('parcel_envelope'), [0.33, 0.24, 0.03], { sound: () => undefined, is_reduced_motion: () => true });
        const envelope = parcel('parcel_envelope', [330, 240, 30]);
        mailer.attach(envelope);
        mailer.down(above(0.33 / 2 - 0.035, 0.12 + 0.008));
        for (let z = 0.12; z > -0.13; z -= 0.01) mailer.move(above(0.33 / 2 - 0.035, z));
        mailer.up(); settle(mailer);
        expect(mailer.ready).toBe(true);
        expect(envelope.getObjectByName('tear_strip')!.visible).toBe(false);
        const tube = new ParcelOpening('p1', unbox_plan('parcel_tube'), [1.1, 0.12, 0.12], { sound: () => undefined, is_reduced_motion: () => true });
        tube.attach(parcel('parcel_tube', [1100, 120, 120]));
        tube.down(above(0.54, 0));
        for (let x = 0.54; x < 0.62; x += 0.01) tube.move(above(x, 0));
        tube.up(); settle(tube);
        expect(tube.ready).toBe(true);
    });

    it('grips a tube cap from a slanted view, where the ray meets the tube just short of the cap', () => {
        const tube = new ParcelOpening('p1', unbox_plan('parcel_tube'), [1.1, 0.12, 0.12], { sound: () => undefined, is_reduced_motion: () => true });
        const group = parcel('parcel_tube', [1100, 120, 120]);
        tube.attach(group);
        const eye = new THREE.Vector3(-0.2, 0.9, 0.9);
        const toward = (x: number): THREE.Ray => new THREE.Ray(eye, new THREE.Vector3(x, 0, 0).sub(eye).normalize());
        tube.down(toward(0.532)); // aimed at the middle of the cap, the slanted ray meets the tube body first
        for (let x = 0.532; x < 0.7; x += 0.01) tube.move(toward(x));
        tube.up(); settle(tube);
        expect(tube.ready).toBe(true);
        expect(Math.abs(group.getObjectByName('cap:right')!.rotation.z)).toBeGreaterThan(1);
    });

    it('backs out every screw of a crate, and the lid lifts off by itself', () => {
        const opening = new ParcelOpening('p1', unbox_plan('parcel_crate'), [1.25, 0.65, 0.18], { sound: () => undefined, is_reduced_motion: () => true });
        opening.attach(parcel('parcel_crate', [1250, 650, 180]));
        let now = performance.now();
        for (const [x, z] of crate_screws(1.25, 0.65)) {
            opening.down(above(x, z));
            for (let frame = 0; frame < 30; frame += 1) { now += 40; opening.step(now); }
            opening.up();
        }
        expect(opening.current).toBe('reveal');
        settle(opening);
        expect(opening.ready).toBe(true);
    });

    it('turns a screw out in real time on a page drawing four frames a second, not counting the quiet before the press', () => {
        const opening = new ParcelOpening('p1', unbox_plan('parcel_crate'), [1.25, 0.65, 0.18], { sound: () => undefined, is_reduced_motion: () => true });
        const crate = parcel('parcel_crate', [1250, 650, 180]);
        opening.attach(crate);
        opening.step(performance.now() - 5000); // the last frame drawn, long ago
        const [x, z] = crate_screws(1.25, 0.65)[0]!;
        opening.down(above(x, z));
        const pressed = performance.now();
        opening.step(pressed + 250);
        expect(crate.getObjectByName('screw:0')!.visible).toBe(true);
        for (const ms of [500, 750, 1000]) opening.step(pressed + ms);
        opening.up();
        expect(crate.getObjectByName('screw:0')!.visible).toBe(false);
        expect(crate.getObjectByName('screw:1')!.visible).toBe(true);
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

describe('rotated receiver grip', () => {
    it('keeps the grip fixed for quarter turns, returns home and rounds the 45 degree limit inward', () => {
        const grip = { x: -0.035, z: 0.01 };
        const zero = { x: 0, z: 0 };
        for (const [degrees, x, y] of [[0, 165, 140], [90, 210, 115], [180, 235, 160], [360, 165, 140]] as const) {
            const delta = offset_of(grip, zero, -degrees * Math.PI / 180);
            expect(200 + delta.x_mm).toBeCloseTo(x, 10);
            expect(150 + delta.y_mm).toBeCloseTo(y, 10);
        }
        const size = footprint([100, 40, 20], Math.PI / 4);
        expect(size[0]).toBeCloseTo(98.995, 3);
        expect(clamp_to_bed({ x_mm: -300, y_mm: 300 }, [600, 600, 20], size, { x_mm: 100, y_mm: 100 }))
            .toEqual({ x_mm: -50.5, y_mm: 50.5 });
    });
    it('holds submillimetre precision until release, then resets over the tray', () => {
        const grip = new BedGrip();
        const at = (x_mm: number) => ({ x_mm, y_mm: 12 });
        grip.begin('mill', at(100), at(65));
        expect(grip.move('mill', at(110), true)).toEqual(at(66));
        expect(grip.move('mill', at(110), false)).toEqual(at(66));
        grip.reset();
        expect(grip.move('mill', at(110), true)).toEqual(at(110));
    });
});
