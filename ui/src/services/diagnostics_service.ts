// External
import type { App, InjectionKey } from 'vue';

// Ours
import type { Topic } from '@shared-types/generated';
import type { FetchImpl } from './ApiService';

const LOG_LIMIT = 500;
const ERROR_TOAST_INTERVAL_MS = 60_000;
const DETAIL_LIMIT = 16_384;

/** One local diagnosis of a browser, HTTP, or WebSocket event. */
export interface DiagnosticEntry {
    at_ms: number;
    kind: 'error' | 'http' | 'websocket';
    label: string;
    detail: string;
}

interface TopicSample {
    topic: Topic['kind'];
    first_ms: number | null;
    last_ms: number;
    messages: number;
    dropped: number;
}

/** The app owns one buffer. Only opt-in developer mode retains transport details. */
export class DiagnosticsService {
    public is_enabled = false;
    private entries: DiagnosticEntry[] = [];
    private next_entry = 0;
    private recent_errors = new Map<string, number>();
    private notify_error: ((message: string) => void) | null = null;
    private topics = new Map<string, TopicSample>();
    private schema_mismatches = 0;
    private frames_ms: number[] = [];
    private next_frame = 0;
    private gpu_bytes: number | null = null;
    private worker_decodes_ms: number[] = [];

    /** Enables transport capture and releases the captured data when disabled. */
    public enable(enabled: boolean): void {
        this.is_enabled = enabled;
        if (enabled) return;
        this.entries = this.read_entries().filter(row => row.kind === 'error');
        this.next_entry = 0;
        this.topics.clear();
        this.schema_mismatches = 0;
        this.frames_ms = [];
        this.next_frame = 0;
        this.gpu_bytes = null;
        this.worker_decodes_ms = [];
    }

    /** Registers the app's toast host and returns its cleanup. */
    public notify_with(callback: (message: string) => void): () => void {
        this.notify_error = callback;
        return () => { if (this.notify_error === callback) this.notify_error = null; };
    }

    /** Records failures immediately and coalesces repeated toasts for one minute. */
    public error(where: string, value: unknown): void {
        const message = value instanceof Error ? value.message : String(value);
        const detail = value instanceof Error ? (value.stack ?? message) : message;
        console.error(`Error in ${where}, ${message}`, value);
        this.push({ at_ms: Date.now(), kind: 'error', label: where, detail });
        const now = performance.now();
        const previous = this.recent_errors.get(message);
        if (previous !== undefined && now - previous < ERROR_TOAST_INTERVAL_MS) return;
        this.recent_errors.delete(message);
        this.recent_errors.set(message, now);
        if (this.recent_errors.size > LOG_LIMIT) {
            const first = this.recent_errors.keys().next().value;
            if (first !== undefined) this.recent_errors.delete(first);
        }
        this.notify_error?.(message);
    }

    /** Measures HTTP time through response headers and records the server request id. */
    public observe_http(fetch_impl: FetchImpl): FetchImpl {
        return async (url, init) => {
            if (!this.is_enabled) return fetch_impl(url, init);
            const started = performance.now();
            const label = `${init?.method ?? 'GET'} ${url}`;
            try {
                const response = await fetch_impl(url, init);
                const elapsed = Math.round(performance.now() - started);
                const request_id = response.headers.get('X-Request-Id');
                if (this.is_enabled) this.push({
                    at_ms: Date.now(), kind: 'http', label,
                    detail: `${response.status} · ${elapsed} ms${request_id === null ? '' : ` · ${request_id}`}`,
                });
                return response;
            } catch (error: unknown) {
                if (this.is_enabled) this.push({ at_ms: Date.now(), kind: 'http', label, detail: String(error) });
                throw error;
            }
        };
    }

    /** Keeps bounded raw server frames when developer mode is active. */
    public websocket_frame(frame: unknown): void {
        if (this.is_enabled) this.push({ at_ms: Date.now(), kind: 'websocket', label: 'Server frame', detail: String(frame) });
    }

    /** Accounts for received messages and observed sequence or inbox losses. */
    public topic_event(id: string, topic: Topic['kind'], missed?: number): void {
        if (!this.is_enabled) return;
        const sample = this.topics.get(id) ?? { topic, first_ms: null, last_ms: 0, messages: 0, dropped: 0 };
        if (missed === undefined) {
            sample.last_ms = performance.now();
            sample.first_ms ??= sample.last_ms;
            sample.messages += 1;
        } else {
            sample.dropped += missed;
        }
        this.topics.set(id, sample);
    }

