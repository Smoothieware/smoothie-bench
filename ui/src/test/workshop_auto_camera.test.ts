// External
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';

// Ours
import { auto_pose, corners, framed_points } from '../three/workshop/auto_camera';
import { MachineNavigation } from '../three/workshop/machine_navigation';
import { MachineStage } from '../three/workshop/machine_stage';
import { work_frame } from '../three/workshop/work_frame';
import { RoomCamera } from '../three/workshop/room_camera';
import { ViewShift } from '../three/panel_pick';

const WORK = corners(new THREE.Box3(new THREE.Vector3(0.1, 0, -0.05), new THREE.Vector3(0.3, 0.02, 0.05)));

/** Where the points land on screen, in pixels, for a canvas whose right `dock` is covered. */
function on_screen(pose: { eye: { x: number; y: number; z: number }; target: { x: number; y: number; z: number } }, points: THREE.Vector3[], width: number, height: number, dock: number): { x: number[]; y: number[] } {
    const camera = new THREE.PerspectiveCamera(40, width / height, 0.001, 100);
    const shift = new ViewShift(() => camera);
    shift.apply(width, height);
    shift.set(dock);
    camera.position.copy(pose.eye);
    camera.lookAt(pose.target.x, pose.target.y, pose.target.z);
    camera.updateMatrixWorld();
    const pixels = points.map(point => point.clone().project(camera));
    return { x: pixels.map(p => (p.x + 1) * width / 2), y: pixels.map(p => (1 - p.y) * height / 2) };
}

