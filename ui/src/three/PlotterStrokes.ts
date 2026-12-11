// External
import { BufferGeometry, Group, Line, LineBasicMaterial, SRGBColorSpace, Vector3 } from 'three';

// Ours
import type { PlotterStroke } from '../services/plotter_guards';

/** Height the lines are drawn above the sheet so the stock surface does not hide them, mm. */
const LIFT_MM = 0.02;

/** The pen strokes of a sheet as one line per stroke (one pixel wide: pen width is not drawn). */
export class PlotterStrokes {
    /** Parent of the lines, in the part frame. */
    public readonly root: Group = new Group();

    /** Replaces the drawn strokes. */
    public set(strokes: readonly PlotterStroke[]): void {
        this.dispose();
        for (const stroke of strokes) {
            const points = stroke.points.map(([x, y, z]) => new Vector3(x, y, z + LIFT_MM));
            const material = new LineBasicMaterial();
            const [r, g, b] = stroke.color;
            material.color.setRGB(r / 255, g / 255, b / 255, SRGBColorSpace);
            this.root.add(new Line(new BufferGeometry().setFromPoints(points), material));
        }
    }

    /** Releases the GPU resources of every line. */
    public dispose(): void {
        for (const child of [...this.root.children]) {
            if (child instanceof Line) {
                child.geometry.dispose();
                (child.material as LineBasicMaterial).dispose();
            }
            child.removeFromParent();
        }
    }
}
