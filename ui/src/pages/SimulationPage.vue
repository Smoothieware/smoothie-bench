<template>
  <main class="simulation" data-testid="simulation-page">
    <ErrorBoundary v-if="session_store.session?.kind === 'live'" label="Pendant">
      <MachinePendant :key="session_store.session.id" :machine="session_item" :session_id="session_store.session.id" />
    </ErrorBoundary>
    <ErrorBoundary v-if="session_store.session?.kind === 'live'" label="Control screen">
      <ControlScreenDock :key="session_store.session.id" :session_board="session_store.session.board_ids[0]" :session_id="session_store.session.id" :machine_id="session_store.session.machine_id" />
    </ErrorBoundary>
    <ErrorBoundary label="Status strip">
      <StatusStrip
        :connection_state="session_store.connection_state"
        :session_state_text="session_store.session_state_text"
        :snapshot_id="machine_store.readout_snapshot?.snapshot_id ?? null"
        :sim_time_text="sim_time_text"
        :playback_speed="session_store.playback_speed"
        :wall_to_sim_ratio="session_store.summary?.wall_to_sim_ratio"
        :is_replay="session_store.session?.kind === 'replay'"
        :is_unpaced="session_store.is_unpaced"
        :hold_causes="session_store.hold_causes"
        :is_paused="session_store.is_paused"
        :can_command="session_store.can_command"
        :can_step="session_store.can_step"
        @pause="void session_store.set_paused(true)"
        @resume="void session_store.set_paused(false)"
        @reset="void session_store.reset()"
        @set_speed="speed => void session_store.set_playback_speed(speed)"
        @step="step => void session_store.step(step)"
      >
        <template v-if="session_store.session?.kind === 'live'" #recording>
          <TransportRecording :session_id="session_store.session.id" />
          <BoardTransport :board_ids="session_store.session.board_ids" />
        </template>
      </StatusStrip>
    </ErrorBoundary>
    <div v-if="session_store.session !== null" class="simulation__timeline">
      <PlaybackTimeline
        :is_replay="session_store.session.kind === 'replay'"
        :time_us="session_store.seek_preview_us ?? machine_store.readout_snapshot?.sim_time_us ?? 0"
        :end_us="session_store.summary?.max_sim_time_us ?? 0"
        :disabled="!session_store.summary?.can_seek || (session_store.pending_command !== null && session_store.pending_command !== 'seek')"
        :density="playback_density"
        :error="density_error"
        @seek="time => void session_store.seek(time)"
      />
    </div>
    <div class="simulation__resolution">
      <div class="simulation__trail">
        <label><input v-model="show_trail" type="checkbox" :disabled="path_points !== null"> Toolpath trail</label>
        <label><input v-model="show_pen_strokes" type="checkbox"> Pen drawing</label>
        <label><input v-model="show_laser_dose" type="checkbox"> Laser dose</label>
        <label><input v-model="show_laser_marks" type="checkbox"> Laser marks</label>
        <Button
          v-if="session_store.session !== null" size="small" text
          :label="path_points === null ? 'Show full path' : 'Refresh full path'"
          :loading="is_loading_path" @click="void load_path()"
        />
        <Button v-if="path_points !== null" size="small" text label="Back to live trail" @click="close_path()" />
        <span v-if="path_points?.length === 0" role="status">No recorded moves yet.</span>
        <span v-if="path_error" role="alert">{{ path_error }}</span>
      </div>
      <ErrorBoundary label="Resolution">
        <ResolutionPill
          v-if="resolution_store.stats !== null"
          :mode="resolution_store.mode"
          :quality="resolution_store.quality"
          :memory_mb="resolution_store.memory_mb"
          :memory_budget_mb="resolution_store.memory_budget_mb"
          :refine_queue="resolution_store.refine_queue"
          :flow_state="resolution_store.flow_state"
          :pitch_mm="resolution_store.pitch_mm"
          :histogram="resolution_store.histogram"
          :pins="resolution_store.pins"
          :stock="readout_workpiece"
          :picked_corners="picked_pin_corners"
          :show_resolution_map="resolution_store.show_resolution_map"
          :saving="resolution_store.saving"
          @set_mode="mode => void resolution_store.set_mode(mode)"
          @set_quality="quality => void resolution_store.set_quality(quality)"
          @set_budget="mb => resolution_store.set_memory_budget_debounced(mb)"
          @set_show_map="on => resolution_store.set_show_resolution_map(on)"
          @resample="on_resample"
          @keep_region="save_pin"
          @pick_corners="start_pin_selection"
          @unpin="pin_id => void resolution_store.unpin_region(pin_id)"
        />
      </ErrorBoundary>
    </div>
    <ErrorBoundary label="Flow">
      <FlowBanner
        v-if="resolution_store.flow !== null"
        :flow="resolution_store.flow"
        :machine_id="session_store.session?.machine_id"
        :warnings="session_store.warnings"
        @action="on_flow_action"
        @resume_automatically="on => void resolution_store.set_resume_automatically(on)"
      />
    </ErrorBoundary>
    <p v-if="unsupported_count > 0" class="simulation__notice" role="status">
      <IconAlertTriangle :size="16" aria-hidden="true" />
      {{ unsupported_count === 1 ? 'One feature is' : `${unsupported_count} features are` }} unsupported by this bench.
      <a href="#warnings-heading" @click="bottom_tab = 'warnings'">View warning history</a>
    </p>
    <div v-if="session_store.phase === 'no_session'" class="simulation__notice" data-testid="no-session">
      <IconPlugOff :size="18" /> No session is running. Start smoothie-bench with <code>--simulate &lt;machine&gt;</code>.
      <Button size="small" text @click="void session_store.load()"><IconRefresh :size="14" /> Retry</Button>
    </div>
    <div v-else-if="session_store.phase === 'failed'" class="simulation__notice" role="alert">
      <IconAlertTriangle :size="18" /> Cannot load the session.
      <Button size="small" text @click="void session_store.load()"><IconRefresh :size="14" /> Retry</Button>
    </div>
    <DockLayout>
      <template #left>
        <ErrorBoundary label="Positions">
          <PositionReadout
            :rows="machine_store.axis_rows"
            :tool_text="machine_store.tool_position_text"
            :active_tool="machine_store.active_tool"
            :is_pose_valid="machine_store.is_pose_valid"
          />
        </ErrorBoundary>
        <ErrorBoundary label="Signals"><SignalsPanel :snapshot="machine_store.snapshot" /></ErrorBoundary>
        <ErrorBoundary label="Machine status">
          <MachineStatusPanel
            :spindles="machine_store.spindle_views"
            :heaters="machine_store.heater_views"
            :lamps="machine_store.lamps"
            :parts="machine_store.readout_snapshot?.machine?.parts"
          />
        </ErrorBoundary>
        <ErrorBoundary v-if="session_store.session?.kind === 'live'" label="Board inputs">
          <InputsPanel
            :key="session_store.session.id"
            :session_id="session_store.session.id"
            :diagnostics="machine_store.readout_snapshot?.machine?.inputs ?? []"
          />
        </ErrorBoundary>
      </template>
      <span v-if="session_store.session_state === 'recovering'" class="simulation__stale" role="status" data-testid="stale-badge">
        Stale: showing the last known position
      </span>
      <ErrorBoundary label="3D view">
        <MachineCanvas
          class="simulation__view"
          :definition="machine_store.definition"
          :joint_kinds="machine_store.joint_kinds"
          :joint_values="machine_store.joint_values"
          :sim_time_us="machine_store.snapshot?.sim_time_us ?? 0"
          :received_ms="machine_store.received_ms"
          :playback_speed="session_store.playback_speed"
          :graphics_quality="preferences.value.viewport_quality"
          :workpiece="workpiece_store.summary"
          :workpiece_origin_mm="workpiece_store.origin_mm"
          :workpiece_revision="workpiece_store.revision"
          :take_workpiece_updates="workpiece_store.take_updates"
          :show_resolution_map="resolution_store.show_resolution_map"
          :precision_window="resolution_store.stats?.precision_window ?? null"
          :clip_height_mm="extrusion_store.layer_view_mm"
          :materials="workpiece_store.materials"
          :plot_strokes="plot_strokes"
          :laser_dose="laser_dose"
          :trail_snapshot="machine_store.snapshot"
          :show_trail="show_trail"
          :path_history="path_points"
          :probe_results="probe_results"
          :warning_highlight="warning_highlight"
          :viewport_description="viewport_description"
          :live_panel="session_store.session?.kind === 'live'"
          :pin_corner="pin_corner"
          @camera="on_camera"
          @pin_corner="on_pin_corner"
          @panel_button="on_panel_button"
          @cancel_pin="pin_corner = undefined"
          @restore_context="workpiece_store.refresh_tiles()"
        />
      </ErrorBoundary>
      <template #right>
        <ErrorBoundary v-if="session_store.session !== null" label="Cameras">
          <CameraPanel :machine_id="session_store.session.machine_id" />
        </ErrorBoundary>
        <ErrorBoundary v-if="session_store.session?.kind === 'live'" label="Processes"><ProcessHealthCard /></ErrorBoundary>
        <ErrorBoundary v-if="extrusion_store.has_extruders" label="Extrusion">
          <ExtrusionPanel
            :extruders="extrusion_store.extruders"
            :layer_view_mm="extrusion_store.layer_view_mm"
            :z_range_mm="workpiece_z_range"
            :can_command="session_store.can_command"
            @set_layer_view="height => extrusion_store.set_layer_view(height)"
            @replace_spool="id => void session_store.replace_spool(id)"
          />
        </ErrorBoundary>
        <ErrorBoundary v-if="consumables.length > 0" label="Consumables">
          <ConsumablesPanel :rows="consumables" />
        </ErrorBoundary>
        <ErrorBoundary label="Workpiece">
          <WorkpiecePanel
            :summary="readout_workpiece"
            :initial_stock="machine_store.definition?.design?.first_workpiece"
            :estimate="workpiece_store.estimate"
            :is_estimating="workpiece_store.is_estimating"
            :is_busy="workpiece_store.is_busy"
            :problem="workpiece_store.last_problem"
            :export_urls="export_urls"
            @create="(body, mesh) => void workpiece_store.create(body, mesh)"
            @reset="void workpiece_store.reset()"
            @remove="void workpiece_store.remove()"
            @remove_body="seed => void workpiece_store.remove_body(seed)"
            @draft="(body, mesh) => void workpiece_store.request_estimate(body, null, mesh)"
          />
        </ErrorBoundary>
      </template>
      <template #bottom>
        <Tabs v-model:value="bottom_tab">
          <TabList>
            <Tab value="warnings">Warnings</Tab>
            <Tab value="probes" data-testid="tab-probes">Probe results</Tab>
          </TabList>
          <TabPanels>
            <TabPanel value="warnings">
        <ErrorBoundary label="Warnings">
          <WarningsList
            heading_id="warnings-heading" :problem="session_store.last_problem" :can_seek="session_store.summary?.can_seek" can_highlight
            @seek="time => void session_store.seek(time)" @highlight="highlight_warning"
          />
        </ErrorBoundary>
            </TabPanel>
            <TabPanel value="probes">
        <ErrorBoundary v-if="session_store.session" label="Probe results">
          <ProbeResultsPanel
            :key="session_store.session.id" :session_id="session_store.session.id"
            :is_live="session_store.session.kind === 'live'"
            @results="rows => probe_results = rows"
          />
        </ErrorBoundary>
            </TabPanel>
          </TabPanels>
        </Tabs>
      </template>
    </DockLayout>
  </main>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle, IconPlugOff, IconRefresh } from '@tabler/icons-vue';
