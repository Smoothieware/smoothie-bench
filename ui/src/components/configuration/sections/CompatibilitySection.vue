<template>
  <section data-testid="compatibility-section">
    <h2><component :is="icon" :size="20" /> {{ label }}</h2>
    <p>The saved machine, checked against the files on each board's card.</p>
    <BoardPicker />
    <p v-if="store.message" role="status" data-testid="compat-message">{{ store.message }}</p>
    <table v-if="store.report?.summary" class="summary" data-testid="compat-summary">
      <thead><tr><th scope="col">Board</th><th scope="col">Errors</th><th scope="col">Warnings</th><th scope="col">Notes</th><th scope="col">Start</th></tr></thead>
      <tbody>
        <tr v-for="board in store.report.boards" :key="board.board_id">
          <th scope="row">{{ board.board_id }}</th>
          <td>{{ count(board.board_id, 'error') }}</td><td>{{ count(board.board_id, 'warning') }}</td><td>{{ count(board.board_id, 'info') }}</td>
          <td>{{ board.start_blocked ? 'blocked' : board.restart_pending ? 'restart pending' : 'ready' }}</td>
        </tr>
      </tbody>
    </table>
    <DataTable v-if="store.report" :value="store.report.findings" size="small" data-key="finding_id">
      <template #empty>The machine and the board's files agree.</template>
      <Column field="severity" header="Severity" sortable />
      <Column field="code" header="Code" sortable />
      <Column header="Finding">
        <template #body="{ data }: { data: Finding }">
          <strong>{{ data.title }}</strong><br>{{ data.message }}
          <small v-if="data.config_location"><br>{{ data.config_location.file }}{{ data.config_location.line === null ? '' : `, line ${data.config_location.line}` }}</small>
          <span class="links">
            <RouterLink v-if="part_of(data)" :to="part_of(data)!" :data-testid="`part-${data.code}`">Show in the machine</RouterLink>
            <RouterLink v-if="file_link(data, store.selected_board)" :to="file_link(data, store.selected_board)!" :data-testid="`line-${data.code}`">Show the line</RouterLink>
          </span>
        </template>
      </Column>
      <Column header="Fix">
        <template #body="{ data }: { data: Finding }">
          <Button
            v-for="(suggestion, index) in data.suggestions" :key="index" size="small" text :label="suggestion_label(suggestion)"
            :data-testid="`fix-${data.code}-${index}`" @click="void store.follow(data, index)"
          />
          <Button v-if="data.acknowledgeable && !data.acknowledged" size="small" text severity="secondary" label="Accept warning" @click="void store.acknowledge(data)" />
          <small v-if="data.acknowledged">accepted</small>
        </template>
      </Column>
    </DataTable>
    <WizardCompatibility v-if="editor.definition?.design" />
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Column from 'primevue/column';
import DataTable from 'primevue/datatable';
import type { Component } from 'vue';
import { RouterLink } from 'vue-router';
import type { Finding, Suggestion } from '@shared-types/generated';

// Ours
import { use_compatibility_store } from '../../../stores/compatibility';
import { use_definition_editor_store } from '../../../stores/definition_editor';
import BoardPicker from '../compatibility/BoardPicker.vue';
import WizardCompatibility from '../compatibility/WizardCompatibility.vue';
import { file_link, machine_link } from '../compatibility/finding_links';
import type { BuilderLink } from '../compatibility/finding_links';

/** The checker's findings and the fixes it proposes. */
defineProps<{ label: string; icon: Component }>();
const store = use_compatibility_store();
const editor = use_definition_editor_store();

/** The link to the part of the machine a finding is about. */
function count(board_id: string, severity: string): number {
    return store.report?.findings.filter(item => item.severity === severity && (item.board_id ?? board_id) === board_id).length ?? 0;
}

function part_of(finding: Finding): BuilderLink | null {
    return editor.definition ? machine_link(finding, editor.definition) : null;
}

/** The words of a fix button. */
function suggestion_label(suggestion: Suggestion): string {
    if ('description' in suggestion) return suggestion.description;
    switch (suggestion.type) {
        case 'remove_peripheral': return `Remove ${suggestion.id} from the machine`;
        case 'restart_board': return `Restart ${suggestion.board_id}`;
        case 'generate_config': return 'Generate config.ini';
        case 'regenerate_simulation_ini': return 'Regenerate simulation.ini';
    }
}
</script>

<style scoped>
.summary th, .summary td { padding: .2rem .8rem; text-align: left; }
h2 { display: flex; align-items: center; gap: 0.5rem; }
.links { display: flex; gap: 0.75rem; font-size: 0.85rem; }
.links a { color: var(--p-primary-color); }
</style>
