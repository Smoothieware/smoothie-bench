<template>
  <span v-if="view" :data-testid="`clock-${board.definition.board_id}`">
    {{ seconds(view.sim_time_us) }} / {{ seconds(view.granted_us) }}
    <small v-if="gap_us > 0"><br>{{ (gap_us / 1000).toFixed(1) }} ms of grant left</small>
  </span>
  <small v-else :data-testid="`clock-${board.definition.board_id}`">{{ board.session_id ? 'reading' : 'no session' }}</small>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';
import type { BoardView } from '@shared-types/generated';

// Ours
import { use_board_stream } from '../../composables/use_board_stream';

/** Simulated time of a board against the limit of the last grant the bench sent it. */
const props = defineProps<{ board: BoardView }>();
const view = use_board_stream(() => props.board);
const gap_us = computed(() => (view.value ? Math.max(0, view.value.granted_us - view.value.sim_time_us) : 0));
const seconds = (time_us: number): string => `${(time_us / 1_000_000).toFixed(3)} s`;
</script>
