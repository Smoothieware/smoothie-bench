// External
import { BufferGeometry, Line, LineBasicMaterial, LineDashedMaterial, Vector3 } from 'three';

// Ours
import type { WorkpieceHover, WorkpieceView } from '../WorkpieceView';
import type { CaliperProbe, ProbeHit } from './caliper_probe';
import { STAGE_LAYER } from './stage_focus';

/** Snapping limits in CSS pixels (plan improve-6 section 4). */
export const ACQUIRE_PX = 8;
export const RETAIN_PX = 12;
/** Neighbouring faces meeting at more than this angle form an explicit edge, not a tessellation diagonal. */
const EDGE_COS = Math.cos(30 * Math.PI / 180);
const RING = 8;

export type ContactKind = 'Edge' | 'Extremum' | 'Surface' | 'Section edge' | 'Section';

/** One jaw, anchored in the stock's own frame (it follows the moving table). */
export interface Contact {
    point: Vector3;
    normal: Vector3 | null;
    spacing_mm: number;
    kind: ContactKind;
    /** The section plane it rests on; a different or removed plane makes it stale. */
    plane: string | null;
}

/** Whether two hits lie on one smooth face: close normals and no depth jump beyond a few samples. */
function same_face(a: ProbeHit, b: ProbeHit, spacing: number): boolean {
    if (!a.normal || !b.normal) return false;
    if (a.normal.dot(b.normal) < EDGE_COS) return false;
    // Distance of b from a's tangent plane.
    return Math.abs(b.point.clone().sub(a.point).dot(a.normal)) <= 3 * spacing;
}

/**
 * Finds the contact the pointer means: a section transition, the nearest explicit edge within the acquire
 * radius (found by a ring of probes and bisection towards the first break), an extremum of the face, or the
 * surface point itself.
 */
export function snap_contact(probe: CaliperProbe, centre: ProbeHit, spacing: number, previous: Contact | null): Contact {
    const surface: Contact = { point: centre.point, normal: centre.normal, spacing_mm: spacing, kind: 'Surface', plane: null };
    if (probe.is_free) return surface;
    // Retain a snapped point while the pointer stays within the retain radius.
    if (previous && previous.kind !== 'Surface' && previous.plane === null) {
        const [dx, dy] = probe.offset_px(previous.point);
        if (Math.hypot(dx, dy) <= RETAIN_PX) return previous;
    }
    let best: { point: Vector3; px: number } | null = null;
    let all_below = true, all_above = true;
    for (let k = 0; k < RING; k += 1) {
        const angle = (k / RING) * Math.PI * 2;
        const [ux, uy] = [Math.cos(angle), Math.sin(angle)];
        const far = probe.cast(ux * ACQUIRE_PX, uy * ACQUIRE_PX);
        if (far && same_face(centre, far, spacing)) {
            const rise = far.point.clone().sub(centre.point).dot(centre.normal!);
            if (rise > -spacing / 2) all_below = false;
            if (rise < spacing / 2) all_above = false;
            continue;
        }
        all_below = all_above = false;
        // Bisect between the centre (same face) and the break.
        let [low, high] = [0, ACQUIRE_PX];
        let last = centre;
        for (let step = 0; step < 4; step += 1) {
            const middle = (low + high) / 2;
            const hit = probe.cast(ux * middle, uy * middle);
            if (hit && same_face(centre, hit, spacing)) { low = middle; last = hit; } else high = middle;
        }
        if (!best || low < best.px) best = { point: last.point, px: low };
    }
    if (best) return { ...surface, point: best.point, kind: 'Edge' };
    if (all_below || all_above) return { ...surface, kind: 'Extremum' };
    return surface;
}

/** Text of a span: deltas, the coarser sampling, and the normal component when it differs. */
export function span_text(a: Contact, b: Contact): string {
    const delta = b.point.clone().sub(a.point);
    const spacing = Math.max(a.spacing_mm, b.spacing_mm);
    const digits = Math.min(4, Math.max(0, Math.ceil(-Math.log10(spacing)) + 1));
    const components = delta.toArray().map(value => Number(value.toFixed(digits)));
    const tentative = spacing >= 0.1 ? ' (tentative)' : '';
    let text = `${a.kind} to ${b.kind} · ≈ ${delta.length().toFixed(digits)} mm${tentative} · ΔX ${components[0]}  ΔY ${components[1]}  ΔZ ${components[2]} · samples ${Number(spacing.toPrecision(3))} mm`;
    if (a.normal) {
        const along = Math.abs(delta.dot(a.normal));
        if (Math.abs(along - delta.length()) > spacing) text += ` · normal to the face ${along.toFixed(digits)} mm`;
    }
    return text;
}

/** Two jaws on the live stock or its section, in the moving stock's own millimetres. */
export class SurfaceCalipers {
    private first: Contact | null = null;
    private second: Contact | null = null;
    private frozen: string | null = null;
    private hover_contact: Contact | null = null;
    private stale = false;
    private line: Line<BufferGeometry, LineBasicMaterial | LineDashedMaterial> | null = null;

