<template>
  <div class="boards-table">
    <DataTable :value="boards" size="small" data-key="definition.board_id">
      <template #empty>No board yet. Create one to connect your control software to it.</template>
      <Column header="Board">
        <template #body="{ data }: { data: BoardView }">
          <RouterLink :to="`/boards/${data.definition.board_id}`"><strong>{{ data.definition.board_id }}</strong></RouterLink>
          <small v-if="data.definition.name"><br>{{ data.definition.name }}</small>
        </template>
      </Column>
      <Column header="Machine">
        <template #body="{ data }: { data: BoardView }">{{ machine_names[data.definition.machine_id] ?? data.definition.machine_id }}</template>
      </Column>
      <Column header="State">
        <template #body="{ data }: { data: BoardView }">
          <Tag :severity="STATE_TAGS[data.status.state].severity" :value="STATE_TAGS[data.status.state].label" :data-testid="`state-${data.definition.board_id}`" />
          <small v-if="data.status.emulation" :data-testid="`emulation-${data.definition.board_id}`"><br>{{ data.status.emulation === 'fast' ? 'fast board' : 'exact firmware' }}</small>
          <small v-if="data.status.pid !== null"><br>pid {{ data.status.pid }}</small>
          <small v-if="data.status.restarts > 0"><br>restarts: {{ data.status.restarts }}</small>
          <small v-if="data.status.last_exit"><br>last exit: {{ data.status.last_exit }}</small>
        </template>
      </Column>
      <Column header="Sim time / grant limit">
        <template #body="{ data }: { data: BoardView }"><BoardClock :board="data" /></template>
      </Column>
      <Column header="Addresses">
        <template #body="{ data }: { data: BoardView }">
          <div v-for="item in data.urls" :key="item.name" class="boards-table__url">
            <CopyableUrl :url="item.url" :is_lan="item.is_lan" />
            <span v-if="item.is_lan">(reachable from the network)</span>
          </div>
        </template>
      </Column>
      <Column header="Actions">
        <template #body="{ data }: { data: BoardView }">
          <Button
            v-for="action in ACTIONS" :key="action.id" size="small" text :label="action.label"
            :disabled="!allowed_actions(data.status.state)[action.id] || store.busy[data.definition.board_id]"
            :data-testid="`${action.id}-${data.definition.board_id}`" @click="void store.act(data.definition.board_id, action.id)"
          />
          <Button
            size="small" text severity="danger" :disabled="!allowed_actions(data.status.state).remove"
            :data-testid="`delete-${data.definition.board_id}`" :label="confirming === data.definition.board_id ? 'Confirm delete (card files are kept)' : 'Delete'"
            @click="remove(data.definition.board_id)"
          />
          <p v-if="store.problems[data.definition.board_id]" role="alert" :data-testid="`problem-${data.definition.board_id}`">
            {{ store.problems[data.definition.board_id]!.text }}
            <RouterLink
              v-if="store.problems[data.definition.board_id]!.is_config" :to="config_link(data)"
              @click="library.activate(data.definition.machine_id)"
            >
              Open the config page
            </RouterLink>
          </p>
        </template>
      </Column>
    </DataTable>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Column from 'primevue/column';
import DataTable from 'primevue/datatable';
import Tag from 'primevue/tag';
import { ref } from 'vue';
import { RouterLink } from 'vue-router';
import type { BoardView } from '@shared-types/generated';

// Ours
import BoardClock from './BoardClock.vue';
import CopyableUrl from '../common/CopyableUrl.vue';
import { allowed_actions, STATE_TAGS } from '../../format/board_state';
import type { BoardAction } from '../../services/BoardService';
import { use_boards_store } from '../../stores/boards';
import { use_definition_library_store } from '../../stores/definition_library';

/** One row per board: its state, the addresses to connect to, and what can be done with it. */
defineProps<{ boards: BoardView[]; machine_names: Record<string, string> }>();

const ACTIONS: { id: BoardAction; label: string }[] = [{ id: 'start', label: 'Start' }, { id: 'stop', label: 'Stop' }, { id: 'restart', label: 'Restart' }];
const store = use_boards_store();
const library = use_definition_library_store();
const confirming = ref<string | null>(null);

/** Deletes on the second click; the card files are moved aside, not erased. */
function remove(board_id: string): void {
    const is_second = confirming.value === board_id;
    confirming.value = is_second ? null : board_id;
    if (is_second) void store.remove(board_id, false);
}

/** The config page of a board's machine, at the refused line when there is one. */
function config_link(board: BoardView): { path: string; query: Record<string, string> } {
    const line = store.problems[board.definition.board_id]?.line;
    return { path: '/configuration/board-config', query: { board: board.definition.board_id, ...(line ? { line: String(line) } : {}) } };
}
</script>

<style scoped>
.boards-table { overflow-x: auto; }
.boards-table small { color: var(--p-text-muted-color); }
.boards-table__url { display: flex; align-items: center; gap: 0.35rem; white-space: nowrap; }
</style>
