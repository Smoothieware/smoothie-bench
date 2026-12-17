<template>
  <div ref="container_ref" class="machine-canvas" data-testid="machine-view"
    :class="{ 'machine-canvas--pick': pin_corner !== undefined }" @pointerdown="start_pin_pick($event); panel.down($event)"
    @click="choose_pin_corner($event); panel.click($event)" @pointermove="read_tile_resolution($event); panel.move($event)" @pointerleave="hover = null; panel.leave()">
    <div v-if="is_context_lost" class="machine-canvas__error" role="status">Graphics context lost. Waiting for the browser to restore it.</div>
    <div v-else-if="render_error !== null" class="machine-canvas__error" role="alert">
      <IconAlertTriangle :size="18" /> 3D view unavailable: {{ render_error }}
    </div>
    <div v-else-if="definition === null" class="machine-canvas__empty">
      <IconCube :size="18" /> No machine loaded
    </div>
    <ViewTools v-if="scene" :scene="scene" :definition="definition" :tool_mm="trail_snapshot?.machine?.tool.tip_mm ?? null" />
    <div v-if="placeholder_count > 0" class="machine-canvas__note">
      <IconInfoCircle :size="14" /> {{ placeholder_count }} mesh visual(s) shown as wireframe placeholders
    </div>
    <p v-if="highlighted_warning !== null" class="machine-canvas__warning" role="status" data-testid="warning-highlight">
      Warning location · {{ highlighted_warning }}
    </p>
    <p v-if="viewport_description !== undefined" :id="description_id" class="machine-canvas__sr-only" aria-live="polite">{{ live_description }}</p>
    <div v-if="hover !== null" class="machine-canvas__resolution" data-testid="tile-resolution-hover">
      Level {{ hover.level }} · {{ Number(hover.pitch_mm.toPrecision(6)) }} mm
      <span v-if="hover.is_precision"> · Precision window</span>
    </div>
    <div v-if="pin_corner !== undefined" class="machine-canvas__selection" role="status">
      {{ pin_corner === 1 ? 'Select the first corner on the stock.' : 'Select the opposite corner on the stock.' }}
      <button type="button" @click.stop="emit('cancel_pin')">Cancel</button>
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle, IconCube, IconInfoCircle } from '@tabler/icons-vue';
import { useToast } from 'primevue/usetoast';
import { Mesh, MeshBasicMaterial, SphereGeometry } from 'three';
import { inject, onBeforeUnmount, onMounted, ref, shallowRef, useId, watch } from 'vue';

// Ours
import ViewTools from './ViewTools.vue';
import { ProbeMarks } from '../three/ProbeMarks';
import { DosePoints } from '../three/DosePoints';
import type { Heightfield } from '../format/heightfield';
import { PlotterStrokes } from '../three/PlotterStrokes';
import type { PlotterStroke } from '../services/plotter_guards';
import type { JointKind, MaterialView, PrecisionWindowView, ProbeResult, Snapshot, ToolPathPoint, ViewCamera, ViewportPx, WorkpieceSummary } from '@shared-types/generated';
import { read_preference, write_preference } from '../services/local_preferences';
import { diagnostics_key } from '../services/diagnostics_service';
import type { UiPreferences } from '../persistence/ui_preferences';
import { JointInterpolator } from '../three/interpolation';
import { MachineScene, is_camera_pose } from '../three/MachineScene';
import { MachineView, type ViewDefinition } from '../three/MachineView'; import { use_panel_pick } from '../workshop/use_panel_pick';
import { TrailRenderer } from '../three/TrailRenderer';
import { did_board_restart, trail_point } from '../three/trail_samples';
import { geometry_buffer_bytes } from '../three/resource_bytes';
import { AutomaticGraphicsQuality, QUALITY_PROFILES, type QualityProfile } from '../three/quality_profiles';
import { WorkpieceView, type ColumnUpdates, type WorkpieceHover } from '../three/WorkpieceView';

