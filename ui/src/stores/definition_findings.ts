// Ours
import type { DefinitionFinding, Finding, MachineDefinition, ValidationReport } from '@shared-types/generated';
import { section_of_path, section_of_subject } from '../components/configuration/section_registry';

/** The findings of one builder section: those about the definition and those against the board. */
export interface SectionFindings {
    definition: DefinitionFinding[];
    compatibility: Finding[];
}

/** The definition findings at a JSON pointer or anywhere below it. */
export function findings_for_path(parameters: { report: ValidationReport | null; path: string }): DefinitionFinding[] {
    const { report, path } = parameters;
    if (report === null) return [];
    return [...report.errors, ...report.warnings].filter(finding => finding.path === path || finding.path.startsWith(`${path}/`));
}

/** Findings grouped under the section that edits what they are about; sections without findings are absent. */
export function findings_by_section(parameters: { report: ValidationReport | null; definition: MachineDefinition }): Map<string, SectionFindings> {
    const { report, definition } = parameters;
    const grouped = new Map<string, SectionFindings>();
    const group = (section_id: string): SectionFindings => {
        const found = grouped.get(section_id) ?? { definition: [], compatibility: [] };
        grouped.set(section_id, found);
        return found;
    };
    for (const finding of [...report?.errors ?? [], ...report?.warnings ?? []]) {
        group(section_of_path(finding.path, definition)).definition.push(finding);
    }
    for (const finding of report?.compatibility?.findings ?? []) {
        group(section_of_subject(finding.subject, definition)).compatibility.push(finding);
    }
    return grouped;
}
