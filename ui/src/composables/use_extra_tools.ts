// External
import { computed } from 'vue';

// Ours
import type { CatalogueEntry, CatalogueValue } from '@shared-types/generated';
import type { use_wizard_design } from '../stores/wizard_design';

/** Whether the generator can build a machine around this catalogue tool as its one head tool. */
export function is_head_tool(entry: CatalogueEntry): boolean {
    if (entry.category !== 'tool') return false;
    return ['spindle', 'laser', 'extruder'].includes(entry.maps_to) || entry.id === 'pen_servo_lift';
}

/**
 * Additional catalogue tools of the guided wizard's Tools step (plan 16 S16.7): every catalogue tool can be added
 * (duplicates allowed), configured from its catalogue parameters and removed. The spindle and the touch probe keep
 * their own controls, so they are excluded from the extra list.
 */
export function use_extra_tools(wizard: ReturnType<typeof use_wizard_design>, spindle_instance: () => string | undefined, probe_id: string) {
    const tool_entries = computed(() => wizard.catalogue?.entries.filter(entry => entry.category === 'tool') ?? []);
    const extra_tools = computed(() => wizard.request?.design.tools.filter(row =>
        row.tool_instance_id !== spindle_instance() && row.catalogue_id !== probe_id) ?? []);

    /** Adds a tool from the catalogue (duplicates allowed) mounted on the first head, with a unique instance id. */
    function add_tool(id: string): void {
        wizard.edit(next => {
            const head = next.design.heads[0];
            if (head === undefined) return;
            const taken = new Set(next.design.tools.map(row => row.tool_instance_id));
            let n = 1;
            while (taken.has(`${id}_${n}`)) n += 1;
            next.design.tools.push({ tool_instance_id: `${id}_${n}`, catalogue_id: id, params: {}, mounting: { head: { head_id: head.head_id } } });
        });
    }

    /** Removes a configured tool with its placement, height and pin assignments. */
    function remove_tool(instance: string): void {
        wizard.edit(next => {
            next.design.tools = next.design.tools.filter(row => row.tool_instance_id !== instance);
            for (const head of next.design.heads) {
                head.placements = head.placements.filter(row => row.tool_instance_id !== instance);
                head.heights = head.heights.filter(row => row.tool_instance_id !== instance);
            }
            for (const key of Object.keys(next.design.electronics.pin_assignments)) {
                if (key.startsWith(`tool.${instance}.`)) delete next.design.electronics.pin_assignments[key];
            }
        });
    }

    /** Sets one parameter of an additional tool. */
    function extra_parameter(instance: string, key: string, value: CatalogueValue): void {
        wizard.edit(next => {
            const row = next.design.tools.find(item => item.tool_instance_id === instance);
            if (row !== undefined) row.params[key] = value;
        });
    }

    return { tool_entries, extra_tools, add_tool, remove_tool, extra_parameter };
}
