<template>
  <div class="corexz-params">
    <FieldRow
      v-for="(field, column) in FIELDS" :key="field.setting" v-slot="slot" :label="field.label"
      path="/kinematics/matrix_actuator_from_joint"
    >
      <UnitInput
        :id="slot.id" :model_value="reductions[column] ?? null" :min="0.000001" :disabled="slot.is_disabled"
        :invalid="slot.is_invalid" @commit="(value: number | null) => change(column, value)"
      />
      <ConfigChip
        v-if="board_id" :board_id="board_id" section="corexz" :setting="field.setting" :expected="reductions[column] ?? null"
      />
    </FieldRow>
  </div>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import ConfigChip from '../fields/ConfigChip.vue';
import FieldRow from '../fields/FieldRow.vue';
import UnitInput from '../fields/UnitInput.vue';
import { corexz_matrix } from './kinematics_registry';

/** The two reductions of a CoreXZ, stored as the rows of its matrix. */
defineProps<{ board_id: string | null }>();

const FIELDS = [{ setting: 'x_reduction', label: 'X reduction' }, { setting: 'z_reduction', label: 'Z reduction' }];
const editor = use_definition_editor_store();
const reductions = computed(() => {
    const kinematics = editor.definition?.kinematics;
    const row = kinematics?.type === 'linear_matrix' ? kinematics.matrix_actuator_from_joint[0] : undefined;
    return [row?.[0] ?? 1, row?.[2] ?? 1];
});

/** Rewrites the matrix for a new reduction. */
function change(column: number, value: number | null): void {
    if (value === null) return;
    const [x = 1, z = 1] = reductions.value.map((old, index) => index === column ? value : old);
    editor.edit([{ op: 'set', path: '/kinematics/matrix_actuator_from_joint', value: corexz_matrix(x, z) }]);
}
</script>
