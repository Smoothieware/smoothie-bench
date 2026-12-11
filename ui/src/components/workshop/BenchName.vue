<template>
  <span v-if="is_editing" class="bench-editor" @focusout="left" @keydown.esc.stop="is_editing = false" @keydown.stop>
    <input ref="field" class="bench-editor__name" aria-label="Bench name" data-testid="bench-name-input" :value="label" maxlength="40" @keydown.enter="save">
    <Button size="small" text label="Copy empty" title="Add an empty bench like this one at the right end" data-testid="bench-copy" @mousedown.prevent @click="copy" />
    <Button size="small" text severity="danger" label="Remove" title="Remove this bench (it must be empty)" data-testid="bench-remove" @mousedown.prevent @click="remove" />
  </span>
  <Button v-else-if="slot_id !== null" size="small" text aria-label="Rename, copy or remove this bench" title="Rename, copy or remove this bench" data-testid="bench-rename" @click="start"><IconPencil :size="14" /></Button>
</template>

<script setup lang="ts">
// External
import { IconPencil } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, nextTick, ref } from 'vue';

// Ours
import { use_workshop_store } from '../../stores/workshop';

/** Inputs. */
interface Props {
    /** The bench in view. */
    slot_id: string | null;
}
const props = defineProps<Props>();

const store = use_workshop_store();
const label = computed(() => store.workshop?.slots.find(slot => slot.slot_id === props.slot_id)?.label ?? '');
const is_editing = ref(false);
const field = ref<HTMLInputElement | null>(null);

async function start(): Promise<void> {
    is_editing.value = true;
    await nextTick();
    field.value?.select();
}
function save(): void {
    if (!is_editing.value) return;
    is_editing.value = false;
    const name = field.value?.value.trim() ?? '';
    if (props.slot_id !== null && name !== '' && name !== label.value) void store.send([{ rename_slot: { slot_id: props.slot_id, label: name } }]);
}
/** Tabbing between the editor's own controls keeps it open. */
function left(event: FocusEvent): void {
    const inside = event.currentTarget instanceof HTMLElement && event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget);
    if (!inside) save();
}
function copy(): void {
    const kind = store.workshop?.slots.find(slot => slot.slot_id === props.slot_id)?.kind;
    is_editing.value = false;
    if (kind !== undefined && 'workbench' in kind) void store.send([{ add_slot: { side: 'right', spec: kind.workbench } }]);
}
/** The server refuses a bench that still holds something and says why. */
function remove(): void {
    is_editing.value = false;
    if (props.slot_id !== null) void store.send([{ remove_slot: { slot_id: props.slot_id } }]);
}
</script>

<style scoped>
.bench-editor { display: inline-flex; align-items: center; gap: 0.25rem; }
.bench-editor__name { width: 10rem; }
</style>
