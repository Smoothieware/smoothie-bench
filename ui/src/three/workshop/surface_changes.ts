// External
import * as THREE from 'three';

// Ours
import type { InspectionClassifyRequest, InspectionClassification, InspectionSection } from '@shared-types/generated';
import type { ServiceResult } from '../../services/result';
import { STAGE_LAYER } from './stage_focus';

const MAX_TRIANGLES = 32_768;
const BATCH_TRIANGLES = 256;
const REPLACEMENT = 0x9a5cd6;
type Point = [number, number, number];
type Pair = readonly [number, number];
type Classify = (body: InspectionClassifyRequest, signal: AbortSignal) => Promise<ServiceResult<InspectionClassification>>;

interface Surface {
    mesh: THREE.Mesh;
    matrix: THREE.Matrix4;
    spacing: number;
    baseline: boolean;
}

interface Triangle {
    vertices: number[];
    points: [Point, Point];
    baseline: boolean;
}

/** Find the change on the solid side of the original or live surface. */
export function surface_change(baseline: boolean, inside: Pair, outside: Pair): number | null {
    if (baseline) return inside[0] !== 0 && inside[1] === 0 ? 0xc8763c : null;
    if (inside[1] === 0 || outside[1] === inside[1]) return null;
    if (inside[0] === 0) return 0x3c8ce6;
    if (inside[0] !== inside[1]) return REPLACEMENT;
    return inside[0] !== 0 && outside[0] !== 0 && outside[1] === 0 ? 0xc8763c : null;
}

/** Copy one triangle in the part frame and sample either side of its display normal. */
function triangle(surface: Surface, at: number): Triangle | null {
    const geometry = surface.mesh.geometry;
    const positions = geometry.getAttribute('position');
    const normals = geometry.getAttribute('normal');
    const index = geometry.getIndex();
    const [a, b, c] = [at, at + 1, at + 2].map(i => new THREE.Vector3()
        .fromBufferAttribute(positions, index?.getX(i) ?? i).applyMatrix4(surface.matrix));
    const normal = b.clone().sub(a).cross(c.clone().sub(a)).normalize();
    if (normal.lengthSq() === 0) return null;
    if (normals) {
        const outward = new THREE.Vector3().fromBufferAttribute(normals, index?.getX(at) ?? at)
            .transformDirection(surface.matrix);
        if (normal.dot(outward) < 0) normal.negate();
    }
    const center = a.clone().add(b).add(c).multiplyScalar(1 / 3);
    const step = surface.spacing / 2;
    return { vertices: [...a.toArray(), ...b.toArray(), ...c.toArray()], baseline: surface.baseline,
        points: [center.clone().addScaledVector(normal, -step).toArray(), center.addScaledVector(normal, step).toArray()] };
}

/** The live and starting-stock surfaces in a common part coordinate system. */
export function* change_surfaces(frame: THREE.Object3D, live: THREE.Object3D, starting: THREE.Mesh, spacing: number, starting_spacing: number): Generator<Surface> {
    frame.updateWorldMatrix(true, true);
    const inverse = frame.matrixWorld.clone().invert();
    yield { mesh: starting, matrix: inverse.clone().multiply(starting.matrixWorld), spacing: starting_spacing, baseline: true };
    for (const group of live.children) {
        const meshes = group instanceof THREE.Mesh ? [group] : group.children;
        for (const mesh of meshes) {
            if (!(mesh instanceof THREE.Mesh) || !mesh.visible || !group.visible) continue;
            const matrix = inverse.clone().multiply(mesh.matrixWorld);
            const group_spacing: unknown = group.userData.sample_spacing_mm;
            const sample_spacing = typeof group_spacing === 'number' ? group_spacing : spacing;
            if (mesh instanceof THREE.InstancedMesh) {
                for (let i = 0; i < mesh.count; i += 1) {
                    const instance = new THREE.Matrix4();
                    mesh.getMatrixAt(i, instance);
                    const local_spacing = Math.min(Math.abs(instance.elements[0]), Math.abs(instance.elements[5]));
                    yield { mesh, matrix: matrix.clone().multiply(instance), spacing: local_spacing > 0 ? local_spacing : sample_spacing, baseline: false };
                }
            } else yield { mesh, matrix, spacing: sample_spacing, baseline: false };
        }
    }
}

/** Use the actual drawn range, which may be smaller than a reusable tile buffer. */
function range(mesh: THREE.Mesh): [number, number] {
    const geometry = mesh.geometry;
    const start = geometry.drawRange.start;
    const end = Math.min(start + geometry.drawRange.count, geometry.getIndex()?.count ?? geometry.getAttribute('position').count);
    return [start, end];
}

