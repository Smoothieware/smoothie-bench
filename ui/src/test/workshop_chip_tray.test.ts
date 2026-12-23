import { InstancedMesh, Matrix4, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { ChipTray } from '../three/workshop/chip_tray';

const unblocked = () => false;
const burst = { at: new Vector3(0, 0.02, 0), amount: 100, seed: 'mill/2/7', color: 0xbcb8a9, now: 0, reduced: false, blocked: unblocked };

describe('decorative milling residue', () => {
    it('reuses settled transforms during flight and repacks them after sweeping', () => {
        const tray = new ChipTray(1, 1);
        const mesh = tray.root.children[0] as InstancedMesh;
        const chip = { x: 0, z: 0, angle: 0, color: 0xffffff };
        tray.restore([chip, { ...chip, x: 0.1 }]);
        tray.step(0, false, unblocked);
        tray.burst(burst);
        tray.step(10, false, unblocked);
        expect(mesh.count).toBe(14);
        tray.sweep(null, new Vector3());
        tray.step(20, false, unblocked);
        const matrix = new Matrix4();
        mesh.getMatrixAt(0, matrix);
        expect(matrix.elements[12]).toBeCloseTo(0.1);
        expect(mesh.count).toBe(13);
        tray.dispose();
    });

    it('settles identically regardless of intermediate draw times', () => {
        const early = new ChipTray(1, 1);
        const late = new ChipTray(1, 1);
        early.burst(burst);
        late.burst(burst);
        early.step(35, false, unblocked);
        early.step(200, false, unblocked);
        late.step(200, false, unblocked);
        expect(early.snapshot()).toHaveLength(12);
        expect(early.snapshot()).toEqual(late.snapshot());
        early.dispose();
        late.dispose();
    });

    it('bounds bursts and discards interrupted flights', () => {
        const tray = new ChipTray(1, 1);
        for (let index = 0; index < 5; index++) tray.burst({ ...burst, now: index });
        expect(tray.omitted).toBe(20);
        tray.quiet();
        tray.step(200, false, unblocked);
        expect(tray.has_chips).toBe(false);
        tray.burst({ ...burst, reduced: true, blocked: () => true });
        expect(tray.snapshot()).toEqual([]);
        tray.dispose();
    });

    it('clears the whole swept segment and preserves other residue', () => {
        const tray = new ChipTray(1, 1);
        const chip = { x: 0, z: 0.01, angle: 0, color: 0xffffff };
        const outside = { ...chip, z: 0.04 };
        tray.restore([chip, outside]);
        expect(tray.sweep(new Vector3(-0.3, 0, 0), new Vector3(0.3, 0, 0))).toBe(true);
        expect(tray.snapshot()).toEqual([outside]);
        expect(tray.sweep(null, null)).toBe(true);
        expect(tray.snapshot()).toEqual([]);
        tray.dispose();
    });
});
