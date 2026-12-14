import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { build_model } from '../three/workshop/models/registry';
import { build_stack_light } from '../three/workshop/stack_light';
import { build_operator_panel } from '../three/workshop/operator_panel';
import { mount_controls, PANEL, TOWER } from '../three/workshop/control_mount';

const catalogue = readFileSync(resolve(process.cwd(), '../crates/bench_workshop/catalogue/machines.toml'), 'utf8');
const machines = catalogue.split(/^\[\[/m).flatMap(block => {
    const id = /^id = "([^"]+)"/m.exec(block)?.[1];
    const size = /^size_mm = \[(\d+), (\d+), (\d+)\]/m.exec(block);
    return id !== undefined && size !== null && /^kind = "machine"/m.test(block) ? [{ id, size: size.slice(1).map(Number) as [number, number, number] }] : [];
});

function dressed(entry: { id: string; size: [number, number, number] }): THREE.Group | null {
    const visual = build_model({ id: entry.id, name: entry.id, size_mm: entry.size, visual: { shape: 'machine', color: '#888888', accent: '#444444' } });
    if (visual === null) return null;
    const item = new THREE.Group();
    item.add(visual, build_stack_light('ready'), build_operator_panel(true));
    return item;
}

/** Distance from a point along a direction to the nearest solid mesh, ignoring the controls. */
function gap(item: THREE.Group, from: THREE.Vector3, direction: THREE.Vector3): number {
    const meshes: THREE.Mesh[] = [];
    item.traverse(node => { if (node instanceof THREE.Mesh && !isControl(node, item)) meshes.push(node); });
    const caster = new THREE.Raycaster(from, direction, 0, 1);
    return caster.intersectObjects(meshes, false)[0]?.distance ?? Infinity;
}

function isControl(node: THREE.Object3D, root: THREE.Object3D): boolean {
    for (let at: THREE.Object3D | null = node; at !== null && at !== root; at = at.parent) if (at.name === TOWER || at.name === PANEL) return true;
    return false;
}

describe('machine controls are attached to the machine', () => {
    it('has machines to check', () => expect(machines.length).toBeGreaterThan(10));
    for (const entry of machines) {
        const item = dressed(entry);
        if (item === null) continue;
        it(`${entry.id}: tower stands on a surface and the operator box touches the frame`, () => {
            const mounting = mount_controls(item);
            item.updateMatrixWorld(true);
            expect(mounting).not.toBeNull();
            expect(mounting!.tower.on, 'tower fell back to floating').not.toBe('fallback');
            expect(mounting!.panel.on, 'panel fell back to floating').not.toBe('fallback');
            const tower = item.getObjectByName(TOWER)!;
            const foot = tower.getWorldPosition(new THREE.Vector3());
            const below = gap(item, foot.clone().add(new THREE.Vector3(0, 0.01, 0)), new THREE.Vector3(0, -1, 0));
            expect(below, 'tower foot is not on a surface').toBeLessThan(0.0125);
                        const panel = item.getObjectByName(PANEL)!;
            const back = panel.getWorldPosition(new THREE.Vector3());
            if (mounting!.panel.leg !== undefined) {
                // A console on a ground pedestal: the post reaches the machine's lowest point.
                const floor = new THREE.Box3().setFromObject(item).min.y;
                expect(Math.abs(back.y - mounting!.panel.leg * 1 - floor), 'pedestal does not reach the ground').toBeLessThan(0.02);
            } else if (mounting!.panel.face === 'top') {
                // A console rests on a flat top: its lowest edge touches the surface (origin is half its height times cos 60 degrees above it).
                const lift = (0.115 * mounting!.panel.scale / 2) * Math.cos(Math.PI / 4);
                const down = gap(item, back.clone().add(new THREE.Vector3(0, 0.01, 0)), new THREE.Vector3(0, -1, 0));
                expect(Math.abs(down - 0.01 - lift), 'console is not resting on a surface').toBeLessThan(0.0125);
            } else {
                const outward = new THREE.Vector3(mounting!.panel.face === 'right' ? 1 : 0, 0, mounting!.panel.face === 'right' ? 0 : 1);
                const behind = gap(item, back.clone().add(outward.clone().multiplyScalar(0.01)), outward.clone().negate());
                expect(behind, 'operator box back is not against a surface').toBeLessThan(0.0125 + (panel.userData['standoff'] as number) + 0.0005);
            }
            const names = new Set<string>();
            panel.traverse(node => names.add(node.name));
            expect(names.has('estop') && names.has('power') && names.has('start') && names.has('stop'), 'panel lacks a clickable control').toBe(true);
            // The pointer must reach the emergency stop and the power switch: a ray from in front of the panel hits them first.
            const everything: THREE.Object3D[] = [];
            item.traverse(node => { if (node instanceof THREE.Mesh) everything.push(node); });
            for (const wanted of ['estop', 'power']) {
                const target = panel.getObjectByName(wanted)!;
                const aim = target.getWorldPosition(new THREE.Vector3());
                const facing = new THREE.Vector3(0, 0, 1).transformDirection(panel.matrixWorld);
                const caster = new THREE.Raycaster(aim.clone().add(facing.clone().multiplyScalar(0.3)), facing.clone().negate(), 0, 1);
                expect(caster.intersectObjects(everything, false)[0]?.object.name, `${wanted} cannot be clicked`).toBe(wanted);
            }
            const again = performance.now();
            mount_controls(item, `timing:${entry.id}`);
            const first = performance.now() - again;
            const cached = performance.now();
            mount_controls(item, `timing:${entry.id}`);
            expect(performance.now() - cached, `cached mount is slow (first ${first.toFixed(0)} ms)`).toBeLessThan(20);
            expect(mounting!.panel.support, 'nothing behind the operator box').toBeGreaterThanOrEqual(1);
        });
    }
});
