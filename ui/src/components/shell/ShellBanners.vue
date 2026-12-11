<template>
  <div v-if="boards.lan_exposed_boards.length || system.version?.is_api_lan_exposed" class="shell-banner" role="status" data-testid="lan-exposure">
    <p v-for="board in boards.lan_exposed_boards" :key="board.definition.board_id">
      Board {{ board.definition.board_id }} is reachable from your network without authentication
      (bound to {{ board.definition.ports?.bind ?? 'a network address' }}).
      <RouterLink :to="{ name: 'board_detail', params: { board_id: board.definition.board_id }, query: { tab: 'ports' } }">
        Restrict to this computer
      </RouterLink>
    </p>
    <p v-if="system.version?.is_api_lan_exposed">
      The smoothie-bench interface is reachable from your network without authentication.
      Restart it without <code>--bind</code> to restrict it.
    </p>
  </div>
  <div v-if="firmware !== null && firmware.state !== 'ok'" class="shell-banner" role="status">
    <p>Firmware {{ format_state(firmware.state) }}. {{ firmware.how_to_fix }}</p>
    <button v-if="firmware.how_to_fix" type="button" @click="copy_fix">Copy instructions</button>
    <span v-if="copy_status" role="status">{{ copy_status }}</span>
  </div>
  <div v-if="session.session_state === 'recovering'" class="shell-banner" role="status">
    <p>
      The simulator for {{ session.session?.machine_id }} restarted. The machine is frozen until it is ready.
      <template v-if="machine.snapshot">Showing data from {{ format_wall_time(machine.snapshot.wall_time_ms) }}.</template>
    </p>
  </div>
  <div v-if="session.is_answer_required" class="shell-banner" role="alert" data-testid="restart-question">
    <p>The board restarted. Keep the workpiece as it is, or restore the initial stock?</p>
    <button type="button" :disabled="!session.can_command" @click="session.keep_workpiece">Keep workpiece</button>
    <button type="button" :disabled="!session.can_command" @click="session.reset">Reset workpiece</button>
  </div>
  <div v-if="system.is_version_mismatch" class="shell-banner" role="alert">
    <p>The server uses API version {{ system.version?.api_version }}, and this page expects {{ API_VERSION }}. Reload the page after updating the server.</p>
  </div>
  <div v-else-if="system.connection_state === 'reconnecting' || system.connection_state === 'closed'" class="shell-banner" role="status">
    <p>{{ system.connection_state === 'reconnecting' ? 'Live updates are disconnected. Reconnecting…' : 'Live updates are disconnected.' }}</p>
    <button type="button" @click="system.retry">Retry now</button>
  </div>
</template>

<script setup lang="ts">
// External
import { computed, ref } from 'vue';
import { RouterLink } from 'vue-router';

// Ours
import { format_state, format_wall_time } from '../../format/format';
import { API_VERSION } from '../../services/ApiService';
import { use_boards_store } from '../../stores/boards';
import { use_machine_store } from '../../stores/machine';
import { use_session_store } from '../../stores/session';
import { use_system_store } from '../../stores/system';

const boards = use_boards_store();
const system = use_system_store();
const session = use_session_store();
const machine = use_machine_store();
const firmware = computed(() => boards.firmware);
const copy_status = ref('');

async function copy_fix(): Promise<void> {
    const text = firmware.value?.how_to_fix;
    if (!text) return;
    try {
        await navigator.clipboard.writeText(text);
        copy_status.value = 'Copied.';
    } catch {
        copy_status.value = 'Select the instructions and copy them manually.';
    }
}
</script>

<style scoped>
.shell-banner { display: flex; flex-wrap: wrap; align-items: baseline; gap: 0.4rem 1rem; padding: 0.45rem 1rem; background: #2a231b; color: #ffe0ad; border-bottom: 1px solid #554637; font-size: 0.85rem; }
.shell-banner p { margin: 0; }
.shell-banner a { color: inherit; margin-inline-start: 0.35rem; }
.shell-banner button { background: transparent; color: inherit; border: 1px solid #83694a; border-radius: 0.25rem; padding: 0.2rem 0.5rem; cursor: pointer; }
</style>
