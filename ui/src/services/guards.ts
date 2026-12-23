// Ours
import type {
    MaterialView,
    DrivenInput,
    ApiErrorBody,
    FlowStatus,
    JobView,
    PinView,
    PrecisionWindowView,
    ResolutionStats,
    AxisView,
    CommandAccepted,
    HealthResponse,
    LinkDefinition,
    JointDefinition,
    ListPage,
    MachineDefinition,
    KinematicTreeDefinition,
    MachineStateView,
    PeripheralView,
    PlaybackDensity,
    PlaybackState,
    ProbePacing,
    ProbeResult,
    ProbeResults, ProbeSummary,
    ProbeTiming,
    ProcessStatus,
    ServerMessage,
    SessionState,
    SessionWarning,
    WarningJournal,
    FirmwareLogLine,
    SessionView,
    ToolPath,
    ToolPathPoint,
    Snapshot,
    TileList,
    TileListItem,
    Warning,
    WorkpieceChangeEntry,
    WorkpieceJournal,
    WorkpieceSummary,
    WorkpieceEstimate,
    TemplateSummary,
    MachineSummary,
    MachineFootprint,
    ValidationReport,
    DefinitionFinding,
    Finding,
 WorkspaceProfile, SlotLayout,
} from '@shared-types/generated';

/**
 * Narrow runtime guards for the JSON the UI receives. The TypeScript shapes come from the generated
 * contracts (`shared-types/generated`); these guards check the fields the UI reads, so a server that
 * drifts from the contract fails with `response_schema_mismatch` instead of rendering garbage.
 */

