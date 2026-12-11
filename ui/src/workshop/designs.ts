// Ours
import type { DesignFamily, Item, MachineSummary } from '@shared-types/generated';

/** The workshop family of a design, from the processes its definition declares. */
export function design_family(processes: readonly string[]): DesignFamily | null {
    if (processes.includes('extrusion') && !processes.includes('milling')) return 'printer';
    if (processes.includes('laser') && !processes.includes('milling')) return 'laser';
    if (processes.includes('plotting') && !processes.includes('milling')) return 'plotter';
    if (processes.includes('pick_and_place')) return 'pnp';
    return processes.includes('milling') ? 'mill' : null;
}

/** Definitions that load and that no item or parcel in the workshop already stands for. */
export function waiting_designs(definitions: readonly MachineSummary[], items: readonly Item[]): MachineSummary[] {
    const used = new Set<string>();
    for (const item of items) {
        if (typeof item.kind !== 'string' && 'machine' in item.kind && item.kind.machine.machine_id !== null) used.add(item.kind.machine.machine_id);
        if (item.state.parcel_design !== null && item.state.parcel_design !== undefined) used.add(item.state.parcel_design.machine_id);
    }
    return definitions.filter(definition => definition.error === null && !used.has(definition.id));
}
