// External
import { BufferGeometry, Line, LineBasicMaterial, Vector3 } from 'three';

// Ours
import type { WorkpieceHover, WorkpieceView } from '../WorkpieceView';
import { STAGE_LAYER } from './stage_focus';

/** Two contacts on the rendered surface, in the moving stock's own millimetres. */
export class SurfaceCalipers {
    private first: WorkpieceHover | null = null;
    private frozen: string | null = null;
    private line: Line<BufferGeometry, LineBasicMaterial> | null = null;

    public constructor(private readonly view: WorkpieceView) {}

    /** Hover previews a span. Click to set each jaw, then click again for a new span. */
    public measure(world: Vector3, commit: boolean): string {
        if (this.frozen && !commit) return this.frozen;
        const contact = this.view.sample_at(world);
        if (!contact) return 'Point just inside the edge of the material.';
        if (!this.first || this.frozen) {
            if (!commit) return 'Click to place the first jaw';
            this.clear();
            this.first = contact;
            this.draw(contact, contact);
            return 'Click a second point to measure';
        }
        const start = this.first;
        const delta = new Vector3(...contact.position_mm).sub(new Vector3(...start.position_mm));
        const pitch = Math.max(start.pitch_mm, contact.pitch_mm);
        const digits = Math.min(4, Math.max(0, Math.ceil(-Math.log10(pitch)) + 1));
        const span = delta.length().toFixed(digits);
        const components = delta.toArray().map(value => Number(value.toFixed(digits)));
        const result = `≈ ${span} mm · ΔX ${components[0]}  ΔY ${components[1]}  ΔZ ${components[2]} · pitch ${Number(pitch.toPrecision(4))} mm`;
        this.draw(start, contact);
        if (commit) this.frozen = result;
        return result;
    }

    /** Draw a witness line and two crosses. The marks must never intercept the next contact. */
    private draw(start: WorkpieceHover, end: WorkpieceHover): void {
        const a = new Vector3(...start.position_mm), b = new Vector3(...end.position_mm);
        const points: Vector3[] = [];
        for (const point of [a, b]) {
            points.push(point);
            for (const axis of [new Vector3(1, 0, 0), new Vector3(0, 1, 0), new Vector3(0, 0, 1)]) {
                points.push(point.clone().sub(axis), point.clone().add(axis), point);
            }
        }
        if (!this.line) {
            this.line = new Line(new BufferGeometry(), new LineBasicMaterial({ color: 0xffc04b, depthTest: false, depthWrite: false }));
            this.line.renderOrder = 100;
            this.line.layers.enable(STAGE_LAYER);
            this.line.raycast = () => {};
            this.view.root.add(this.line);
        }
        this.line.geometry.setFromPoints(points);
        this.line.geometry.computeBoundingSphere();
    }

    /** Marks expire with the held tool or the workpiece. */
    public clear(): void {
        this.first = null;
        this.frozen = null;
        this.line?.removeFromParent();
        this.line?.geometry.dispose();
        this.line?.material.dispose();
        this.line = null;
    }
}
