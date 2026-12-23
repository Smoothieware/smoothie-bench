<template>
  <section class="control" data-testid="control-app">
    <header>
      <IconDeviceDesktopCog :size="18" aria-hidden="true" /> <strong>Machine control</strong>
      <span :data-state="state" data-testid="control-state">{{ state_label }}</span>
    </header>
    <DeviceTarget v-if="device" :device="device" test_id="control-link" />
    <OtherDrafts :active="board_label" />
    <RecentMachines v-if="device" :device="device" :current="target?.item_id ?? null" />
    <LinkDiagnostics :link="evidence" :target="target_evidence" @retry="reconnect" @refresh="emit('refresh')" />
    <template v-if="board_label !== null">
      <p v-if="unconfirmed !== null" role="alert" class="control__unconfirmed" data-testid="control-unconfirmed">
        Start unconfirmed · check machine status. {{ unconfirmed }}
        <Button size="small" severity="secondary" label="Checked" data-testid="control-unconfirmed-close" @click="unconfirmed = null" />
      </p>
      <p class="control__hint">{{ target?.name ?? linked?.name }} · {{ link_mode === 'pinned' ? 'Pinned' : 'Nearest' }} · {{ board_label }}. Closing the lid leaves a card job running.</p>
      <HostConnections v-if="board" :board="board" />
      <p v-if="position !== null" class="control__position" data-testid="control-position">X {{ position[0].toFixed(3) }}  Y {{ position[1].toFixed(3) }}  Z {{ position[2].toFixed(3) }} mm</p>
      <p v-if="loose_warning !== null" class="control__hint" role="alert" data-testid="control-loose">{{ loose_warning }}</p>
      <ControlStatus v-if="report !== null && state === 'connected'" :report="report" />
      <ControlJog :is_linked="state === 'connected'" :is_enabled="state === 'connected' && can.jog" :can_home="state === 'connected' && can.home" :is_grbl="is_grbl" :machine_state="machine_state" @send="send_line" />
      <div class="control__actions" role="group" aria-label="Machine actions">
        <Button size="small" severity="secondary" label="Hold" :disabled="!can.hold || state !== 'connected'" data-testid="control-hold" @click="send_line(HOLD)" />
        <Button size="small" severity="secondary" label="Resume" :disabled="!can.resume || state !== 'connected'" data-testid="control-resume" @click="send_line(RESUME)" />
        <Button size="small" severity="danger" label="Abort" :disabled="state !== 'connected'" data-testid="control-abort" @click="send_line(ABORT)" />
        <Button v-if="can.unlock && state === 'connected'" size="small" label="Unlock" data-testid="control-unlock" @click="send_line(UNLOCK)" />
      </div>
      <TemperatureGraph v-if="Object.keys(heat_history).length > 0" :history="heat_history" />
      <ControlTool v-if="linked !== null && !is_printer" :loaded="loaded_tool" :has_rack="has_rack" :disabled="state !== 'connected' || !can.jog" @send="send_line" />
      <ControlChecklist v-if="linked !== null" :lines="checklist" />
      <ControlWorkZero :disabled="!can.jog || state !== 'connected'" @send="send_line" />
      <ControlFiles v-if="board !== null" :board_id="board.definition.board_id" :machine="linked?.catalogue_id ?? ''" :can_play="can.play && state === 'connected'" :is_connected="state === 'connected'" :machine_name="target?.name ?? linked?.name" @play="start_file" @note="note" />
      <ControlOutputs v-if="outputs !== null" :controls="outputs" :disabled="state !== 'connected' || !can.jog" @send="send_line" />
      <ControlExtras :disabled="state !== 'connected' || !can.jog" :is_printer="is_printer" :has_keypad="has_keypad" @send="lines => lines.forEach(send_line)" />
      <details v-if="machine_id !== null" data-testid="control-camera" @toggle="is_camera_open = ($event.target as HTMLDetailsElement).open">
        <summary>Camera beside the controls</summary>
        <ErrorBoundary v-if="is_camera_open" label="Cameras"><CameraPanel :machine_id="machine_id" /></ErrorBoundary>
      </details>
      <router-link v-if="session_id !== null && is_developer" :to="{ name: 'simulation', params: { session_id } }">Open the machine view</router-link>
      <ControlConsole v-if="board_label !== null" :board_id="board_label" :log="log" :reply_count="reply_count" :send="submit" :is_connected="state === 'connected'" :is_halted="can.unlock" :status_text="machine_state ?? 'no report yet'" />
    </template>
  </section>
</template>

<script setup lang="ts">
// External
import { IconDeviceDesktopCog } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { inject, computed, onBeforeUnmount, ref, toRef, watch } from 'vue';
import { next_play_phase } from '../../workshop/play_phase';
import type { PlayEvent, PlayPhase } from '../../workshop/play_phase';

