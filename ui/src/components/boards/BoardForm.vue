<template>
  <p v-if="machines.length === 0">
    There is no machine yet. <RouterLink to="/configuration/machines">Create a machine first.</RouterLink>
  </p>
  <form v-else class="create-board" @submit.prevent="void submit()">
      <label for="board-machine">Machine</label>
      <Select v-model="machine_id" input-id="board-machine" :options="[...machines]" option-label="name" option-value="id" placeholder="Choose a machine" />
      <label for="board-name">Name</label>
      <InputText id="board-name" v-model="name" />
      <label for="board-image">Card</label>
      <SelectButton id="board-image" v-model="card" :options="[...CARDS]" option-label="label" option-value="value" :allow-empty="false" />
      <template v-if="card === 'image'">
        <label for="board-size">Image size, MiB</label>
        <InputNumber v-model="size_mib" input-id="board-size" :min="64" :max="32768" />
      </template>
      <label for="board-generate">Write config.ini and simulation.ini from the machine</label>
      <ToggleSwitch v-model="is_generating" input-id="board-generate" />
      <label for="board-autostart">Start with the server</label>
      <ToggleSwitch v-model="is_autostart" input-id="board-autostart" />
      <details class="create-board__ports" data-testid="board-ports">
        <summary>Advanced: host ports</summary>
        <label>HTTP <input v-model="http_port" inputmode="numeric" class="p-inputtext" data-testid="board-http-port" placeholder="automatic"></label>
        <label>WebSocket <input v-model="ws_port" inputmode="numeric" class="p-inputtext" data-testid="board-ws-port" placeholder="automatic"></label>
        <p v-if="port_problem" role="alert" data-testid="board-port-problem">{{ port_problem }}</p>
      </details>
  </form>
  <p v-if="refusal" role="alert">{{ refusal }}</p>
  <p>The board gets the next free pair of ports on this computer only.</p>
</template>

<script setup lang="ts">
// External
import InputNumber from 'primevue/inputnumber';
import InputText from 'primevue/inputtext';
import Select from 'primevue/select';
import SelectButton from 'primevue/selectbutton';
import ToggleSwitch from 'primevue/toggleswitch';
import { computed, ref, watch } from 'vue';
import { RouterLink } from 'vue-router';
import type { MachineSummary } from '@shared-types/generated';

// Ours
import { use_boards_store } from '../../stores/boards';

/** The fields of a new board; the surrounding component owns the button that calls `submit`. */
const props = defineProps<{ machines: readonly MachineSummary[]; preselected?: string | null }>();
const emit = defineEmits<{ created: [board_id: string] }>();

const CARDS = [{ label: 'Folder', value: 'folder' }, { label: 'FAT32 image', value: 'image' }] as const;
const store = use_boards_store();
const machine_id = ref<string | null>(null);
const name = ref('');
const card = ref<'folder' | 'image'>('folder');
const size_mib = ref(512);
const is_generating = ref(true);
const is_autostart = ref(false);
const is_busy = ref(false);
const refusal = ref<string | null>(null);

const http_port = ref('');
const ws_port = ref('');
const port_problem = computed(() => {
    const typed = [http_port.value, ws_port.value].map(text => text.trim()).filter(text => text !== '');
    if (typed.some(text => !/^\d+$/.test(text) || Number(text) < 1024 || Number(text) > 65535)) return 'Ports are whole numbers from 1024 to 65535.';
    return typed.length === 2 && typed[0] === typed[1] ? 'The two ports must differ.' : null;
});

// Side effect only: follow the machine the surrounding page chose.
watch(() => props.preselected, next => { if (next) machine_id.value = next; }, { immediate: true });

/** Creates the board; a refusal stays in the form. */
async function submit(): Promise<void> {
    if (machine_id.value === null || is_busy.value || port_problem.value !== null) return;
    is_busy.value = true;
    const answer = await store.create({
        board_id: null, machine_id: machine_id.value, name: name.value.trim(), ports: null, autostart: is_autostart.value,
        sd: card.value === 'folder' ? { kind: 'folder' } : { kind: 'image', size_mib: size_mib.value },
        initial_files: is_generating.value ? 'generate' : 'none', acknowledge_lan_exposure: false,
    });
    const typed = [http_port.value.trim(), ws_port.value.trim()];
    const refused_ports = answer.board_id !== null && typed.some(text => text !== '') ? await store.set_host_ports(answer.board_id, typed.map(Number)) : null;
    is_busy.value = false;
    refusal.value = answer.refusal ?? refused_ports;
    if (answer.board_id !== null) {
        name.value = '';
        emit('created', answer.board_id);
    }
}

defineExpose({ submit, is_busy, can_submit: computed(() => machine_id.value !== null && port_problem.value === null) });
</script>

<style scoped>
.create-board__ports { grid-column: 1 / -1; }
.create-board__ports input { width: 8rem; }
.create-board { display: grid; grid-template-columns: minmax(8rem, 1fr) 2fr; gap: 0.6rem; align-items: center; }
</style>
