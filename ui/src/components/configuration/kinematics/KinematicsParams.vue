<template>
  <div class="kinematics-params">
    <FieldRow v-for="field in fields" :key="field.label" v-slot="slot" :label="field.label" :path="path_of(field)">
      <ToggleSwitch
        v-if="field.is_flag" :input-id="slot.id" :model-value="value_of(field) === true" :disabled="slot.is_disabled"
        @update:model-value="(value: boolean) => set(field, value)"
      />
      <UnitInput
        v-else :id="slot.id" :model_value="number_of(field)" :unit="field.unit" :describedby="slot.describedby"
        :disabled="slot.is_disabled" :invalid="slot.is_invalid" @commit="(value: number | null) => set(field, value ?? 0)"
      />
      <ConfigChip
        v-if="field.config && board_id" :board_id="board_id" :section="field.config[0]" :setting="field.config[1]"
        :expected="expected_of(field)"
      />
    </FieldRow>
  </div>
</template>

<script setup lang="ts">
// External
import ToggleSwitch from 'primevue/toggleswitch';
import { computed } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import ConfigChip from '../fields/ConfigChip.vue';
import FieldRow from '../fields/FieldRow.vue';
import UnitInput from '../fields/UnitInput.vue';
import { PARAMETER_FIELDS } from './kinematics_registry';
import type { ParameterField } from './kinematics_registry';

/** The numbers of the current kinematics, each edited at its own path. */
defineProps<{ board_id: string | null }>();

const editor = use_definition_editor_store();
const fields = computed(() => {
    const type = editor.definition?.kinematics.type;
    return type ? PARAMETER_FIELDS[type] : [];
});

/** JSON pointer of a field. */
function path_of(field: ParameterField): string {
    return `/kinematics/${field.member}${field.index === undefined ? '' : `/${field.index}`}`;
}

/** The stored value. */
function value_of(field: ParameterField): unknown {
    return editor.value_at(path_of(field));
}

/** The stored value of a numeric field. */
function number_of(field: ParameterField): number | null {
    const value = value_of(field);
    return typeof value === 'number' ? value : null;
}

/** What the config file should say. */
function expected_of(field: ParameterField): number | boolean | null {
    const value = value_of(field);
    return typeof value === 'number' || typeof value === 'boolean' ? value : null;
}

/** Commits one value. */
function set(field: ParameterField, value: number | boolean): void {
    editor.edit([{ op: 'set', path: path_of(field), value }]);
}
</script>