import Button from 'primevue/button';
import Tab from 'primevue/tab';
import TabList from 'primevue/tablist';
import TabPanel from 'primevue/tabpanel';
import TabPanels from 'primevue/tabpanels';
import Tabs from 'primevue/tabs';
import { computed, onBeforeUnmount, onMounted, ref, watch, type ComputedRef, type Ref } from 'vue';
import { useRoute } from 'vue-router';

// Ours
import DockLayout from '../components/simulation/DockLayout.vue';
import MachinePendant from '../components/workshop/MachinePendant.vue';
import { use_control_screen_store } from '../stores/control_screen';
import { use_workshop_store } from '../stores/workshop';
import ControlScreenDock from '../components/workshop/ControlScreenDock.vue';
import ErrorBoundary from '../components/ErrorBoundary.vue';
import CameraPanel from '../components/CameraPanel.vue';
import BoardTransport from '../components/BoardTransport.vue';
import ProcessHealthCard from '../components/boards/ProcessHealthCard.vue';
import SignalsPanel from '../components/SignalsPanel.vue';
import ConsumablesPanel from '../components/ConsumablesPanel.vue';
import { use_playback_density } from '../composables/use_playback_density';
import { use_workpiece_layer, type LayerSource } from '../composables/use_workpiece_layer';
import { use_toolpath_history } from '../composables/use_toolpath_history';
import ExtrusionPanel from '../components/ExtrusionPanel.vue';
import FlowBanner from '../components/FlowBanner.vue';
import ResolutionPill from '../components/ResolutionPill.vue';
import type { PinRequest, ProbeResult, SessionWarning } from '@shared-types/generated';
import MachineCanvas from '../components/MachineCanvas.vue';
import ProbeResultsPanel from '../components/ProbeResultsPanel.vue';
import InputsPanel from '../components/InputsPanel.vue';
import MachineStatusPanel from '../components/MachineStatusPanel.vue';
import PositionReadout from '../components/PositionReadout.vue';
import PlaybackTimeline from '../components/PlaybackTimeline.vue';
import StatusStrip from '../components/StatusStrip.vue';
import TransportRecording from '../components/TransportRecording.vue';
import WarningsList from '../components/WarningsList.vue';
import WorkpiecePanel from '../components/WorkpiecePanel.vue';
import { format_sim_time, format_state } from '../format/format';
import { use_services } from '../services';
import { use_extrusion_store } from '../stores/extrusion';
import { use_dialog_host } from '../stores/dialog_host';
import { use_machine_store } from '../stores/machine';
import { use_session_store } from '../stores/session';
import { use_ui_preferences_store } from '../stores/ui_preferences';
import { use_workpiece_store } from '../stores/workpiece';
import { use_resolution_store } from '../stores/resolution';
import { ViewService } from '../services/ViewService';
import type { ViewCamera, ViewportPx } from '@shared-types/generated';

