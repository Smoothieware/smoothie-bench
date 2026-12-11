// Ours
import type {
    CommandAccepted,
    DrivenInputs,
    ForceInputRequest,
    HealthResponse,
    ListPage,
    MachineDefinition,
    PlaybackDensity,
    PlaybackRequest,
    PlaybackState,
    ProbePacing,
    ProbeResults, ProbeSummary,
    ResetRequest,
    SessionView,
    Snapshot,
    TemplateSummary,
    ToolPath,
    WarningJournal,
} from '@shared-types/generated';
import {
    is_api_error_body,
    is_array_of,
    is_record,
    is_command_accepted,
    is_driven_input,
    is_health_response,
    is_machine_definition,
    is_playback_density,
    is_playback_state,
    is_probe_pacing,
    is_probe_results,
    is_probe_summary,
    is_session_page,
    is_session_view,
    is_snapshot,
    is_template_page,
    is_tool_path,
    is_warning_journal,
} from './guards';
import { CLIENT_ERROR_CODES, fail, ok } from './result';
import type { ServiceError, ServiceResult } from './result';
import type { DiagnosticsService } from './diagnostics_service';

/** API version this UI speaks (`X-Bench-Api-Version`, spec 06). */
export const API_VERSION = 1;

/** Delays between GET retries in milliseconds (spec 07: 200, 600, 1800). POST is never retried. */
export const GET_RETRY_DELAYS_MS: readonly number[] = [200, 600, 1800];

/** HTTP statuses worth retrying for idempotent requests. */
const RETRYABLE_STATUSES: ReadonlySet<number> = new Set([502, 503, 504]);

/** The `fetch` signature the service needs (injectable for tests). */
export type FetchImpl = (input: string, init?: RequestInit) => Promise<Response>;

/** Construction options of `ApiService`. */
export interface ApiServiceOptions {
    /** Prefix of every route, normally `/api/v1`. */
    base_url: string;
    /** `fetch` implementation. */
    fetch_impl: FetchImpl;
    /** Sleep used between retries (tests pass an instant one). */
    sleep?: (ms: number) => Promise<void>;
    diagnostics?: DiagnosticsService;
}

/** Options of one request. */
export interface RequestOptions<T> {
    /** HTTP method. */
    method: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';
    /** Path below the base URL. */
    path: string;
    /** Validates the parsed JSON body. */
    guard: (value: unknown) => value is T;
    /** JSON request body; a multipart form or a file is sent as it is. */
    body?: unknown;
    /** Cancels the request. */
    signal?: AbortSignal;
    /** When true, `204 No Content` is a success carrying `undefined` (the guard is not run). */
    is_empty_allowed?: boolean;
    /** Extra request headers (for example `If-Match`). */
    headers?: Record<string, string>;
    /** Sees the response headers of a successful answer. */
    on_headers?: (headers: Headers) => void;
    /** The discovery response identifies even an incompatible API version. */
    is_version_discovery?: boolean;
}

/** The body of a binary download with its validator. */
export interface BinaryBody {
    /** The bytes. */
    bytes: ArrayBuffer;
    /** `ETag` header, when sent. */
    etag: string | null;
    /** `Content-Type` header, when sent (a multipart answer carries its boundary there). */
    content_type?: string | null;
}

/** Waits `ms` milliseconds. */
function default_sleep(ms: number): Promise<void> {
    return new Promise(resolve => setTimeout(resolve, ms));
}

/** Percent-encodes one path segment. */
function segment(value: string): string {
    return encodeURIComponent(value);
}

/** Typed access to the smoothie-bench HTTP API. Components never call the API directly; they use stores that use this. */
export class ApiService {
    private readonly base_url: string;
    private readonly fetch_impl: FetchImpl;
    private readonly sleep: (ms: number) => Promise<void>;
    private readonly diagnostics: DiagnosticsService | undefined;

    /** Creates the service. */
    public constructor(options: ApiServiceOptions) {
        this.base_url = options.base_url.replace(/\/$/, '');
        this.diagnostics = options.diagnostics;
        this.fetch_impl = options.diagnostics?.observe_http(options.fetch_impl) ?? options.fetch_impl;
        this.sleep = options.sleep ?? default_sleep;
    }

