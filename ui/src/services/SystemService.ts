// External
import type { BoardsDefaults, JobView, ListPage, PaceDefaults, ProcessStatus, RecorderDefaults, ResolutionDefaults, ServerSettingsView, SessionDefaults, SetupStatus, VersionInfo, WorkpieceDefaults } from '@shared-types/generated';

// Ours
import type { ApiService } from './ApiService';
import { is_array_of, is_job_view, is_record } from './guards';
import type { ServiceResult } from './result';
import { is_address_page, is_process_page, is_server_settings, is_setup_status, is_version_info } from './system_guards';

/** The bench itself: its processes and what the first run still needs. */
export class SystemService {
    /** @param api the HTTP client. */
    public constructor(private readonly api: ApiService) {}

    /** `GET /bind_addresses`. */
    public bind_addresses(): Promise<ServiceResult<ListPage<string>>> {
        return this.api.request({ method: 'GET', path: '/bind_addresses', guard: is_address_page });
    }

    /** `GET /setup_status`. */
    public setup_status(): Promise<ServiceResult<SetupStatus>> {
        return this.api.request({ method: 'GET', path: '/setup_status', guard: is_setup_status });
    }

    /** Whether the bench serves the staged smoothie-control web app under `/control/` (see `tools/stage_control.sh`). */
    public async is_control_app_staged(): Promise<boolean> {
        try {
            return (await fetch('/control/', { method: 'HEAD' })).ok;
        } catch {
            return false;
        }
    }

    /** Version and network exposure reported by the running bench. */
    public version(signal?: AbortSignal): Promise<ServiceResult<VersionInfo>> {
        return this.api.request({ method: 'GET', path: '/version', guard: is_version_info, is_version_discovery: true, signal });
    }

    /** Read the bench's effective settings and their sources. */
    public server_settings(signal?: AbortSignal): Promise<ServiceResult<ServerSettingsView>> {
        return this.api.request({ method: 'GET', path: '/settings', guard: is_server_settings, signal });
    }

    /** Save a change and read back the resulting settings. */
    public patch_server_settings(body: { session?: Partial<SessionDefaults>; recorder?: RecorderDefaults; workpiece?: WorkpieceDefaults; resolution?: Partial<ResolutionDefaults>; pace?: Partial<PaceDefaults>; boards?: Partial<Pick<BoardsDefaults, 'emulation'>> }): Promise<ServiceResult<ServerSettingsView>> {
        return this.api.request({
            method: 'PATCH', path: '/settings', guard: is_server_settings, body,
            headers: { 'Content-Type': 'application/merge-patch+json' },
        });
    }

    /** `GET /processes`. */
    public processes(): Promise<ServiceResult<ListPage<ProcessStatus>>> {
        return this.api.request({ method: 'GET', path: '/processes', guard: is_process_page });
    }

    /** Reads the active background jobs for initial load and reconnect. */
    public running_jobs(signal: AbortSignal): Promise<ServiceResult<ListPage<JobView>>> {
        return this.api.request({
            method: 'GET', path: '/jobs?state=running', signal,
            guard: (value: unknown): value is ListPage<JobView> =>
                is_record(value) && (value.next_cursor === null || typeof value.next_cursor === 'string')
                && is_array_of(value.items, is_job_view),
        });
    }

    /** `POST /processes/{id}/restart`: simulators and the renderer only. */
    public restart_process(process_id: string): Promise<ServiceResult<undefined>> {
        return this.api.request({
            method: 'POST', path: `/processes/${encodeURIComponent(process_id)}/restart`, body: {},
            guard: (value: unknown): value is undefined => value === undefined || value === null, is_empty_allowed: true,
        });
    }
}
