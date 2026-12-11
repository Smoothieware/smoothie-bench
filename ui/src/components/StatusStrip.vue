<template>
  <div class="strip" data-testid="status-strip">
    <span :class="['strip__item', `strip__conn--${connection_state}`]" data-testid="connection-state">
      <IconPlugConnected v-if="connection_state === 'open'" :size="16" />
      <IconPlugConnectedX v-else :size="16" />
      {{ connection_label }}
    </span>
    <span class="strip__item" data-testid="session-state"><IconActivity :size="16" /> {{ session_state_text }}</span>
    <span class="strip__item" data-testid="playback-mode">{{ is_replay ? 'Replay' : 'Live' }}{{ is_paused ? ' · Paused' : '' }}</span>
    <span class="strip__item" data-testid="snapshot-id"><IconHash :size="16" /> snapshot {{ snapshot_id ?? '—' }}</span>
    <span class="strip__item"><IconClock :size="16" /> {{ sim_time_text }}</span>
    <label class="strip__item">
      Speed
      <select
        :aria-label="is_replay ? 'Replay speed' : 'Live speed'" :value="is_unpaced ? 'max' : playback_speed"
        :title="is_replay ? undefined : 'Live boards cannot run faster than real time'"
        :disabled="!can_command" @change="change_speed"
      >
        <option v-for="rate in speeds" :key="rate" :value="rate" :disabled="!is_replay && rate > 1">{{ rate }}×</option>
        <option value="max" :disabled="!is_replay">Maximum</option>
      </select>
    </label>
    <details v-if="measured_speed !== null" class="strip__pacing">
      <summary data-testid="measured-speed">
        Actual {{ measured_speed.toFixed(2) }}×<template v-if="is_speed_limited"> · the bench is limiting speed</template>
      </summary>
      <div class="strip__pacing-details">
        <strong>Pacing</strong>
        <p>Simulated time per second of wall time over the last two seconds.</p>
        <p v-if="hold_causes.length">{{ hold_causes.map(cause => FLOW_CAUSE_TEXT[cause as FlowCause] ?? cause).join(' ') }}</p>
      </div>
    </details>
    <span v-if="hold_causes.length > 0" class="strip__item strip__hold"><IconHandStop :size="16" /> held: {{ hold_causes.join(', ') }}</span>
    <span class="strip__spacer" />
    <slot name="recording" />
    <Button
      v-if="is_paused"
      size="small"
      severity="success"
      :disabled="!can_command"
      data-testid="resume"
      @click="emit('resume')"
    >
      <IconPlayerPlay :size="16" /> Resume
    </Button>
    <Button v-else
      size="small" severity="secondary" :disabled="!can_command" data-testid="pause"
      :title="is_replay ? undefined : 'Pauses firmware time. The board web interface stays available.'"
      @click="emit('pause')"
    >
      <IconPlayerPause :size="16" /> {{ is_replay ? 'Pause' : 'Pause machine' }}
    </Button>
    <template v-if="is_paused">
      <Button size="small" text label="Step 100 ms" data-testid="step-time" :disabled="!can_command || !can_step"
        @click="emit('step', { sim_time_us: 100_000 })" />
      <Button v-if="is_replay" size="small" text label="Step 1000 events" data-testid="step-events" :disabled="!can_command || !can_step"
        @click="emit('step', { events: 1000 })" />
      <details v-else class="strip__step-menu">
        <summary>Other step lengths</summary>
        <div class="strip__step-options">
          <Button size="small" text label="Step 10 ms" data-testid="step-10ms" :disabled="!can_command || !can_step"
            @click="step_from_menu($event, 10_000)" />
          <Button size="small" text label="Step 1 s" data-testid="step-1s" :disabled="!can_command || !can_step"
            @click="step_from_menu($event, 1_000_000)" />
        </div>
      </details>
    </template>
    <Button size="small" severity="danger" outlined :disabled="!can_command" data-testid="reset" @click="emit('reset')">
      <IconRefresh :size="16" /> Reset
    </Button>
  </div>
</template>

<script setup lang="ts">
// External
import {
    IconActivity,
    IconClock,
    IconHandStop,
    IconHash,
    IconPlayerPause,
    IconPlayerPlay,
    IconPlugConnected,
    IconPlugConnectedX,
    IconRefresh,
} from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, onBeforeUnmount, onMounted } from 'vue';

// Ours
import type { FlowCause, PlaybackSpeed, PlaybackStep } from '@shared-types/generated';
import type { ConnectionState } from '../services/WebSocketService';
import { FLOW_CAUSE_TEXT } from '../stores/resolution';

