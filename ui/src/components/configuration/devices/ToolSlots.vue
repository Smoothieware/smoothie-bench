<template>
  <div class="tool-slots" data-testid="tool-slots">
    <h4>Slots</h4>
    <fieldset v-for="(slot, index) in slots" :key="slot.slot_id" :disabled="is_read_only" :data-field-path="`${entry.path}/slots/${index}`">
      <legend>{{ slot.slot_id }}</legend>
      <label>Tool <ToolSelect :model_value="slot.tool_id" :disabled="is_read_only" :label="`Tool in ${slot.slot_id}`" @commit="(tool: string | null) => change(index, { tool_id: tool, occupied: tool !== null })" /></label>
      <VectorInput :model_value="slot.position_mm" unit="mm" :label="`${slot.slot_id} position`" :disabled="is_read_only" @commit="(value: number[]) => change(index, { position_mm: value as [number, number, number] })" />
      <label><Checkbox :model-value="slot.occupied" binary :disabled="is_read_only" @update:model-value="(occupied: boolean) => change(index, { occupied })" /> holds a tool at start</label>
      <Button size="small" text severity="danger" :aria-label="`Remove ${slot.slot_id}`" :disabled="is_read_only" @click="store(slots.filter((_, at) => at !== index))"><IconTrash :size="16" /></Button>
    </fieldset>
    <div class="tool-slots__row">
      <Button size="small" :disabled="is_read_only" data-testid="add-slot" @click="store(with_new_slot(slots))"><IconPlus :size="16" /> Add slot</Button>
      <UnitInput :model_value="count" :min="1" :max="64" label="Number of slots to lay out" @commit="(value: number | null) => count = value ?? count" />
      <Button size="small" outlined :disabled="is_read_only || is_asking || entry.value.kind === 'manual_pause'" data-testid="auto-layout" @click="auto_layout">Lay out evenly</Button>
    </div>
    <p v-for="message in messages" :key="message" role="alert">{{ message }}</p>
  </div>
</template>

<script setup lang="ts">
// External
import { IconPlus, IconTrash } from '@tabler/icons-vue';
import Button from 'primevue/button';
import Checkbox from 'primevue/checkbox';
import { computed, inject, ref } from 'vue';
import type { ToolChangerKind, ToolSelection, ToolSlot } from '@shared-types/generated';

// Ours
import { use_services } from '../../../services';
import { use_definition_editor_store } from '../../../stores/definition_editor';
import { builder_read_only_key } from '../builder_keys';
import ToolSelect from '../fields/ToolSelect.vue';
import UnitInput from '../fields/UnitInput.vue';
import VectorInput from '../fields/VectorInput.vue';
import type { DeviceEntry } from './device_patches';
import { laid_out, resized_selection, with_new_slot } from './slot_patches';

/** The pockets of a tool changer; the even layout is worked out by the server. */
const props = defineProps<{ entry: DeviceEntry }>();

const services = use_services();
const editor = use_definition_editor_store();
const is_read_only = inject(builder_read_only_key, ref(false));
const slots = computed(() => props.entry.value.slots as ToolSlot[]);
const count = ref(slots.value.length || 6);
const is_asking = ref(false);
const messages = ref<string[]>([]);

/** Commits the whole list. */
function store(next: ToolSlot[]): void {
    for (const slot of slots.value) {
        if (!slot.assembly_id) continue;
        const kept = next.find(row => row.slot_id === slot.slot_id);
        if (!kept?.occupied || kept.tool_id !== slot.tool_id) {
            messages.value = [`Remove the fitted assembly from ${slot.slot_id} before changing its contents.`];
            return;
        }
    }
    const selection = props.entry.value.selection as ToolSelection | undefined;
    const change_slots = { op: 'set' as const, path: `${props.entry.path}/slots`, value: next };
    if (!selection) {
        editor.edit([change_slots]);
        return;
    }
    editor.edit([change_slots, {
        op: 'set', path: `${props.entry.path}/selection`, value: resized_selection(selection, next),
    }]);
}

/** Changes one slot. */
function change(index: number, part: Partial<ToolSlot>): void {
    store(slots.value.map((slot, at) => at === index ? { ...slot, ...part } : slot));
}

/** Asks the server for evenly spaced places. */
async function auto_layout(): Promise<void> {
    if (!editor.definition) return;
    is_asking.value = true;
    const asked_for = editor.definition;
    const result = await services.definitions.slot_layout({
        definition: asked_for, changer_kind: props.entry.value.kind as ToolChangerKind, slot_count: count.value,
    });
    is_asking.value = false;
    if (!result.is_ok) {
        messages.value = [result.error.message];
    } else if (editor.definition === asked_for) {
        messages.value = result.value.warnings;
        store(laid_out(slots.value, result.value.slots));
    } else {
        messages.value = ['The machine changed while the server was working; ask again.'];
    }
}
</script>

<style scoped>
.tool-slots fieldset { display: flex; flex-wrap: wrap; align-items: center; gap: 0.75rem; border: 1px solid var(--p-content-border-color); border-radius: 6px; margin-bottom: 0.5rem; }
.tool-slots__row { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem; }
</style>
