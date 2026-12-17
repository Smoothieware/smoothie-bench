// External
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';

// Ours
import { build_bench } from '../three/workshop/bench_build';
import { first_bench_part, bench_part_click } from '../three/workshop/drawer_control';
import { build_cabinet, SHUT_DRAWERS } from '../three/workshop/bench_cabinet';
import { DrawerSlides } from '../three/workshop/drawer_slide';
import type { BenchFrame } from '../three/workshop/workshop_layout';

const frame: BenchFrame = {
    slot_id: 'a', left_x: -0.75, width: 1.5, depth: 0.7, height: 0.9, wall_columns: 75, wall_rows: 50, leg_m: 0,
    drawer_count: 3, drawer_inner_mm: [{ x: 600, y: 500, z: 120 }, { x: 600, y: 500, z: 120 }, { x: 600, y: 500, z: 120 }],
};

describe('drawer slides', () => {
    it('starts with every drawer shut and shows nothing from inside', () => {
        const slides = new DrawerSlides();
        expect(slides.wanted('a')).toBe(-1);
        expect(slides.pose('a')).toEqual(SHUT_DRAWERS);
        expect(slides.shows_items('a', 0)).toBe(false);
    });

    it('slides out over time and shows its items only when fully out', () => {
        const slides = new DrawerSlides();
        expect(slides.open('a', 1, false)).toBe(true);
        expect(slides.open('a', 1, false)).toBe(false);
        slides.step(0);
        expect(slides.step(100).is_moving).toBe(true);
        expect(slides.shows_items('a', 1)).toBe(false);
        slides.step(200);
        const done = slides.step(300);
        expect(done.is_moving).toBe(false);
        expect(done.settled).toEqual(['a']);
        expect(slides.shows_items('a', 1)).toBe(true);
        expect(slides.wanted('a')).toBe(1);
    });

    it('hides its items at once when asked to close, and is forgotten once shut', () => {
        const slides = new DrawerSlides();
        slides.open('a', 0, true);
        expect(slides.shows_items('a', 0)).toBe(true);
        expect(slides.close('a', false)).toBe(true);
        expect(slides.shows_items('a', 0)).toBe(false);
        expect(slides.wanted('a')).toBe(-1);
        slides.step(0); slides.step(100); slides.step(200); slides.step(300);
        expect(slides.pose('a')).toEqual(SHUT_DRAWERS);
        expect(slides.close('a', false)).toBe(false);
    });

    it('shuts the other drawer of the bench when a second one is pulled out, and snaps with reduced motion', () => {
        const slides = new DrawerSlides();
        slides.open('a', 0, true);
        slides.open('a', 2, true);
        expect(slides.wanted('a')).toBe(2);
        expect(slides.shows_items('a', 0)).toBe(false);
        slides.close('a', true);
        expect(slides.pose('a')).toEqual(SHUT_DRAWERS);
    });
});

describe('closed cabinet', () => {
    const build = (pose: typeof SHUT_DRAWERS): THREE.Group => { const group = new THREE.Group(); build_cabinet(frame, pose, group); group.updateMatrixWorld(true); return group; };

    it('is a solid body with full-width drawer fronts, and nothing of a drawer out when shut', () => {
        const group = build(SHUT_DRAWERS);
        const body = group.getObjectByName('cabinet') as THREE.Mesh;
        const box = new THREE.Box3().setFromObject(body);
        expect(box.min.x).toBeCloseTo(frame.left_x, 6);
        expect(box.max.x).toBeCloseTo(frame.left_x + frame.width, 6);
        expect(box.min.y).toBeCloseTo(0, 6);
        expect(box.max.z - box.min.z).toBeCloseTo(frame.depth, 6);
        expect(group.children.filter(child => child.name.startsWith('drawerbox:'))).toHaveLength(3);
        // Only fronts and handles: a floor and walls would be hidden clutter that clicks could hit.
        expect(group.getObjectByName('drawerbox:0')?.children).toHaveLength(2);
        expect(group.children.filter(child => child.name === 'door')).toHaveLength(0);
    });

    it('gives the drawer that is out a floor and walls, and its front clears the cabinet by the whole travel', () => {
        const group = build({ drawer: 1, extent: 1 });
        const out = group.getObjectByName('drawerbox:1') as THREE.Group;
        expect(out.children).toHaveLength(5);
        const front = out.children[0] as THREE.Mesh;
        expect(new THREE.Box3().setFromObject(front).min.z).toBeCloseTo(frame.depth / 2 + 0.54, 6);
        const shut = build({ drawer: 1, extent: 0 }).getObjectByName('drawerbox:1') as THREE.Group;
        expect(new THREE.Box3().setFromObject(shut.children[0] as THREE.Mesh).min.z).toBeCloseTo(frame.depth / 2, 6);
    });
});

it('picks the empty machine table by its top or leg without making a leg a drop surface', () => {
    const room = new THREE.Group();
    room.add(build_bench({ ...frame, leg_m: 0.04, wall_columns: 0, wall_rows: 0, drawer_count: 0 }, new THREE.Texture(), SHUT_DRAWERS));
    room.updateMatrixWorld(true);
    const top = new THREE.Raycaster(new THREE.Vector3(0, 2, 0), new THREE.Vector3(0, -1, 0));
    const leg = new THREE.Raycaster(new THREE.Vector3(0.71, 0.4, 2), new THREE.Vector3(0, 0, -1));
    expect(bench_part_click(first_bench_part(top, room, true)!).slot_id).toBe('a');
    expect(bench_part_click(first_bench_part(leg, room, true)!).slot_id).toBe('a');
    expect(first_bench_part(leg, room)).toBeUndefined();
});