/** Inputs. */
interface Props {
    /** WebSocket state. */
    connection_state: ConnectionState;
    /** Readable session state. */
    session_state_text: string;
    /** Latest snapshot id. */
    snapshot_id: number | null;
    /** Formatted simulated time. */
    sim_time_text: string;
    /** Playback speed. */
    playback_speed: number;
    /** Measured amount of simulated time per second of wall time. */
    wall_to_sim_ratio?: number;
    /** Whether a recording is playing. */
    is_replay?: boolean;
    /** Whether a replay is currently unpaced. */
    is_unpaced?: boolean;
    /** Why simulated time is held. */
    hold_causes: string[];
    /** Whether playback is paused. */
    is_paused: boolean;
    /** Whether a command may be sent now. */
    can_command: boolean;
    /** Whether the simulator has reached a position where it can step. */
    can_step: boolean;
}

const props = defineProps<Props>();
const emit = defineEmits<{ pause: []; resume: []; reset: []; set_speed: [speed: PlaybackSpeed]; step: [step: PlaybackStep] }>();
const speeds = computed(() => [...new Set([0.1, 0.25, 0.5, 1, 2, 5, 10, 100, props.playback_speed])]
    .sort((left, right) => left - right));
const measured_speed = computed(() => {
    const value = props.wall_to_sim_ratio;
    return value !== undefined && Number.isFinite(value) ? value : null;
});
const is_speed_limited = computed(() => !props.is_paused && !props.is_unpaced
    && measured_speed.value !== null && measured_speed.value > 0
    && measured_speed.value < props.playback_speed - 0.005);

/** Sends the selected rate to the session controls. */
function change_speed(event: Event): void {
    const select = event.target;
    if (select instanceof HTMLSelectElement) {
        const value = select.value;
        emit('set_speed', value === 'max' ? 'max' : Number(value));
        select.value = props.is_unpaced ? 'max' : String(props.playback_speed);
    }
}

/** Close the step menu and request the chosen amount of live time. */
function step_from_menu(event: MouseEvent, sim_time_us: number): void {
    if (event.currentTarget instanceof HTMLElement) {
        event.currentTarget.closest('details')?.removeAttribute('open');
    }
    emit('step', { sim_time_us });
}

/** Handle transport shortcuts outside interactive controls. */
function on_key(event: KeyboardEvent): void {
    if (event.defaultPrevented || event.repeat || event.ctrlKey || event.metaKey || event.altKey || !props.can_command) return;
    if (event.target instanceof Element && event.target.closest(
        'input, textarea, select, button, a[href], summary, [contenteditable], [role="dialog"], [role="slider"]',
    )) return;
    if (event.key === ' ') {
        if (props.is_paused) emit('resume');
        else emit('pause');
    } else if (event.key === '.' && props.is_paused && props.can_step) {
        emit('step', props.is_replay ? { events: 1000 } : { sim_time_us: 100_000 });
    } else if (event.key === '[' || event.key === ']') {
        const available = speeds.value.filter(rate => props.is_replay || rate <= 1);
        const current = props.is_unpaced ? Number.POSITIVE_INFINITY : props.playback_speed;
        const speed = event.key === '['
            ? available.reverse().find(rate => rate < current)
            : available.find(rate => rate > current) ?? (props.is_replay && !props.is_unpaced ? 'max' : undefined);
        if (speed === undefined) return;
        emit('set_speed', speed);
    } else {
        return;
    }
    event.preventDefault();
}

onMounted(() => window.addEventListener('keydown', on_key));
onBeforeUnmount(() => window.removeEventListener('keydown', on_key));

const connection_label = computed(() => ({
    idle: 'not connected',
    connecting: 'connecting',
    open: 'connected',
    reconnecting: 'reconnecting',
    closed: 'disconnected',
})[props.connection_state]);
</script>

<style scoped>
.strip { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem 1rem; padding: 0.4rem 0.75rem; background: #1b1e22; border-bottom: 1px solid #262a30; font-size: 0.85rem; }
.strip__item { display: inline-flex; align-items: center; gap: 0.3rem; }
.strip__spacer { flex: 1; }
.strip__conn--open { color: #7ddc8b; }
.strip__conn--connecting, .strip__conn--reconnecting { color: #f2c94c; }
.strip__conn--closed, .strip__conn--idle { color: #ffb4a8; }
.strip__hold { color: #f2c94c; }
.strip__step-menu, .strip__pacing { position: relative; }
.strip__step-menu summary, .strip__pacing summary { cursor: pointer; }
.strip__step-options, .strip__pacing-details {
  position: absolute; inset-inline-end: 0; z-index: 2;
  display: grid; background: var(--p-content-background); border: 1px solid var(--p-content-border-color);
  border-radius: 0.25rem; padding: 0.25rem; white-space: nowrap;
}
.strip__pacing-details { inset-inline: 0 auto; min-width: 14rem; white-space: normal; padding: 0.6rem; }
.strip__pacing-details p { margin: 0.25rem 0 0; }
.strip :deep(.p-button) { display: inline-flex; gap: 0.3rem; }
</style>