const services = use_services();
const route = useRoute();
const session_store = use_session_store();
const workshop_store = use_workshop_store();
// A replay may use the very same definition as a powered workshop machine.
const session_item = computed(() => {
    const session = session_store.session;
    if (session?.kind !== 'live' || !session.board_ids[0]) return null;
    return workshop_store.items.find(item => item.location !== 'trash' && typeof item.kind !== 'string'
        && 'machine' in item.kind && item.kind.machine.machine_id === session.machine_id
        && item.kind.machine.board_ids[0] === session.board_ids[0]) ?? null;
});
const control_screen = use_control_screen_store();
const preferences = use_ui_preferences_store();
const dialogs = use_dialog_host();
const lifetime = new AbortController();
const machine_store = use_machine_store();
const probe_results = ref<ProbeResult[]>([]);
const warning_highlight = ref<{ code: string; position_mm: [number, number, number] } | null>(null);
const unsupported_count = computed(() => session_store.warnings.filter(warning => warning.is_unsupported_notice).length);
const viewport_description = computed(() => {
    if (machine_store.definition === null) return 'No machine loaded.';
    const position = machine_store.is_pose_valid && machine_store.axis_rows.length > 0
        ? machine_store.axis_positions_text : 'Tool pose unavailable';
    const spindles = machine_store.spindle_views.map(spindle => `${spindle.peripheral_id} ${Math.round(spindle.value)} rpm`);
    const holds = session_store.hold_causes.map(cause => format_state(cause));
    return [session_store.session_state_text, position, ...spindles, ...holds].filter(Boolean).join('. ');
});
watch(() => session_store.session?.id, () => {
    probe_results.value = [];
    warning_highlight.value = null;
});