    /** `GET /health`. */
    public get_health(signal?: AbortSignal): Promise<ServiceResult<HealthResponse>> {
        return this.request({ method: 'GET', path: '/health', guard: is_health_response, signal });
    }

    /** Reads the bench's text metrics for its developer diagnostics. */
    public async get_metrics(signal: AbortSignal): Promise<ServiceResult<string>> {
        try {
            const response = await this.fetch_impl(`${this.base_url}/metrics`, {
                method: 'GET', headers: { Accept: 'text/plain' }, signal,
            });
            if (!response.ok) return fail(this.http_error(response.status, null));
            return ok(await response.text());
        } catch (error: unknown) {
            return fail({
                code: signal.aborted ? CLIENT_ERROR_CODES.aborted : CLIENT_ERROR_CODES.network_unreachable,
                message: String(error), is_retryable: !signal.aborted,
            });
        }
    }

    /** `GET /machines/templates`: the built-in machine templates. */
    public list_templates(signal?: AbortSignal): Promise<ServiceResult<ListPage<TemplateSummary>>> {
        return this.request({ method: 'GET', path: '/machines/templates', guard: is_template_page, signal });
    }

    /** `GET /sessions`. */
    public list_sessions(signal?: AbortSignal): Promise<ServiceResult<ListPage<SessionView>>> {
        return this.request({ method: 'GET', path: '/sessions', guard: is_session_page, signal });
    }

    /** `GET /sessions/:id`. */
    public get_session(session_id: string, signal?: AbortSignal): Promise<ServiceResult<SessionView>> {
        return this.request({ method: 'GET', path: `/sessions/${segment(session_id)}`, guard: is_session_view, signal });
    }

    /** Lists inputs owned by the live session. */
    public get_inputs(session_id: string, signal?: AbortSignal): Promise<ServiceResult<DrivenInputs>> {
        return this.request({
            method: 'GET', path: `/sessions/${segment(session_id)}/inputs`, signal,
            guard: (value): value is DrivenInputs => is_record(value) && is_array_of(value.items, is_driven_input),
        });
    }

    /** Pass null to return control to the model. */
    public set_input(
        session_id: string, board_id: string, pin: string, body: ForceInputRequest | null, signal?: AbortSignal,
    ): Promise<ServiceResult<undefined>> {
        return this.request({
            method: body === null ? 'DELETE' : 'PUT',
            path: `/sessions/${segment(session_id)}/inputs/${segment(board_id)}/${segment(pin)}`,
            body: body ?? undefined, signal, is_empty_allowed: true,
            guard: (value): value is undefined => value === undefined,
        });
    }

    /** Release the pin to its firmware-configured idle state. */
    public set_input_firmware_idle(
        session_id: string, board_id: string, pin: string, signal?: AbortSignal,
    ): Promise<ServiceResult<undefined>> {
        return this.request({
            method: 'PUT',
            path: `/sessions/${segment(session_id)}/inputs/${segment(board_id)}/${segment(pin)}/firmware_idle`,
            signal, is_empty_allowed: true,
            guard: (value): value is undefined => value === undefined,
        });
    }

    /** Retained probe measurements for a session. */
    public get_probe_results(session_id: string, signal?: AbortSignal): Promise<ServiceResult<ProbeResults>> {
        return this.request({
            method: 'GET', path: `/sessions/${segment(session_id)}/probe_results`, guard: is_probe_results, signal,
        });
    }

    /** Plane fit and edge-find analyses of the retained probe contacts. */
    public get_probe_summary(session_id: string, signal?: AbortSignal): Promise<ServiceResult<ProbeSummary>> {
        return this.request({
            method: 'GET', path: `/sessions/${segment(session_id)}/probe_results/summary`, guard: is_probe_summary, signal,
        });
    }

    /** Set the policy for subsequent live probe cycles. */
    public set_probe_pacing(session_id: string, body: ProbePacing, signal?: AbortSignal): Promise<ServiceResult<ProbePacing>> {
        return this.request({
            method: 'PUT', path: `/sessions/${segment(session_id)}/probe_pacing`, body, guard: is_probe_pacing, signal,
        });
    }

