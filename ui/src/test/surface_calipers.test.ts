// External
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';

// Ours
import type { CaliperProbe, ProbeHit, SectionContact } from '../three/workshop/caliper_probe';
import { SurfaceCalipers, snap_contact } from '../three/workshop/surface_calipers';
import type { WorkpieceView } from '../three/WorkpieceView';

const UP = new THREE.Vector3(0, 0, 1);

/** SYNTHETIC probe over a flat top at Z 10 seen from above at 0.1 mm per pixel; the stock ends at X 20. */
function probe(x: number, options: { is_free?: boolean; section?: SectionContact } = {}): CaliperProbe {
    const cast = (dx: number, dy: number): ProbeHit | null => {
        const at = x + dx * 0.1;
        return at > 20 ? null : { point: new THREE.Vector3(at, 5 + dy * 0.1, 10), normal: UP.clone(), distance: 50 };
    };
    return { cast, offset_px: p => [(p.x - x) / 0.1, (p.y - 5) / 0.1], section: () => options.section ?? null, is_free: options.is_free ?? false };
}

/** Calipers on a SYNTHETIC stock frame with 0.1 mm samples. */
function calipers() {
    const root = new THREE.Group();
    const view = { root, sample_at: (world: THREE.Vector3) => ({ position_mm: world.toArray(), pitch_mm: 0.1 }) } as unknown as WorkpieceView;
    return { root, tool: new SurfaceCalipers(view) };
}

const at = (x: number): THREE.Vector3 => new THREE.Vector3(x, 5, 10);

describe('caliper snapping', () => {
    it('snaps to an edge within reach, not to a far one, and not while Alt is held', () => {
        const near = probe(19.6);
        const snapped = snap_contact(near, near.cast(0, 0)!, 0.1, null);
        expect(snapped.kind).toBe('Edge');
        expect(Math.abs(snapped.point.x - 20)).toBeLessThanOrEqual(0.1);
        const far = probe(10);
        expect(snap_contact(far, far.cast(0, 0)!, 0.1, null).kind).toBe('Surface');
        const free = probe(19.6, { is_free: true });
        expect(snap_contact(free, free.cast(0, 0)!, 0.1, null)).toMatchObject({ kind: 'Surface', point: { x: 19.6 } });
    });
});

describe('caliper contacts', () => {
    it('keeps the marks in the stock frame, so they follow a moving table', () => {
        const { root, tool } = calipers();
        tool.measure(at(5), true, probe(5));
        expect(tool.measure(at(9), true, probe(9))).toContain('4.00 mm');
        const line = root.children[0] as THREE.Line;
        line.geometry.computeBoundingBox();
        expect(line.parent).toBe(root);
        expect(line.geometry.boundingBox!.containsPoint(at(5)) && line.geometry.boundingBox!.containsPoint(at(9))).toBe(true);
    });

    it('marks the reading as earlier once a jaw loses its surface, and recovers when it returns', () => {
        const { tool } = calipers();
        tool.measure(at(5), true, probe(5));
        tool.measure(at(9), true, probe(9));
        const intact = (): number => 0.3; // three samples above the face, as it was measured
        expect(tool.revalidate(intact, null)).toBe(false);
        expect(tool.text).not.toContain('Earlier');
        const cut_deeper = (point: THREE.Vector3): number => (point.x > 8 ? 2.3 : 0.3);
        expect(tool.revalidate(cut_deeper, null)).toBe(true);
        expect(tool.text).toMatch(/^Earlier: .*a jaw lost its surface$/);
        expect(tool.revalidate(intact, null)).toBe(true);
        expect(tool.text).not.toContain('Earlier');
        expect(tool.revalidate(() => null, null)).toBe(true);
        expect(tool.text).toContain('Earlier');
    });

    it('marks a section reading as earlier when its plane moves or is put away', () => {
        const { tool } = calipers();
        const jaw = (x: number): SectionContact => ({ point: at(x), spacing_mm: 0.1, is_edge: true, plane: 'z:7', distance: 1 });
        tool.measure(at(5), true, probe(5, { section: jaw(5) }));
        expect(tool.measure(at(9), true, probe(9, { section: jaw(9) }))).toContain('4.00 mm');
        expect(tool.revalidate(() => null, 'z:7')).toBe(false);
        expect(tool.revalidate(() => null, 'z:6')).toBe(true);
        expect(tool.text).toContain('Earlier');
        tool.revalidate(() => null, 'z:7');
        expect(tool.text).not.toContain('Earlier');
        tool.revalidate(() => null, null);
        expect(tool.text).toContain('Earlier');
    });
});
