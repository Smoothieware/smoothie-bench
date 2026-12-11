<template>
  <FieldRow v-slot="slot" :label="label" :path="path">
    <UnitInput
      :id="slot.id" :model_value="value" :unit="unit" :describedby="slot.describedby" :disabled="slot.is_disabled"
      :invalid="slot.is_invalid" @commit="(next: number | null) => editor.edit([{ op: 'set', path, value: next ?? 0 }])"
    />
    <ConfigChip
      v-if="config && board_id" :board_id="board_id" :section="config[0]" :setting="config[1]"
      :expected="expected === undefined ? value : expected"
    />
  </FieldRow>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import ConfigChip from '../fields/ConfigChip.vue';
import FieldRow from '../fields/FieldRow.vue';
import UnitInput from '../fields/UnitInput.vue';

/** One number of the definition, optionally compared with a `config.ini` key. */
const props = defineProps<{
    label: string; path: string; unit?: string; config?: readonly [string, string] | null;
    board_id?: string | null; expected?: number | null;
}>();

const editor = use_definition_editor_store();
const value = computed(() => {
    const found = editor.value_at(props.path);
    return typeof found === 'number' ? found : null;
});
</script>