    public constructor(private readonly view: WorkpieceView) {}

    /** The kept reading, as shown ("Earlier: …" once a jaw went stale), or null. */
    public get text(): string | null { return this.frozen && this.stale ? `Earlier: ${this.frozen} · a jaw lost its surface` : this.frozen; }

    /** The jaw contact under the pointer: section first when it is nearer, then the snapped surface. */
    private contact(world: Vector3 | null, probe: CaliperProbe | undefined, previous: Contact | null): Contact | null {
        const section = probe?.section() ?? null;
        const centre = probe?.cast(0, 0) ?? null;
        if (section && (!centre || section.distance <= centre.distance + section.spacing_mm)) {
            return { point: section.point, normal: null, spacing_mm: section.spacing_mm, kind: section.is_edge ? 'Section edge' : 'Section', plane: section.plane };
        }
        const sample: WorkpieceHover | null = world ? this.view.sample_at(world) : null;
        if (!sample) return null;
        if (!probe || !centre) return { point: new Vector3(...sample.position_mm), normal: null, spacing_mm: sample.pitch_mm, kind: 'Surface', plane: null };
        return snap_contact(probe, centre, sample.pitch_mm, previous);
    }

    /** Hover previews a span. Click to set each jaw, then click again for a new span. */
    public measure(world: Vector3 | null, commit: boolean, probe?: CaliperProbe): string {
        if (this.frozen && !commit) return this.stale ? `Earlier: ${this.frozen} · a jaw lost its surface` : this.frozen;
        const contact = this.contact(world, probe, this.hover_contact);
        this.hover_contact = contact;
        if (!contact) return 'Point at the material or a section';
        if (!this.first || this.frozen) {
            if (!commit) return `${contact.kind} · click to place the first jaw`;
            this.clear();
            this.first = contact;
            this.draw();
            return `${contact.kind} · click a second point to measure`;
        }
        const result = span_text(this.first, contact);
        this.second = contact;
        this.draw();
        if (commit) this.frozen = result;
        else this.second = null;
        return result;
    }

    /**
     * Re-checks both jaws after the stock or the section changed: a surface jaw must still find material
     * within one local sample along its normal; a section jaw must still have its plane.
     */
    public revalidate(probe_at: (point: Vector3, normal: Vector3) => number | null, plane: string | null, section_support?: (jaw: Contact) => boolean): boolean {
        if (!this.frozen || !this.first || !this.second) return false;
        const lost = [this.first, this.second].some(jaw => {
            if (jaw.plane !== null) return jaw.plane !== plane || section_support?.(jaw) === false;
            if (!jaw.normal) return false;
            const lift = 3 * jaw.spacing_mm;
            const distance = probe_at(jaw.point.clone().addScaledVector(jaw.normal, lift), jaw.normal.clone().negate());
            return distance === null || Math.abs(distance - lift) > 1.5 * jaw.spacing_mm;
        });
        if (lost === this.stale) return false;
        this.stale = lost;
        this.draw();
        return true;
    }

    /** Draw a witness line and two crosses, dashed when stale. The marks never intercept the next contact. */
    private draw(): void {
        const jaws = [this.first, this.second ?? this.first].filter((jaw): jaw is Contact => jaw !== null);
        const points: Vector3[] = [];
        for (const { point, spacing_mm } of jaws) {
            const arm = Math.max(0.5, spacing_mm * 4);
            points.push(point);
            for (const axis of [new Vector3(1, 0, 0), new Vector3(0, 1, 0), new Vector3(0, 0, 1)]) {
                points.push(point.clone().addScaledVector(axis, -arm), point.clone().addScaledVector(axis, arm), point);
            }
        }
        if (this.line && (this.line.material instanceof LineDashedMaterial) !== this.stale) this.drop_line();
        if (!this.line) {
            const material = this.stale
                ? new LineDashedMaterial({ color: 0xff8a5b, dashSize: 0.8, gapSize: 0.6, depthTest: false, depthWrite: false })
                : new LineBasicMaterial({ color: 0xffc04b, depthTest: false, depthWrite: false });
            this.line = new Line(new BufferGeometry(), material);
            this.line.renderOrder = 100;
            this.line.layers.enable(STAGE_LAYER);
            this.line.raycast = () => {};
            this.line.userData.ignore_pick = true;
            this.view.root.add(this.line);
        }
        this.line.geometry.setFromPoints(points);
        this.line.geometry.computeBoundingSphere();
        if (this.stale) this.line.computeLineDistances();
    }

    private drop_line(): void {
        this.line?.removeFromParent();
        this.line?.geometry.dispose();
        this.line?.material.dispose();
        this.line = null;
    }

    /** Marks expire with the held tool or the workpiece. */
    public clear(): void {
        this.first = this.second = this.hover_contact = null;
        this.frozen = null;
        this.stale = false;
        this.drop_line();
    }
}
