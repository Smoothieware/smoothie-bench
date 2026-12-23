// External
import * as THREE from 'three';

// Ours
import type { MaterialView, PartTraceRecord, WorkpieceSummary } from '@shared-types/generated';
import type { SbibGeometry } from '../../format/sbib';
import type { InspectionPresentation, SectionAxis } from '../../workshop/use_part_inspection';
import { record_speed_mm_min } from '../../workshop/use_part_inspection';
import { STAGE_LAYER } from './stage_focus';
import { paint } from './textures';

/** What the overlay needs from the live view: its local cut (local = part − stock origin). */
export interface CutTarget {
    readonly clip_plane_world: THREE.Plane | null;
    set_section: (section: { axis: 0 | 1 | 2; local_mm: number; keep_positive: boolean } | null) => void;
}

const AXIS_INDEX: Readonly<Record<SectionAxis, 0 | 1 | 2>> = { x: 0, y: 1, z: 2 };
/** Change tint of section pixels (plan improve-6 section 3). */
const REMOVED = [0xc8, 0x76, 0x3c, 150] as const;
const ADDED = [0x3c, 0x8c, 0xe6, 255] as const;
const REPLACED = [0x9a, 0x5c, 0xd6, 255] as const;
const REPLACED_STRIPE = [0x61, 0x39, 0x8c, 255] as const;
/** Fixed labelled speed scale, mm/min: 0, 500, 2000 and 5000+. */
export const SPEED_STOPS: readonly (readonly [number, number])[] = [[0, 0x3355ff], [500, 0x22c4a0], [2000, 0xf2d43c], [5000, 0xe8452c]];
const UNKNOWN_SPEED = 0xd040d0;
const CATEGORY: Readonly<Record<string, number>> = {
    rapid: 0x8fa3b8, cutting: 0xff9a3c, extruding: 0x4cc36b, laser_on: 0xff4f6a, probing: 0x41c8ed, other: 0xb0b0b0,
};

/** Colour of an average speed on the fixed scale; `null` (no simulated time) is the unknown colour. */
export function speed_color(mm_min: number | null): THREE.Color {
    if (mm_min === null) return new THREE.Color(UNKNOWN_SPEED);
    const stops = SPEED_STOPS;
    if (mm_min >= stops[stops.length - 1][0]) return new THREE.Color(stops[stops.length - 1][1]);
    let i = 0;
    while (mm_min > stops[i + 1][0]) i += 1;
    const t = (mm_min - stops[i][0]) / (stops[i + 1][0] - stops[i][0]);
    return new THREE.Color(stops[i][1]).lerp(new THREE.Color(stops[i + 1][1]), t);
}

/**
 * RGBA of a section: material colours, air transparent; while comparing, removed air is copper, added material
 * blue and replaced material violet. Pure, so the change rules are testable without a renderer.
 */
export function section_pixels(ids: Uint8Array, baseline: Uint8Array | null, color: (id: number) => readonly [number, number, number], width = ids.length): Uint8Array<ArrayBuffer> {
    // A settled section holds about a million cells: one colour lookup per material id, no allocation per cell.
    const out = new Uint8Array(ids.length * 4);
    const table = new Array<readonly [number, number, number] | undefined>(256);
    const put = (at: number, r: number, g: number, b: number, a: number): void => { out[at] = r; out[at + 1] = g; out[at + 2] = b; out[at + 3] = a; };
    for (let i = 0; i < ids.length; i += 1) {
        const now = ids[i];
        const was = baseline === null ? now : baseline[i] ?? now;
        const rgba = was !== 0 && now === 0 ? REMOVED : was === 0 && now !== 0 ? ADDED : null;
        if (rgba) { put(i * 4, rgba[0], rgba[1], rgba[2], rgba[3]); continue; }
        if (now === 0) continue;
        if (was !== now) {
            const stripe = ((i % width) + Math.floor(i / width)) % 8 < 5 ? REPLACED : REPLACED_STRIPE;
            put(i * 4, stripe[0], stripe[1], stripe[2], stripe[3]);
            continue;
        }
        const c = table[now] ??= color(now);
        put(i * 4, c[0], c[1], c[2], 255);
    }
    return out;
}

/** A section image may be drawn only on the plane it was computed for (within one sample). */
export function cap_matches(image: InspectionPresentation['section_image'], plane: InspectionPresentation['section']): boolean {
    return image !== null && plane !== null && image.section.axis === plane.axis
        && Math.abs(image.section.coordinate_mm - plane.coordinate_mm) <= image.section.spacing_mm / 2 + 1e-6;
}

