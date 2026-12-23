import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { build_operator_panel, keep_dials_only, LIGHT } from '../three/workshop/operator_panel';
import { Glide } from '../three/workshop/glide';
import { fractions } from '../three/workshop/pendant_tray';
import { ComponentLabel } from '../three/workshop/component_label';

describe('machine controls and inspection', () => {
    it('keeps the light reachable on a compact panel and tags the entire key', () => {
        const panel = build_operator_panel(false);
        keep_dials_only(panel);
        const parts: string[] = [];
        panel.traverseVisible(node => { if (node.name === LIGHT) parts.push(node.userData.tag); });
        expect(parts).toEqual(Array(5).fill('button:work_light'));
    });

    it('does not glide a restored tray pose back to its original placement', () => {
        const tray = new THREE.Group();
        tray.userData.tray_for = 'mill';
        const glide = new Glide();
        glide.start(new Map([['hand', tray]]), new Map([['hand', new THREE.Vector3(1, 0, 0)]]), false);
        tray.position.x = .15;
        expect(glide.step()).toBe(false);
        expect(tray.position.x).toBe(.15);
    });

    it('limits a shallow model cap to half depth and restores its exact matrix', async () => {
        const { depress_face } = await import('../three/workshop/scene_pointer');
        const mesh = new THREE.Mesh(new THREE.BoxGeometry(3, 3, 0.5));
        mesh.matrixAutoUpdate = false;
        mesh.matrix.makeRotationX(Math.PI / 2);
        mesh.updateMatrixWorld(true);
        const initial = mesh.matrix.clone();
        const release = depress_face(mesh, new THREE.Vector3(0, 1, 0));
        expect(mesh.matrix.elements[13]).toBeCloseTo(.25);
        release();
        expect(mesh.matrix.equals(initial)).toBe(true);
    });

    it('clamps both axes in the turned host frame and centres a tight fit', () => {
        const tray = { key: 'test', group: new THREE.Group(), centre: new THREE.Vector3(1, 0, 1), yaw: Math.PI / 2, span: new THREE.Vector3(.5, 0, .1), changed: false };
        expect(fractions(tray, new THREE.Vector3(2, 0, 2))).toEqual([0, 1]);
        tray.span.z = 0;
        expect(fractions(tray, tray.centre)).toEqual([.5, .5]);
    });

    it('delays hover, preserves a pin across pointer movement and dismisses a removed link', () => {
        const seen: (string | null)[] = [];
        const label = new ComponentLabel(value => seen.push(value?.text ?? null));
        const camera = new THREE.PerspectiveCamera();
        camera.position.z = 1;
        const node = new THREE.Group();
        node.userData.instrument = { kind: 'axis', axis_id: 'X', is_rotary: false };
        const hit = { id: 'm', node, point: new THREE.Vector3(), mesh: null, panel: null, is_core: false, detail_label: 'X axis' };
        const canvas = { clientWidth: 100, clientHeight: 100 } as HTMLCanvasElement;
        label.target(hit, false, 0);
        label.frame(249, camera, canvas, [node]);
        expect(seen).toHaveLength(0);
        label.frame(250, camera, canvas, [node]);
        expect(seen).toEqual(['X axis · Reading: Unavailable']);
        label.target(hit, true, 251);
        label.target(null, false, 252);
        label.frame(252, camera, canvas, [node]);
        expect(seen.at(-1)).toContain('X axis');
        label.frame(253, camera, canvas, []);
        expect(seen.at(-1)).toBeNull();
        expect(label.dismiss()).toBe(false);
    });
});

describe('ordered board frames', () => {
    it('keeps an incomplete tail on its own connection and preserves all complete records', async () => {
        const { BoardFrames, parse_report } = await import('../workshop/status_report');
        const frames = new BoardFrames();
        const both = frames.take('<Idle|F:1200,85><Run|F:600,,85><Al');
        expect(both.map(line => parse_report(line)?.override_percent)).toEqual([85, null]);
        expect(frames.take('arm|MPos:0,0,0>')).toEqual(['<Alarm|MPos:0,0,0>']);
        expect(new BoardFrames().take('arm|MPos:0,0,0>').map(parse_report)).toEqual([null]);
    });
});
