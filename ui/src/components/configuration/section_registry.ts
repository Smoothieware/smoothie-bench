// External
import {
    IconAdjustmentsHorizontal, IconArrowsLeftRight, IconAxisX, IconBolt, IconBox, IconCamera, IconCpu,
    IconDroplet, IconEngine, IconFileImport, IconFlame, IconHandGrab, IconListCheck, IconRulerMeasure, IconSitemap,
    IconTool, IconTools,
} from '@tabler/icons-vue';
import type { Component } from 'vue';

// Ours
import type { MachineDefinition, PeripheralDefinition, Subject, ValidationReport } from '@shared-types/generated';
import { pointer_segments } from '../../stores/definition_patch';
import AxesSection from './sections/AxesSection.vue';
import BoardConfigSection from './sections/BoardConfigSection.vue';
import CompatibilitySection from './sections/CompatibilitySection.vue';
import ImportExportSection from './sections/ImportExportSection.vue';
import DeviceSection from './sections/DeviceSection.vue';
import KinematicsSection from './sections/KinematicsSection.vue';
import MaterialsSection from './sections/MaterialsSection.vue';
import OverviewSection from './sections/OverviewSection.vue';
import SectionPlaceholder from './sections/SectionPlaceholder.vue';
import StockSection from './sections/StockSection.vue';
import ToolsSection from './sections/ToolsSection.vue';

/** One builder section. Registering it here is the only change needed to add one. */
export interface BuilderSection {
    section_id: string;
    label: string;
    icon: Component;
    component: Component;
    /** Top-level members of the definition edited here. */
    members: readonly (keyof MachineDefinition)[];
    /** Peripheral kinds edited here (items of `/peripherals`). */
    peripherals: readonly PeripheralDefinition['type'][];
}

/** A section whose editor is the placeholder until it is built. */
function section(
    section_id: string, label: string, icon: Component,
    owns: Partial<Pick<BuilderSection, 'members' | 'peripherals' | 'component'>> = {},
): BuilderSection {
    return { section_id, label, icon, component: SectionPlaceholder, members: [], peripherals: [], ...owns };
}

/** The builder's sections, in navigation order. */
export const BUILDER_SECTIONS: readonly BuilderSection[] = [
    section('overview', 'Overview', IconAdjustmentsHorizontal, {
        component: OverviewSection,
        members: ['schema_version', 'machine_id', 'name', 'description', 'processes', 'environment', 'power_on', 'field_notes', 'milling', 'plot_sheet'],
    }),
    section('kinematics', 'Kinematics', IconSitemap, { members: ['kinematics', 'tree'], component: KinematicsSection }),
    section('axes', 'Axes', IconAxisX, { members: ['axes', 'actuators', 'endstops', 'inputs'], component: AxesSection }),
    section('spindles', 'Spindles', IconEngine, { peripherals: ['spindle'], component: DeviceSection }),
    section('lasers', 'Lasers', IconBolt, { peripherals: ['laser'], component: DeviceSection }),
    section('extruders', 'Extruders', IconDroplet, { peripherals: ['extruder'], component: DeviceSection }),
    section('heaters', 'Heaters and fans', IconFlame, { peripherals: ['heater', 'fan'], component: DeviceSection }),
    section('probes', 'Probes and sensors', IconRulerMeasure, { members: ['probes'], peripherals: ['sensor'], component: DeviceSection }),
    section('tool-changer', 'Tool changer', IconArrowsLeftRight, { members: ['tools'], peripherals: ['tool_changer'], component: DeviceSection }),
    section('grippers', 'Grippers and outputs', IconHandGrab, { peripherals: ['gripper', 'feeder', 'relay', 'servo'], component: DeviceSection }),
    section('cameras', 'Cameras', IconCamera, { members: ['cameras'], component: DeviceSection }),
    section('fixtures', 'Fixtures', IconBox, { members: ['workholding'], component: DeviceSection }),
    section('stock', 'Stock', IconBox, { component: StockSection }),
    section('tools', 'Tool library', IconTool, { component: ToolsSection }),
    section('materials', 'Materials', IconTools, { component: MaterialsSection }),
    section('board-config', 'Board config', IconCpu, { members: ['pin_bindings'], component: BoardConfigSection }),
    section('compatibility', 'Compatibility', IconListCheck, { component: CompatibilitySection }),
    section('import-export', 'Import and export', IconFileImport, { component: ImportExportSection }),
];

/** The section registered under an id. */
export function find_section(section_id: string): BuilderSection | null {
    return BUILDER_SECTIONS.find(item => item.section_id === section_id) ?? null;
}

/** The section that edits a peripheral of this kind. */
function section_of_peripheral(type: string | undefined): string {
    return BUILDER_SECTIONS.find(item => item.peripherals.some(kind => kind === type))?.section_id ?? 'overview';
}

/** The section that edits the value at a JSON pointer of the definition. */
export function section_of_path(path: string, definition: MachineDefinition): string {
    const [member, index] = pointer_segments(path);
    if (member === 'peripherals') {
        return section_of_peripheral(definition.peripherals[Number(index)]?.type);
    }
    return BUILDER_SECTIONS.find(item => item.members.some(name => name === member))?.section_id ?? 'overview';
}

/** The section that deals with what a compatibility finding is about. */
export function section_of_subject(subject: Subject, definition: MachineDefinition): string {
    switch (subject.kind) {
        case 'axis':
        case 'actuator': return 'axes';
        case 'kinematics': return 'kinematics';
        case 'thermal': return 'heaters';
        case 'peripheral':
            return section_of_peripheral(definition.peripherals.find(item => item.peripheral_id === subject.id)?.type);
        default: return 'board-config';
    }
}

/** Findings of one section. */
export interface SectionBadge {
    errors: number;
    warnings: number;
}

/** Errors and warnings per section, from the last check. Acknowledged and informational findings do not count. */
export function section_badges(report: ValidationReport | null, definition: MachineDefinition | null): Map<string, SectionBadge> {
    const badges = new Map<string, SectionBadge>();
    if (report === null || definition === null) return badges;
    const count = (section_id: string, severity: string): void => {
        if (severity !== 'error' && severity !== 'warning') return;
        const badge = badges.get(section_id) ?? { errors: 0, warnings: 0 };
        badge[severity === 'error' ? 'errors' : 'warnings'] += 1;
        badges.set(section_id, badge);
    };
    for (const finding of [...report.errors, ...report.warnings]) {
        count(section_of_path(finding.path, definition), finding.severity);
    }
    for (const finding of report.compatibility?.findings ?? []) {
        if (!finding.acknowledged) count(section_of_subject(finding.subject, definition), finding.severity);
    }
    return badges;
}
