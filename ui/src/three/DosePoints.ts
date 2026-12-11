// External
import { BufferGeometry, Float32BufferAttribute, Group, Points, PointsMaterial } from 'three';

// Ours
import type { Heightfield } from '../format/heightfield';

/** The laser dose map as one point per dosed sample, coloured from dim red (little) to yellow (the most). */
export class DosePoints {
    /** Parent of the points, in the part frame. */
    public readonly root: Group = new Group();

    /** Replaces the shown map; the points lie on the plane `z`, mm. */
    public set(map: Heightfield | null, z: number, is_mark = false): void {
        this.dispose();
        if (map === null) return;
        const most = map.top.reduce((max, dose) => (dose > max ? dose : max), 0);
        if (most <= 0) return;
        const positions: number[] = [];
        const colors: number[] = [];
        map.top.forEach((dose, index) => {
            if (!(dose > 0)) return;
            const column = index % map.width;
            const row = Math.floor(index / map.width);
            positions.push(map.origin_x_mm + column * map.pitch_mm, map.origin_y_mm + row * map.pitch_mm, z);
            if (is_mark) {
                // Light tan fading into the char colour as the darkening grows.
                const light = 1 - Math.min(1, dose);
                colors.push(0.16 + 0.66 * light, 0.1 + 0.57 * light, 0.06 + 0.38 * light);
                return;
            }
            const share = Math.sqrt(dose / most);
            colors.push(0.3 + 0.7 * share, share * share, 0);
        });
        const geometry = new BufferGeometry();
        geometry.setAttribute('position', new Float32BufferAttribute(positions, 3));
        geometry.setAttribute('color', new Float32BufferAttribute(colors, 3));
        this.root.add(new Points(geometry, new PointsMaterial({ size: map.pitch_mm, vertexColors: true })));
    }

    /** Releases the GPU resources. */
    public dispose(): void {
        for (const child of [...this.root.children]) {
            if (child instanceof Points) {
                child.geometry.dispose();
                (child.material as PointsMaterial).dispose();
            }
            child.removeFromParent();
        }
    }
}