/** Inputs of the 3D view (all from the machine and session stores). */
interface Props {
    /** The machine definition (kinematic tree). */
    definition: ViewDefinition | null;
    /** Joint kinds in definition order. */
    joint_kinds: JointKind[];
    /** Latest joint values. */
    joint_values: number[];
    /** Simulated time of the latest snapshot. */
    sim_time_us: number;
    /** When the latest snapshot arrived (`performance.now()`). */
    received_ms: number;
    /** Playback speed. */
    playback_speed: number;
    /** The live workpiece, when there is one. */
    workpiece: WorkpieceSummary | null;
    /** Stock origin in the machine frame, mm. */
    workpiece_origin_mm: [number, number, number];
    /** Changes whenever the workpiece store has new tile columns. */
    workpiece_revision: number;
    /** Takes the tile column changes accumulated since the last call. */
    take_workpiece_updates: () => ColumnUpdates;
    /** Tint the workpiece by resolution level (resolution map). */
    show_resolution_map?: boolean;
    /** Committed area refined for probe display. */
    precision_window?: PrecisionWindowView | null;
    /** Layer view: hide the workpiece above this part-frame height, mm (`null` or absent: off). */
    clip_height_mm?: number | null;
    /** Stock being edited, drawn as a translucent box in the part frame (builder preview). */
    ghost_stock?: { origin_mm: [number, number, number]; size_mm: [number, number, number] } | null;
    /** The server's material table (colour per material byte). */
    materials?: readonly MaterialView[];
    /** Pen strokes on the workpiece, part frame. */
    plot_strokes?: readonly PlotterStroke[];
    /** The laser dose map and the plane it is drawn on. */
    laser_dose?: { map: Heightfield; z_mm: number; is_mark?: boolean } | null;
    /** The received snapshot used for the live toolpath overlay. */
    trail_snapshot?: Snapshot | null;
    /** Visibility of the live toolpath overlay. */
    show_trail?: boolean;
    /** The retained full-path view, when opened instead of the live trail. */
    path_history?: readonly ToolPathPoint[] | null;
    /** Retained probe measurements in the current part frame. */
    probe_results?: readonly ProbeResult[];
    /** A warning location supplied in the machine frame by the simulator. */
    warning_highlight?: { code: string; position_mm: [number, number, number] } | null;
    /** A short spoken description of the current simulation viewport. */
    viewport_description?: string;
    /** Which XY corner the user is selecting for a resolution pin. */
    pin_corner?: 1 | 2;
    live_panel?: boolean;
    /** Browser graphics quality for the Simulation page. */
    graphics_quality?: UiPreferences['viewport_quality'];
}

const props = defineProps<Props>();
const emit = defineEmits<{
    camera: [camera: ViewCamera, viewport_px: ViewportPx];
    pin_corner: [xy: [number, number]];
    cancel_pin: []; panel_button: [name: string];
    restore_context: [];
}>();

const container_ref = ref<HTMLElement | null>(null);
const diagnostics = inject(diagnostics_key, null);
const toast = diagnostics === null ? null : useToast();
const render_error = ref<string | null>(null);
const is_context_lost = ref(false);
const description_id = useId();
const live_description = ref(props.viewport_description ?? '');
let stop_context_listener: (() => void) | null = null;
let next_description_ms = 0;
let next_resource_sample_ms = 0;
let previous_frame_ms = 0;
let motion_preference: MediaQueryList | null = null;
const placeholder_count = ref(0);
const hover = shallowRef<WorkpieceHover | null>(null);
let last_hover_ms = Number.NEGATIVE_INFINITY;
let pin_pointer_down: [number, number] | null = null;
const scene = shallowRef<MachineScene | null>(null);
const view = shallowRef<MachineView | null>(null);
let workpiece_view: WorkpieceView | null = null;
let graphics_profile = initial_graphics_profile();
let auto_quality = new AutomaticGraphicsQuality();
let last_workpiece_revision: number | null = null;
const queued_columns: ColumnUpdates['columns'] = new Map();
const TILE_GEOMETRY_BUDGET_MS = 4;
const TILE_COLUMNS_PER_BATCH = 4;
let trail: TrailRenderer | null = null;
let history: TrailRenderer | null = null;
const probe_marks = new ProbeMarks();
const plotter_strokes = new PlotterStrokes();
const dose_points = new DosePoints();
const warning_geometry = new SphereGeometry(3, 16, 10);
const warning_material = new MeshBasicMaterial({ color: 0xffc857, wireframe: true, depthTest: false });
const warning_marker = new Mesh(warning_geometry, warning_material);
const highlighted_warning = ref<string | null>(null);
const WARNING_HIGHLIGHT_MS = 2600;
let warning_started_ms = 0;
let is_reduced_motion = false;
let previous_trail_snapshot: Snapshot | null = null;
const interpolator = new JointInterpolator();
const frame_joint_values: number[] = [];
const rendered_joint_values: number[] = [];
let resize_observer: ResizeObserver | null = null;
let intersection_observer: IntersectionObserver | null = null;
let pending_viewport_size: { width: number; height: number } | null = null;
let stop_camera_listener: (() => void) | null = null;
let stop_camera_move: (() => void) | null = null;