// Ours
import { ui_preferences_key } from '../../stores/ui_preferences';
import { loose_start_warning } from '../../workshop/hands_off';
import { spindle_item } from '../../workshop/spindle_contents';
import type { BoardView, Item } from '@shared-types/generated';
import { ABORT, HOLD, RESUME, UNLOCK, allowed, is_grbl_config } from '../../workshop/control_commands';
import { use_services } from '../../services';
import { use_workshop_store } from '../../stores/workshop';
import OtherDrafts from './OtherDrafts.vue';
import CameraPanel from '../CameraPanel.vue';
import ErrorBoundary from '../ErrorBoundary.vue';
import { with_report } from '../../workshop/temperature_history';
import type { HeatHistory } from '../../workshop/temperature_history';
import { job_checklist } from '../../workshop/job_checklist';
import { config_controls } from '../../workshop/config_controls';
import ControlChecklist from './ControlChecklist.vue';
import ControlConsole from './ControlConsole.vue';
import ControlExtras from './ControlExtras.vue';
import ControlFiles from './ControlFiles.vue';
import HostConnections from './HostConnections.vue';
import DeviceTarget from './DeviceTarget.vue';
import ControlJog from './ControlJog.vue';
import ControlOutputs from './ControlOutputs.vue';
import ControlStatus from './ControlStatus.vue';
import TemperatureGraph from './TemperatureGraph.vue';
import ControlTool from './ControlTool.vue';
import ControlWorkZero from './ControlWorkZero.vue';
import LinkDiagnostics from './LinkDiagnostics.vue';
import RecentMachines from './RecentMachines.vue';
import { use_workshop_recents } from '../../stores/workshop_recents';
import { bench_label } from '../../workshop/device_link';
import { alarm_reply_of } from '../../workshop/link_diagnosis';
import type { SendResult, TargetEvidence } from '../../workshop/link_diagnosis';
import { use_machine_monitor } from '../../workshop/machine_monitor';
import { use_board_link } from '../../workshop/use_board_link';

/** Inputs. */
interface Props {
    /** The board of the linked machine that is switched on, or null. */
    board: BoardView | null;
    device?: string;
    /** The machine the laptop is linked to, on or off. */
    target?: Item | null;
    link_mode?: string;
}
const preferences = inject(ui_preferences_key, undefined);
const is_developer = computed(() => preferences?.value.developer_mode === true);
const props = defineProps<Props>();
const emit = defineEmits<{ refresh: [] }>();
const services = use_services();
const store = use_workshop_store();
const has_keypad = computed(() => Object.values(store.workshop?.items ?? {}).some(item => item?.catalogue_id.includes('macro') === true && item.location !== 'trash'));
const linked = computed(() => store.items.find(item => item.state.powered && typeof item.kind !== 'string' && 'machine' in item.kind
    && item.kind.machine.board_ids.includes(props.board?.definition.board_id ?? '')) ?? null);
const is_printer = computed(() => linked.value !== null && store.is_printer(linked.value));
const machine_id = computed(() => linked.value !== null && typeof linked.value.kind !== 'string' && 'machine' in linked.value.kind ? linked.value.kind.machine.machine_id : null);
const is_camera_open = ref(false);
const board_ref = toRef(props, 'board');
const { state, log, machine_state, position, report, session_id, held, evidence, reply_count, submit_line, start, reconnect, note } = use_board_link(board_ref);
const directory = use_machine_monitor()?.directory;
const target_evidence = computed<TargetEvidence>(() => {
    const item = props.target ?? linked.value;
    return {
        name: item?.name ?? null, bench: item === null ? null : bench_label(store.workshop, item), is_powered: item?.state.powered === true || props.board !== null,
        has_board: props.board !== null, directory_at_ms: directory?.value.at_ms ?? null, is_directory_stale: directory?.value.is_stale === true,
        held: held.value, machine_state: machine_state.value, alarm_reply: machine_state.value === 'alarm' ? alarm_reply_of(log.value) : null,
    };
});
// A machine is recent once its firmware has really answered this laptop.
const recents = use_workshop_recents();
watch(() => evidence.value.has_report ? props.target?.item_id : undefined, id => { if (id !== undefined && props.device !== undefined) recents.note_machine(props.device, id); });
const loaded_tool = computed(() => linked.value === null ? null
    : spindle_item(store.items, entry_id => store.catalogue.find(entry => entry.id === entry_id), linked.value.item_id)?.name ?? null);

/** A machine with tools standing in a rack changes them itself (M6). */
const has_rack = computed(() => store.items.some(item => typeof item.location !== 'string' && 'on_machine' in item.location
    && item.location.on_machine.machine === linked.value?.item_id
    && typeof item.location.on_machine.mount === 'object' && 'changer_slot' in item.location.on_machine.mount));
