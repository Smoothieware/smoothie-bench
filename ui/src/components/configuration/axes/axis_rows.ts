// External
import type { MachineDefinition, ValidationReport } from '@shared-types/generated';

// Ours
import { ACTUATOR_NAMES } from './axis_patches';

/** One line of the axis table. */
export interface AxisRow {
    axis_id: string; kind: string; motor: string; steps: string; travel: string; speed: string; home: string;
    endstops: string; status: string;
}

/** The worst finding about an axis or its motor, in words. */
function status_of(report: ValidationReport | null, paths: readonly string[]): string {
    if (report === null) return 'not checked';
    const about = (path: string): boolean => paths.some(wanted => path === wanted || path.startsWith(`${wanted}/`));
    if (report.errors.some(finding => about(finding.path))) return 'error';
    return report.warnings.some(finding => about(finding.path)) ? 'warning' : 'ok';
}

/** The table of a machine's axes. */
export function axis_rows(definition: MachineDefinition, report: ValidationReport | null): AxisRow[] {
    return definition.axes.map((axis, index) => {
        const motor = definition.actuators.findIndex(item => 'motion' in item.role && item.role.motion.axis === axis.axis_id);
        const binding = definition.actuators[motor];
        const unit = axis.kind === 'rotary' ? '°' : 'mm';
        return {
            axis_id: axis.axis_id, kind: axis.kind,
            motor: binding ? ACTUATOR_NAMES[binding.actuator] ?? String(binding.actuator) : 'kinematics',
            steps: binding?.steps_per_unit === null || !binding ? '' : String(binding.steps_per_unit),
            travel: `${axis.min} to ${axis.max} ${unit}`, speed: `${axis.max_speed} ${unit}/s`,
            home: axis.home_direction === 'none' ? 'none' : `${axis.home_direction} (${axis.home_position})`,
            endstops: definition.endstops.filter(item => item.axis === axis.axis_id).map(item => item.endstop_id).join(', '),
            status: status_of(report, [`/axes/${index}`, ...(motor < 0 ? [] : [`/actuators/${motor}`])]),
        };
    });
}
