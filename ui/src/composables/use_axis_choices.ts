// Ours
import type { AxisDesign, EndstopChoice } from '@shared-types/generated';
import type { use_wizard_design } from '../stores/wizard_design';

/** Which mechanical part of an axis a picker sets. */
export type AxisPart = 'drive' | 'guide' | 'motor';

/** Axis step pickers of the guided wizard (plan 16 S16.12): drive, guide, motor and endstops per axis group. */
export function use_axis_choices(wizard: ReturnType<typeof use_wizard_design>, defaults: () => AxisDesign[]) {
    /** Applies a change to the saved row of an axis, saving the generator's default row first if there is none. */
    function edit_axis(axis_group: string, change: (axis: AxisDesign) => void): void {
        wizard.edit(next => {
            let axis = next.design.axes.find((row: AxisDesign) => row.axis_group === axis_group);
            if (axis === undefined) {
                const fallback = defaults().find(row => row.axis_group === axis_group);
                if (fallback === undefined) return;
                axis = JSON.parse(JSON.stringify(fallback)) as AxisDesign;
                next.design.axes.push(axis);
            }
            change(axis);
        });
    }

    /** Replaces the catalogue entry of one part, dropping parameters that belonged to the previous entry. */
    function choose_part(axis_group: string, part: AxisPart, catalogue_id: string): void {
        edit_axis(axis_group, axis => {
            if (axis[part].catalogue_id !== catalogue_id) axis[part] = { catalogue_id, params: {} };
        });
    }

    /** Sets the switch kind at one end of an axis. */
    function choose_endstop(axis_group: string, end: 'min' | 'max', value: EndstopChoice): void {
        edit_axis(axis_group, axis => {
            if (end === 'min') axis.endstop_min = value;
            else axis.endstop_max = value;
        });
    }

    return { choose_part, choose_endstop };
}
