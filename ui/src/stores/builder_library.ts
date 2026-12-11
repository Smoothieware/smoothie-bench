// External
import { defineStore } from 'pinia';
import { ref, shallowRef } from 'vue';

// Ours
import type { BoardDeclarationsView, LibraryTool, MachineSchema, MaterialView, PinCatalog } from '@shared-types/generated';
import { use_services } from '../services';
import { parse_config } from './config_text';
import type { ConfigLine } from './config_text';

/** The lists the builder's pickers show, loaded when a picker first needs them. */
export const use_builder_library_store = defineStore('builder_library', () => {
    const services = use_services();
    const tools = shallowRef<LibraryTool[]>([]);
    const materials = shallowRef<MaterialView[]>([]);
    const catalogs = shallowRef<Record<string, PinCatalog>>({});
    const configs = shallowRef<Record<string, Map<string, ConfigLine>>>({});
    const declarations = shallowRef<Record<string, BoardDeclarationsView>>({});
    const schema = shallowRef<MachineSchema | null>(null);
    const error_message = ref<string | null>(null);
    /** Requests already made, so many pickers share one. */
    const asked = new Map<string, Promise<void>>();

    /** Runs a request once per key; a failure may be asked again. */
    function once(key: string, run: () => Promise<boolean>): Promise<void> {
        const running = asked.get(key) ?? run().then(is_done => {
            if (!is_done) asked.delete(key);
        });
        asked.set(key, running);
        return running;
    }

    /** Loads the tool library. */
    function load_tools(): Promise<void> {
        return once('tools', async () => {
            const result = await services.library.tools();
            if (result.is_ok) tools.value = result.value.items;
            else error_message.value = result.error.message;
            return result.is_ok;
        });
    }

    /** Asks for the tool and material lists again after they were changed. */
    async function reload(list: 'tools' | 'materials'): Promise<void> {
        asked.delete(list);
        await (list === 'tools' ? load_tools() : load_materials());
    }

    /** Loads the field schema and new-device defaults. */
    function load_schema(): Promise<void> {
        return once('schema', async () => {
            const result = await services.library.schema();
            if (result.is_ok) schema.value = result.value;
            else error_message.value = result.error.message;
            return result.is_ok;
        });
    }

    /** Loads the material table. */
    function load_materials(): Promise<void> {
        return once('materials', async () => {
            const result = await services.library.materials();
            if (result.is_ok) materials.value = result.value.items;
            else error_message.value = result.error.message;
            return result.is_ok;
        });
    }

    /** Loads a board's pins; a board without files still lists the bare pins. */
    function load_pins(board_id: string): Promise<void> {
        return once(`pins/${board_id}`, async () => {
            let result = await services.library.pin_catalog(board_id);
            if (!result.is_ok) result = await services.library.pin_catalog(null);
            if (result.is_ok) catalogs.value = { ...catalogs.value, [board_id]: result.value };
            else error_message.value = result.error.message;
            return result.is_ok;
        });
    }

    /** Loads a board's `config.ini`; a missing file leaves the board without settings. */
    function load_config(board_id: string): Promise<void> {
        return once(`config/${board_id}`, async () => {
            const result = await services.library.board_config(board_id);
            if (result.is_ok) configs.value = { ...configs.value, [board_id]: parse_config(result.value.text) };
            return result.is_ok;
        });
    }

    /** Asks what the running firmware declared; asked again each time, since boards start and stop. */
    async function load_declarations(board_id: string): Promise<void> {
        const result = await services.library.declarations(board_id);
        if (result.is_ok) declarations.value = { ...declarations.value, [board_id]: result.value };
    }

    /** Forgets a board's pins and settings after its files changed. */
    function forget_board(board_id: string): void {
        asked.delete(`pins/${board_id}`);
        asked.delete(`config/${board_id}`);
    }

    return { reload, schema, load_schema, declarations, load_declarations, tools, materials, catalogs, configs, error_message, load_tools, load_materials, load_pins, load_config, forget_board };
});
