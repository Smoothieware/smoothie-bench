// External
import type { BoardView, FirmwareLogPage, FirmwareView, ListPage, PortValidation } from '@shared-types/generated';

// Ours
import { is_array_of, is_firmware_log_line, is_record } from './guards';

/** One board: its definition, its process state and its addresses. */
export function is_board_view(value: unknown): value is BoardView {
    if (!is_record(value) || !is_record(value.definition) || !is_record(value.status)) return false;
    return typeof value.definition.board_id === 'string' && typeof value.definition.machine_id === 'string'
        && typeof value.definition.name === 'string' && typeof value.status.state === 'string'
        && is_array_of(value.urls, (item: unknown): item is BoardView['urls'][number] =>
            is_record(item) && typeof item.name === 'string' && typeof item.url === 'string');
}

/** `GET /boards`. */
export function is_board_page(value: unknown): value is ListPage<BoardView> {
    return is_record(value) && is_array_of(value.items, is_board_view);
}

/** `GET /firmware`. */
export function is_firmware_view(value: unknown): value is FirmwareView {
    return is_record(value) && typeof value.state === 'string' && typeof value.matches_lock === 'boolean';
}

/** `GET /boards/{id}/firmware_log`. */
export function is_log_page(value: unknown): value is FirmwareLogPage {
    return is_record(value) && typeof value.dropped_before_seq === 'number'
        && Number.isSafeInteger(value.dropped_before_seq) && value.dropped_before_seq >= 0
        && is_array_of(value.items, is_firmware_log_line);
}

/** The check of a port map. */
export function is_port_validation(value: unknown): value is PortValidation {
    return is_record(value) && typeof value.is_ok === 'boolean' && is_array_of(value.issues, (item: unknown): item is PortValidation['issues'][number] =>
        is_record(item) && typeof item.code === 'string' && typeof item.message === 'string' && typeof item.severity === 'string');
}