/** Uses the chosen simulation preset, with Automatic starting at High. */
function initial_graphics_profile(): QualityProfile | null {
    const choice = props.graphics_quality;
    return choice === undefined ? null : QUALITY_PROFILES[choice === 'auto' ? 'high' : choice];
}

/** Changes the drawing profile without discarding the camera, tiles or retained trail. */
function apply_graphics_profile(profile: QualityProfile): void {
    graphics_profile = profile;
    if (is_context_lost.value) return;
    scene.value?.apply_profile(profile);
    workpiece_view?.apply_profile(profile);
    trail?.resize(profile.trail_point_cap);
}

/** Reports the camera in the machine frame (view hints for adaptive resolution). */
function report_camera(current: MachineScene): void {
    const { camera, viewport_px } = current.view_camera();
    emit('camera', camera, viewport_px);
}

/** Preference key of the camera of the current machine. */
function camera_key(): string {
    return `camera.${props.definition?.machine_id ?? 'none'}`;
}

/** Builds the machine objects for the current definition (replacing the previous ones). */
function build_view(): void {
    const current_scene = scene.value;
    current_scene?.invalidate_shadows();
    rendered_joint_values.length = 0;
    // Park the workpiece on the machine root while the old view goes away.
    if (current_scene !== null && workpiece_view !== null) {
        current_scene.machine_root.add(workpiece_view.root);
    }
    probe_marks.group.removeFromParent();
    view.value?.dispose();
    view.value = null;
    placeholder_count.value = 0;
    if (current_scene === null || props.definition === null) {
        return;
    }
    const machine_view = new MachineView(props.definition);
    current_scene.machine_root.add(machine_view.root);
    if (workpiece_view !== null) {
        machine_view.part_frame.add(workpiece_view.root);
    }
    machine_view.part_frame.add(probe_marks.group);
    machine_view.update(props.joint_values);
    machine_view.set_ghost_stock(props.ghost_stock ?? null);
    view.value = machine_view;
    placeholder_count.value = machine_view.placeholder_count;
    interpolator.set_joints(props.joint_kinds);
    const saved = read_preference(camera_key(), is_camera_pose);
    if (saved === null) {
        current_scene.frame_machine();
    } else {
        current_scene.set_camera_pose(saved);
    }
}

/** Takes one simulator snapshot into the trail in machine coordinates. */
function sync_trail(snapshot: Snapshot | null | undefined): void {
    const is_visible = props.show_trail === true && props.path_history == null;
    if (snapshot === null || snapshot === undefined) {
        if (trail?.clear() && is_visible) scene.value?.invalidate();
        previous_trail_snapshot = null;
        return;
    }
    if (snapshot.machine && view.value?.impact.sample(snapshot.machine)) scene.value?.invalidate();
    const previous = previous_trail_snapshot;
    if (previous !== null && (previous.machine_id !== snapshot.machine_id || did_board_restart(previous, snapshot))) {
        if (trail?.clear() && is_visible) scene.value?.invalidate();
    }
    const point = trail_point(previous, snapshot);
    if (point !== null && trail?.push(point) && is_visible) scene.value?.invalidate();
    if (snapshot.session.state !== 'recovering') previous_trail_snapshot = snapshot;
}