    /** Drops telemetry for a subscription that has been removed. */
    public remove_subscription(id: string): void {
        this.topics.delete(id);
    }

    /** Counts response bodies or frames that do not match the typed contract. */
    public schema_mismatch(): void {
        if (this.is_enabled) this.schema_mismatches += 1;
    }

    /** Samples an interval between displayed frames, omitting long background pauses. */
    public frame(interval_ms: number): void {
        if (!this.is_enabled || interval_ms <= 0 || interval_ms > 1000) return;
        if (this.frames_ms.length < 120) this.frames_ms.push(interval_ms);
        else {
            this.frames_ms[this.next_frame] = interval_ms;
            this.next_frame = (this.next_frame + 1) % this.frames_ms.length;
        }
    }

    /** Replaces the uploaded buffer estimate, or clears it when the viewport closes. */
    public gpu_memory(bytes: number | null): void {
        if (this.is_enabled) this.gpu_bytes = bytes;
    }

    /** Retains recent heightfield decode times measured inside the tile worker. */
    public worker_decode(elapsed_ms: number): void {
        if (!this.is_enabled || !Number.isFinite(elapsed_ms) || elapsed_ms < 0) return;
        if (this.worker_decodes_ms.length === 120) this.worker_decodes_ms.shift();
        this.worker_decodes_ms.push(elapsed_ms);
    }

    /** Takes a stable view for the drawer or a local bug report. */
    public snapshot(): {
        entries: DiagnosticEntry[]; topics: { id: string; topic: Topic['kind']; rate: number; dropped: number }[];
        schema_mismatches: number; frames_ms: number[]; gpu_bytes: number | null; worker_decodes_ms: number[];
    } {
        return {
            entries: this.read_entries(),
            topics: [...this.topics].map(([id, sample]) => ({
                id, topic: sample.topic, dropped: sample.dropped,
                rate: sample.first_ms !== null && sample.last_ms > sample.first_ms
                    ? (sample.messages - 1) * 1000 / (sample.last_ms - sample.first_ms) : 0,
            })),
            schema_mismatches: this.schema_mismatches,
            frames_ms: this.frames_ms.slice(this.next_frame).concat(this.frames_ms.slice(0, this.next_frame)),
            gpu_bytes: this.gpu_bytes,
            worker_decodes_ms: this.worker_decodes_ms.slice(),
        };
    }

    /** Returns the retained log in chronological order. */
    private read_entries(): DiagnosticEntry[] {
        return this.entries.slice(this.next_entry).concat(this.entries.slice(0, this.next_entry));
    }

    /** Adds one event, rotating the full buffer without copying the other entries. */
    private push(entry: DiagnosticEntry): void {
        entry.detail = entry.detail.slice(0, DETAIL_LIMIT);
        if (this.entries.length < LOG_LIMIT) this.entries.push(entry);
        else {
            this.entries[this.next_entry] = entry;
            this.next_entry = (this.next_entry + 1) % LOG_LIMIT;
        }
    }
}

export const diagnostics_key: InjectionKey<DiagnosticsService> = Symbol('diagnostics');

/** Installs app and browser handlers, restoring the previous handlers on unmount. */
export function install_global_error_handlers(app: App, diagnostics: DiagnosticsService, browser: Window): () => void {
    const previous = app.config.errorHandler;
    const handler: NonNullable<typeof previous> = (error, instance, info) => {
        diagnostics.error(`Vue:${info}`, error);
        previous?.(error, instance, info);
    };
    const window_error = (event: ErrorEvent): void => {
        diagnostics.error(event.filename ? `${event.filename}:${event.lineno}` : 'window:error', event.error ?? event.message);
    };
    const rejection = (event: PromiseRejectionEvent): void => diagnostics.error('window:unhandledrejection', event.reason);
    app.config.errorHandler = handler;
    browser.addEventListener('error', window_error);
    browser.addEventListener('unhandledrejection', rejection);
    return () => {
        if (app.config.errorHandler === handler) app.config.errorHandler = previous;
        browser.removeEventListener('error', window_error);
        browser.removeEventListener('unhandledrejection', rejection);
    };
}
