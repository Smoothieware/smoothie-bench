// External
import type { ListPage, ProcessStatus, ServerSettingsView, SetupStatus, VersionInfo } from '@shared-types/generated';

// Ours
import { is_array_of, is_process_status, is_record } from './guards';

/** The processes. */
export function is_process_page(value: unknown): value is ListPage<ProcessStatus> {
    return is_record(value) && is_array_of(value.items, is_process_status);
}

/** What the first run still needs. */
export function is_setup_status(value: unknown): value is SetupStatus {
    return is_record(value) && typeof value.is_first_run === 'boolean' && typeof value.machine_count === 'number'
        && typeof value.board_count === 'number' && typeof value.firmware_state === 'string' && typeof value.next_step === 'string';
}

/** The version and feature discovery response. */
export function is_version_info(value: unknown): value is VersionInfo {
    return is_record(value) && typeof value.product === 'string' && typeof value.server_version === 'string'
        && typeof value.api_version === 'number' && Number.isSafeInteger(value.api_version)
        && typeof value.is_api_lan_exposed === 'boolean'
        && is_record(value.build) && typeof value.build.profile === 'string'
        && (value.build.commit === null || typeof value.build.commit === 'string')
        && is_record(value.firmware) && typeof value.firmware.revision === 'string'
        && typeof value.firmware.matches_lock === 'boolean' && is_array_of(value.features, is_string)
        && is_record(value.gpu) && typeof value.gpu.available === 'boolean' && typeof value.gpu.software_fallback === 'boolean'
        && (value.gpu.adapter === null || typeof value.gpu.adapter === 'string')
        && (value.gpu.backend === null || typeof value.gpu.backend === 'string');
}

function is_string(value: unknown): value is string {
    return typeof value === 'string';
}

/** Effective settings and the source of each editable key. */
export function is_server_settings(value: unknown): value is ServerSettingsView {
    return is_record(value) && is_record(value.session) && typeof value.session.strict_compatibility === 'boolean'
        && typeof value.session.on_board_restart === 'string'
        && is_record(value.pace) && typeof value.pace.window_us === 'number'
        && is_record(value.resolution) && typeof value.resolution.default_mode === 'string'
        && is_record(value.workpiece) && typeof value.workpiece.default_pitch_mm === 'number'
        && is_record(value.recorder) && typeof value.recorder.auto_start === 'boolean'
        && is_record(value.boards) && typeof value.boards.emulation === 'string'
        && is_record(value.api) && typeof value.api.allow_shutdown_endpoint === 'boolean'
        && is_record(value.shutdown) && is_deadline_ms(value.shutdown.board_ms) && is_deadline_ms(value.shutdown.simulator_ms)
        && is_record(value.sources) && Object.values(value.sources).every(source => typeof source === 'string');
}

/** A positive millisecond count within the supervisor's wait range. */
function is_deadline_ms(value: unknown): value is number {
    return typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= 2147483647;
}

/** A page of addresses. */
export function is_address_page(value: unknown): value is ListPage<string> {
    return typeof value === 'object' && value !== null && Array.isArray((value as ListPage<string>).items)
        && (value as ListPage<string>).items.every(item => typeof item === 'string');
}
