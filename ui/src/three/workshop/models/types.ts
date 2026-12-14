// External
import type * as THREE from 'three';

// Ours
import type { Pose } from './kit';

/** What a model builder reads of a catalogue entry (tests and the export script need no full entry). */
export interface ModelSource {
    readonly id: string;
    readonly name: string;
    readonly size_mm: readonly [number, number, number];
    readonly bore_mm?: number | null;
    readonly kind?: string;
    readonly visual: { readonly shape: string; readonly color: string; readonly accent: string };
}

/** The size box in metres: x width, y height (up), z depth. */
export interface Dims { readonly w: number; readonly h: number; readonly d: number }

export type ModelBuilder = (source: ModelSource, dims: Dims) => THREE.Group;

/** One model: which entries it draws and how, and how a thumbnail photographs it. */
export interface ModelRule {
    readonly name: string;
    readonly match: (source: ModelSource) => boolean;
    readonly build: ModelBuilder;
    readonly pose?: Pose;
}
