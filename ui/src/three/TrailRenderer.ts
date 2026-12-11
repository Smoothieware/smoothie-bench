// External
import { BufferAttribute, BufferGeometry, Color, DynamicDrawUsage, LineBasicMaterial, LineSegments } from 'three';
import type { Object3D } from 'three';

// Ours
import type { ToolPathPoint, ToolPathState } from '@shared-types/generated';

const COLORS: Record<ToolPathState, string> = {
    rapid: '#8cabc5',
    cutting: '#fb923c',
    extruding: '#4ade80',
    laser_on: '#f87171',
    probing: '#22d3ee',
    other: '#9299a3',
};

/** Accumulates one bounded upload between draws, including when the canvas is hidden. */
function mark_dirty(attribute: BufferAttribute, offset: number): void {
    const range = attribute.updateRanges[0];
    if (range === undefined) {
        attribute.addUpdateRange(offset, 6);
    } else {
        const end = Math.max(range.start + range.count, offset + 6);
        range.start = Math.min(range.start, offset);
        range.count = end - range.start;
    }
    attribute.needsUpdate = true;
}

/** Independent line segments let the ring wrap without drawing a connector across the seam. */
export class TrailRenderer {
    private capacity: number;
    private readonly geometry = new BufferGeometry();
    private readonly material = new LineBasicMaterial({ vertexColors: true });
    private positions: BufferAttribute;
    private colors: BufferAttribute;
    private readonly palette: Record<ToolPathState, Color>;
    private readonly line: LineSegments;
    private head = 0;
    private count = 0;
    private previous: ToolPathPoint | null = null;

    /** Preallocates storage and resolves the trail palette once. */
    public constructor(parent: Object3D, capacity: number, style?: CSSStyleDeclaration) {
        this.capacity = capacity;
        this.positions = new BufferAttribute(new Float32Array(capacity * 6), 3).setUsage(DynamicDrawUsage);
        this.colors = new BufferAttribute(new Float32Array(capacity * 6), 3).setUsage(DynamicDrawUsage);
        this.palette = Object.fromEntries(Object.entries(COLORS).map(([state, fallback]) => [
            state, new Color(style?.getPropertyValue(`--bench-trail-${state.replaceAll('_', '-')}`).trim() || fallback),
        ])) as Record<ToolPathState, Color>;
        this.geometry.setAttribute('position', this.positions);
        this.geometry.setAttribute('color', this.colors);
        this.geometry.setDrawRange(0, 0);
        this.line = new LineSegments(this.geometry, this.material);
        this.line.frustumCulled = false;
        this.line.name = 'toolpath-trail';
        parent.add(this.line);
    }

    /** Adds a sample when the position, process state, or time changes enough to merit one. */
    public push(point: ToolPathPoint, is_pre_sampled = false): boolean {
        const cleared = this.previous !== null && point.sim_time_us < this.previous.sim_time_us && this.clear();
        const previous = this.previous;
        if (previous === null) {
            this.previous = point;
            return cleared;
        }
        const [x, y, z] = point.position_mm;
        const [px, py, pz] = previous.position_mm;
        if (!is_pre_sampled && point.state === previous.state && point.sim_time_us - previous.sim_time_us < 100_000
            && (x - px) ** 2 + (y - py) ** 2 + (z - pz) ** 2 < 0.05 ** 2) return false;
        const offset = this.head * 2;
        const color = this.palette[point.state];
        this.positions.setXYZ(offset, px, py, pz).setXYZ(offset + 1, x, y, z);
        this.colors.setXYZ(offset, color.r, color.g, color.b).setXYZ(offset + 1, color.r, color.g, color.b);
        mark_dirty(this.positions, offset * 3);
        mark_dirty(this.colors, offset * 3);
        this.head = (this.head + 1) % this.capacity;
        this.count = Math.min(this.count + 1, this.capacity);
        this.geometry.setDrawRange(0, this.count * 2);
        this.previous = point;
        return true;
    }

    /** Starts a new disconnected trail. */
    public clear(): boolean {
        const changed = this.count > 0;
        this.head = 0;
        this.count = 0;
        this.previous = null;
        this.geometry.setDrawRange(0, 0);
        return changed;
    }

    /** Retains the newest segments in order when the viewport chooses a different quality preset. */
    public resize(capacity: number): void {
        if (capacity === this.capacity) return;
        const kept = Math.min(this.count, capacity);
        const start = (this.head - kept + this.capacity) % this.capacity;
        const copy = (attribute: BufferAttribute): BufferAttribute => {
            const array = new Float32Array(capacity * 6);
            const first = Math.min(kept, this.capacity - start);
            array.set(attribute.array.subarray(start * 6, (start + first) * 6));
            array.set(attribute.array.subarray(0, (kept - first) * 6), first * 6);
            return new BufferAttribute(array, 3).setUsage(DynamicDrawUsage);
        };
        this.geometry.dispose();
        this.positions = copy(this.positions);
        this.colors = copy(this.colors);
        this.geometry.setAttribute('position', this.positions);
        this.geometry.setAttribute('color', this.colors);
        this.geometry.setDrawRange(0, kept * 2);
        this.capacity = capacity;
        this.count = kept;
        this.head = kept % capacity;
    }

    /** Hides the overlay while continuing to retain recent motion. */
    public set_visible(is_visible: boolean): void {
        this.line.visible = is_visible;
    }

    /** Releases GPU storage when the viewport unmounts. */
    public dispose(): void {
        this.line.removeFromParent();
        this.geometry.dispose();
        this.material.dispose();
    }
}