const heat_history = ref<HeatHistory>({});
const play_phase = ref<PlayPhase>('none');
let play_timer: ReturnType<typeof setTimeout> | null = null;
/** File and board of a Play whose start was never seen. It is not sent again by itself. */
const unconfirmed = ref<string | null>(null);
let played = '';
/** Applies one observation to the played-file tracker and announces the end. */
function observe_play(event: PlayEvent): void {
    const step = next_play_phase(play_phase.value, event);
    if (event.kind === 'timeout' && play_phase.value === 'armed') unconfirmed.value = `${played} was sent, and the machine has not been seen starting it.`;
    if (event.kind === 'job_seen') unconfirmed.value = null;
    play_phase.value = step.phase;
    if (step.ended) store.announcement = { text: `${linked.value?.name ?? 'The machine'}: the played file has ended.` };
}
// A job may disappear while the state word stays Idle. Observe both fields together.
watch([machine_state, () => report.value?.job != null], ([now, has_job]) => {
    if (has_job && now !== 'alarm') observe_play({ kind: 'job_seen' });
    observe_play({ kind: 'state', state: now, has_job });
});
watch(state, next => {
    if (next === 'connected') return;
    if (play_phase.value === 'armed') unconfirmed.value = `The connection was lost right after ${played} was sent.`;
    play_phase.value = 'none';
    is_zero_set.value = false;
    loose_warning.value = null;
    if (play_timer !== null) clearTimeout(play_timer);
});
onBeforeUnmount(() => { if (play_timer !== null) clearTimeout(play_timer); });
/** Starts a card file once and watches for the machine to begin. */
function start_file(request: { line: string; name: string }): void {
    if (!send_line(request.line)) return;
    played = `${request.name} on ${linked.value?.name ?? 'the machine'} (${board_label.value ?? ''})`;
    unconfirmed.value = null;
    observe_play({ kind: 'play' });
    if (play_timer !== null) clearTimeout(play_timer);
    play_timer = setTimeout(() => observe_play({ kind: 'timeout' }), 30_000);
}
const link_started = Date.now();
watch(report, latest => { if (latest !== null) heat_history.value = with_report(heat_history.value, latest, (Date.now() - link_started) / 1000); });
const is_zero_set = ref(false);
const loose_warning = ref<string | null>(null);
/** Sends a line; answers whether the connection took it. */
function send_line(text: string): boolean { return submit(text).kind === 'accepted'; }
/** Hands a line to the board, noting what it changes: the work zero, a loose tool, a stopped job. */
function submit(text: string): SendResult {
    const result = submit_line(text);
    if (result.kind !== 'accepted') return result;
    if (text === ABORT) play_phase.value = 'none';
    if (text.startsWith('G10 L20')) is_zero_set.value = true;
    const tool = store.items.find(item => !item.state.tight && typeof item.location !== 'string' && 'on_machine' in item.location
        && item.location.on_machine.machine === linked.value?.item_id && item.location.on_machine.mount === 'tool_mount');
    const is_mill = /mill|router|spindle/.test(linked.value?.catalogue_id ?? '');
    loose_warning.value = loose_start_warning(text, is_mill ? tool?.name ?? null : null) ?? loose_warning.value;
    if (/^\s*M0*5(?!\d)/i.test(text)) loose_warning.value = null;
    return result;
}
const checklist = computed(() => linked.value === null ? [] : job_checklist(store.items, linked.value.item_id, is_zero_set.value, is_printer.value));
// The socket can open before the firmware has reported a usable state. Abort remains available.
const can = computed(() => {
    const permissions = allowed(machine_state.value);
    return machine_state.value === null ? { ...permissions, home: false, jog: false, play: false } : permissions;
});

const board_label = computed(() => props.board === null ? null : props.board.definition.board_id);
const state_label = computed(() => ({ idle: 'not connected', connecting: 'connecting...', connected: 'connected', closed: 'disconnected' })[state.value]);
start();
watch(board_label, () => { is_zero_set.value = false; heat_history.value = {}; });
const config_text = ref<string | null>(null);
const is_grbl = computed(() => config_text.value === null ? null : is_grbl_config(config_text.value));
const outputs = computed(() => config_text.value === null ? null : config_controls(config_text.value));
watch([board_label, session_id], async ([id], _previous, on_cleanup) => {
    let current = true;
    on_cleanup(() => { current = false; });
    config_text.value = null;
    if (id === null) return;
    const file = await services.board_config.file(id, 'config');
    if (current && file.is_ok && board_label.value === id) config_text.value = file.value.text;
}, { immediate: true });
</script>

<style scoped>
.control { display: flex; flex-direction: column; gap: 0.6rem; }
.control header { display: flex; align-items: center; gap: 0.5rem; }
.control header span { margin-left: auto; font-size: 0.8rem; opacity: 0.7; }
.control__hint { opacity: 0.7; margin: 0; }
.control__unconfirmed { margin: 0; border-left: 4px solid #ffbc9b; padding-left: 0.6rem; }
.control__position { font-family: monospace; margin: 0; }
.control__actions { display: flex; gap: 0.4rem; flex-wrap: wrap; }
</style>
