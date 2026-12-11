// Ours
import type { ServiceError } from '../services/result';

/** Warning codes of the workshop (plan 23 section 23.7) that the browser raises itself. */
export const WKS_MISSING_DEFINITION = 'WKS_MISSING_DEFINITION';
/** A part's saved shape could not be put back. */
export const WKS_RESTORE_FAILED = 'WKS_RESTORE_FAILED';

/** A failure to switch a machine on: when the board or its definition is not there any more it gets the stable code and the way out. */
export function power_failure(error: ServiceError, machine_name: string): ServiceError {
    if (error.code !== 'board_not_found' && error.code !== 'machine_not_found' && error.code !== 'not_found') return error;
    return { ...error, message: `${WKS_MISSING_DEFINITION}: the machine or board of ${machine_name} no longer exists. Remove it from the workshop and order it again.` };
}

/** A failure to put a saved part shape back, with the stable code. */
export function restore_failure(error: ServiceError, part_name: string): ServiceError {
    return { ...error, message: `${WKS_RESTORE_FAILED}: ${part_name} could not be restored from its saved shape (${error.message.trim() === '' ? error.code : error.message}).` };
}
