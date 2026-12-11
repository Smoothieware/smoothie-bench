// External
import type { ListPage, RecordingDetails, RecordingSummary, SessionRecording } from '@shared-types/generated';

// Ours
import { is_array_of, is_record } from './guards';

/** One row of the library. */
export function is_recording_summary(value: unknown): value is RecordingSummary {
    return is_record(value) && typeof value.id === 'string' && typeof value.created_at === 'string' && typeof value.duration_us === 'number'
        && typeof value.records === 'number' && typeof value.bytes === 'number' && typeof value.machine_id === 'string'
        && Array.isArray(value.board_ids) && typeof value.is_truncated === 'boolean' && typeof value.is_lossy === 'boolean';
}

/** The library. */
export function is_recording_page(value: unknown): value is ListPage<RecordingSummary> {
    return is_record(value) && is_array_of(value.items, is_recording_summary);
}

/** One recording's header, card files and markers. */
export function is_recording_details(value: unknown): value is RecordingDetails {
    return is_record(value) && is_recording_summary(value.summary) && typeof value.bench_version === 'string'
        && is_array_of(value.generations, is_record) && Array.isArray(value.markers);
}

/** Whether a session records. */
export function is_session_recording(value: unknown): value is SessionRecording {
    return is_record(value) && typeof value.is_active === 'boolean' && (value.status === null || is_record(value.status));
}
