<template>
  <div class="endstop-list">
    <h3>Endstops</h3>
    <fieldset v-for="item in rows" :key="item.endstop.endstop_id" :data-endstop="item.endstop.endstop_id">
      <legend>{{ item.endstop.endstop_id }} ({{ item.endstop.end }} end)</legend>
      <FieldRow v-slot="slot" label="Pin" :path="`/inputs/${item.input_index}/pin`">
        <PinSelect
          :id="slot.id" :model_value="item.input?.pin ?? null" :board_id="board_id ?? ''" need="any" :label="`${item.endstop.endstop_id} pin`"
          :disabled="slot.is_disabled || item.input_index < 0" :invalid="slot.is_invalid"
          @commit="(pin: string | null) => set(`/inputs/${item.input_index}/pin`, pin ?? '')"
        />
        <ConfigChip
          v-if="board_id && item.endstop.config_instance" :board_id="board_id" section="endstops"
          :setting="`${item.endstop.config_instance}.pin`" :expected="item.input?.pin ?? null"
        />
      </FieldRow>
      <FieldRow v-slot="slot" label="Triggered when the pin is high" :path="`/inputs/${item.input_index}/active_level`">
        <ToggleSwitch
          :input-id="slot.id" :model-value="item.input?.active_level ?? false" :disabled="slot.is_disabled || item.input_index < 0"
          @update:model-value="(level: boolean) => set(`/inputs/${item.input_index}/active_level`, level)"
        />
      </FieldRow>
      <FieldRow v-slot="slot" label="Name in config.ini [endstops]" :path="`/endstops/${item.index}/config_instance`">
        <InputText
          :id="slot.id" size="small" :model-value="item.endstop.config_instance ?? ''" :disabled="slot.is_disabled"
          @change="(event: Event) => set(`/endstops/${item.index}/config_instance`, (event.target as HTMLInputElement).value || null)"
        />
      </FieldRow>
      <NumberRow label="Trigger position" :path="`/endstops/${item.index}/trigger_position`" :unit="unit" />
      <Button size="small" severity="danger" text :disabled="is_read_only" @click="editor.edit(remove_endstop(editor.definition!, item.endstop.endstop_id))">
        <IconTrash :size="16" /> Remove endstop
      </Button>
    </fieldset>
    <div class="endstop-list__add">
      <Button v-for="end in ENDS" :key="end" size="small" :data-testid="`add-endstop-${end}`" :disabled="is_read_only" @click="add(end)">
        <IconPlus :size="16" /> Add {{ end }} endstop
      </Button>
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import { IconPlus, IconTrash } from '@tabler/icons-vue';
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import ToggleSwitch from 'primevue/toggleswitch';
import { computed, inject, ref } from 'vue';
import type { AxisEnd } from '@shared-types/generated';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import { builder_read_only_key } from '../builder_keys';
import FieldRow from '../fields/FieldRow.vue';
import ConfigChip from '../fields/ConfigChip.vue';
import PinSelect from '../fields/PinSelect.vue';
import { add_endstop, remove_endstop } from './axis_patches';
import NumberRow from './NumberRow.vue';

/** The endstops of one axis, each with the input it reads. */
const props = defineProps<{ axis_id: string; board_id: string | null; unit: string }>();

const ENDS: readonly AxisEnd[] = ['min', 'max'];
const editor = use_definition_editor_store();
const is_read_only = inject(builder_read_only_key, ref(false));
const rows = computed(() => (editor.definition?.endstops ?? []).flatMap((endstop, index) => {
    if (endstop.axis !== props.axis_id) return [];
    const input_index = editor.definition?.inputs.findIndex(item => item.input_id === endstop.input) ?? -1;
    return [{ endstop, index, input_index, input: editor.definition?.inputs[input_index] }];
}));

/** Commits one value. */
function set(path: string, value: unknown): void {
    editor.edit([{ op: 'set', path, value }]);
}

/** Adds an endstop with an empty pin, to be chosen next. */
function add(end: AxisEnd): void {
    if (editor.definition) editor.edit(add_endstop(editor.definition, { axis_id: props.axis_id, end, pin: '' }));
}
</script>

<style scoped>
.endstop-list fieldset { border: 1px solid var(--p-content-border-color); border-radius: 6px; margin-bottom: 0.75rem; }
.endstop-list__add { display: flex; gap: 0.5rem; }
</style>
