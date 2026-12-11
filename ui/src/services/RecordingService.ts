// External
import type { ListPage, RecordingDetails, RecordingRequestBody, RecordingSummary, SessionRecording, SessionView } from '@shared-types/generated';

// Ours
import type { ApiService } from './ApiService';
import { is_session_view } from './guards';
import { is_recording_details, is_recording_page, is_recording_summary, is_session_recording } from './recording_guards';
import type { ServiceResult } from './result';

/** Accepts the empty answer of a command. */
function is_nothing(value: unknown): value is undefined {
    return value === undefined || value === null;
}

/** The recordings library and the recording of a live session. */
export class RecordingService {
    /** @param api the HTTP client. */
    public constructor(private readonly api: ApiService) {}

    /** `GET /recordings`. */
    public list(): Promise<ServiceResult<ListPage<RecordingSummary>>> {
        return this.api.request({ method: 'GET', path: '/recordings', guard: is_recording_page });
    }

    /** `GET /recordings/{id}`. */
    public details(id: string): Promise<ServiceResult<RecordingDetails>> {
        return this.api.request({ method: 'GET', path: this.path(id), guard: is_recording_details });
    }

    /** `PATCH /recordings/{id}`. */
    public rename(id: string, name: string): Promise<ServiceResult<RecordingSummary>> {
        return this.api.request({ method: 'PATCH', path: this.path(id), body: { name }, guard: is_recording_summary });
    }

    /** `DELETE /recordings/{id}`. */
    public remove(id: string): Promise<ServiceResult<undefined>> {
        return this.api.request({ method: 'DELETE', path: this.path(id), guard: is_nothing, is_empty_allowed: true });
    }

    /** `POST /recordings?name=`: the file is the request body. */
    public upload(name: string, file: Blob): Promise<ServiceResult<RecordingSummary>> {
        return this.api.request({
            method: 'POST', path: `/recordings?name=${encodeURIComponent(name)}`, body: file, guard: is_recording_summary,
        });
    }

    /** Address of the file. */
    public download_url(id: string): string {
        return this.api.url_for(`${this.path(id)}/download`);
    }

    /** Address of the decoded events. */
    public events_url(id: string): string {
        return this.api.url_for(`${this.path(id)}/events.jsonl`);
    }

    /** `POST /sessions`: plays a recording back on its recorded machine, or on `machine_id`. */
    public replay(id: string, machine_id?: string): Promise<ServiceResult<SessionView>> {
        return this.api.request({ method: 'POST', path: '/sessions', body: { kind: 'replay', recording_id: id, ...(machine_id ? { machine_id } : {}) }, guard: is_session_view });
    }

    /** `GET /sessions/{id}/recording`. */
    public session_status(session_id: string, signal?: AbortSignal): Promise<ServiceResult<SessionRecording>> {
        return this.api.request({ method: 'GET', path: this.session_path(session_id), guard: is_session_recording, signal });
    }

    /** `POST /sessions/{id}/recording`: start or stop. */
    public control(session_id: string, body: RecordingRequestBody): Promise<ServiceResult<undefined>> {
        return this.api.request({
            method: 'POST', path: this.session_path(session_id), body, guard: is_nothing, is_empty_allowed: true,
        });
    }

    private path(id: string): string {
        return `/recordings/${encodeURIComponent(id)}`;
    }

    private session_path(session_id: string): string {
        return `/sessions/${encodeURIComponent(session_id)}/recording`;
    }
}
