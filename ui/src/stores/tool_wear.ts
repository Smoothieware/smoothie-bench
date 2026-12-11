// External
import { defineStore } from 'pinia';
import { shallowRef } from 'vue';

// Ours
import { use_services } from '../services';

/** Writes a cutter's wear of this session into the tool library, so later sessions start from it. */
export const use_tool_wear_store = defineStore('tool_wear', () => {
    const services = use_services();
    const message = shallowRef<string | null>(null);
    const is_saving = shallowRef(false);

    /** Stores `used_mm3` on the user tool `id`; a built-in tool cannot be changed. */
    async function save(id: string, used_mm3: number): Promise<void> {
        is_saving.value = true;
        try {
            const listed = await services.library.tools();
            if (!listed.is_ok) {
                message.value = listed.error.message;
                return;
            }
            const found = listed.value.items.find(item => item.tool.id === id);
            if (!found || found.is_builtin) {
                message.value = `${id} is not a tool of your own: copy it in the tool library to keep its wear.`;
                return;
            }
            const stored = await services.library.put_tool({ ...found.tool, used_mm3 });
            message.value = stored.is_ok ? `Wear of ${id} saved to the tool library.` : stored.error.message;
        } finally {
            is_saving.value = false;
        }
    }

    return { message, is_saving, save };
});
