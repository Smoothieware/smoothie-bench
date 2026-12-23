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

/** The renderer expects final joint coordinates, including translations without a slider. */
function initial_value(joint: MachineDefinition['tree']['joints'][number]): number {
    const source = joint.value_source;
    const value = source && 'constant' in source ? source.constant.value : 0;
    return value * (joint.scale ?? 1) + (joint.offset ?? 0);
}

export function preview_values(definition: MachineDefinition | null, sliders: PreviewSlider[]): number[] {
    const values = new Map(sliders.map(slider => [slider.joint_id, slider.value]));
    return (definition?.tree.joints ?? []).map(joint => values.get(joint.joint_id) ?? initial_value(joint));
}

/** A slider for every moving joint that has limits; positions outside the limits are clamped. */
export function preview_sliders(definition: MachineDefinition | null, positions: Record<string, number>): PreviewSlider[] {
    return (definition?.tree.joints ?? []).flatMap(joint => {
        if (joint.kind === 'fixed' || joint.limits === null) return [];
        const [min, max] = joint.limits;
        const value = Math.min(max, Math.max(min, positions[joint.joint_id] ?? initial_value(joint)));
        return [{ joint_id: joint.joint_id, min, max, value }];
    });
}