/** Switches between the live overlay and a captured view of retained server samples. */
function sync_path_history(): void {
    scene.value?.invalidate();
    const points = props.path_history;
    trail?.set_visible(props.show_trail === true && points == null);
    if (points == null) {
        history?.dispose();
        history = null;
        return;
    }
    const current = scene.value;
    const container = container_ref.value;
    if (current === null || container === null) return;
    history ??= new TrailRenderer(current.machine_root, 20_000, getComputedStyle(container));
    history.clear();
    for (const point of points) history.push(point, true);
}

/** Contact markers remain fixed to the workpiece as the table moves. */
function sync_probe_markers(): void {
    scene.value?.invalidate();
    probe_marks.sync(props.probe_results ?? []);
}

/** Restarts a short machine-frame highlight whenever the same or another warning is selected. */
function sync_warning_marker(): void {
    const warning = props.warning_highlight;
    const current = scene.value;
    current?.invalidate();
    if (warning == null || current === null || props.definition === null) {
        warning_marker.removeFromParent();
        highlighted_warning.value = null;
        return;
    }
    warning_started_ms = performance.now();
    warning_marker.position.set(...warning.position_mm);
    warning_marker.scale.setScalar(1);
    warning_marker.renderOrder = 20;
    current.machine_root.add(warning_marker);
    highlighted_warning.value = warning.code;
}

/** Responds to operating-system motion preference changes while the viewport is open. */
function apply_motion_preference(): void {
    is_reduced_motion = motion_preference?.matches ?? false;
    workpiece_view?.set_reduced_motion(is_reduced_motion);
    scene.value?.set_reduced_motion(is_reduced_motion);
    scene.value?.invalidate();
    if (is_reduced_motion) warning_marker.scale.setScalar(1);
}

/** Moves the workpiece to its origin and colours it for its material. */
function sync_workpiece_layout(): void {
    workpiece_view?.set_layout(props.workpiece, props.workpiece_origin_mm);
    scene.value?.invalidate();
    if (props.workpiece === null) hover.value = null;
}

/** Samples a visible stock tile during pointer motion, with no ray casting while orbiting. */
function read_tile_resolution(event: PointerEvent): void {
    if (event.buttons !== 0 || !(event.target instanceof HTMLCanvasElement)) {
        hover.value = null;
        return;
    }
    if (event.timeStamp - last_hover_ms < 75) return;
    last_hover_ms = event.timeStamp;
    hover.value = read_stock_point(event);
}

const panel = use_panel_pick(scene, () => !props.live_panel || props.pin_corner !== undefined, name => emit('panel_button', name));
/** Records the click origin so an orbit drag cannot pick a corner. */
function start_pin_pick(event: PointerEvent): void {
    pin_pointer_down = props.pin_corner === undefined || event.button !== 0 ? null : [event.clientX, event.clientY];
}

/** Selects a corner on the visible stock surface. */
function choose_pin_corner(event: MouseEvent): void {
    const down = pin_pointer_down;
    pin_pointer_down = null;
    if (props.pin_corner === undefined || down === null || !(event.target instanceof HTMLCanvasElement)
        || Math.hypot(event.clientX - down[0], event.clientY - down[1]) > 5) return;
    const hit = read_stock_point(event);
    if (hit !== null) emit('pin_corner', [hit.position_mm[0], hit.position_mm[1]]);
}

/** Queries the displayed stock in the workpiece frame. */
function read_stock_point(event: MouseEvent): WorkpieceHover | null {
    const ray = scene.value?.ray_at(event.clientX, event.clientY);
    return ray ? workpiece_view?.hover(ray) ?? null : null;
}