/** Displays the simulator's recorded warning position when the warning has spatial context. */
function highlight_warning(warning: SessionWarning): void {
    if (warning.context.position_mm !== null) {
        warning_highlight.value = { code: warning.code, position_mm: warning.context.position_mm };
    }
}
const workpiece_store = use_workpiece_store();
const resolution_store = use_resolution_store();
const extrusion_store = use_extrusion_store();
const consumables = computed(() => machine_store.readout_snapshot?.consumables ?? []);
const pin_corner = ref<1 | 2>();
const first_pin_corner = ref<[number, number] | null>(null);
const picked_pin_corners = ref<[[number, number], [number, number]] | null>(null);
watch([() => session_store.session?.id, () => workpiece_store.summary?.id], () => {
    pin_corner.value = undefined;
    picked_pin_corners.value = null;
});
const show_pen_strokes = ref(false);
const show_laser_dose = ref(false);
const show_laser_marks = ref(false);
const layer_source = (is_shown: Ref<boolean>): ComputedRef<LayerSource | null> => computed(() => {
    const session_id = session_store.session?.id;
    const summary = workpiece_store.summary;
    if (!is_shown.value || session_id === undefined || summary === null) return null;
    return { session_id, workpiece_id: summary.id, version: summary.version };
});
const { value: plot_sheet } = use_workpiece_layer(layer_source(show_pen_strokes),
    wanted => services.workpieces.plotter_strokes(wanted.session_id, wanted.workpiece_id));
