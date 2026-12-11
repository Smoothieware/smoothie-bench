<template>
  <div data-testid="start-step">
    <p v-if="!board">Create a board first.</p>
    <template v-else>
      <Button
        :label="`Start ${board.definition.board_id}`" :loading="store.busy[board.definition.board_id]"
        :disabled="!allowed_actions(board.status.state).start" data-testid="first-start" @click="void store.act(board.definition.board_id, 'start')"
      />
      <ul>
        <li v-for="check in checks" :key="check.label" :data-met="check.is_met">{{ check.is_met ? 'Done' : 'Waiting' }}: {{ check.label }}</li>
      </ul>
      <p v-if="store.problems[board.definition.board_id]" role="alert">{{ store.problems[board.definition.board_id]!.text }}</p>
      <div v-if="board.status.state === 'running'" data-testid="first-run-success">
        <p><RouterLink :to="'/simulation'">Open the simulation</RouterLink></p>
        <p v-if="web">Connect your control software to <CopyableUrl :url="web" /></p>
        <PortRedirectExplainer />
      </div>
      <template v-if="is_failed">
        <p role="alert">The firmware stopped unexpectedly{{ board.status.last_exit ? `: ${board.status.last_exit}` : '' }}.</p>
        <FirmwareLogTail :key="board.definition.board_id" :board_id="board.definition.board_id" />
      </template>
    </template>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, onBeforeUnmount, onMounted } from 'vue';
import { RouterLink } from 'vue-router';
import type { BoardView } from '@shared-types/generated';

// Ours
import FirmwareLogTail from '../boards/FirmwareLogTail.vue';
import PortRedirectExplainer from '../boards/PortRedirectExplainer.vue';
import CopyableUrl from '../common/CopyableUrl.vue';
import { use_board_network } from '../../composables/use_board_network';
import { use_board_stream } from '../../composables/use_board_stream';
import { allowed_actions, url_of } from '../../format/board_state';
import { start_checks } from '../../format/first_run';
import { use_boards_store } from '../../stores/boards';
import { use_processes_store } from '../../stores/processes';

/** Starts the first board and shows how far it got. */
const props = defineProps<{ board: BoardView | null }>();
const store = use_boards_store();
const processes = use_processes_store();
const stream = use_board_stream(() => props.board);
const network = use_board_network(() => props.board);
const checks = computed(() => start_checks(props.board, processes.processes, stream.value?.records ?? 0, network.value));
const web = computed(() => (props.board ? url_of(props.board, 'http') : null));
const is_failed = computed(() => props.board?.status.state === 'crashed' || props.board?.status.state === 'failed');
let stop: (() => void) | null = null;

onMounted(() => { stop = processes.follow(); });
onBeforeUnmount(() => stop?.());
</script>