describe('auto camera', () => {
    it.each([[1280, 720, 0, 0, 0], [1280, 720, 480, 0, 50], [1600, 900, 0, 380, 50], [1600, 900, 500, 380, 50], [720, 960, 200, 250, 60]])(
        'keeps the work large and inside the free part of a %i x %i canvas (dock %i, left %i, top %i)',
        (width, height, dock, left, top) => {
            for (const yaw of [0, 0.8, -2.5]) {
                const pose = auto_pose({ points: WORK, fov_deg: 40, width: width - dock, height, insets: { left, top }, yaw_rad: yaw, pitch_rad: 0.45 });
                const { x, y } = on_screen(pose, WORK, width, height, dock);
                expect(Math.min(...x)).toBeGreaterThan(left);
                expect(Math.max(...x)).toBeLessThan(width - dock);
                expect(Math.min(...y)).toBeGreaterThan(top);
                expect(Math.max(...y)).toBeLessThan(height);
                const fill = Math.max((Math.max(...x) - Math.min(...x)) / (width - dock - left), (Math.max(...y) - Math.min(...y)) / (height - top));
                expect(fill).toBeGreaterThan(0.65);
            }
        },
    );

    it('widens for a tool near the work and ignores a parked one', () => {
        const alone = new THREE.Box3().setFromPoints(framed_points(WORK, null)!);
        const parked = new THREE.Box3().setFromPoints(framed_points(WORK, new THREE.Vector3(2, 1, 2))!);
        const near = new THREE.Box3().setFromPoints(framed_points(WORK, new THREE.Vector3(0.33, 0.09, 0))!);
        expect(parked).toEqual(alone);
        expect(near.max.x).toBeCloseTo(0.33);
        expect(near.max.y).toBeCloseTo(0.09);
    });

    it('frames nothing without work, however close the tool', () => {
        expect(framed_points([], new THREE.Vector3(1, 1, 1))).toBeNull();
    });

    it('asks for the whole machine while the blank or the cutter still needs hands', () => {
        const mount = { on_machine: { machine: 'mill', mount: 'work_area' } };
        const items = (hold: string, tool_tight: boolean) => ({
            blank: { kind: 'stock', location: mount, state: { hold, tight: false } },
            cutter: { kind: 'tool', location: { on_machine: { machine: 'mill', mount: 'tool_mount' } }, state: { hold: 'resting', tight: tool_tight } },
        }) as unknown as Parameters<typeof work_frame>[0]['items'];
        const frame = (hold: string, tool_tight: boolean) => work_frame({ id: 'mill', parts: { bounds: () => WORK }, items: items(hold, tool_tight), groups: new Map(), tracking: { read: () => 'Board disconnected' } });
        expect(frame('resting', true)).toBeNull();
        expect(frame('vised', true)).toBeNull();
        expect(frame('glued', false)).toBeNull();
        expect(frame('glued', true)).not.toBeNull();
    });

    /** A view of a one-metre machine with a small workpiece on it. */
    function visit(): { navigation: MachineNavigation; eye: RoomCamera; clock: { now: number }; work: { points: THREE.Vector3[] } } {
        const stage = new MachineStage();
        const host = new THREE.Group().add(new THREE.Mesh(new THREE.BoxGeometry(1, 0.6, 0.7)));
        stage.prepare('host', new Map([['host', host]]), {}, () => true);
        const eye = new RoomCamera(() => 'machine:host');
        const clock = { now: 0 };
        const work = { points: WORK };
        const navigation = new MachineNavigation({ eye, stage, wake: () => {}, now: () => clock.now, frame: () => work.points });
        navigation.enter({ workshop: 'w', item: 'host', definition: 'd', bench: 'b' });
        navigation.layout(1280, 720, true);
        clock.now = 1000;
        navigation.step();
        return { navigation, eye, clock, work };
    }

    /** Advance frames until the camera rests. */
    function settle(navigation: MachineNavigation, clock: { now: number }): number {
        for (let frame = 0; frame < 400; frame++) {
            clock.now += 16;
            if (!navigation.step()) return frame;
        }
        throw new Error('the camera never rested');
    }

    it('starts on the work, follows it when it moves, then rests', () => {
        const { navigation, eye, clock, work } = visit();
        expect(navigation.auto).toBe(true);
        settle(navigation, clock);
        expect(eye.displayed().target.x).toBeCloseTo(0.2, 1);
        work.points = WORK.map(point => point.clone().add(new THREE.Vector3(0.2, 0, 0)));
        expect(settle(navigation, clock)).toBeGreaterThan(1);
        expect(eye.displayed().target.x).toBeCloseTo(0.4, 1);
    });

    it('yields to a pan and returns when asked', () => {
        const { navigation, eye, clock } = visit();
        settle(navigation, clock);
        const framed = eye.displayed();
        navigation.pan(200, 0);
        expect(navigation.auto).toBe(false);
        settle(navigation, clock);
        expect(new THREE.Vector3().copy(eye.displayed().target).distanceTo(framed.target as THREE.Vector3)).toBeGreaterThan(0.01);
        expect(navigation.toggle_auto()).toBe(true);
        settle(navigation, clock);
        expect(new THREE.Vector3().copy(eye.displayed().target).distanceTo(framed.target as THREE.Vector3)).toBeLessThan(0.005);
        expect(navigation.toggle_auto()).toBe(false);
    });

    it('stays on while the player turns around the work', () => {
        const { navigation, eye, clock } = visit();
        settle(navigation, clock);
        navigation.drag(80, 0);
        expect(navigation.auto).toBe(true);
        settle(navigation, clock);
        expect(eye.displayed().target.x).toBeCloseTo(0.2, 1);
    });

    it('keeps the whole machine in view after Front and fit', () => {
        const { navigation, eye, clock } = visit();
        settle(navigation, clock);
        const close = new THREE.Vector3().copy(eye.displayed().eye);
        navigation.home();
        settle(navigation, clock);
        expect(navigation.auto).toBe(false);
        expect(close.distanceTo(eye.displayed().eye as THREE.Vector3)).toBeGreaterThan(0.1);
        expect(navigation.toggle_auto()).toBe(true);
        settle(navigation, clock);
        expect(close.distanceTo(eye.displayed().eye as THREE.Vector3)).toBeLessThan(0.005);
    });
});
