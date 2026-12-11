// External
import { defineStore } from 'pinia';
import { ref } from 'vue';

// Ours
import type { MaterialEntry, ToolDefinition, ToolFile } from '@shared-types/generated';
import { use_services } from '../services';
import type { ServiceResult } from '../services/result';
import { use_builder_library_store } from './builder_library';

/** Reads a tool library file chosen by the user. */
export function parse_tool_file(text: string): ToolFile | null {
    try {
        const value = JSON.parse(text) as Partial<ToolFile> | null;
        const is_file = Array.isArray(value?.tool) && value.tool.every(item => typeof item?.id === 'string' && typeof item.kind === 'string');
        return is_file ? value as ToolFile : null;
    } catch (error: unknown) {
        console.error('Error in library_editor.ts:parse_tool_file', error);
        return null;
    }
}

/** Changes to the tool library and material table. Each change is stored by the server at once. */
export const use_library_editor_store = defineStore('library_editor', () => {
    const services = use_services();
    const library = use_builder_library_store();
    const message = ref<string | null>(null);

    /** Shows a failure, or reloads the list after a success. */
    async function settle(list: 'tools' | 'materials', result: ServiceResult<unknown>): Promise<boolean> {
        message.value = result.is_ok ? null : result.error.message;
        if (result.is_ok) await library.reload(list);
        return result.is_ok;
    }

    /** Creates or replaces a user tool. */
    const save_tool = async (tool: ToolDefinition): Promise<boolean> => settle('tools', await services.library.put_tool(tool));
    /** Deletes a user tool; the server refuses while a machine uses it. */
    const delete_tool = async (id: string): Promise<boolean> => settle('tools', await services.library.delete_tool(id));
    /** Creates or replaces a user material. */
    const save_material = async (entry: MaterialEntry): Promise<boolean> => settle('materials', await services.library.put_material(entry));
    /** Deletes a user material. */
    const delete_material = async (id: string): Promise<boolean> => settle('materials', await services.library.delete_material(id));

    /** Imports a tool library file. */
    async function import_tools(text: string): Promise<void> {
        const file = parse_tool_file(text);
        if (!file) {
            message.value = 'That file is not a tool library: it needs a "tool" list whose entries have an id and a kind.';
            return;
        }
        const result = await services.library.import_tools(file);
        await settle('tools', result);
        if (result.is_ok && result.value.collisions.length > 0) message.value = `Ids already taken: ${result.value.collisions.join(', ')}`;
    }

    return { message, save_tool, delete_tool, save_material, delete_material, import_tools };
});