/** Coalesces tile updates by column and leaves time for drawing and input on each frame. */
function sync_workpiece_tiles(): boolean {
    if (workpiece_view === null) return false;
    let is_changed = false;
    if (last_workpiece_revision !== props.workpiece_revision) {
        last_workpiece_revision = props.workpiece_revision;
        const updates = props.take_workpiece_updates();
        if (updates.is_cleared) {
            queued_columns.clear();
            workpiece_view.apply({ is_cleared: true, columns: new Map() });
            is_changed = true;
        }
        for (const [key, column] of updates.columns) queued_columns.set(key, column);
    }
    const deadline = performance.now() + TILE_GEOMETRY_BUDGET_MS;
    while (queued_columns.size > 0) {
        const columns: ColumnUpdates['columns'] = new Map();
        for (const [key, column] of queued_columns) {
            columns.set(key, column);
            queued_columns.delete(key);
            if (columns.size === TILE_COLUMNS_PER_BATCH) break;
        }
        workpiece_view.apply({ is_cleared: false, columns });
        is_changed = true;
        if (performance.now() >= deadline) break;
    }
    return is_changed;
}

/** Per-frame update: interpolated joint values, then the workpiece (geomorph clock, client decimation). */
function on_frame(now_ms: number): boolean {
    if (props.graphics_quality === 'auto' && graphics_profile !== null) {
        const quality = auto_quality.observe(now_ms, graphics_profile.quality_id);
        if (quality !== null) {
            apply_graphics_profile(QUALITY_PROFILES[quality]);
            toast?.add({ severity: 'info', summary: 'Simulation graphics quality',
                detail: `Automatic graphics quality changed to ${quality}.`, life: 3500 });
        }
    }
    if (props.viewport_description !== undefined && now_ms >= next_description_ms) {
        live_description.value = props.viewport_description;
        next_description_ms = now_ms + 5000;
    }
    if (diagnostics?.is_enabled && previous_frame_ms > 0) diagnostics.frame(now_ms - previous_frame_ms);
    previous_frame_ms = now_ms;
    let warning_changed = false;
    if (warning_marker.parent !== null) {
        const elapsed = now_ms - warning_started_ms;
        if (elapsed >= WARNING_HIGHLIGHT_MS) {
            warning_marker.removeFromParent();
            highlighted_warning.value = null;
            warning_changed = true;
        } else if (!is_reduced_motion) {
            warning_marker.scale.setScalar(1 + 0.6 * (1 - Math.cos(elapsed / 140)));
            warning_changed = true;
        }
    }
    const values = interpolator.sample(now_ms, frame_joint_values);
    const pose_changed = values.length > 0 && (values.length !== rendered_joint_values.length
        || values.some((value, index) => !Object.is(value, rendered_joint_values[index])));
    if (pose_changed) {
        rendered_joint_values.length = values.length;
        for (const [index, value] of values.entries()) rendered_joint_values[index] = value;
        view.value?.update(values);
        scene.value?.invalidate_shadows();
    }
    const tiles_changed = sync_workpiece_tiles();
    const current = workpiece_view;
    const current_scene = scene.value;
    if (current_scene !== null && pending_viewport_size !== null) {
        const { width, height } = pending_viewport_size;
        pending_viewport_size = null;
        current_scene.resize(width, height, window.devicePixelRatio);
        report_camera(current_scene);
    }
    if (current_scene !== null && diagnostics?.is_enabled && now_ms >= next_resource_sample_ms) {
        diagnostics.gpu_memory(geometry_buffer_bytes(current_scene.machine_root));
        next_resource_sample_ms = now_ms + 1000;
    }
    const surface_changed = current !== null && current_scene !== null
        && current.frame(now_ms, () => current_scene.camera_in(current.root));
    const shaking = view.value?.impact.advance(now_ms) ?? false;
    return shaking || warning_changed || pose_changed || tiles_changed || surface_changed;
}

