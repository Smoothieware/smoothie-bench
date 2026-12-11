<template>
  <section class="playback-timeline" aria-label="Playback timeline">
    <canvas
      v-if="density !== null" ref="canvas" width="832" height="38"
      role="img" aria-label="Decoded records and steps over time" data-testid="playback-density"
      :title="marker_title" @pointermove="show_marker" @pointerleave="marker_title = ''"
    />
    <details v-if="density?.markers.length" data-testid="timeline-markers" @toggle="open_markers">
      <summary>Timeline markers ({{ density.markers.length }})</summary>
      <template v-if="markers_open">
        <ol>
          <li v-for="(marker, index) in density.markers.slice(0, visible_markers)" :key="index">
            {{ describe(marker) }}
          </li>
        </ol>
        <button v-if="visible_markers < density.markers.length" type="button" @click="visible_markers += MARKER_PAGE">
          Show more markers
        </button>
      </template>
    </details>
    <label v-if="is_replay">
      <span>Replay position</span>
      <input
        type="range" min="0" :max="end_us" step="any" :value="time_us" :disabled="disabled"
        :aria-valuetext="format_sim_time(time_us)" data-testid="replay-position"
        @input="change_position"
      >
      <span>{{ format_sim_time(time_us) }} / {{ format_sim_time(end_us) }}</span>
    </label>
    <p v-if="error" role="status">Timeline unavailable. {{ error }}</p>
  </section>
</template>

<script setup lang="ts">
import { ref, watchEffect } from 'vue';
import type { FlowCause, MarkerKind, PlaybackDensity, TimelineMarker } from '@shared-types/generated';
import { format_sim_time } from '../format/format';
import { FLOW_CAUSE_TEXT } from '../stores/resolution';

const props = defineProps<{
    time_us: number; end_us: number; disabled: boolean; is_replay: boolean;
    density: PlaybackDensity | null; error: string | null;
}>();
const emit = defineEmits<{ seek: [time_us: number] }>();
const canvas = ref<HTMLCanvasElement | null>(null);
const marker_title = ref('');
const MARKER_PAGE = 100;
const visible_markers = ref(MARKER_PAGE);
const markers_open = ref(false);
const elapsed_since_sample_us = ref(0);
watchEffect(cleanup => {
    elapsed_since_sample_us.value = 0;
    if (!props.density?.markers.some(marker => marker.kind === 'held' && marker.until_us === undefined)) return;
    const sampled_ms = performance.now();
    const timer = setInterval(() => {
        elapsed_since_sample_us.value = (performance.now() - sampled_ms) * 1000;
    }, 250);
    cleanup(() => clearInterval(timer));
});
const markers: Record<MarkerKind, { name: string; color: string }> = {
    warning: { name: 'Warning', color: '#f3ae61' },
    probe: { name: 'Probe', color: '#b59eef' },
    tool_change: { name: 'Tool change', color: '#75d5ad' },
    board_restart: { name: 'Board restart', color: '#ff8079' },
    held: { name: 'Held', color: '#a66c54' },
};
const hold_colors: Partial<Record<FlowCause, string>> = {
    user_pause: '#9b97e6',
    compatibility_blocked: '#dfb46a',
    memory_budget: '#c98c74',
    simulator_recovering: '#8aabce',
};

function fraction(time: number, density: PlaybackDensity): number {
    return Math.max(0, Math.min(1, (time - density.from_us) / Math.max(1, density.to_us - density.from_us)));
}

