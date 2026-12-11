<template>
  <span class="board-transport" data-testid="board-transport">
    <template v-for="board in boards" :key="board.definition.board_id">
      <button
        type="button" :disabled="!allowed_actions(board.status.state).start || store.busy[board.definition.board_id]"
        :data-testid="`transport-start-${board.definition.board_id}`" @click="void store.act(board.definition.board_id, 'start')"
      >Start {{ board.definition.board_id }}</button>
      <button
        type="button" :disabled="!allowed_actions(board.status.state).stop || store.busy[board.definition.board_id]"
        :data-testid="`transport-stop-${board.definition.board_id}`" @click="void store.act(board.definition.board_id, 'stop')"
      >Stop {{ board.definition.board_id }}</button>
      <span v-if="store.problems[board.definition.board_id]" role="alert">
        {{ store.problems[board.definition.board_id]!.text }}
        <RouterLink v-if="store.problems[board.definition.board_id]!.is_config" :to="`/boards/${board.definition.board_id}?tab=config`">Open config.ini</RouterLink>
      </span>
    </template>
  </span>
</template>

<script setup lang="ts">
// External
import { computed, onBeforeUnmount, onMounted } from 'vue';
import { RouterLink } from 'vue-router';

// Ours
import { allowed_actions } from '../format/board_state';
import { use_boards_store } from '../stores/boards';

/** Starts and stops the boards of the shown session. */
const props = defineProps<{ board_ids: readonly string[] }>();
const store = use_boards_store();
const boards = computed(() => store.boards.filter(board => props.board_ids.includes(board.definition.board_id)));
let unfollow: (() => void) | null = null;

onMounted(() => {
    unfollow = store.follow();
    void store.load();
});
onBeforeUnmount(() => unfollow?.());
</script>

<style scoped>
.board-transport { display: inline-flex; gap: .4rem; flex-wrap: wrap; align-items: center; }
</style>