/** Keep a bounded number of representatives of the part's display cells. */
export function capture_change_samples(surfaces: Iterable<Surface>): Triangle[] {
    const entries = Array.from(surfaces, surface => ({ surface, limits: range(surface.mesh) }));
    const total = entries.reduce((sum, { limits: [start, end] }) => sum + Math.floor((end - start) / 3), 0);
    const grouped = total > MAX_TRIANGLES;
    const step = Math.max(1, Math.ceil(total / (MAX_TRIANGLES * 2)));
    const cells = new Set<string>();
    let offset = 0;
    const samples: Triangle[] = [];
    for (const { surface, limits: [start, end] } of entries) {
        const first = (step - offset % step) % step;
        for (let at = start + first * 3; at + 2 < end; at += step * 3) {
            const sample = triangle(surface, at);
            if (!sample) continue;
            if (grouped) {
                const [a, b] = sample.points;
                const cell = a.map((v, axis) => Math.floor((v + b[axis]) / (2 * surface.spacing)));
                const facing = a.map((v, axis) => Math.round((b[axis] - v) / surface.spacing));
                const key = [surface.baseline, surface.spacing, ...cell, ...facing].join('/');
                if (cells.has(key)) continue;
                cells.add(key);
            }
            samples.push(sample);
        }
        offset += Math.floor((end - start) / 3);
    }
    if (samples.length <= MAX_TRIANGLES) return samples;
    return Array.from({ length: MAX_TRIANGLES }, (_, i) => samples[Math.floor(i * samples.length / MAX_TRIANGLES)]);
}

/** Query sequentially to bound the number of outstanding requests and discard an incomplete answer. */
export async function classify_surface(samples: readonly Triangle[], identity: InspectionSection, revision: number, serial: number, query: Classify, signal: AbortSignal): Promise<THREE.Mesh | null> {
    const vertices: number[] = [];
    const colors: number[] = [];
    const hatch: number[] = [];
    for (let at = 0; at < samples.length && !signal.aborted; at += BATCH_TRIANGLES) {
        const batch = samples.slice(at, at + BATCH_TRIANGLES);
        const result = await query({
            epoch: identity.epoch, reset_op: identity.reset_op, cutoff_op: identity.cutoff_op, serial, revision,
            points: batch.flatMap(sample => sample.points),
        }, signal);
        if (!result.is_ok) return null;
        const { value } = result;
        if (value.generation !== identity.generation || value.piece_id !== identity.piece_id || value.epoch !== identity.epoch
            || value.serial !== serial || value.revision !== revision || value.classes.length !== batch.length * 2) return null;
        for (const [i, sample] of batch.entries()) {
            const tint = surface_change(sample.baseline, value.classes[2 * i], value.classes[2 * i + 1]);
            if (tint === null) continue;
            const rgb = new THREE.Color(tint).toArray();
            vertices.push(...sample.vertices);
            colors.push(...rgb, ...rgb, ...rgb);
            const replacement = tint === REPLACEMENT ? 1 : 0;
            hatch.push(replacement, replacement, replacement);
        }
    }
    if (signal.aborted || vertices.length === 0) return null;
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute('position', new THREE.Float32BufferAttribute(vertices, 3));
    geometry.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
    geometry.setAttribute('inspectionHatch', new THREE.Float32BufferAttribute(hatch, 1));
    const material = new THREE.MeshBasicMaterial({
        vertexColors: true, side: THREE.DoubleSide, polygonOffset: true, polygonOffsetFactor: -1,
    });
    material.onBeforeCompile = shader => {
        shader.vertexShader = `attribute float inspectionHatch;
varying float vInspectionHatch;
varying vec3 vInspectionPartPosition;
` + shader.vertexShader.replace('#include <begin_vertex>', `#include <begin_vertex>
vInspectionHatch = inspectionHatch;
vInspectionPartPosition = position;`);
        shader.fragmentShader = `varying float vInspectionHatch;
varying vec3 vInspectionPartPosition;
` + shader.fragmentShader.replace('#include <color_fragment>', `#include <color_fragment>
float hatchPhase = dot(vInspectionPartPosition, vec3(1.0, 0.7, 0.45));
float hatchWidth = fwidth(hatchPhase);
float hatchBand = smoothstep(0.3 - hatchWidth, 0.3 + hatchWidth, abs(fract(hatchPhase) - 0.5));
diffuseColor.rgb *= mix(1.0, 0.48, hatchBand * vInspectionHatch);`);
    };
    const mesh = new THREE.Mesh(geometry, material);
    mesh.name = 'stock_surface_changes';
    mesh.layers.enable(STAGE_LAYER);
    mesh.raycast = () => {};
    return mesh;
}