const plot_strokes = computed(() => plot_sheet.value?.strokes ?? []);
const { value: dose_map } = use_workpiece_layer(layer_source(show_laser_dose),
    wanted => services.workpieces.dose_map(wanted.session_id, wanted.workpiece_id));
const { value: mark_map } = use_workpiece_layer(layer_source(show_laser_marks),
    wanted => services.workpieces.dose_map(wanted.session_id, wanted.workpiece_id, 'mark'));
/** The marks view wins when both boxes are ticked: the two paint the same samples. */
const laser_dose = computed(() => {
    const top = workpiece_store.summary?.bounds_max_mm[2];
    const map = mark_map.value ?? dose_map.value;
    return map === null || top === undefined ? null : { map, z_mm: top + 0.03, is_mark: mark_map.value !== null };
});
const show_trail = computed({
    get: () => preferences.value.is_trail_enabled,
    set: value => preferences.update({ is_trail_enabled: value }),
});
const { points: path_points, is_loading: is_loading_path, error: path_error, close: close_path, load: load_path } =
    use_toolpath_history(() => session_store.session?.id ?? null);
const { density: playback_density, error: density_error } = use_playback_density(
    () => session_store.session?.id ?? null,
    () => machine_store.snapshot?.sim_time_us ?? 0,
    () => session_store.hold_causes.join(','),
);
const view_service = new ViewService({
    sink: services.ws,
    client_id: `ui_${Math.random().toString(36).slice(2, 10)}`,
    timers: {
        set_timeout: (callback, ms) => setTimeout(callback, ms),
        clear_timeout: handle => clearTimeout(handle as ReturnType<typeof setTimeout>),
        now: () => performance.now(),
        random: () => Math.random(),
    },
});

/** Begins a two-corner selection on the stock. */
function start_pin_selection(): void {
    first_pin_corner.value = null;
    picked_pin_corners.value = null;
    pin_corner.value = 1;
}

/** Returns the selected footprint to the bounding-box fields. */
/** The POWER button on the machine's front panel switches the machine on or off, like the one in the shop. */
function on_panel_button(name: string): void {
    const item = session_item.value;
    if (!item) return;
    if (name === 'power') void workshop_store.set_power(item.item_id, !item.state.powered); else control_screen.press_button(name, item.item_id);
}

function on_pin_corner(xy: [number, number]): void {
    if (pin_corner.value === 1) {
        first_pin_corner.value = xy;
        pin_corner.value = 2;
    } else if (pin_corner.value === 2 && first_pin_corner.value !== null) {
        picked_pin_corners.value = [first_pin_corner.value, xy];
        pin_corner.value = undefined;
    }
}

/** Commits the entered box and closes any active corner selection. */
function save_pin(pin: PinRequest): void {
    pin_corner.value = undefined;
    void resolution_store.pin_region(pin);
}

/** Sends the camera as a view hint (adaptive resolution follows what this page shows). */
function on_camera(camera: ViewCamera, viewport_px: ViewportPx): void {
    const session = session_store.session;
    if (session !== null) {
        resolution_store.bind(services.resolution, session.id);
        view_service.submit_camera(session.id, camera, viewport_px, 'machine');
    }
}

/** "Change..." of the workpiece pitch: asks for the new pitch and rebuilds. */
function on_resample(): void {
    const current = resolution_store.pitch_mm ?? 0.1;
    const answer = globalThis.prompt?.('New workpiece pitch, mm (0.005 to 10)', String(current * 2)) ?? null;
    const pitch = answer === null ? Number.NaN : Number(answer);
    if (Number.isFinite(pitch) && pitch >= 0.005 && pitch <= 10) {
        void resolution_store.resample(pitch);
    }
}