/** The inspection drawings of one live stock, in the part frame: section cap, starting stock, trace, collisions. */
export class PartInspectionOverlay {
    public readonly group = new THREE.Group();
    private cap: THREE.Mesh<THREE.BufferGeometry, THREE.MeshBasicMaterial> | null = null;
    private baseline: { source: SbibGeometry; mesh: THREE.Mesh<THREE.BufferGeometry, THREE.MeshStandardMaterial> } | null = null;
    private trace: { source: readonly PartTraceRecord[]; drawn: readonly PartTraceRecord[]; speed: boolean; lines: THREE.LineSegments<THREE.BufferGeometry, THREE.LineBasicMaterial> } | null = null;
    private markers = new THREE.Group();
    private label: THREE.Sprite | null = null;
    private marker_ids = '';
    private shown: InspectionPresentation | null = null;
    private hidden_live = false;

    public constructor(private readonly view: CutTarget, frame: THREE.Object3D, private readonly materials: () => readonly MaterialView[]) {
        this.group.name = 'part_inspection';
        // Room picking passes through every inspection drawing; the tools ask the overlay directly.
        this.group.userData.ignore_pick = true;
        this.group.add(this.markers);
        frame.add(this.group);
    }

    private color(id: number): readonly [number, number, number] {
        const entry = this.materials().find(material => material.material_index === id);
        const rgb = entry?.color_srgb ?? [0.62, 0.66, 0.7];
        return [Math.round(rgb[0] * 255), Math.round(rgb[1] * 255), Math.round(rgb[2] * 255)];
    }

    /** Applies a presentation; only what changed is rebuilt. */
    public show(state: InspectionPresentation, piece: WorkpieceSummary): void {
        const before = this.shown;
        this.shown = state;
        const plane = state.section;
        if (plane?.axis !== before?.section?.axis || plane?.coordinate_mm !== before?.section?.coordinate_mm || plane?.keep_positive !== before?.section?.keep_positive) {
            const axis = plane ? AXIS_INDEX[plane.axis] : 0;
            this.view.set_section(plane ? { axis, local_mm: plane.coordinate_mm - piece.origin_in_machine_mm[axis], keep_positive: plane.keep_positive } : null);
        }
        if (state.section_image !== before?.section_image || plane !== before?.section || state.comparing !== before?.comparing) this.update_cap(state);
        if (state.comparing !== before?.comparing || state.baseline !== before?.baseline || plane !== before?.section) this.update_baseline(state);
        if (state.trace_records !== before?.trace_records || state.trace !== before?.trace || state.speed_colour !== before?.speed_colour) this.update_trace(state);
        this.update_markers(state);
    }

    /** The cap only appears when the answer is for the plane on screen; a moving plane hides a mismatched one. */
    private update_cap(state: InspectionPresentation): void {
        const image = state.section_image;
        const plane = state.section;
        const matches = cap_matches(image, plane);
        if (!matches || !image) {
            if (this.cap) this.cap.visible = false;
            if (this.label && plane) this.update_label(`${plane.axis.toUpperCase()} = ${plane.coordinate_mm.toFixed(2)} mm · part · reading`, this.label.position.clone(), this.label.scale.x);
            else if (this.label) this.label.visible = false;
            return;
        }
        const { section } = image;
        const pixels = section_pixels(image.ids, state.comparing ? image.baseline_ids : null, id => this.color(id), image.section.width);
        const texture = new THREE.DataTexture(pixels, section.width, section.height, THREE.RGBAFormat);
        texture.magFilter = texture.minFilter = THREE.NearestFilter;
        texture.colorSpace = THREE.SRGBColorSpace;
        texture.needsUpdate = true;
        const u = new THREE.Vector3(...section.step_u_mm), v = new THREE.Vector3(...section.step_v_mm);
        const corner = new THREE.Vector3(...section.first_center_mm).addScaledVector(u, -0.5).addScaledVector(v, -0.5);
        const du = u.clone().multiplyScalar(section.width), dv = v.clone().multiplyScalar(section.height);
        const points = [corner, corner.clone().add(du), corner.clone().add(du).add(dv), corner.clone().add(dv)];
        const geometry = new THREE.BufferGeometry().setFromPoints(points);
        geometry.setAttribute('uv', new THREE.Float32BufferAttribute([0, 0, 1, 0, 1, 1, 0, 1], 2));
        geometry.setIndex([0, 1, 2, 0, 2, 3]);
        if (!this.cap) {
            const material = new THREE.MeshBasicMaterial({ side: THREE.DoubleSide, alphaTest: 0.25, transparent: true, polygonOffset: true, polygonOffsetFactor: -2 });
            this.cap = new THREE.Mesh(geometry, material);
            this.cap.name = 'section_cap';
            this.cap.raycast = () => {};
            this.cap.layers.enable(STAGE_LAYER);
            this.group.add(this.cap);
        } else {
            this.cap.geometry.dispose();
            this.cap.geometry = geometry;
        }
        // Swapping one texture for another keeps the shader; only the first map needs a rebuild.
        if (!this.cap.material.map) this.cap.material.needsUpdate = true;
        this.cap.material.map?.dispose();
        this.cap.material.map = texture;
        this.cap.visible = true;
        this.update_label(`${section.axis.toUpperCase()} = ${section.coordinate_mm.toFixed(2)} mm · part${section.quality === 'preview' ? ' · preview' : ''}`, points[3], Math.max(8, du.length() * 0.35));
    }

