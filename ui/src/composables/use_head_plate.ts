// External
import { computed } from 'vue';
import type { ComputedRef } from 'vue';

// Ours
import type { CatalogueEntry, ToolChoice } from '@shared-types/generated';
import type { use_wizard_design } from '../stores/wizard_design';

/** A tool as the head layout step lists it. */
export interface LayoutTool {
    id: string;
    name: string;
}

/**
 * What the head layout step needs from the design: every tool that can be placed (the head tool, the probe and each
 * additional catalogue tool), and the trim request stored on the first head's plate.
 */
export function use_head_plate(
    wizard: ReturnType<typeof use_wizard_design>,
    sources: {
        head_tool: ComputedRef<ToolChoice | undefined>; head_tool_name: ComputedRef<string | undefined>;
        probe: ComputedRef<ToolChoice | undefined>; extra_tools: ComputedRef<ToolChoice[]>;
        entries: ComputedRef<CatalogueEntry[]>;
    },
) {
    const layout_tools = computed<LayoutTool[]>(() => [
        ...(sources.head_tool.value === undefined ? [] : [{ id: sources.head_tool.value.tool_instance_id, name: sources.head_tool_name.value ?? 'Head tool' }]),
        ...(sources.probe.value === undefined ? [] : [{ id: sources.probe.value.tool_instance_id, name: 'Probe' }]),
        ...sources.extra_tools.value.map(row => ({
            id: row.tool_instance_id,
            name: `${sources.entries.value.find(entry => entry.id === row.catalogue_id)?.name ?? row.catalogue_id} (${row.tool_instance_id})`,
        })),
    ]);
    const trim_requested = computed(() => wizard.request?.design.heads[0]?.plate.auto_trim === true);

    /** Asks for the plate outline trimmed around the tools (the server says when it cannot draw it). */
    function set_plate_trim(enabled: boolean): void {
        wizard.edit(next => {
            const plate = next.design.heads[0]?.plate;
            if (plate !== undefined) plate.auto_trim = enabled;
        });
    }

    return { layout_tools, trim_requested, set_plate_trim };
}