/** Runs a Held-banner suggestion. */
function on_flow_action(code: string): void {
    const session = session_store.session;
    if (session !== null) {
        resolution_store.bind(services.resolution, session.id);
    }
    switch (code) {
        case 'switch_to_optimized': void resolution_store.set_mode('optimized'); return;
        case 'coarser_pitch':
        case 'coarsen_workpiece': on_resample(); return;
        case 'lower_playback_speed': void session_store.set_playback_speed(Math.max(0.1, session_store.playback_speed / 2)); return;
        case 'raise_memory_budget': resolution_store.set_memory_budget_debounced(Math.max(1024, resolution_store.memory_budget_mb * 2)); return;
        case 'resume': void session_store.set_paused(false); return;
        case 'resume_now':
            if (session !== null) void confirm_resume(session.id);
            return;
        default: return;
    }
}
/** Checks consent for overriding pacing and ensures the selected session still matches. */
async function confirm_resume(session_id: string): Promise<void> {
    const confirmed = await dialogs.request_confirmation({
        title: 'Resume simulation now?',
        message: 'The simulation may lag or run out of memory.',
        confirm_label: 'Resume now', dedupe_key: `resume:${session_id}`,
    }, lifetime.signal);
    if (confirmed && !lifetime.signal.aborted && session_store.session?.id === session_id) await resolution_store.resume_now();
}
const export_urls = computed(() => ({
    stl: workpiece_store.export_url('stl'),
    sbwp: workpiece_store.export_url('sbwp'),
    heightmap_png: workpiece_store.export_url('heightmap_png'),
}));
const readout_workpiece = computed(() => {
    const current = workpiece_store.summary;
    const sampled = machine_store.readout_snapshot?.workpiece;
    return current !== null && sampled?.id === current.id && sampled.epoch === current.epoch ? sampled : current;
});
const workpiece_z_range = computed<[number, number] | null>(() => {
    const summary = workpiece_store.summary;
    return summary === null ? null : [summary.bounds_min_mm[2], summary.bounds_max_mm[2]];
});
const sim_time_text = computed(() => format_sim_time(machine_store.readout_snapshot?.sim_time_us));

function route_session_id(): string | null {
    const id = route.params.session_id;
    return typeof id === 'string' && id !== '' ? id : null;
}

watch(route_session_id, id => {
    if (route.name === 'simulation') void session_store.load(id, preferences.value.selected_session_id);
});

watch(() => preferences.is_loaded, ready => {
    if (ready && route_session_id() === null && preferences.value.selected_session_id !== null) {
        void session_store.load(null, preferences.value.selected_session_id);
    }
});

onMounted(() => {
    void session_store.start(services, {
        session_id: route_session_id(),
        preferred_id: preferences.value.selected_session_id,
    }).catch((error: unknown) => {
        console.error('Error in SimulationPage.vue:onMounted, session start failed', error);
    });
});

onBeforeUnmount(() => {
    lifetime.abort();
    view_service.dispose();
    session_store.stop();
});

const bottom_tab = ref('warnings');
</script>

<style scoped>
.simulation__trail { display: flex; flex-wrap: wrap; gap: 0.5rem; align-items: center; font-size: 0.9rem; }
.simulation__timeline { display: flex; flex-wrap: wrap; align-items: center; gap: 0.75rem; padding: 0.4rem 0.75rem; }
.simulation { display: flex; flex-direction: column; min-height: 0; padding: 0; }
.simulation__resolution { display: flex; justify-content: flex-end; padding: 0.25rem 0.75rem; background: #1b1e22; }
.simulation__notice { display: flex; align-items: center; gap: 0.5rem; padding: 0.5rem 0.75rem; background: #22262b; font-size: 0.85rem; }
p.simulation__notice { margin: 0; }
.simulation__notice a { color: #a9cbf5; }
.simulation__view { height: 100%; }
.simulation__stale { position: absolute; top: 0.5rem; left: 0.5rem; z-index: 4; padding: 0.15rem 0.6rem; border-radius: 1rem; background: #5a4410; color: #ffe9a8; font-size: 0.85rem; }
</style>
