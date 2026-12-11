// External
import type { Material } from 'three';

/**
 * Geomorph (plan 12 AR-22 step 2): when a tile is replaced by one at another level, the new mesh starts at the
 * old surface and blends to its own heights over `GEOMORPH_MS`, driven by the render loop clock. Meshes are
 * built on the CPU, so the old heights travel as a vertex attribute (`old_z`, the old surface resampled at the
 * new vertices) with the blend start time (`morph_t0`); one shared uniform carries the clock.
 */

/** Blend duration, ms. */
export const GEOMORPH_MS = 200;

/** A start time that makes the blend finished from the first frame (no morph). */
export const NO_MORPH_T0 = -1e9;

/** The blend factor at `now_ms` of a morph started at `t0_ms`: smoothstep of the elapsed fraction. */
export function geomorph_blend(now_ms: number, t0_ms: number, duration_ms = GEOMORPH_MS): number {
    const t = Math.min(Math.max((now_ms - t0_ms) / duration_ms, 0), 1);
    return t * t * (3 - 2 * t);
}

/** The drawn height of a vertex: `mix(old, new, blend)`. */
export function geomorph_height(old_z: number, new_z: number, blend: number): number {
    return old_z + (new_z - old_z) * blend;
}

/** The clock shared by every geomorphing material: ms since the view started (fits a float uniform). */
export interface GeomorphClock {
    /** Uniform value, ms. */
    value: number;
}

/** Vertex shader lines that replace the height by the blend (GLSL of the plan, with attributes not textures). */
const DECLARATIONS = `attribute float old_z;
attribute float morph_t0;
uniform float u_geomorph_now;
uniform float u_geomorph_ms;
`;
const BLEND = `#include <begin_vertex>
float geomorph_t = clamp((u_geomorph_now - morph_t0) / u_geomorph_ms, 0.0, 1.0);
transformed.z = mix(old_z, transformed.z, smoothstep(0.0, 1.0, geomorph_t));
`;

/** Makes `material` geomorph with `clock`; returns it. */
export function install_geomorph<M extends Material>(material: M, clock: GeomorphClock): M {
    material.onBeforeCompile = shader => {
        shader.uniforms['u_geomorph_now'] = clock;
        shader.uniforms['u_geomorph_ms'] = { value: GEOMORPH_MS };
        shader.vertexShader = DECLARATIONS + shader.vertexShader.replace('#include <begin_vertex>', BLEND);
    };
    material.customProgramCacheKey = () => 'geomorph';
    return material;
}
