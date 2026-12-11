// External
import { onBeforeUnmount, onMounted } from 'vue';

// Ours
import { use_definition_editor_store } from '../stores/definition_editor';

/** Ctrl or Cmd with Z (undo), Shift+Z or Y (redo) and S (save), while the component is mounted. */
export function use_editor_shortcuts(): void {
    const editor = use_definition_editor_store();

    /** Runs the editor action of a key press. */
    function on_key(event: KeyboardEvent): void {
        if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
        const key = event.key.toLowerCase();
        if (key === 's') void editor.save();
        else if (key === 'y' || (key === 'z' && event.shiftKey)) editor.redo();
        else if (key === 'z') editor.undo();
        else return;
        event.preventDefault();
    }

    onMounted(() => window.addEventListener('keydown', on_key));
    onBeforeUnmount(() => window.removeEventListener('keydown', on_key));
}