    /** Clear the measurement list. */
    public clear_probe_results(session_id: string, signal?: AbortSignal): Promise<ServiceResult<undefined>> {
        return this.request({
            method: 'DELETE', path: `/sessions/${segment(session_id)}/probe_results`, signal,
            is_empty_allowed: true, guard: (value): value is undefined => value === undefined,
        });
    }

    /** Direct download URL for retained probe measurements. */
    public probe_csv_url(session_id: string): string {
        return this.url_for(`/sessions/${segment(session_id)}/probe_results.csv`);
    }

    /** `GET /sessions/:id/state`: the latest snapshot. */
    public get_state(session_id: string, signal?: AbortSignal): Promise<ServiceResult<Snapshot>> {
        return this.request({ method: 'GET', path: `/sessions/${segment(session_id)}/state`, guard: is_snapshot, signal });
    }

    /** Reads one warning page for a session, replacing the cursor when its simulator was restarted. */
    public get_warning_history(options: {
        session_id: string; generation: number | null; from_index: number; signal: AbortSignal;
    }): Promise<ServiceResult<WarningJournal>> {
        const query = new URLSearchParams({ from_index: String(options.from_index) });
        if (options.generation !== null) query.set('generation', String(options.generation));
        return this.request({
            method: 'GET', path: `/sessions/${segment(options.session_id)}/warnings?${query}`,
            guard: is_warning_journal, signal: options.signal,
        });
    }

    /** The exact definition loaded by a live or replay simulator. */
    public get_session_definition(session_id: string, signal?: AbortSignal): Promise<ServiceResult<MachineDefinition>> {
        return this.request({
            method: 'GET', path: `/sessions/${segment(session_id)}/machine_definition`,
            guard: is_machine_definition, signal,
        });
    }

    /** Gets decimated machine-frame tool tip samples in an optional simulated-time range. */
    public get_path(options: {
        session_id: string; from_us?: number; to_us?: number; max_points?: number; signal?: AbortSignal;
    }): Promise<ServiceResult<ToolPath>> {
        const params = new URLSearchParams();
        for (const key of ['from_us', 'to_us', 'max_points'] as const) {
            const value = options[key];
            if (value !== undefined) params.set(key, String(value));
        }
        const query = params.size === 0 ? '' : `?${params}`;
        return this.request({
            method: 'GET', path: `/sessions/${segment(options.session_id)}/state/path${query}`,
            guard: is_tool_path, signal: options.signal,
        });
    }

    /** `GET /sessions/:id/playback`. */
    public get_playback(session_id: string, signal?: AbortSignal): Promise<ServiceResult<PlaybackState>> {
        return this.request({
            method: 'GET', path: `/sessions/${segment(session_id)}/playback`, guard: is_playback_state, signal,
        });
    }

    /** Timeline counts and event markers for the session's available range. */
    public get_playback_density(session_id: string, signal?: AbortSignal): Promise<ServiceResult<PlaybackDensity>> {
        return this.request({
            method: 'GET', path: `/sessions/${segment(session_id)}/playback/density`,
            guard: is_playback_density, signal,
        });
    }

    /** `POST /sessions/:id/playback`: pause, resume or change the speed; answers the new playback state. */
    public set_playback(session_id: string, request: PlaybackRequest): Promise<ServiceResult<PlaybackState>> {
        if (typeof request.speed === 'number' && !(Number.isFinite(request.speed) && request.speed > 0)) {
            return Promise.resolve(fail({
                code: CLIENT_ERROR_CODES.invalid_request, message: 'speed must be a positive number', is_retryable: false,
            }));
        }
        return this.request({
            method: 'POST', path: `/sessions/${segment(session_id)}/playback`, guard: is_playback_state, body: request,
        });
    }

    /** `POST /sessions/:id/reset`. */
    public reset(session_id: string, request: ResetRequest): Promise<ServiceResult<CommandAccepted>> {
        return this.request({
            method: 'POST', path: `/sessions/${segment(session_id)}/reset`, guard: is_command_accepted, body: request,
        });
    }

    /** `POST /sessions/:id/keep_workpiece`: answers the `ask` board restart policy. */
    public keep_workpiece(session_id: string): Promise<ServiceResult<CommandAccepted>> {
        return this.request({
            method: 'POST', path: `/sessions/${segment(session_id)}/keep_workpiece`, guard: is_command_accepted,
        });
    }