    /** The plane's own label, at its upper corner, sized to the part. */
    private update_label(text: string, at: THREE.Vector3, width_mm: number): void {
        if (!this.label) {
            this.label = new THREE.Sprite(new THREE.SpriteMaterial({ depthTest: false, transparent: true }));
            this.label.renderOrder = 96;
            this.label.layers.enable(STAGE_LAYER);
            this.group.add(this.label);
        }
        const texture = paint(256, 48, context => {
            context.fillStyle = 'rgba(20, 22, 28, 0.82)';
            context.fillRect(0, 0, 256, 48);
            context.fillStyle = '#ffe9b0';
            context.font = 'bold 22px sans-serif';
            context.fillText(text, 10, 32);
        });
        texture.colorSpace = THREE.SRGBColorSpace;
        if (!this.label.material.map) this.label.material.needsUpdate = true;
        this.label.material.map?.dispose();
        this.label.material.map = texture;
        this.label.scale.set(width_mm, width_mm * 48 / 256, 1);
        this.label.position.copy(at);
        this.label.visible = true;
    }

    /** Comparing hides the live stock and shows the starting stock, clipped by the same section. */
    private update_baseline(state: InspectionPresentation): void {
        if (this.baseline && this.baseline.source !== state.baseline) this.drop_baseline();
        if (state.comparing && state.baseline && !this.baseline) {
            const { positions, normals, materials, indices } = state.baseline;
            const colors = new Float32Array(materials.length * 3);
            for (let i = 0; i < materials.length; i += 1) colors.set(this.color(materials[i]).map(c => c / 255), i * 3);
            const geometry = new THREE.BufferGeometry();
            geometry.setAttribute('position', new THREE.BufferAttribute(positions, 3));
            geometry.setAttribute('normal', new THREE.BufferAttribute(normals, 3));
            geometry.setAttribute('color', new THREE.BufferAttribute(colors, 3));
            geometry.setIndex(new THREE.BufferAttribute(indices, 1));
            geometry.computeBoundingSphere();
            const material = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.75, metalness: 0.05, side: THREE.DoubleSide });
            const mesh = new THREE.Mesh(geometry, material);
            mesh.name = 'starting_stock';
            mesh.raycast = () => {};
            mesh.layers.enable(STAGE_LAYER);
            this.baseline = { source: state.baseline, mesh };
            this.group.add(mesh);
        }
        const comparing = state.comparing && this.baseline !== null;
        if (this.baseline) {
            this.baseline.mesh.visible = comparing;
            const plane = this.view.clip_plane_world;
            const material = this.baseline.mesh.material;
            const count = material.clippingPlanes?.length ?? 0;
            material.clippingPlanes = plane ? [plane] : [];
            if (count !== material.clippingPlanes.length) material.needsUpdate = true;
        }
        // The live part stays until the starting stock's geometry is here.
        this.hidden_live = comparing;
    }

    /** While comparing, the starting stock replaces the live part on screen. */
    public get hides_live(): boolean { return this.hidden_live; }

    /** Starting-stock mesh in the same part frame as the change samples. */
    public get baseline_surface(): THREE.Mesh | null { return this.baseline?.mesh ?? null; }

    /** Whether a section cap is drawn now. */
    public get cap_visible(): boolean { return this.cap?.visible ?? false; }

    private drop_baseline(): void {
        if (!this.baseline) return;
        this.baseline.mesh.removeFromParent();
        this.baseline.mesh.geometry.dispose();
        this.baseline.mesh.material.dispose();
        this.baseline = null;
    }

    /** Independent line pairs: no record is ever joined to the next, so a gap stays a gap. */
    private update_trace(state: InspectionPresentation): void {
        if (!state.trace) { this.drop_trace(); return; }
        if (this.trace?.source === state.trace_records && this.trace.speed === state.speed_colour) return;
        const records = state.trace_records.filter(record => !record.dwell);
        const positions = new Float32Array(records.length * 6);
        const colors = new Float32Array(records.length * 6);
        records.forEach((record, i) => {
            positions.set(record.from_mm, i * 6);
            positions.set(record.to_mm, i * 6 + 3);
            const color = state.speed_colour ? speed_color(record_speed_mm_min(record)) : new THREE.Color(CATEGORY[record.category] ?? 0xb0b0b0);
            colors.set([color.r, color.g, color.b, color.r, color.g, color.b], i * 6);
        });
        const geometry = new THREE.BufferGeometry();
        geometry.setAttribute('position', new THREE.BufferAttribute(positions, 3));
        geometry.setAttribute('color', new THREE.BufferAttribute(colors, 3));
        geometry.computeBoundingSphere();
        if (this.trace) {
            this.trace.lines.geometry.dispose();
            this.trace.lines.geometry = geometry;
            this.trace = { ...this.trace, source: state.trace_records, drawn: records, speed: state.speed_colour };
            return;
        }
        const lines = new THREE.LineSegments(geometry, new THREE.LineBasicMaterial({ vertexColors: true, depthTest: false, transparent: true, opacity: 0.9 }));
        lines.name = 'part_trace';
        lines.renderOrder = 90;
        lines.layers.enable(STAGE_LAYER);
        this.group.add(lines);
        this.trace = { source: state.trace_records, drawn: records, speed: state.speed_colour, lines };
    }

    private drop_trace(): void {
        if (!this.trace) return;
        this.trace.lines.removeFromParent();
        this.trace.lines.geometry.dispose();
        this.trace.lines.material.dispose();
        this.trace = null;
    }

    /** One ring per occurrence with a point; a ring for a tool tip at detection is dashed-looking (open). */
    private update_markers(state: InspectionPresentation): void {
        const ids = state.collisions.map(marker => marker.warning_id).join('|');
        if (ids === this.marker_ids) return;
        this.marker_ids = ids;
        this.clear_markers();
        for (const marker of state.collisions) {
            const at = marker.evidence.part_position_mm;
            if (!at) continue;
            const contact = marker.evidence.location === 'contact';
            const ring = new THREE.Mesh(
                new THREE.TorusGeometry(1.6, 0.25, 6, 24, contact ? Math.PI * 2 : Math.PI * 1.5),
                new THREE.MeshBasicMaterial({ color: contact ? 0xff3b30 : 0xffb020, depthTest: false, transparent: true }),
            );
            ring.position.set(at[0], at[1], at[2]);
            ring.renderOrder = 95;
            ring.userData.collision = marker.warning_id;
            ring.layers.enable(STAGE_LAYER);
            this.markers.add(ring);
        }
    }

    private clear_markers(): void {
        for (const child of [...this.markers.children]) {
            const mesh = child as THREE.Mesh<THREE.BufferGeometry, THREE.Material>;
            mesh.geometry.dispose();
            mesh.material.dispose();
            mesh.removeFromParent();
        }
    }

    /**
     * The section contact under a world ray, in part mm: the plane point, snapped to the nearest occupied/air
     * transition within the acquire radius (8 CSS px). Air with no transition near is no contact.
     */
    public section_contact(world_ray: THREE.Ray, to_px: (part: THREE.Vector3) => [number, number], frame: THREE.Object3D): { point: THREE.Vector3; spacing_mm: number; is_edge: boolean; plane: string; distance: number } | null {
        const image = this.shown?.section_image, plane = this.shown?.section;
        if (!image || !plane || !this.cap?.visible) return null;
        const { section, ids } = image;
        frame.updateWorldMatrix(true, false);
        const ray = world_ray.clone().applyMatrix4(frame.matrixWorld.clone().invert());
        ray.direction.normalize();
        const axis = AXIS_INDEX[plane.axis];
        const hit = ray.intersectPlane(new THREE.Plane(new THREE.Vector3().setComponent(axis, 1), -section.coordinate_mm), new THREE.Vector3());
        if (!hit) return null;
        const first = new THREE.Vector3(...section.first_center_mm);
        const u = new THREE.Vector3(...section.step_u_mm), v = new THREE.Vector3(...section.step_v_mm);
        const rel = hit.clone().sub(first);
        const [i, j] = [Math.round(rel.dot(u) / u.lengthSq()), Math.round(rel.dot(v) / v.lengthSq())];
        const at = (a: number, b: number): boolean => a >= 0 && b >= 0 && a < section.width && b < section.height && ids[b * section.width + a] !== 0;
        const cell_px = Math.max(0.25, Math.hypot(...to_px(hit.clone().add(u)).map((value, k) => value - to_px(hit)[k])));
        const radius = Math.min(32, Math.ceil(8 / cell_px));
        const centre = (a: number, b: number) => first.clone().addScaledVector(u, a).addScaledVector(v, b);
        let best: { point: THREE.Vector3; d: number } | null = null;
        for (const [du, dv] of [[1, 0], [-1, 0], [0, 1], [0, -1]] as const) {
            for (let k = 0; k <= radius; k += 1) {
                const [a, b] = [i + du * k, j + dv * k];
                if (at(a, b) === at(a + du, b + dv)) continue;
                const point = centre(a, b).lerp(centre(a + du, b + dv), 0.5);
                const d = point.distanceTo(hit);
                if (!best || d < best.d) best = { point, d };
                break;
            }
        }
        if (!best && !at(i, j)) return null;
        return {
            point: best?.point ?? hit, spacing_mm: section.spacing_mm, is_edge: best !== null,
            plane: `${plane.axis}:${section.coordinate_mm}`, distance: hit.distanceTo(ray.origin),
        };
    }

    /** Check whether a section jaw still lands on its sampled face or edge. */
    public section_support(part: THREE.Vector3, edge: boolean): boolean {
        const image = this.shown?.section_image;
        if (!image || !this.cap?.visible) return false;
        const { section, ids } = image;
        const rel = part.clone().sub(new THREE.Vector3(...section.first_center_mm));
        const u = new THREE.Vector3(...section.step_u_mm), v = new THREE.Vector3(...section.step_v_mm);
        const [i, j] = [rel.dot(u) / u.lengthSq(), rel.dot(v) / v.lengthSq()];
        const at = (a: number, b: number): boolean => a >= 0 && b >= 0 && a < section.width && b < section.height && ids[b * section.width + a] !== 0;
        if (!edge) return at(Math.round(i), Math.round(j));
        for (const [di, dj] of [[1, 0], [0, 1]] as const) {
            for (let b = Math.floor(j) - 1; b <= Math.ceil(j); b += 1) {
                for (let a = Math.floor(i) - 1; a <= Math.ceil(i); a += 1) {
                    const distance = Math.hypot(i - a - di / 2, j - b - dj / 2);
                    if (distance <= 0.75 && at(a, b) !== at(a + di, b + dj)) return true;
                }
            }
        }
        return false;
    }

    /** Identity of the drawn plane (`null` with no cap): a caliper jaw on another plane is stale. */
    public get plane_key(): string | null {
        const image = this.shown?.section_image;
        return image && this.cap?.visible ? `${image.section.axis}:${image.section.coordinate_mm}` : null;
    }

    /** Speed, state and simulated time of the trace record under a ray (2 mm pick band). */
    public trace_at(ray: THREE.Raycaster): string | null {
        if (!this.trace) return null;
        const saved = ray.params.Line?.threshold ?? 1;
        ray.params.Line = { threshold: 0.002 };
        try {
            const hit = ray.intersectObject(this.trace.lines, false)[0];
            const record = hit?.index === undefined ? undefined : this.trace.drawn[Math.floor(hit.index / 2)];
            if (!record) return null;
            const speed = record_speed_mm_min(record);
            const state = record.category === 'cutting' ? 'cutting (commanded)' : record.category.replace('_', ' ');
            return `${state} · ${speed === null ? 'speed unknown (no time)' : `${Math.round(speed)} mm/min`} · ${(record.t0_us / 1e6).toFixed(2)} s`;
        } finally { ray.params.Line = { threshold: saved }; }
    }

    /** The collision ring under a ray, if any. */
    public collision_at(ray: THREE.Raycaster): string | null {
        const hit = ray.intersectObjects(this.markers.children, false)[0];
        return (hit?.object.userData.collision as string | undefined) ?? null;
    }

    /** Leaves the live view exactly as it was. */
    public dispose(): void {
        this.view.set_section(null);
        this.hidden_live = false;
        this.cap?.geometry.dispose();
        this.cap?.material.map?.dispose();
        this.cap?.material.dispose();
        this.cap = null;
        this.label?.material.map?.dispose();
        this.label?.material.dispose();
        this.label = null;
        this.drop_baseline();
        this.drop_trace();
        this.clear_markers();
        this.group.removeFromParent();
    }
}
