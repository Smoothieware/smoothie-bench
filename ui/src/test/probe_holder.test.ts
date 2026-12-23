import { describe, expect, it } from 'vitest';
import { Box3, BoxGeometry, Group, Mesh, Ray, Vector3 } from 'three';
import { slot_under, slot_world } from '../three/workshop/rack_slots';
import type { ShopEntry, Workshop } from '@shared-types/generated';
import { build_item_visual } from '../three/workshop/item_visual';
import { drawbar_holder } from '../three/workshop/models/probing';
import { fit_rotating_cutter, update_fitted_tool_poses } from '../three/workshop/fitted_tool_poses';
import { note_active_tool } from '../workshop/spindle_contents';

const probe = { id: 'probe_wireless', name: 'Wireless Z probe', size_mm: [40,40,110], sim_tool: 'probe_tip_2mm',
    visual: { shape: 'cylinder', color: '#ccc', accent: '#222' } } as unknown as ShopEntry;

describe('tool changer measuring instruments', () => {
    it('clears both jaw edges and the nose throughout the permitted seating error', () => {
        const flange = drawbar_holder(12).getObjectByName('grooved_flange_and_taper');
        if (!(flange instanceof Mesh)) throw new Error('missing flange');
        const vertices = flange.geometry.getAttribute('position');
        // Intersect the actual revolved profile with the two extreme jaw planes.
        const profile = flange.geometry.parameters.points as Array<{ x: number; y: number }>;
        for (const plane of [43.9, 48.1, 50.9]) {
            const radii = profile.flatMap((start, index) => {
                const end = profile[index + 1];
                if (!end || start.y > plane || end.y < plane || start.y === end.y) return [];
                return [start.x + (end.x - start.x) * (plane - start.y) / (end.y - start.y)];
            });
            expect(radii).toHaveLength(1);
            expect(Math.max(...radii) + 0.25).toBeLessThan(plane === 50.9 ? 13.3 : 14.5);
        }
        let radius = 0;
        for (let i = 0; i < vertices.count; i++) {
            radius = Math.max(radius, Math.hypot(vertices.getX(i), vertices.getZ(i)));
        }
        expect(radius - 14.5 - 0.25).toBeGreaterThan(4);
        expect(44 - 2 * (radius + 0.25)).toBeGreaterThan(5);
    });

    it('picks the actual opening on a rotated carrier and preserves physical order', () => {
        const host = new Group();
        host.rotation.x = -Math.PI / 2;
        host.scale.setScalar(0.001);
        host.position.set(1, 2, 3);
        for (const [index, name] of ['t9', 't0'].entries()) {
            const mark = new Group();
            mark.name = 'slot:rack:' + name;
            mark.position.set(44 * index, 0, -92);
            host.add(mark);
            for (const side of [-1, 1]) {
                const jaw = new Mesh(new BoxGeometry(5, 37, 4));
                jaw.name = 'drawbar_fork';
                jaw.position.set(mark.position.x + side * 17, -3, -46);
                host.add(jaw);
            }
        }
        const pick = (x: number): number | null => slot_under(host, new Ray(new Vector3(1 + x / 1000, 3, 3), new Vector3(0, -1, 0)));
        expect(pick(0)).toBe(1);
        expect(pick(14.4)).toBe(1);
        expect(pick(14.6)).toBeNull();
        expect(pick(22)).toBeNull();
        expect(pick(44)).toBe(2);
        expect(slot_world(host, 2)?.x).toBeCloseTo(1.044, 6);
    });

    it.each([
        ['endmill_3mm', 'Upcut end mill 3 mm'],
        ['endmill_ball', 'Ball end mill 5 mm'],
    ])('keeps the cutting edge of %s below the shank and on the holder datum', (id, name) => {
        const tool = new Group();
        const entry = { ...probe, id, name, size_mm: [30, 30, 50] as [number, number, number] };
        tool.add(build_item_visual(entry));
        for (const repeat of [1, 2]) {
            fit_rotating_cutter(tool, 0.05);
            tool.updateMatrixWorld(true);
            const bounds = (part: string): Box3 => new Box3().setFromObject(tool.getObjectByName(part)!);
            expect(bounds('flutes').min.y).toBeCloseTo(-0.025, 6);
            expect(bounds('flutes').max.y).toBeCloseTo(bounds('shank').min.y, 6);
            expect(bounds('pull_stud').max.y).toBeCloseTo(0.074, 6);
            expect(tool.children.filter(child => child.name === 'drawbar_holder'), String(repeat)).toHaveLength(1);
        }
        const loose = build_item_visual(entry);
        expect(loose.getObjectByName('spinning_tool')?.rotation.x).toBeCloseTo(0, 10);
    });

    it('keeps the ruby centre on the programmed point through pickup and return', () => {
        const scene = new Group(), host = new Group(), tool = new Group();
        scene.add(host, tool);
        tool.add(build_item_visual(probe));
        const ball = tool.getObjectByName('ruby_ball')!;
        const slot = new Group(), spindle = new Group(), fork = new Group();
        slot.name = 'slot:rack:t1';
        fork.name = 'drawbar_fork';
        spindle.name = 'tool_tip:spindle';
        host.add(slot, spindle, fork);
        slot.position.set(0.04,-0.092,0.285);
        spindle.position.set(0.1,0.2,0.3);
        const items = { probe: { kind: 'tool', catalogue_id: probe.id, item_id: 'probe',
            location: { on_machine: { machine: 'test_mill', mount: { changer_slot: { n: 1 } } } } } } as unknown as Workshop['items'];
        for (const target of [slot, spindle, slot]) {
            note_active_tool('test_mill', target === slot ? null : probe.sim_tool);
            update_fitted_tool_poses({ meshes: new Map([['probe',tool],['test_mill',host]]), items,
                catalogue: new Map([[probe.id,probe]]), carried: () => false });
            expect(ball.getWorldPosition(new Vector3()).distanceTo(target.position)).toBeLessThan(1e-7);
            expect(new Box3().setFromObject(ball).getSize(new Vector3()).y).toBeCloseTo(0.002,6);
        }
    });

    it('puts the 16 mm setter pad 40 mm above the bed', () => {
        const setter = build_item_visual({ ...probe, id: 'tool_height_sensor', size_mm: [40,40,40] });
        setter.updateMatrixWorld();
        const pad = new Box3().setFromObject(setter.getObjectByName('contact_pad')!);
        expect(pad.max.y).toBeCloseTo(0.02,6);
        expect(pad.max.x-pad.min.x).toBeCloseTo(0.016,6);
    });
});
