<template>
  <form class="ports" data-testid="ports-card" @submit.prevent="void save(false)">
    <p>Connections to these ports on this computer are passed to the board. No network interface is created.</p>
    <label for="port-bind">Listen on address</label>
    <InputText id="port-bind" list="port-bind-options" :model-value="draft.bind" @update:model-value="(bind: string | undefined) => change({ ...draft, bind: bind ?? '' })" />
    <datalist id="port-bind-options" data-testid="bind-options"><option v-for="address in addresses" :key="address" :value="address" /></datalist>
    <template v-for="item in draft.redirects" :key="item.name">
      <label :for="`port-${item.name}`">{{ item.name }} (board port {{ item.guest_port }})</label>
      <InputNumber
        :input-id="`port-${item.name}`" :model-value="item.host_port" :min="1" :max="65535" :use-grouping="false"
        @input="change(with_host_port(draft, item.name, Number($event.value)))"
      />
    </template>
    <ul v-if="issues.length > 0" class="ports__wide" data-testid="port-issues">
      <li v-for="(issue, index) in issues" :key="index">{{ issue.severity }}: {{ issue.redirect ? `${issue.redirect}: ` : '' }}{{ issue.message }}</li>
    </ul>
    <div v-if="is_lan" class="ports__wide" role="alert">
      <p>Anyone on your network could connect to this board and command it. The board has no password.</p>
      <label><Checkbox v-model="is_acknowledged" binary input-id="port-lan" /> I understand</label>
    </div>
    <p v-if="message" class="ports__wide" role="status">{{ message }}</p>
    <div class="ports__wide">
      <Button type="submit" :label="is_active ? 'Apply at next start' : 'Save'" :disabled="!can_save" data-testid="save-ports" />
      <Button v-if="is_active" type="button" severity="secondary" label="Apply now (restarts the board)" :disabled="!can_save" @click="void save(true)" />
    </div>
    <PortRedirectExplainer />
  </form>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Checkbox from 'primevue/checkbox';
import InputNumber from 'primevue/inputnumber';
import InputText from 'primevue/inputtext';
import { computed, onBeforeUnmount, ref, shallowRef } from 'vue';
import type { BoardView, PortIssue, PortMap } from '@shared-types/generated';

// Ours
import PortRedirectExplainer from './PortRedirectExplainer.vue';
import { allowed_actions } from '../../format/board_state';
import { is_loopback, with_host_port } from '../../format/port_form';
import { use_services } from '../../services';
import { use_boards_store } from '../../stores/boards';

/** The ports of one board, checked by the server while they are typed. */
const props = defineProps<{ board: BoardView }>();
const services = use_services();
const addresses = ref<string[]>(['127.0.0.1', '0.0.0.0']);
// The server may know the address it is reached at; an older one keeps the two fixed choices.
void services.system?.bind_addresses().then(result => { if (result.is_ok) addresses.value = result.value.items; });
const store = use_boards_store();
const draft = shallowRef<PortMap>(props.board.definition.ports);
const issues = shallowRef<PortIssue[]>([]);
const is_acknowledged = ref(false);
const message = ref<string | null>(null);
const is_lan = computed(() => !is_loopback(draft.value.bind));
const is_active = computed(() => !allowed_actions(props.board.status.state).start);
const can_save = computed(() => (!is_lan.value || is_acknowledged.value) && !issues.value.some(item => item.severity === 'error'));
let timer: ReturnType<typeof setTimeout> | undefined;
let asked = 0;

/** Keeps an edit and has the server check it shortly after. */
function change(next: PortMap): void {
    draft.value = next;
    message.value = null;
    clearTimeout(timer);
    timer = setTimeout(() => void check(), 300);
}

/** Asks the server about the typed ports; a late answer is dropped. */
async function check(): Promise<void> {
    const mine = ++asked;
    const result = await services.boards.validate_ports(props.board.definition.board_id, draft.value);
    if (mine !== asked) return;
    if (result.is_ok) issues.value = result.value.issues;
    else message.value = result.error.message;
}

/** Stores the ports. */
async function save(is_restart: boolean): Promise<void> {
    if (!can_save.value) return;
    const result = await services.boards.set_ports(
        props.board.definition.board_id, { ports: draft.value, acknowledge_lan_exposure: is_acknowledged.value }, is_restart,
    );
    if (!result.is_ok) {
        message.value = result.error.message;
        return;
    }
    message.value = is_active.value && !is_restart ? 'Saved. The new ports are used at the next start.' : 'Saved.';
    await store.load();
}

onBeforeUnmount(() => clearTimeout(timer));
</script>

<style scoped>
.ports { display: grid; grid-template-columns: minmax(10rem, max-content) minmax(0, 14rem); gap: 0.6rem; align-items: center; }
.ports__wide { grid-column: 1 / -1; display: flex; flex-wrap: wrap; gap: 0.6rem; flex-direction: column; align-items: flex-start; }
</style>