/** A plain JSON object. */
export function is_record(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** A finite number. */
function is_number(value: unknown): value is number {
    return typeof value === 'number' && Number.isFinite(value);
}

/** A Rust unsigned integer that JavaScript can represent exactly. */
function is_uint(value: unknown): value is number {
    return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

/** An array whose items all pass `guard`. */
export function is_array_of<T>(value: unknown, guard: (item: unknown) => item is T): value is T[] {
    return Array.isArray(value) && value.every(guard);
}

/** A three-component numeric vector. */
export function is_vec3(value: unknown): value is [number, number, number] {
    return Array.isArray(value) && value.length === 3 && value.every(is_number);
}

/** The server error envelope. */
export function is_api_error_body(value: unknown): value is ApiErrorBody {
    return is_record(value) && typeof value.code === 'string' && typeof value.message === 'string';
}

/** `GET /health`. */
export function is_health_response(value: unknown): value is HealthResponse {
    return is_record(value) && typeof value.status === 'string' && typeof value.version === 'string'
        && Array.isArray(value.components);
}

/** One warning. */
export function is_warning(value: unknown): value is Warning {
    return is_record(value) && typeof value.code === 'string' && typeof value.message === 'string'
        && (value.subject === null || typeof value.subject === 'string')
        && (value.severity === 'info' || value.severity === 'caution' || value.severity === 'problem');
}

/** A session warning has server-assigned occurrence identity and simulation time. */
function is_session_warning(value: unknown): value is SessionWarning {
    if (!is_record(value) || typeof value.warning_id !== 'string' || value.warning_id.length === 0
        || !is_uint(value.sim_time_us) || typeof value.is_unsupported_notice !== 'boolean') return false;
    const context = value.context;
    return is_record(context)
        && (context.board_id === null || typeof context.board_id === 'string')
        && (context.axis_id === null || typeof context.axis_id === 'string')
        && (context.tool_id === null || typeof context.tool_id === 'string')
        && (context.position_mm === null || is_vec3(context.position_mm))
        && is_warning(value);
}

/** A bounded journal page with a consistent forward cursor. */
export function is_warning_journal(value: unknown): value is WarningJournal {
    return is_record(value) && is_uint(value.generation) && is_uint(value.dropped)
        && is_uint(value.next_index) && is_uint(value.end_index) && value.next_index <= value.end_index
        && is_array_of(value.items, is_session_warning) && value.items.length <= value.next_index
        && (value.next_index === value.end_index || value.items.length > 0);
}

/** One axis of the machine state. */
function is_axis_view(value: unknown): value is AxisView {
    return is_record(value) && typeof value.axis_id === 'string' && is_number(value.position)
        && typeof value.homed === 'boolean';
}

/** Older recordings omit structured telemetry. Reject partial records before drawing. */
export function is_peripheral_view(value: unknown): value is PeripheralView {
    if (!is_record(value) || typeof value.kind !== 'string' || typeof value.peripheral_id !== 'string'
        || typeof value.detail !== 'string' || typeof value.is_on !== 'boolean' || !is_number(value.value)) return false;
    const { heater, spindle } = value;
    if (heater != null && (value.kind !== 'heater' || !is_record(heater)
        || !(heater.actual_c === null || is_number(heater.actual_c))
        || !(heater.target_c === null || is_number(heater.target_c)))) return false;
    return spindle == null || (value.kind === 'spindle' && is_record(spindle) && is_number(spindle.target_rpm)
        && typeof spindle.clockwise === 'boolean' && typeof spindle.cutting_ready === 'boolean');
}

/** The machine part of a snapshot. */
function is_machine_state_view(value: unknown): value is MachineStateView {
    if (!is_record(value) || !is_array_of(value.axes, is_axis_view) || !is_array_of(value.joint_values, is_number)) {
        return false;
    }
    const tool = value.tool;
    return is_record(tool) && is_vec3(tool.tip_mm) && is_array_of(value.peripherals, is_peripheral_view) && Array.isArray(value.endstops)
        && Array.isArray(value.probes) && typeof value.pose_valid === 'boolean';
}

/** A full snapshot (`GET /sessions/:id/state` and the `machine_state` WebSocket message). */
export function is_snapshot(value: unknown): value is Snapshot {
    if (!is_record(value) || !is_uint(value.snapshot_id) || !is_uint(value.sim_time_us)) {
        return false;
    }
    const session = value.session;
    if (!is_record(session) || typeof session.state !== 'string' || typeof session.is_paused !== 'boolean') {
        return false;
    }
    const has_valid_workpiece = value.workpiece === undefined || value.workpiece === null
        || is_workpiece_summary(value.workpiece);
    return (value.machine === null || is_machine_state_view(value.machine)) && is_array_of(value.warnings, is_session_warning)
        && is_uint(value.warning_history_cursor)
        && has_valid_workpiece
        && (value.resolution == null || is_resolution_stats(value.resolution));
}

/** An array of strings. */
function is_string_array(value: unknown): value is string[] {
    return is_array_of(value, (item): item is string => typeof item === 'string');
}

/** A workpiece summary (snapshot field and `GET /sessions/:id/workpieces`). */
export function is_workpiece_summary(value: unknown): value is WorkpieceSummary {
    return is_record(value) && typeof value.id === 'string' && is_number(value.full_pitch_mm)
        && is_vec3(value.bounds_min_mm) && is_vec3(value.bounds_max_mm) && is_uint(value.epoch)
        && is_uint(value.version) && is_uint(value.memory_bytes) && is_uint(value.tile_count_allocated)
        && is_number(value.volume_mm3) && is_number(value.removed_mm3) && typeof value.name === 'string'
        && is_string_array(value.materials_present);
}

/** A page of workpieces. */
export function is_workpiece_page(value: unknown): value is ListPage<WorkpieceSummary> {
    return is_record(value) && is_array_of(value.items, is_workpiece_summary);
}

/** `GET /materials`. */
export function is_material_page(value: unknown): value is ListPage<MaterialView> {
    return is_record(value) && is_array_of(value.items, (item: unknown): item is MaterialView =>
        is_record(item) && is_number(item.material_index) && Array.isArray(item.color_srgb) && item.color_srgb.every(is_number));
}

/** One journal entry. */
export function is_workpiece_change_entry(value: unknown): value is WorkpieceChangeEntry {
    return is_record(value) && is_uint(value.version) && typeof value.kind === 'string'
        && is_string_array(value.tiles);
}

/** `GET .../journal`. */
export function is_workpiece_journal(value: unknown): value is WorkpieceJournal {
    return is_record(value) && is_uint(value.epoch) && is_uint(value.version) && typeof value.is_complete === 'boolean'
        && is_array_of(value.changes, is_workpiece_change_entry);
}

/** One entry of the tile list. */
function is_tile_list_item(value: unknown): value is TileListItem {
    return is_record(value) && typeof value.tile === 'string' && is_uint(value.version);
}

/** `GET .../tiles`. */
export function is_tile_list(value: unknown): value is TileList {
    return is_record(value) && is_uint(value.epoch) && is_uint(value.version) && is_array_of(value.items, is_tile_list_item);
}

/** `POST /workpieces/estimate`. */
export function is_workpiece_estimate(value: unknown): value is WorkpieceEstimate {
    return is_record(value) && is_number(value.cells) && is_number(value.rays_total)
        && is_number(value.full_resolution_bytes) && is_number(value.optimized_estimate_bytes)
        && typeof value.fits_budget_full === 'boolean' && is_string_array(value.warnings)
        && is_number(value.suggested_pitch_mm);
}

/** Finite tool tip coordinates and a supported segment state. */
function is_tool_path_point(value: unknown): value is ToolPathPoint {
    return is_record(value) && is_number(value.sim_time_us) && value.sim_time_us >= 0
        && is_vec3(value.position_mm) && typeof value.state === 'string'
        && ['rapid', 'cutting', 'extruding', 'laser_on', 'probing', 'other'].includes(value.state);
}

/** Decimated motion samples from a session. */
export function is_tool_path(value: unknown): value is ToolPath {
    return is_record(value) && is_array_of(value.points, is_tool_path_point);
}

/** One session. */
export function is_session_view(value: unknown): value is SessionView {
    return is_record(value) && typeof value.id === 'string' && typeof value.machine_id === 'string'
        && typeof value.state === 'string';
}

/** A page of sessions. */
export function is_session_page(value: unknown): value is ListPage<SessionView> {
    return is_record(value) && is_array_of(value.items, is_session_view);
}

/** A built-in machine template. */
export function is_template_summary(value: unknown): value is TemplateSummary {
    return is_record(value) && typeof value.template_id === 'string' && typeof value.name === 'string'
        && typeof value.description === 'string' && typeof value.kinematics === 'string'
        && Array.isArray(value.axes) && Array.isArray(value.processes) && Array.isArray(value.tags)
        && typeof value.is_user === 'boolean';
}

/** Template page. */
export function is_template_page(value: unknown): value is ListPage<TemplateSummary> {
    return is_record(value) && is_array_of(value.items, is_template_summary);
}

/** One saved machine. */
export function is_machine_summary(value: unknown): value is MachineSummary {
    return is_record(value) && typeof value.id === 'string' && typeof value.name === 'string'
        && typeof value.kinematics === 'string' && is_array_of(value.board_ids, is_text)
        && is_array_of(value.family_tags, is_text) && is_number(value.axis_count) && is_number(value.revision)
        && typeof value.updated_at === 'string';
}

/** Page of saved machines. */
export function is_machine_footprint(value: unknown): value is MachineFootprint {
    return is_record(value) && Array.isArray(value.size_mm) && value.size_mm.length === 3 && value.size_mm.every(size => typeof size === 'number');
}

export function is_machine_summary_page(value: unknown): value is ListPage<MachineSummary> {
    return is_record(value) && is_array_of(value.items, is_machine_summary);
}

/** One definition finding. */
function is_definition_finding(value: unknown): value is DefinitionFinding {
    return is_record(value) && typeof value.code === 'string' && typeof value.severity === 'string'
        && typeof value.path === 'string' && typeof value.message === 'string';
}

/** One compatibility finding. */
export function is_finding(value: unknown): value is Finding {
    return is_record(value) && typeof value.finding_id === 'string' && typeof value.code === 'string'
        && typeof value.severity === 'string' && typeof value.message === 'string' && is_record(value.subject)
        && Array.isArray(value.suggestions);
}

/** The reachable radius of a delta over its height. */
export function is_workspace_profile(value: unknown): value is WorkspaceProfile {
    return is_record(value) && is_array_of(value.samples, (item: unknown): item is WorkspaceProfile['samples'][number] =>
        is_record(item) && typeof item.z_mm === 'number' && typeof item.radius_mm === 'number');
}

/** A proposed tool-changer layout. */
export function is_slot_layout(value: unknown): value is SlotLayout {
    return is_record(value) && Array.isArray(value.warnings) && Array.isArray(value.slots)
        && value.slots.every((item: unknown) => is_record(item) && Array.isArray(item.position_mm) && item.position_mm.length === 3);
}

/** `GET /boards`, as far as the builder reads it: which board belongs to which machine. */
export function is_board_list(value: unknown): value is ListPage<{ definition: { board_id: string; machine_id: string } }> {
    return is_record(value) && is_array_of(value.items, (item: unknown): item is { definition: { board_id: string; machine_id: string } } =>
        is_record(item) && is_record(item.definition) && typeof item.definition.board_id === 'string'
        && typeof item.definition.machine_id === 'string');
}

/** The result of checking a definition. */
export function is_validation_report(value: unknown): value is ValidationReport {
    if (!is_record(value) || !is_array_of(value.errors, is_definition_finding)
        || !is_array_of(value.warnings, is_definition_finding)) {
        return false;
    }
    const compatibility = value.compatibility;
    return compatibility === null
        || (is_record(compatibility) && is_array_of(compatibility.findings, is_finding) && is_record(compatibility.summary));
}

/** A string. */
function is_text(value: unknown): value is string {
    return typeof value === 'string';
}

/** Playback state. */
export function is_playback_state(value: unknown): value is PlaybackState {
    return is_record(value) && (value.mode === 'live' || value.mode === 'replay')
        && typeof value.is_paused === 'boolean' && (value.speed === 'max' || is_number(value.speed))
        && typeof value.speed_capped === 'boolean' && is_number(value.sim_time_us)
        && is_number(value.max_sim_time_us) && is_number(value.wall_to_sim_ratio)
        && typeof value.can_step === 'boolean' && typeof value.can_seek === 'boolean';
}

/** Histogram counts and positions used to draw the timeline. */
export function is_playback_density(value: unknown): value is PlaybackDensity {
    return is_record(value) && is_number(value.from_us) && is_number(value.to_us)
        && is_number(value.bin_us) && value.bin_us > 0 && Array.isArray(value.bins)
        && value.bins.every(bin => is_record(bin) && is_number(bin.steps) && is_number(bin.records))
        && Array.isArray(value.markers) && value.markers.every(marker => is_record(marker)
            && (marker.kind === 'warning' || marker.kind === 'probe' || marker.kind === 'tool_change'
                || marker.kind === 'board_restart' || marker.kind === 'held')
            && is_number(marker.sim_time_us) && is_text(marker.ref)
            && (marker.label === undefined || is_text(marker.label))
            && (marker.wall_duration_us === undefined || (is_number(marker.wall_duration_us) && marker.wall_duration_us >= 0))
            && (marker.is_truncated === undefined || typeof marker.is_truncated === 'boolean')
            && (marker.until_us === undefined || is_number(marker.until_us)));
}

/** `202 Accepted` body of a command. */
export function is_command_accepted(value: unknown): value is CommandAccepted {
    return is_record(value) && typeof value.session_id === 'string' && typeof value.command === 'string';
}

/** A transform. */
function is_transform(value: unknown): boolean {
    return is_record(value) && is_vec3(value.translation) && is_vec3(value.rotation_euler_deg);
}

/** One link of the kinematic tree. */
function is_link_definition(value: unknown): value is LinkDefinition {
    return is_record(value) && typeof value.link_id === 'string' && is_transform(value.origin)
        && Array.isArray(value.visual);
}

/** One joint of the kinematic tree. */
function is_joint_definition(value: unknown): value is JointDefinition {
    return is_record(value) && typeof value.joint_id === 'string' && typeof value.parent_link === 'string'
        && typeof value.kind === 'string' && is_vec3(value.axis_in_parent);
}

/** `GET /machines/:id` (the UI reads the kinematic tree and the axes). */
export function is_machine_definition(value: unknown): value is MachineDefinition {
    return is_record(value) && typeof value.machine_id === 'string' && Array.isArray(value.axes)
        && is_kinematic_tree(value.tree);
}

/** A renderable tree from an ordinary definition or a partial wizard design. */
export function is_kinematic_tree(value: unknown): value is KinematicTreeDefinition {
    return is_record(value) && typeof value.root === 'string' && is_array_of(value.links, is_link_definition)
        && is_array_of(value.joints, is_joint_definition);
}

/** Any message the server sends on the WebSocket. */
export function is_server_message(value: unknown): value is ServerMessage {
    if (!is_record(value) || typeof value.type !== 'string') {
        return false;
    }
    if (Object.hasOwn(CONTROL_GUARDS, value.type)) return CONTROL_GUARDS[value.type as keyof typeof CONTROL_GUARDS](value);
    return typeof value.subscription_id === 'string' && is_uint(value.seq) && value.seq > 0
        && Object.hasOwn(TOPIC_GUARDS, value.type) && TOPIC_GUARDS[value.type as keyof typeof TOPIC_GUARDS](value);
}

type ControlTag = Exclude<ServerMessage, { seq: number }>['type'];
type TopicTag = Extract<ServerMessage, { seq: number }>['type'];
type MessageGuard = (value: Record<string, unknown>) => boolean;

const SESSION_STATES = {
    starting: true, waiting_for_board: true, running: true, held: true, board_restarting: true,
    recovering: true, failed: true, finished: true,
} satisfies Record<SessionState, true>;

const CONTROL_GUARDS = {
    welcome: value => typeof value.connection_id === 'string' && is_uint(value.api_version) && typeof value.server_time === 'string',
    subscribed: value => typeof value.id === 'string' && typeof value.subscription_id === 'string',
    error: value => (value.id === null || typeof value.id === 'string') && is_api_error_body(value.error),
    pong: value => is_number(value.t),
} satisfies Record<ControlTag, MessageGuard>;

const TOPIC_GUARDS = {
    machine_state: value => is_snapshot(value.snapshot),
    warning: value => is_session_warning(value.warning),
    probe_result: value => is_probe_result(value.result),
    input_state: value => is_array_of(value.inputs, is_driven_input),
    input_gap: value => value.dropped === null || (is_uint(value.dropped) && value.dropped > 0),
    session_state: value => typeof value.session_id === 'string' && typeof value.state === 'string'
        && Object.hasOwn(SESSION_STATES, value.state),
    workpiece_changes: value => typeof value.session_id === 'string' && typeof value.workpiece_id === 'string'
        && is_uint(value.epoch) && is_array_of(value.changes, is_workpiece_change_entry),
    board_status: value => is_record(value.board) && is_record(value.board.status) && is_record(value.board.definition)
        && typeof value.board.definition.board_id === 'string' && typeof value.board.is_lan_exposed === 'boolean',
    process_status: value => is_process_status(value.process),
    workshop_changed: value => typeof value.workshop_id === 'string' && is_uint(value.revision),
    board_log: value => typeof value.board_id === 'string' && (value.dropped_before_seq === null || is_uint(value.dropped_before_seq))
        && is_array_of(value.lines, is_firmware_log_line),
    board_files_changed: value => typeof value.board_id === 'string' && (value.hash === null || typeof value.hash === 'string')
        && typeof value.file === 'string' && typeof value.restart_pending === 'boolean',
    compatibility_updated: value => typeof value.machine_id === 'string',
    job_progress: value => is_job_view(value.job),
    resolution: value => typeof value.session_id === 'string'
        && is_flow_status(value.flow) && (value.stats === null || is_resolution_stats(value.stats)),
} satisfies Record<TopicTag, MessageGuard>;

/** Guard of `FirmwareLogLine`. */
export function is_firmware_log_line(value: unknown): value is FirmwareLogLine {
    return is_record(value) && is_uint(value.seq) && typeof value.at === 'string'
        && typeof value.text === 'string' && typeof value.stream === 'string' && typeof value.is_truncated === 'boolean';
}

/** One supervised process as published over HTTP and the socket. */
export function is_process_status(value: unknown): value is ProcessStatus {
    return is_record(value) && typeof value.process_id === 'string'
        && typeof value.kind === 'string' && ['main', 'firmware', 'simulator', 'renderer'].includes(value.kind)
        && typeof value.state === 'string' && ['starting', 'running', 'restarting', 'stopped', 'crashed', 'failed'].includes(value.state)
        && (value.subject === null || typeof value.subject === 'string') && (value.pid === null || is_uint(value.pid))
        && (value.started_at === null || typeof value.started_at === 'string')
        && (value.last_exit === null || typeof value.last_exit === 'string')
        && is_uint(value.restarts) && is_uint(value.rss_bytes) && is_number(value.cpu_percent);
}

/** Guard of `FlowStatus` (the fields the UI reads). */
export function is_flow_status(value: unknown): value is FlowStatus {
    return is_record(value) && is_record(value.flow) && typeof value.flow.state === 'string'
        && is_number(value.flow.window_us) && Array.isArray(value.suggestions) && is_number(value.backlog_ms)
        && typeof value.resume_automatically === 'boolean';
}

/** Guard of `ResolutionStats`. */
export function is_resolution_stats(value: unknown): value is ResolutionStats {
    return is_record(value) && typeof value.workpiece_id === 'string' && is_record(value.policy)
        && typeof value.policy.mode === 'string' && is_record(value.level_histogram) && is_number(value.memory_bytes)
        && is_number(value.budget_bytes) && Array.isArray(value.cells) && Array.isArray(value.pins)
        && is_flow_status(value.flow)
        && (value.precision_window == null || is_precision_window(value.precision_window));
}

/** Guard of the committed probe display window. */
function is_precision_window(value: unknown): value is PrecisionWindowView {
    return is_record(value) && is_vec3(value.bounds_min_mm) && is_vec3(value.bounds_max_mm)
        && is_number(value.level) && is_number(value.pitch_mm) && is_number(value.ray_capacity)
        && is_number(value.tile_bytes) && is_string_array(value.replaced_tiles)
        && (value.regions == null || (Array.isArray(value.regions) && value.regions.every(region =>
            is_record(region) && is_vec3(region.bounds_min_mm) && is_vec3(region.bounds_max_mm)
                && is_number(region.level))));
}

/** Guard of `PinView`. */
export function is_pin_view(value: unknown): value is PinView {
    return is_record(value) && typeof value.pin_id === 'string' && Array.isArray(value.min) && Array.isArray(value.max)
        && is_number(value.level);
}

/** Guard of `JobView`. */
export function is_job_view(value: unknown): value is JobView {
    return is_record(value) && typeof value.job_id === 'string' && typeof value.kind === 'string'
        && typeof value.session_id === 'string' && (value.board_id === null || typeof value.board_id === 'string')
        && (value.state === 'running' || value.state === 'done' || value.state === 'failed' || value.state === 'cancelled')
        && typeof value.message === 'string' && is_number(value.progress) && value.progress >= 0 && value.progress <= 1;
}


export function is_driven_input(value: unknown): value is DrivenInput {
    return is_record(value) && typeof value.board_id === 'string' && typeof value.pin === 'string'
        && typeof value.role === 'string'
        && (value.source === 'firmware' ? value.level === null
            : (value.source === 'model' || value.source === 'user') && (value.level === 0 || value.level === 1))
        && typeof value.since_sim_time_us === 'number' && Number.isSafeInteger(value.since_sim_time_us);
}

export function is_probe_pacing(value: unknown): value is ProbePacing {
    return value === 'lockstep' || value === 'lookahead';
}

function is_probe_timing(value: unknown): value is ProbeTiming {
    return is_record(value) && is_probe_pacing(value.pacing_mode)
        && is_number(value.applied_from_us) && is_number(value.applied_until_us)
        && is_number(value.lateness_us) && (value.error_mm === null || is_number(value.error_mm))
        && (value.error_budget_mm === null || is_number(value.error_budget_mm));
}

function is_probe_result(value: unknown): value is ProbeResult {
    return is_record(value) && is_number(value.index) && is_number(value.sim_time_us)
        && is_vec3(value.position_mm) && typeof value.is_contact === 'boolean'
        && (value.source === 'probe' || value.source === 'endstop' || value.source === 'tool_setter')
        && typeof value.probe_id === 'string'
        && (value.expected_surface_mm === null || is_number(value.expected_surface_mm))
        && (value.deviation_mm === null || is_number(value.deviation_mm))
        && (value.body_id === null || typeof value.body_id === 'string')
        && (value.normal == null || is_vec3(value.normal))
        && (value.sensor_position_mm == null || is_vec3(value.sensor_position_mm))
        && (value.display_normal == null || is_vec3(value.display_normal))
        && (value.material == null || typeof value.material === 'string')
        && (value.effective_resolution_um == null || is_number(value.effective_resolution_um))
        && (value.contact_tolerance_um == null || is_number(value.contact_tolerance_um))
        && (value.tool_length == null || (is_record(value.tool_length)
            && typeof value.tool_length.tool_id === 'string' && is_number(value.tool_length.length_mm)))
        && (value.timing === null || is_probe_timing(value.timing));
}

export function is_probe_summary(value: unknown): value is ProbeSummary {
    if (!is_record(value)) return false;
    const { grid, edge } = value;
    return (grid === null || (is_record(grid) && is_number(grid.count) && is_number(grid.min_z_mm)
            && is_number(grid.max_z_mm) && is_number(grid.slope_x) && is_number(grid.slope_y)
            && is_number(grid.z_at_origin_mm) && is_number(grid.flatness_mm)))
        && (edge === null || (is_record(edge) && is_number(edge.first_index) && is_number(edge.second_index)
            && is_number(edge.separation_mm) && Array.isArray(edge.centre_mm) && edge.centre_mm.length === 3
            && edge.centre_mm.every(is_number)));
}

export function is_probe_results(value: unknown): value is ProbeResults {
    return is_record(value) && is_probe_pacing(value.pacing_mode) && is_array_of(value.items, is_probe_result);
}