onMounted(() => {
    const container = container_ref.value;
    if (container === null) {
        return;
    }
    try {
        const created = new MachineScene(container, window.devicePixelRatio, graphics_profile);
        scene.value = created;
        if (props.viewport_description !== undefined) created.describe(description_id);
        stop_context_listener = created.on_context_change(lost => {
            is_context_lost.value = lost;
            if (lost) {
                created.pause();
                diagnostics?.gpu_memory(null);
            } else {
                previous_frame_ms = 0;
                if (graphics_profile !== null) apply_graphics_profile(graphics_profile);
                emit('restore_context');
                created.start(on_frame);
            }
        });
        created.resize(container.clientWidth, container.clientHeight, window.devicePixelRatio);
        resize_observer = new ResizeObserver(entries => {
            const box = entries[0]?.contentRect;
            if (box !== undefined) {
                // Apply the measurement in the next frame, outside the observer's layout cycle.
                pending_viewport_size = { width: box.width, height: box.height };
            }
        });
        resize_observer.observe(container);
        if (typeof IntersectionObserver !== 'undefined') {
            intersection_observer = new IntersectionObserver(entries => {
                created.set_in_view(entries[0]?.isIntersecting === true);
                auto_quality.observe(null, graphics_profile?.quality_id ?? 'high');
            });
            intersection_observer.observe(container);
        }
        stop_camera_listener = created.on_camera_change(() => write_preference(camera_key(), created.camera_pose()));
        stop_camera_move = created.on_camera_move(() => report_camera(created));
        workpiece_view = new WorkpieceView();
        motion_preference = window.matchMedia('(prefers-reduced-motion: reduce)');
        motion_preference.addEventListener('change', apply_motion_preference);
        apply_motion_preference();
        created.machine_root.add(workpiece_view.root);
        if (props.trail_snapshot !== undefined) {
            trail = new TrailRenderer(created.machine_root, graphics_profile?.trail_point_cap ?? 20_000, getComputedStyle(container));
            sync_trail(props.trail_snapshot);
            sync_path_history();
        }
        sync_workpiece_layout();
        sync_workpiece_tiles();
        workpiece_view.set_level_map(props.show_resolution_map === true);
        workpiece_view.set_precision_window(props.precision_window ?? null);
        workpiece_view.set_clip_height(props.clip_height_mm ?? null);
        workpiece_view.set_material_table(props.materials ?? []);
        workpiece_view.root.add(plotter_strokes.root);
        plotter_strokes.set(props.plot_strokes ?? []);
        workpiece_view.root.add(dose_points.root);
        show_dose();
        if (graphics_profile !== null) workpiece_view.apply_profile(graphics_profile);
        build_view();
        sync_probe_markers();
        sync_warning_marker();
        created.start(on_frame);
    } catch (error: unknown) {
        console.error('Error in MachineCanvas.vue:onMounted, cannot create the WebGL view', error);
        render_error.value = error instanceof Error ? error.message : String(error);
    }
});

onBeforeUnmount(() => {
    stop_context_listener?.();
    motion_preference?.removeEventListener('change', apply_motion_preference);
    diagnostics?.gpu_memory(null);
    resize_observer?.disconnect();
    resize_observer = null;
    intersection_observer?.disconnect();
    intersection_observer = null;
    stop_camera_listener?.();
    stop_camera_listener = null;
    stop_camera_move?.();
    stop_camera_move = null;
    view.value?.dispose();
    view.value = null;
    trail?.dispose();
    trail = null;
    history?.dispose();
    history = null;
    workpiece_view?.dispose();
    workpiece_view = null;
    probe_marks.dispose();
    plotter_strokes.dispose();
    dose_points.dispose();
    warning_marker.removeFromParent();
    warning_geometry.dispose();
    warning_material.dispose();
    scene.value?.dispose();
    scene.value = null;
});

