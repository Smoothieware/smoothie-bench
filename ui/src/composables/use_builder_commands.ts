// External
import { useRouter } from 'vue-router';

// Ours
import { add_device } from '../components/configuration/devices/device_patches';
import { BUILDER_SECTIONS } from '../components/configuration/section_registry';
import { use_builder_library_store } from '../stores/builder_library';
import { use_compatibility_store } from '../stores/compatibility';
import { use_definition_editor_store } from '../stores/definition_editor';
import { use_definition_library_store } from '../stores/definition_library';
import { use_commands } from './use_commands';

/** The builder's palette entries: its sections, a new machine and the common devices. */
export function use_builder_commands(): void {
    const router = useRouter();
    const editor = use_definition_editor_store();
    const library = use_definition_library_store();
    const builder = use_builder_library_store();
    void builder.load_schema();
    const compatibility = use_compatibility_store();

    /** Adds a device to the working copy and shows its section. */
    function add(kind: 'spindle' | 'laser' | 'extruder'): void {
        if (!editor.definition) return;
        const defaults = builder.schema?.heater_defaults ?? [];
        editor.edit(add_device(editor.definition, { kind, defaults, board: editor.board_id }));
        void router.push(`/configuration/${kind}s`);
    }

    use_commands(() => [
        ...BUILDER_SECTIONS.map(item => ({
            command_id: `section-${item.section_id}`, label: `Go to section ${item.label}`,
            run: () => void router.push(`/configuration/${item.section_id}`),
        })),
        {
            command_id: 'new-machine', label: 'Create machine from template',
            run: () => {
                library.is_picking = true;
                void router.push('/configuration/machines');
            },
        },
        ...library.summaries.map(item => ({
            command_id: `machine-${item.id}`, label: `Work on machine ${item.name}`,
            run: () => {
                if (library.activate(item.id)) void router.push('/configuration/overview');
            },
        })),
        ...compatibility.board_ids.map(board_id => ({
            command_id: `board-${board_id}`, label: `Open board config of ${board_id}`,
            run: () => void router.push({ path: '/configuration/board-config', query: { board: board_id } }),
        })),
        ...(editor.is_editable ? (['spindle', 'laser', 'extruder'] as const).map(kind => ({
            command_id: `add-${kind}`, label: `Add ${kind}`, run: () => add(kind),
        })) : []),
    ]);
}
