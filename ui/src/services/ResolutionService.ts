// Ours
import type {
    FlowStatus,
    JobView,
    PinRequest,
    PinView,
    ResolutionPolicyPatch,
    ResolutionStats,
} from '@shared-types/generated';
import type { ApiService } from './ApiService';
import { is_flow_status, is_job_view, is_pin_view, is_resolution_stats } from './guards';
import type { ServiceResult } from './result';

/** Percent-encodes one path segment. */
function segment(value: string): string {
    return encodeURIComponent(value);
}

/** Accepts any body (202 answers without a contract body). */
function is_anything(_value: unknown): _value is unknown {
    return true;
}

/**
 * Typed access to the adaptive-resolution routes (spec 06 6.14.3, plan 12 AR-18): statistics and policy, pins,
 * level requests, resample jobs and the flow commands. Components reach it through the `resolution` store.
 */
export class ResolutionService {
    private readonly api: ApiService;

    /** Creates the service over the shared HTTP client. */
    public constructor(api: ApiService) {
        this.api = api;
    }

    /** Path of one workpiece. */
    private base(session_id: string, workpiece_id: string): string {
        return `/sessions/${segment(session_id)}/workpieces/${segment(workpiece_id)}`;
    }

    /** `GET .../resolution`. */
    public get_stats(session_id: string, workpiece_id: string, signal?: AbortSignal): Promise<ServiceResult<ResolutionStats>> {
        return this.api.request({ method: 'GET', path: `${this.base(session_id, workpiece_id)}/resolution`, guard: is_resolution_stats, signal });
    }

    /** `PUT .../resolution`: partial policy update (mode, budget, quality, ...). */
    public set_policy(session_id: string, workpiece_id: string, patch: ResolutionPolicyPatch): Promise<ServiceResult<ResolutionStats>> {
        return this.api.request({
            method: 'PUT', path: `${this.base(session_id, workpiece_id)}/resolution`, guard: is_resolution_stats, body: patch,
        });
    }

    /** `POST .../pins`: keep a region fine. */
    public pin_region(session_id: string, workpiece_id: string, request: PinRequest): Promise<ServiceResult<PinView>> {
        return this.api.request({ method: 'POST', path: `${this.base(session_id, workpiece_id)}/pins`, guard: is_pin_view, body: request });
    }

    /** `DELETE .../pins/:pin_id`. */
    public unpin_region(session_id: string, workpiece_id: string, pin_id: string): Promise<ServiceResult<void>> {
        return this.api.request({
            method: 'DELETE',
            path: `${this.base(session_id, workpiece_id)}/pins/${segment(pin_id)}`,
            guard: (value: unknown): value is void => value === undefined,
            is_empty_allowed: true,
        });
    }

    /** `POST .../request_level`: "inspect here" for `ttl_ms`. */
    public request_level(session_id: string, workpiece_id: string, request: PinRequest, ttl_ms: number): Promise<ServiceResult<unknown>> {
        return this.api.request({
            method: 'POST', path: `${this.base(session_id, workpiece_id)}/request_level`, guard: is_anything, body: { ...request, ttl_ms },
        });
    }

    /** `POST .../resample`: rebuild at a new pitch. */
    public resample(session_id: string, workpiece_id: string, pitch_mm: number): Promise<ServiceResult<JobView>> {
        return this.api.request({ method: 'POST', path: `${this.base(session_id, workpiece_id)}/resample`, guard: is_job_view, body: { pitch_mm } });
    }

    /** `POST /sessions/:id/flow` `resume_now`. */
    public resume_now(session_id: string): Promise<ServiceResult<FlowStatus>> {
        return this.api.request({ method: 'POST', path: `/sessions/${segment(session_id)}/flow`, guard: is_flow_status, body: { action: 'resume_now' } });
    }

    /** `POST /sessions/:id/flow` `set_resume_automatically`. */
    public set_resume_automatically(session_id: string, on: boolean): Promise<ServiceResult<FlowStatus>> {
        return this.api.request({
            method: 'POST', path: `/sessions/${segment(session_id)}/flow`, guard: is_flow_status, body: { action: 'set_resume_automatically', on },
        });
    }
}
