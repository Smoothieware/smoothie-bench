<template>
  <div class="list-editor" role="list" :aria-label="label">
    <div
      v-for="(item, index) in items" :key="key_of(item, index)" role="listitem" class="list-editor__row"
      :data-testid="`row-${index}`" @keydown="(event: KeyboardEvent) => on_key(event, index)"
      @dragover.prevent @drop.prevent="drop(index)"
    >
      <button
        type="button" class="list-editor__grip" :draggable="!disabled" :disabled="disabled"
        :aria-label="`Reorder item ${index + 1} (Alt+Up, Alt+Down)`" @dragstart="dragged = index" @dragend="dragged = null"
      ><IconGripVertical :size="16" /></button>
      <div class="list-editor__content"><slot :item="item" :index="index" :path="`${path}/${index}`" /></div>
      <Button size="small" text :aria-label="`Move item ${index + 1} up`" :disabled="disabled || index === 0" @click="move(index, index - 1)"><IconArrowUp :size="16" /></Button>
      <Button size="small" text :aria-label="`Move item ${index + 1} down`" :disabled="disabled || index === items.length - 1" @click="move(index, index + 1)"><IconArrowDown :size="16" /></Button>
      <Button size="small" text severity="danger" :aria-label="`Remove item ${index + 1}`" :disabled="disabled" @click="emit('patch', [{ op: 'remove', path: `${path}/${index}` }])"><IconTrash :size="16" /></Button>
    </div>
    <p v-if="items.length === 0" class="list-editor__empty">Nothing here yet.</p>
    <Button v-if="new_item !== undefined" size="small" severity="secondary" :disabled="disabled" data-testid="list-add" @click="add"><IconPlus :size="16" /> {{ add_label }}</Button>
  </div>
</template>

<script setup lang="ts" generic="T">
// External
import { IconArrowDown, IconArrowUp, IconGripVertical, IconPlus, IconTrash } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { ref } from 'vue';

// Ours
import type { DefinitionPatch } from '../../../stores/definition_patch';

/** The rows of a list in the definition; every change is a patch of one item, never of the whole list. */
const props = withDefaults(defineProps<{
    items: readonly T[]; path: string; label: string; new_item?: () => T; add_label?: string; disabled?: boolean;
    item_key?: (item: T, index: number) => string;
}>(), { new_item: undefined, add_label: 'Add', item_key: undefined });
const emit = defineEmits<{ patch: [patches: DefinitionPatch[]] }>();

/** Index of the row being dragged. */
const dragged = ref<number | null>(null);

/** A stable key of a row. */
function key_of(item: T, index: number): string {
    return props.item_key?.(item, index) ?? `${index}`;
}

/** Appends a new item. */
function add(): void {
    if (props.new_item) emit('patch', [{ op: 'add', path: `${props.path}/-`, value: props.new_item() }]);
}

/** Moves one item. */
function move(from: number, to: number): void {
    if (props.disabled || from === to || to < 0 || to >= props.items.length) return;
    emit('patch', [{ op: 'move', from: `${props.path}/${from}`, path: `${props.path}/${to}` }]);
}

/** Alt+Up and Alt+Down move the focused row. */
function on_key(event: KeyboardEvent, index: number): void {
    if (!event.altKey || (event.key !== 'ArrowUp' && event.key !== 'ArrowDown')) return;
    event.preventDefault();
    move(index, index + (event.key === 'ArrowUp' ? -1 : 1));
}

/** Ends a drag on a row. */
function drop(index: number): void {
    if (dragged.value !== null) move(dragged.value, index);
    dragged.value = null;
}
</script>

<style scoped>
.list-editor { display: flex; flex-direction: column; gap: 0.35rem; align-items: stretch; }
.list-editor__row { display: flex; align-items: center; gap: 0.35rem; }
.list-editor__content { flex: 1; min-width: 0; }
.list-editor__grip { background: none; border: none; color: var(--p-text-muted-color); cursor: grab; padding: 0.2rem; }
.list-editor__empty { margin: 0; color: var(--p-text-muted-color); }
</style>
