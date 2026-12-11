<template>
  <DataTable :value="rows" data-key="axis_id" selection-mode="single" size="small" data-testid="axis-table" @row-click="emit('open', ($event.data as AxisRow).axis_id)">
    <Column header="Axis">
      <template #body="{ data }">
        <Button text size="small" :aria-label="`Edit axis ${data.axis_id}`" :data-testid="`open-axis-${data.axis_id}`" @click.stop="emit('open', data.axis_id)">{{ data.axis_id.toUpperCase() }}</Button>
      </template>
    </Column>
    <Column field="kind" header="Kind" />
    <Column field="motor" header="Motor" />
    <Column field="steps" header="Steps per unit" />
    <Column field="travel" header="Travel" />
    <Column field="speed" header="Max speed" />
    <Column field="home" header="Home" />
    <Column field="endstops" header="Endstops" />
    <Column header="Status">
      <template #body="{ data }"><span :data-status="data.status">{{ data.status }}</span></template>
    </Column>
    <template #empty>No axes yet.</template>
  </DataTable>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Column from 'primevue/column';
import DataTable from 'primevue/datatable';
import { computed } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import { axis_rows } from './axis_rows';
import type { AxisRow } from './axis_rows';

/** One line per axis; a line opens its editor. */
const emit = defineEmits<{ open: [axis_id: string] }>();

const editor = use_definition_editor_store();
const rows = computed(() => editor.definition ? axis_rows(editor.definition, editor.report) : []);
</script>
