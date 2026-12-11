// External
import { createPinia, setActivePinia } from 'pinia';
import { createApp, defineComponent, h } from 'vue';
import { describe, expect, it } from 'vitest';

// Ours
import { use_commands } from '../composables/use_commands';
import { matching_commands, use_commands_store } from '../stores/commands';

const command = (command_id: string, label: string) => ({ command_id, label, run: () => undefined });

describe('command palette registry', () => {
    it('matches every word of the query', () => {
        const all = [command('a', 'Go to section Lasers'), command('b', 'Add laser'), command('c', 'Add spindle')];
        expect(matching_commands(all, 'add las').map(item => item.command_id)).toEqual(['b']);
        expect(matching_commands(all, '')).toHaveLength(3);
    });

    it('drops the commands of an unmounted page', () => {
        const pinia = createPinia();
        setActivePinia(pinia);
        const app = createApp(defineComponent({ setup() { use_commands(() => [command('a', 'A')]); return () => h('div'); } }));
        app.use(pinia);
        app.mount(document.createElement('div'));
        expect(use_commands_store().commands).toHaveLength(1);
        app.unmount();
        expect(use_commands_store().commands).toHaveLength(0);
    });
});
