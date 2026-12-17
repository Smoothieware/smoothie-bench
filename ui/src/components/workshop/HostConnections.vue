<template>
  <details class="connections" data-testid="host-connections">
    <summary>Connect other software to {{ board.definition.name }}</summary>
    <p>Use these addresses from the computer running the bench. Commands from other hosts move this same machine.</p>
    <dl>
      <template v-if="http">
        <dt>Board HTTP</dt>
        <dd><CopyableUrl :key="http" :url="http" /></dd>
      </template>
      <template v-if="command">
        <dt>WebSocket console</dt>
        <dd><CopyableUrl :key="command" :url="command" /></dd>
      </template>
      <dt v-if="!command">No WebSocket console configured</dt>
    </dl>
    <p v-if="board.is_lan_exposed">This board also accepts network connections. For another computer, use the bench computer’s network address in place of a loopback host.</p>
    <p v-else>This board accepts local connections only.</p>
  </details>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import type { BoardView } from '@shared-types/generated';
import { board_endpoints, command_endpoint } from '../../workshop/control_screen';
import CopyableUrl from '../common/CopyableUrl.vue';

const props = defineProps<{ board: BoardView }>();
const http = computed(() => board_endpoints(props.board).http);
const command = computed(() => command_endpoint(props.board));
</script>

<style scoped>
.connections summary { cursor: pointer; }
.connections dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(15rem, 100%), 1fr)); gap: .35rem; }
.connections dd { margin: 0; min-width: 0; }
.connections :deep(.copyable-url) { flex-wrap: wrap; white-space: normal; max-width: 100%; }
.connections :deep(code) { overflow-wrap: anywhere; }
.connections p { margin: .4rem 0; }
</style>