watchEffect(() => {
    const surface = canvas.value;
    const data = props.density;
    const ctx = surface?.getContext('2d');
    if (!surface || !ctx || !data) return;
    const { width, height } = surface;
    ctx.clearRect(0, 0, width, height);
    const max_records = data.bins.reduce((highest, bin) => Math.max(highest, bin.records), 1);
    data.bins.forEach((bin, index) => {
        const left = fraction(data.from_us + data.bin_us * index, data) * width;
        const right = fraction(data.from_us + data.bin_us * (index + 1), data) * width;
        const bar = (count: number, color: string): void => {
            ctx.fillStyle = color;
            const bar_height = count * (height - 6) / max_records;
            ctx.fillRect(left, height - bar_height, Math.max(1, right - left), bar_height);
        };
        bar(bin.records, '#4d6781');
        bar(bin.steps, '#70aadb');
    });
    for (const marker of data.markers) {
        const x = fraction(marker.sim_time_us, data) * width;
        const end = fraction(marker.until_us ?? data.to_us, data) * width;
        ctx.fillStyle = marker.kind === 'held' ? hold_colors[marker.ref as FlowCause] ?? markers.held.color : markers[marker.kind].color;
        if (marker.kind === 'held') {
            // Holds that start and end at the same simulated time still need a visible mark.
            ctx.globalAlpha = 0.55;
            ctx.fillRect(x - 1, 0, Math.max(2, end - x), height);
            ctx.globalAlpha = 1;
        } else {
            ctx.fillRect(x - 1, 0, 2, 8);
        }
    }
    ctx.fillStyle = '#f5f7fa';
    ctx.fillRect(fraction(props.time_us, data) * (width - 1), 0, 1, height);
});

function describe(marker: TimelineMarker): string {
    const from = format_sim_time(marker.sim_time_us);
    if (marker.kind === 'held') {
        const cause = FLOW_CAUSE_TEXT[marker.ref as FlowCause] ?? marker.ref.replaceAll('_', ' ');
        const elapsed = marker.wall_duration_us;
        const running_us = marker.until_us === undefined ? elapsed_since_sample_us.value : 0;
        const duration = elapsed === undefined
            ? 'wall time unavailable'
            : `${((elapsed + running_us) / 1_000_000).toFixed(3)} s wall time`;
        const status = marker.is_truncated ? ' · hold end unavailable'
            : marker.until_us === undefined ? ' · ongoing' : '';
        return `Held · ${cause} · ${from} · ${duration}${status}`;
    }
    const label = marker.label ?? marker.ref.replaceAll('_', ' ');
    return `${markers[marker.kind].name} · ${label} · ${from}`;
}

/** Render marker descriptions when the native details control opens. */
function open_markers(event: Event): void {
    if (event.currentTarget instanceof HTMLDetailsElement) markers_open.value = event.currentTarget.open;
}

function show_marker(event: PointerEvent): void {
    const data = props.density;
    const bounds = canvas.value?.getBoundingClientRect();
    if (!data || !bounds || bounds.width === 0) return;
    const pointed = (event.clientX - bounds.left) / bounds.width;
    marker_title.value = data.markers
        .filter(marker => {
            const start = fraction(marker.sim_time_us, data);
            const end = marker.kind === 'held' ? fraction(marker.until_us ?? data.to_us, data) : start;
            const tolerance = 5 / bounds.width;
            return pointed >= start - tolerance && pointed <= end + tolerance;
        })
        .map(describe)
        .join('\n');
}

function change_position(event: Event): void {
    if (event.target instanceof HTMLInputElement && Number.isFinite(event.target.valueAsNumber)) {
        emit('seek', Math.round(event.target.valueAsNumber));
    }
}
</script>

<style scoped>
.playback-timeline { display: grid; flex: 1; gap: 0.25rem; min-width: 14rem; }
.playback-timeline canvas { display: block; width: 100%; height: 2.25rem; background: #202832; }
.playback-timeline label { display: flex; align-items: center; gap: 0.75rem; }
.playback-timeline input { flex: 1; min-width: 4rem; }
.playback-timeline span:last-child { font-variant-numeric: tabular-nums; }
.playback-timeline p { margin: 0; }
.playback-timeline details { max-width: 100%; font-size: 0.85rem; }
.playback-timeline summary { cursor: pointer; }
.playback-timeline ol { max-height: 10rem; overflow: auto; margin: 0.25rem 0; padding-inline-start: 1.5rem; }
</style>