    /** `POST /sessions/:id/reload_definition`: load the saved machine revision when the session allows it. */
    public reload_definition(session_id: string, signal?: AbortSignal): Promise<ServiceResult<CommandAccepted>> {
        return this.request({
            method: 'POST', path: `/sessions/${segment(session_id)}/reload_definition`,
            guard: is_command_accepted, signal,
        });
    }

    /** `POST /sessions/:id/extruders/:extruder/spool`: a new spool, of the definition's length unless given. */
    public replace_spool(session_id: string, extruder_id: string, length_mm?: number): Promise<ServiceResult<CommandAccepted>> {
        return this.request({
            method: 'POST', path: `/sessions/${segment(session_id)}/extruders/${segment(extruder_id)}/spool`,
            guard: is_command_accepted, body: length_mm === undefined ? {} : { length_mm },
        });
    }

    /** `POST /sessions/:id/tool`: a hand tool change; null empties the spindle. */
    public load_tool(session_id: string, tool_id: string | null): Promise<ServiceResult<void>> {
        return this.request<void>({
            method: 'POST', path: `/sessions/${segment(session_id)}/tool`, body: { tool_id },
            guard: (_value: unknown): _value is void => true, is_empty_allowed: true,
        });
    }

    /** `GET /machines/:id`: the machine definition, including its kinematic tree. */
    public get_machine(machine_id: string, signal?: AbortSignal): Promise<ServiceResult<MachineDefinition>> {
        return this.request({ method: 'GET', path: `/machines/${segment(machine_id)}`, guard: is_machine_definition, signal });
    }

    /** Absolute-path URL of an API route (for plain links such as exports). */
    public url_for(path: string): string {
        return `${this.base_url}${path}`;
    }

    /** `GET` of a binary body (`application/octet-stream`), with the same retries and error mapping as JSON calls. */
    public async request_bytes(path: string, signal?: AbortSignal): Promise<ServiceResult<BinaryBody>> {
        let last: ServiceResult<BinaryBody> = fail({
            code: CLIENT_ERROR_CODES.network_unreachable, message: 'no attempt made', is_retryable: true,
        });
        for (let attempt = 0; attempt <= GET_RETRY_DELAYS_MS.length; attempt += 1) {
            if (attempt > 0) {
                await this.sleep(GET_RETRY_DELAYS_MS[attempt - 1] ?? 0);
            }
            last = await this.attempt_bytes(path, signal);
            if (last.is_ok || !last.error.is_retryable || signal?.aborted === true) {
                return last;
            }
        }
        return last;
    }

    /** POSTs JSON for a binary result. The request runs once, with the shared API error mapping. */
    public post_bytes(options: {
        path: string; body: unknown; accept: string; signal?: AbortSignal;
    }): Promise<ServiceResult<BinaryBody>> {
        return this.attempt_bytes(options.path, options.signal, {
            method: 'POST',
            headers: { Accept: options.accept, 'Content-Type': 'application/json' },
            body: JSON.stringify(options.body),
        });
    }

    /** One binary attempt. */
    private async attempt_bytes(
        path: string, signal?: AbortSignal,
        request: RequestInit = { method: 'GET', headers: { Accept: 'application/octet-stream' } },
    ): Promise<ServiceResult<BinaryBody>> {
        const url = `${this.base_url}${path}`;
        let response: Response;
        try {
            response = await this.fetch_impl(url, { ...request, signal });
        } catch (error: unknown) {
            if (signal?.aborted === true) {
                return fail({ code: CLIENT_ERROR_CODES.aborted, message: 'request aborted', is_retryable: false });
            }
            console.error(`Error in ApiService.ts:attempt_bytes, ${request.method} ${url} failed`, error);
            return fail({
                code: CLIENT_ERROR_CODES.network_unreachable,
                message: `cannot reach the smoothie-bench server (${String(error)})`,
                is_retryable: true,
            });
        }
        if (!response.ok) {
            let body: unknown;
            try {
                body = await response.json();
            } catch {
                body = undefined;
            }
            return fail(this.http_error(response.status, body));
        }
        try {
            return ok({ bytes: await response.arrayBuffer(), etag: response.headers.get('ETag'), content_type: response.headers.get('Content-Type') });
        } catch (error: unknown) {
            if (signal?.aborted === true) {
                return fail({ code: CLIENT_ERROR_CODES.aborted, message: 'request aborted', is_retryable: false });
            }
            return fail({
                code: CLIENT_ERROR_CODES.network_unreachable,
                message: `cannot read the smoothie-bench response (${String(error)})`,
                is_retryable: request.method === 'GET',
            });
        }
    }

