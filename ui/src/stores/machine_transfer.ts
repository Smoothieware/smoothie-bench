// External
import { defineStore } from 'pinia';
import { ref, shallowRef } from 'vue';

// Ours
import type { ImportPreview, MachineDefinition } from '@shared-types/generated';
import { use_services } from '../services';
import type { ServiceResult } from '../services/result';
import type { ImportChoice } from '../services/TransferService';
import { use_definition_library_store } from './definition_library';

/** Import of a file or of a board's configuration, and saving a machine as a template. */
export const use_machine_transfer_store = defineStore('machine_transfer', () => {
    const services = use_services();
    const library = use_definition_library_store();
    const message = ref<string | null>(null);
    const is_busy = ref(false);
    const file = shallowRef<File | null>(null);
    const preview = shallowRef<ImportPreview | null>(null);
    const draft = shallowRef<MachineDefinition | null>(null);

    /** Runs a request; a failure becomes the message and null. */
    async function run<T>(request: () => Promise<ServiceResult<T>>): Promise<T | null> {
        if (is_busy.value) return null;
        is_busy.value = true;
        const result = await request();
        is_busy.value = false;
        message.value = result.is_ok ? null : result.error.message;
        return result.is_ok ? result.value : null;
    }

    /** Reads a chosen file on the server without storing anything. */
    async function choose(chosen: File, choice: ImportChoice = {}): Promise<void> {
        preview.value = null;
        file.value = null;
        if (!/\.(toml|json|zip)$/i.test(chosen.name)) {
            message.value = `${chosen.name} is not supported: choose a .toml, .json or .zip file.`;
            return;
        }
        preview.value = await run(() => services.transfer.preview(chosen, choice));
        if (preview.value) file.value = chosen;
    }

    /** Forgets the chosen file and the draft. */
    function cancel(): void {
        file.value = null;
        preview.value = null;
        draft.value = null;
        message.value = null;
    }

    /** Stores the previewed file and selects the machine. */
    async function confirm(choice: ImportChoice): Promise<boolean> {
        const chosen = file.value;
        if (!chosen) return false;
        const done = await run(() => services.transfer.import_file(chosen, choice));
        if (!done) return false;
        cancel();
        await library.refresh();
        library.activate(done.machine_id);
        const kept = done.collisions.map(entry => `${entry.kind} ${entry.id}`).join(', ');
        message.value = `Imported ${done.machine_id}.${kept ? ` Kept the existing ${kept}.` : ''}`;
        return true;
    }

    /** Builds a machine from a board's `config.ini` for review. */
    async function read_config(board_id: string, name: string): Promise<void> {
        draft.value = await run(() => services.transfer.from_config(board_id, name));
    }

    /** Stores the reviewed draft through the import route, so it is checked like any file. */
    async function create_draft(): Promise<boolean> {
        if (!draft.value) return false;
        file.value = new File([JSON.stringify(draft.value)], `${draft.value.machine_id}.json`);
        draft.value = null;
        return confirm({});
    }

    /** Saves a stored machine as a user template. */
    async function save_as_template(machine_id: string, template_id: string, name: string): Promise<boolean> {
        const saved = await run(() => services.transfer.save_as_template({ machine_id, template_id, name, tags: [] }));
        if (saved) message.value = `Saved the template ${saved.name}.`;
        return saved !== null;
    }

    return { message, is_busy, preview, draft, choose, cancel, confirm, read_config, create_draft, save_as_template };
});
