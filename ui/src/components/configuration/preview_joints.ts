// Ours
import type { MachineDefinition } from '@shared-types/generated';

/** Pause in the edits before the preview is rebuilt. */
export const PREVIEW_DELAY_MS = 400;

/** One preview slider (mm for sliding joints, degrees or radians as the definition's limits for turning ones). */
export interface PreviewSlider {
    joint_id: string;
    min: number;
    max: number;
    value: number;
}

/** A slider for every moving joint that has limits; positions outside the limits are clamped. */
export function preview_sliders(definition: MachineDefinition | null, positions: Record<string, number>): PreviewSlider[] {
    return (definition?.tree.joints ?? []).flatMap(joint => {
        if (joint.kind === 'fixed' || joint.limits === null) return [];
        const [min, max] = joint.limits;
        const value = Math.min(max, Math.max(min, positions[joint.joint_id] ?? 0));
        return [{ joint_id: joint.joint_id, min, max, value }];
    });
}