    /** Runs one request with retries (GET only) and maps every failure to a `ServiceError`. */
    public async request<T>(options: RequestOptions<T>): Promise<ServiceResult<T>> {
        const attempts = options.method === 'GET' ? GET_RETRY_DELAYS_MS.length + 1 : 1;
        let last: ServiceResult<T> = fail({
            code: CLIENT_ERROR_CODES.network_unreachable, message: 'no attempt made', is_retryable: true,
        });
        for (let attempt = 0; attempt < attempts; attempt += 1) {
            if (attempt > 0) {
                await this.sleep(GET_RETRY_DELAYS_MS[attempt - 1] ?? 0);
            }
            last = await this.attempt(options);
            if (last.is_ok || !last.error.is_retryable || options.signal?.aborted === true) {
                return last;
            }
        }
        return last;
    }

    /** One HTTP attempt. */
    private async attempt<T>(options: RequestOptions<T>): Promise<ServiceResult<T>> {
        const url = `${this.base_url}${options.path}`;
        const headers: Record<string, string> = { Accept: 'application/json', ...options.headers };
        const form = options.body instanceof FormData || options.body instanceof Blob ? options.body : null;
        if (options.body !== undefined && form === null && headers['Content-Type'] === undefined) {
            headers['Content-Type'] = 'application/json';
        } else if (form instanceof Blob) {
            headers['Content-Type'] = 'application/octet-stream';
        }
        let response: Response;
        try {
            response = await this.fetch_impl(url, {
                method: options.method,
                headers,
                body: form ?? (options.body === undefined ? undefined : JSON.stringify(options.body)),
                signal: options.signal,
            });
        } catch (error: unknown) {
            if (options.signal?.aborted === true) {
                return fail({ code: CLIENT_ERROR_CODES.aborted, message: 'request aborted', is_retryable: false });
            }
            console.error(`Error in ApiService.ts:attempt, ${options.method} ${url} failed`, error);
            return fail({
                code: CLIENT_ERROR_CODES.network_unreachable,
                message: `cannot reach the smoothie-bench server (${String(error)})`,
                is_retryable: true,
            });
        }
        const version = response.headers.get('X-Bench-Api-Version');
        if (version !== null && version !== String(API_VERSION) && !options.is_version_discovery) {
            return fail({
                code: CLIENT_ERROR_CODES.api_version_mismatch,
                message: `server speaks API version ${version}, this UI speaks ${API_VERSION}`,
                is_retryable: false,
                http_status: response.status,
            });
        }
        if (response.ok) {
            options.on_headers?.(response.headers);
        }
        if (response.ok && response.status === 204 && options.is_empty_allowed === true) {
            return ok(undefined as T);
        }
        let body: unknown;
        try {
            body = await response.json();
        } catch {
            body = undefined;
        }
        if (!response.ok) {
            return fail(this.http_error(response.status, body));
        }
        if (!options.guard(body)) {
            this.diagnostics?.schema_mismatch();
            return fail({
                code: CLIENT_ERROR_CODES.response_schema_mismatch,
                message: `${options.method} ${options.path} returned a body that does not match the contract`,
                details: body,
                is_retryable: false,
                http_status: response.status,
            });
        }
        return ok(body);
    }

    /** Maps an HTTP error status and body. */
    private http_error(status: number, body: unknown): ServiceError {
        const is_retryable = RETRYABLE_STATUSES.has(status);
        if (is_api_error_body(body)) {
            return { code: body.code, message: body.message, details: body.details, is_retryable, http_status: status };
        }
        return { code: `http_${status}`, message: `HTTP ${status}`, is_retryable, http_status: status };
    }
}
