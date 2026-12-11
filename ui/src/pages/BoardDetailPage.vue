<template>
  <main class="board" data-testid="board-detail-page">
    <p><RouterLink to="/boards">All boards</RouterLink></p>
    <p v-if="store.error" role="alert">{{ store.error }}</p>
    <p v-if="store.is_loaded && !board">There is no board {{ board_id }}.</p>
    <template v-if="board">
      <header class="board__header">
        <h2>{{ board.definition.name || board_id }}</h2>
        <template v-if="board.status.state === 'stopped'">
          <label v-if="is_deleting"><input v-model="is_purge" type="checkbox" data-testid="board-purge"> Delete the SD card files too</label>
          <Button size="small" severity="danger" outlined data-testid="board-delete" :label="is_deleting ? 'Confirm delete' : 'Delete board'" @click="void remove_board()" />
          <span v-if="is_deleting && !is_purge">The folder moves to fleet/removed.</span>
        </template>
      </header>
      <nav class="board__tabs" aria-label="Board">
        <RouterLink v-for="item in TABS" :key="item.id" :to="{ query: { tab: item.id } }" :aria-current="tab === item.id ? 'page' : undefined" :data-testid="`tab-${item.id}`">
          {{ item.label }}
        </RouterLink>
      </nav>
      <ErrorBoundary :key="`${board_id}:${tab}`" :label="tab">
        <template v-if="tab === 'overview'">
          <BoardsTable :boards="[board]" :machine_names="machine_names" />
          <BoardStream :key="board.session_id ?? ''" :board="board" />
        </template>
        <PortsCard v-else-if="tab === 'ports'" :board="board" />
        <SdCard v-else-if="tab === 'sd'" :board_id="board_id" :is_running="board.status.state === 'running'" />
        <BoardTextTab
          v-else-if="tab === 'config' || tab === 'simulation'" :board_id="board_id" :machine_id="board.definition.machine_id"
          :file="tab === 'config' ? 'config' : 'simulation_ini'"
        />
        <FirmwareLogTail v-else :board_id="board_id" :last_exit="board.status.last_exit" />
      </ErrorBoundary>
    </template>
  </main>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { RouterLink, useRoute, useRouter } from 'vue-router';

// Ours
import BoardTextTab from '../components/boards/BoardTextTab.vue';
import BoardStream from '../components/boards/BoardStream.vue';
import BoardsTable from '../components/boards/BoardsTable.vue';
import FirmwareLogTail from '../components/boards/FirmwareLogTail.vue';
import PortsCard from '../components/boards/PortsCard.vue';
import SdCard from '../components/boards/SdCard.vue';
import ErrorBoundary from '../components/ErrorBoundary.vue';
import { use_boards_store } from '../stores/boards';
import { use_definition_library_store } from '../stores/definition_library';

/** One board: its state, ports, card and firmware log. */
const TABS = [{ id: 'overview', label: 'Overview' }, { id: 'ports', label: 'Ports' }, { id: 'sd', label: 'SD card' }, { id: 'config', label: 'config.ini' }, { id: 'simulation', label: 'simulation.ini' }, { id: 'log', label: 'Firmware log' }] as const;
const route = useRoute();
const store = use_boards_store();
const library = use_definition_library_store();
const board_id = computed(() => String(route.params.board_id ?? ''));
const tab = computed(() => TABS.find(item => item.id === route.query.tab)?.id ?? 'overview');
const board = computed(() => store.boards.find(item => item.definition.board_id === board_id.value) ?? null);
const machine_names = computed(() => Object.fromEntries(library.summaries.map(item => [item.id, item.name])));
const router = useRouter();
const is_deleting = ref(false);
const is_purge = ref(false);
let unfollow: (() => void) | null = null;

/** Deletes a stopped board on the second click, then returns to the list. */
async function remove_board(): Promise<void> {
    if (!is_deleting.value) {
        is_deleting.value = true;
        return;
    }
    await store.remove(board_id.value, is_purge.value);
    is_deleting.value = false;
    if (board.value === null) await router.push('/boards');
}

onMounted(() => {
    unfollow = store.follow();
    void store.load();
    void library.refresh();
});
onBeforeUnmount(() => unfollow?.());
</script>

<style scoped>
.board { padding: 1rem; }
.board__header { display: flex; flex-wrap: wrap; gap: .75rem; align-items: center; }
.board__tabs { display: flex; flex-wrap: wrap; gap: 1.25rem; margin-bottom: 1rem; }
.board__tabs a { color: var(--p-text-muted-color); }
.board__tabs a[aria-current='page'] { color: var(--p-primary-color); font-weight: 600; }
</style>
