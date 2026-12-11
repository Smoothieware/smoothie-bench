// External
import { onBeforeUnmount } from 'vue';

// Ours
import { use_commands_store } from '../stores/commands';
import type { Command } from '../stores/commands';

/** Offers commands in the palette while the calling component is mounted. */
export function use_commands(source: () => readonly Command[]): void {
    const remove = use_commands_store().register(source);
    onBeforeUnmount(remove);
}
