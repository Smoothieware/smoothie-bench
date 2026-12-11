/** Error codes the services produce themselves (the server's own codes pass through unchanged). */
export const CLIENT_ERROR_CODES = {
    network_unreachable: 'network_unreachable',
    response_schema_mismatch: 'response_schema_mismatch',
    api_version_mismatch: 'api_version_mismatch',
    aborted: 'aborted',
    invalid_request: 'invalid_request',
} as const;

/** One failure of a service call, mapped from a network error, an HTTP error body or a validation failure. */
export interface ServiceError {
    /** Stable code: a server `ApiErrorBody.code` or one of `CLIENT_ERROR_CODES`. */
    code: string;
    /** Human-readable explanation. */
    message: string;
    /** Server details or validation context. */
    details?: unknown;
    /** Whether repeating the same call may succeed. */
    is_retryable: boolean;
    /** HTTP status when a response arrived. */
    http_status?: number;
}

/** A successful service result. */
export interface ServiceOk<T> {
    /** Discriminant. */
    is_ok: true;
    /** The validated value. */
    value: T;
}

/** A failed service result. */
export interface ServiceFailure {
    /** Discriminant. */
    is_ok: false;
    /** What went wrong. */
    error: ServiceError;
}

/** Structured result of every service call: services never throw for flow control. */
export type ServiceResult<T> = ServiceOk<T> | ServiceFailure;

/** Wraps a value as a successful result. */
export function ok<T>(value: T): ServiceOk<T> {
    return { is_ok: true, value };
}

/** Wraps an error as a failed result. */
export function fail(error: ServiceError): ServiceFailure {
    return { is_ok: false, error };
}