// Side effects only: rebuild the Three.js objects for a new definition, feed snapshots to the interpolator.
watch(() => props.definition, () => build_view());
watch(() => props.graphics_quality, () => {
    auto_quality = new AutomaticGraphicsQuality();
    const profile = initial_graphics_profile();
    if (profile !== null) apply_graphics_profile(profile);
});
watch(() => props.trail_snapshot, snapshot => sync_trail(snapshot));
watch(() => props.show_trail, is_visible => {
    trail?.set_visible(is_visible === true && props.path_history == null);
    scene.value?.invalidate();
});
watch(() => props.path_history, sync_path_history);
watch(() => props.probe_results, sync_probe_markers);
watch(() => props.warning_highlight, sync_warning_marker);
watch(() => props.ghost_stock, box => {
    view.value?.set_ghost_stock(box ?? null);
    scene.value?.invalidate();
});
watch(() => props.received_ms, () => {
    interpolator.push(props.joint_values, props.sim_time_us, props.received_ms);
});
watch([
    () => props.workpiece?.id,
    () => props.workpiece?.full_pitch_mm,
    () => props.workpiece?.bounds_min_mm[2],
    () => props.workpiece?.materials_present[0],
    () => props.workpiece_origin_mm[0],
    () => props.workpiece_origin_mm[1],
    () => props.workpiece_origin_mm[2],
], sync_workpiece_layout);
watch(() => props.precision_window, window => {
    workpiece_view?.set_precision_window(window ?? null);
    if (props.show_resolution_map) scene.value?.invalidate();
});
watch(() => props.show_resolution_map, on => {
    workpiece_view?.set_level_map(on === true);
    scene.value?.invalidate();
});
watch(() => props.materials, materials => {
    workpiece_view?.set_material_table(materials ?? []);
    scene.value?.invalidate();
});
/** Shows the current dose map. */
function show_dose(): void {
    dose_points.set(props.laser_dose?.map ?? null, props.laser_dose?.z_mm ?? 0, props.laser_dose?.is_mark);
}

watch(() => props.laser_dose, () => {
    show_dose();
    scene.value?.invalidate();
});

watch(() => props.plot_strokes, strokes => {
    plotter_strokes.set(strokes ?? []);
    scene.value?.invalidate();
});
watch(() => props.clip_height_mm, height => {
    workpiece_view?.set_clip_height(height ?? null);
    scene.value?.invalidate();
});
watch(() => props.playback_speed, speed => interpolator.set_speed(speed), { immediate: true });
</script>

<style scoped>
.machine-canvas { position: relative; width: 100%; height: 100%; min-height: 320px; overflow: hidden; background: #15171a; }
.machine-canvas :deep(canvas) { display: block; position: absolute; inset: 0; width: 100%; height: 100%; }
.machine-canvas > [class^="machine-canvas__"] { z-index: 1; }
.machine-canvas__error, .machine-canvas__empty { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; gap: 0.5rem; color: var(--bench-text-muted, #9aa3ad); }
.machine-canvas__error { color: #ffb4a8; background: #15171add; z-index: 1; }
.machine-canvas__note { position: absolute; left: 0.5rem; bottom: 0.5rem; display: flex; align-items: center; gap: 0.25rem; font-size: 0.75rem; color: #9aa3ad; }
.machine-canvas__warning { position: absolute; top: 0.5rem; right: 0.5rem; z-index: 1; pointer-events: none; margin: 0; padding: 0.3rem 0.5rem; border-radius: 0.25rem; background: #2b2530; color: #ffda8b; font-size: 0.8rem; }
.machine-canvas__sr-only { position: absolute; width: 1px; height: 1px; clip-path: inset(50%); overflow: hidden; white-space: nowrap; }
.machine-canvas__resolution { position: absolute; right: 0.5rem; bottom: 0.5rem; pointer-events: none; padding: 0.25rem 0.45rem; border-radius: 0.25rem; background: #222830; color: #dce5ef; font-size: 0.75rem; }
.machine-canvas--pick :deep(canvas) { cursor: crosshair; }
.machine-canvas__selection { position: absolute; top: 0.5rem; left: 0.5rem; display: flex; align-items: center; gap: 0.6rem; padding: 0.4rem; border-radius: 0.25rem; background: #222830; color: #dce5ef; font-size: 0.8rem; }
</style>
