<template>
  <section class="stream" data-testid="board-stream">
    <template v-if="board.session_id">
      <p>
        <RouterLink :to="`/simulation/${board.session_id}`" data-testid="session-link">Open the simulation</RouterLink>
        <template v-if="board.status.state === 'running'">
          · listening on {{ board.status.ports.redirects.map(item => `${item.name} ${item.host_port}`).join(', ') }}
        </template>
      </p>
      <dl v-if="view" data-testid="stream-numbers">
        <dt>Simulated time</dt><dd>{{ seconds(view.sim_time_us) }}</dd>
        <dt>Granted to the firmware</dt><dd>{{ seconds(view.granted_us) }}</dd>
        <dt>Records</dt><dd>{{ view.records }} ({{ view.buffered }} waiting, {{ view.dropped }} dropped)</dd>
        <dt>Phase</dt><dd>{{ view.phase }}</dd>
      </dl>
    </template>
    <p v-else>This board has no simulation session until it starts.</p>
  </section>
</template>

<script setup lang="ts">
// External
import { RouterLink } from 'vue-router';
import type { BoardView } from '@shared-types/generated';

// Ours
import { use_board_stream } from '../../composables/use_board_stream';

/** What a board has streamed to its simulator. */
const props = defineProps<{ board: BoardView }>();
const view = use_board_stream(() => props.board);
const seconds = (time_us: number): string => `${(time_us / 1_000_000).toFixed(3)} s`;
</script>

<style scoped>
.stream dl { display: grid; grid-template-columns: max-content 1fr; gap: .2rem 1rem; }
.stream dd { margin: 0; }
a { color: var(--p-primary-color); }
</style>
