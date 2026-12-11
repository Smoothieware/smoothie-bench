// External
import { IconAlertTriangle, IconCircleCheck, IconCircleDashed, IconDeviceFloppy, IconLoader2, IconLock, IconPencil, IconPlugConnectedX } from '@tabler/icons-vue';
import type { Component } from 'vue';

// Ours
import type { EditorState } from '../../stores/definition_editor';

/** How the header shows each editor state. */
export const EDITOR_STATES: Record<EditorState, { text: string; icon: Component }> = {
    empty: { text: 'No machine open', icon: IconCircleDashed },
    loading: { text: 'Loading', icon: IconLoader2 },
    failed: { text: 'Could not be loaded', icon: IconPlugConnectedX },
    clean: { text: 'Saved', icon: IconCircleCheck },
    dirty: { text: 'Unsaved changes', icon: IconPencil },
    saving: { text: 'Saving', icon: IconDeviceFloppy },
    conflict: { text: 'Changed on the server', icon: IconAlertTriangle },
    locked_elsewhere: { text: 'Read-only: open in another tab', icon: IconLock },
};
