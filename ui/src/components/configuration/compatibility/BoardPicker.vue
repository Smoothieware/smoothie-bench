<template>
  <div class="board-picker">
    <p v-if="store.board_ids.length === 0">No simulated board belongs to this machine, so there are no card files to check.</p>
    <label v-else>Board
      <Select size="small" :model-value="store.selected_board" :options="store.board_ids" data-testid="board-picker" @update:model-value="(board: string) => void store.select_board(board)" />
    </label>
    <Button size="small" text label="Check again" @click="void store.refresh()" />
    <p v-for="board in store.restart_pending" :key="board" role="status">
      Restart pending: {{ board }} still runs with its previous files.
      <Button size="small" text label="Restart" @click="store.restart_offer = board" />
    </p>
    <p v-if="store.message" role="status">{{ store.message }}</p>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Select from 'primevue/select';

// Ours
import { use_compatibility_store } from '../../../stores/compatibility';

/** Which board is shown, and what is pending on the machine's boards. */
const store = use_compatibility_store();
</script>
