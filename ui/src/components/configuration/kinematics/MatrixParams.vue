<template>
  <table class="matrix-params">
    <caption>Motor position from joint positions</caption>
    <thead><tr><th scope="col">Motor</th><th v-for="output in matrix.outputs" :key="output" scope="col">{{ output }}</th></tr></thead>
    <tbody>
      <tr v-for="(row, motor) in matrix.matrix_actuator_from_joint" :key="motor">
        <th scope="row">{{ matrix.inputs[motor] }}</th>
        <td v-for="(value, column) in row" :key="column">
          <UnitInput
            :model_value="value" :label="`motor ${matrix.inputs[motor]} from ${matrix.outputs[column]}`" :disabled="is_read_only"
            @commit="(next: number | null) => change(motor, column, next ?? 0)"
          />
        </td>
      </tr>
    </tbody>
  </table>
</template>

<script setup lang="ts">
// External
import { computed, inject, ref } from 'vue';

// Ours
import type { LinearMatrixKinematics } from '@shared-types/generated';
import { use_definition_editor_store } from '../../../stores/definition_editor';
import { builder_read_only_key } from '../builder_keys';
import UnitInput from '../fields/UnitInput.vue';

/** The entries of a custom matrix. */
const editor = use_definition_editor_store();
const is_read_only = inject(builder_read_only_key, ref(false));
const matrix = computed<LinearMatrixKinematics>(() => {
    const kinematics = editor.definition?.kinematics;
    if (kinematics?.type === 'custom') return kinematics.matrix;
    if (kinematics?.type === 'linear_matrix') return kinematics;
    return { inputs: [], outputs: [], matrix_actuator_from_joint: [] };
});

/** Commits one entry. */
function change(motor: number, column: number, value: number): void {
    const base = editor.definition?.kinematics.type === 'custom' ? '/kinematics/matrix' : '/kinematics';
    editor.edit([{ op: 'set', path: `${base}/matrix_actuator_from_joint/${motor}/${column}`, value }]);
}
</script>

<style scoped>
.matrix-params { border-collapse: collapse; }
.matrix-params td, .matrix-params th { padding: 0.15rem 0.35rem; }
.matrix-params caption { text-align: left; margin-bottom: 0.25rem; }
</style>
