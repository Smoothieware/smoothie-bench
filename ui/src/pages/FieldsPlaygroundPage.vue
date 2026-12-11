<template>
  <main class="playground" data-testid="fields-playground">
    <h1>Form building blocks</h1>
    <p>Developer page with SYNTHETIC sample values; nothing is saved.</p>
    <FieldRow label="Travel" path="/axes/0/max" help="A number with a unit." is_required>
      <template #default="{ id, describedby }">
        <UnitInput :id="id" label="Travel" :describedby="describedby" :model_value="travel" unit="mm" :min="0" @commit="value => travel = value ?? 0" />
      </template>
      <template #chip><ConfigChip board_id="board0" section="actuator" setting="alpha.steps_per_mm" :expected="80" /></template>
    </FieldRow>
    <FieldRow label="Offset" path="/offset">
      <VectorInput :model_value="offset" label="Offset" unit="mm" @commit="value => offset = value" />
    </FieldRow>
    <FieldRow label="Direction" path="/direction">
      <template #default="{ id }">
        <EnumSelect :id="id" label="Direction" :model_value="direction" :options="directions" @commit="value => direction = value" />
      </template>
    </FieldRow>
    <FieldRow label="Pin" path="/pin">
      <template #default="{ id }">
        <PinSelect :id="id" label="Pin" board_id="board0" :model_value="pin" @commit="value => pin = value" />
      </template>
    </FieldRow>
    <FieldRow label="Link" path="/link">
      <template #default="{ id }"><LinkSelect :id="id" label="Link" :model_value="link" @commit="value => link = value" /></template>
    </FieldRow>
    <FieldRow label="Tool" path="/tool">
      <template #default="{ id }"><ToolSelect :id="id" label="Tool" :model_value="tool" @commit="value => tool = value" /></template>
    </FieldRow>
    <FieldRow label="Material" path="/material">
      <template #default="{ id }"><MaterialSelect :id="id" label="Material" :model_value="material" @commit="value => material = value" /></template>
    </FieldRow>
    <FieldRow label="Names" path="/names">
      <ListEditor :items="document.names" path="/names" label="Names" :new_item="() => 'new'" @patch="change">
        <template #default="{ item }">{{ item }}</template>
      </ListEditor>
    </FieldRow>
  </main>
</template>

<script setup lang="ts">
// External
import { ref, shallowRef } from 'vue';

// Ours
import ConfigChip from '../components/configuration/fields/ConfigChip.vue';
import EnumSelect from '../components/configuration/fields/EnumSelect.vue';
import FieldRow from '../components/configuration/fields/FieldRow.vue';
import LinkSelect from '../components/configuration/fields/LinkSelect.vue';
import ListEditor from '../components/configuration/fields/ListEditor.vue';
import MaterialSelect from '../components/configuration/fields/MaterialSelect.vue';
import PinSelect from '../components/configuration/fields/PinSelect.vue';
import ToolSelect from '../components/configuration/fields/ToolSelect.vue';
import UnitInput from '../components/configuration/fields/UnitInput.vue';
import VectorInput from '../components/configuration/fields/VectorInput.vue';
import { apply_patches } from '../stores/definition_patch';
import type { DefinitionPatch } from '../stores/definition_patch';

const travel = ref(300);
const offset = ref<number[]>([0, 0, 0]);
const direction = ref<string | null>('positive');
const directions = { positive: { label: 'Positive' }, negative: { label: 'Negative' } };
const pin = ref<string | null>(null);
const link = ref<string | null>(null);
const tool = ref<string | null>(null);
const material = ref<string | null>(null);
const document = shallowRef({ names: ['first', 'second'] });

/** Applies list patches to the sample. */
function change(patches: DefinitionPatch[]): void {
    const result = apply_patches({ document: document.value, patches });
    if (result.is_ok) document.value = result.document;
}
</script>

<style scoped>
.playground { max-width: 46rem; }
</style>
