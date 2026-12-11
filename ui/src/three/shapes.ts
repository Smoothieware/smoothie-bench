// External
import { BoxGeometry, CapsuleGeometry, CylinderGeometry, SphereGeometry } from 'three';
import type { BufferGeometry } from 'three';

// Ours
import type { Shape } from '@shared-types/generated';

/** Size of the placeholder drawn for shapes the M2 view cannot draw (mesh files), in mm. */
export const PLACEHOLDER_SIZE_MM = 20;

/** Geometry of one visual shape, in the link frame (mm, Z up). */
export interface ShapeGeometry {
    /** The geometry (the caller owns and disposes it). */
    geometry: BufferGeometry;
    /** True when the shape is shown as a placeholder (mesh files arrive in a later phase). */
    is_placeholder: boolean;
}

/** Radial segments of round shapes. */
const SEGMENTS = 32;

/**
 * Turns a definition shape into geometry. Cylinders and capsules run along the link's Z axis (Three.js
 * builds them along Y, so they are turned 90 degrees about X). A mesh file becomes a small cube
 * placeholder flagged `is_placeholder`, so the view shows something instead of failing.
 */
export function shape_geometry(shape: Shape): ShapeGeometry {
    if ('box' in shape) {
        const [x, y, z] = shape.box.size;
        return { geometry: new BoxGeometry(x, y, z), is_placeholder: false };
    }
    if ('cylinder' in shape) {
        const { radius, height } = shape.cylinder;
        return { geometry: new CylinderGeometry(radius, radius, height, SEGMENTS).rotateX(Math.PI / 2), is_placeholder: false };
    }
    if ('sphere' in shape) {
        return { geometry: new SphereGeometry(shape.sphere.radius, SEGMENTS, SEGMENTS / 2), is_placeholder: false };
    }
    if ('capsule' in shape) {
        const { radius, height } = shape.capsule;
        return { geometry: new CapsuleGeometry(radius, height, 8, SEGMENTS).rotateX(Math.PI / 2), is_placeholder: false };
    }
    if ('triangle_prism' in shape) {
        const { side, height } = shape.triangle_prism;
        const radius = side / Math.sqrt(3);
        return { geometry: new CylinderGeometry(radius, radius, height, 3).rotateX(-Math.PI / 2), is_placeholder: false };
    }
    return {
        geometry: new BoxGeometry(PLACEHOLDER_SIZE_MM, PLACEHOLDER_SIZE_MM, PLACEHOLDER_SIZE_MM),
        is_placeholder: true,
    };
}

/** A linear RGB color with opacity, each in [0, 1]. */
export interface LinearColor {
    /** Red. */
    r: number;
    /** Green. */
    g: number;
    /** Blue. */
    b: number;
    /** Opacity. */
    opacity: number;
}

/** Converts a linear RGBA color (definition convention) to a Three.js linear color and opacity. */
export function linear_rgba(color: readonly number[]): LinearColor {
    const clamp = (value: number | undefined, fallback: number): number => Math.min(1, Math.max(0, value ?? fallback));
    return { r: clamp(color[0], 0.7), g: clamp(color[1], 0.7), b: clamp(color[2], 0.7), opacity: clamp(color[3], 1) };
}
