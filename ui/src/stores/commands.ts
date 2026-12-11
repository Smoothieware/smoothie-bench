// External
import { defineStore } from 'pinia';
import { computed, shallowRef } from 'vue';

/** One entry of the command palette. */
export interface Command {
    command_id: string;
    label: string;
    run: () => void;
}

/** The commands the mounted pages offer; each registration is removed with its returned function. */
export const use_commands_store = defineStore('commands', () => {
    const groups = shallowRef<ReadonlyArray<() => readonly Command[]>>([]);
    const commands = computed(() => groups.value.flatMap(group => group()));

    /** Adds a source of commands; call the result to remove it. */
    function register(source: () => readonly Command[]): () => void {
        groups.value = [...groups.value, source];
        return () => {
            groups.value = groups.value.filter(item => item !== source);
        };
    }

    return { commands, register };
});

/** The commands whose label holds every word of the query, in order of registration. */
export function matching_commands(commands: readonly Command[], query: string): Command[] {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    return commands.filter(item => words.every(word => item.label.toLowerCase().includes(word)));
}
