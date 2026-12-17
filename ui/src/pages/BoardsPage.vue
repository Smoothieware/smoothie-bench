<template>
  <main class="boards" data-testid="boards-page">
    <header>
      <h2>Boards</h2>
      <Button label="New board" data-testid="new-board" @click="is_creating = true" />
    </header>
    <Message v-if="store.firmware && store.firmware.how_to_fix" severity="warn" :closable="false">
      The board firmware is not ready: {{ store.firmware.how_to_fix }}
    </Message>
    <p v-if="store.error" role="alert">
      The boards could not be read: {{ store.error }}
      <Button size="small" text label="Retry" @click="void store.load()" />
    </p>
    <ErrorBoundary label="Board list">
      <BoardsTable v-if="store.is_loaded" :boards="store.boards" :machine_names="machine_names" />
    </ErrorBoundary>
    <ErrorBoundary v-for="board in store.boards.filter(item => item.session_id)" :key="board.definition.board_id" :label="board.definition.board_id">
      <h3>{{ board.definition.name || board.definition.board_id }}: simulation</h3>
      <BoardStream :key="board.session_id ?? ''" :board="board" />
    </ErrorBoundary>
    <ErrorBoundary label="Processes"><ProcessHealthCard /></ErrorBoundary>
    <p>
      Each board is the SmoothieV2 firmware running on this computer, or in Fast emulation (Settings) the bench's own imitation of it, which
      runs whole G-code moves and is not proof of firmware behaviour. Control software connects to its addresses as it would to a board on the
      network; only the ports are redirected, no network interface is created.
    </p>
    <PortRedirectExplainer />
    <CreateBoardDialog v-model:visible="is_creating" :machines="library.summaries" />
  </main>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Message from 'primevue/message';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';

// Ours
import BoardStream from '../components/boards/BoardStream.vue';
import BoardsTable from '../components/boards/BoardsTable.vue';
import CreateBoardDialog from '../components/boards/CreateBoardDialog.vue';
import PortRedirectExplainer from '../components/boards/PortRedirectExplainer.vue';
import ProcessHealthCard from '../components/boards/ProcessHealthCard.vue';
import ErrorBoundary from '../components/ErrorBoundary.vue';
import { use_boards_store } from '../stores/boards';
import { use_definition_library_store } from '../stores/definition_library';

/** The simulated boards. */
const store = use_boards_store();
const library = use_definition_library_store();
const is_creating = ref(false);
const machine_names = computed(() => Object.fromEntries(library.summaries.map(item => [item.id, item.name])));
let unfollow: (() => void) | null = null;

onMounted(() => {
    unfollow = store.follow();
    void store.load();
    void library.refresh();
});
onBeforeUnmount(() => unfollow?.());
</script>

<style scoped>
.boards { padding: 1rem; }
.boards header { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
</style>
