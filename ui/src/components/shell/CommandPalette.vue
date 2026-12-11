<template>
  <Dialog v-model:visible="is_open" modal header="Commands" :style="{ width: 'min(32rem, 94vw)' }" @show="focus_search" @after-hide="restore_focus">
    <div class="palette" data-testid="command-palette">
      <InputText
        ref="search" v-model="query" autofocus fluid placeholder="Type a command" aria-label="Search commands" role="combobox" aria-expanded="true"
        aria-controls="palette-list" :aria-activedescendant="found[at] ? `command-${found[at]?.command_id}` : undefined"
        @keydown.down.prevent="move(1)" @keydown.up.prevent="move(-1)" @keydown.enter.prevent="run(found[at])" @input="at = 0"
      />
      <ul id="palette-list" role="listbox" aria-label="Commands">
        <li
          v-for="(item, index) in found" :id="`command-${item.command_id}`" :key="item.command_id" role="option"
          :aria-selected="index === at" :data-testid="`command-${item.command_id}`" @click="run(item)" @mousemove="at = index"
        >{{ item.label }}</li>
      </ul>
      <p v-if="found.length === 0">No command matches.</p>
    </div>
  </Dialog>
</template>

<script setup lang="ts">
// External
import Dialog from 'primevue/dialog';
import InputText from 'primevue/inputtext';
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef } from 'vue';

// Ours
import { matching_commands, use_commands_store } from '../../stores/commands';
import type { Command } from '../../stores/commands';

/** Every command of the mounted pages, opened with Ctrl or Cmd and K. */
const store = use_commands_store();
const is_open = ref(false);
const query = ref('');
const at = ref(0);
const search = useTemplateRef<{ $el: HTMLInputElement }>('search');
const found = computed(() => matching_commands(store.commands, query.value));
let opener: HTMLElement | null = null;

/** Opens on the shortcut. */
function on_key(event: KeyboardEvent): void {
    if (!(event.ctrlKey || event.metaKey) || event.altKey || event.key.toLowerCase() !== 'k') return;
    event.preventDefault();
    if (is_open.value) {
        is_open.value = false;
        return;
    }
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    query.value = '';
    at.value = 0;
    is_open.value = true;
}

/** Puts the caret in the search box once the dialog is shown. */
function focus_search(): void {
    void nextTick(() => search.value?.$el.focus());
}

/** Gives the focus back to where it was. */
function restore_focus(): void {
    opener?.focus();
}

/** Moves the highlight, wrapping around. */
function move(step: number): void {
    const count = found.value.length;
    if (count > 0) at.value = (at.value + step + count) % count;
}

/** Closes and runs a command. */
function run(item: Command | undefined): void {
    if (!item) return;
    is_open.value = false;
    item.run();
}

onMounted(() => window.addEventListener('keydown', on_key));
onBeforeUnmount(() => window.removeEventListener('keydown', on_key));
</script>

<style scoped>
ul { max-height: 50vh; overflow: auto; padding: 0; margin: 0.5rem 0 0; list-style: none; }
li { padding: 0.5rem 0.75rem; border-radius: var(--p-content-border-radius); cursor: pointer; }
li[aria-selected="true"] { background: var(--p-content-hover-background); }
</style>
