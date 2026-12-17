// Ours
import type { BoardView, ClientMessage, JobView, ProcessStatus, ServerMessage, SessionWarning, Snapshot, Topic, ViewHint } from '@shared-types/generated';
import { is_server_message } from './guards';
import { API_VERSION } from './ApiService';
import { SocketInbox } from './SocketInbox';
import type { TopicGap, TopicPush } from './SocketInbox';
import type { DiagnosticsService } from './diagnostics_service';

/** Connection states shown by the status strip. */
export type ConnectionState = 'idle' | 'connecting' | 'open' | 'reconnecting' | 'closed';

/** Reconnect delays in milliseconds (spec 07): 250, 500, 1000, 2000, 4000, then capped at 5000, each with ±20 % jitter. */
export const RECONNECT_DELAYS_MS: readonly number[] = [250, 500, 1000, 2000, 4000];

/** Upper bound of a reconnect delay. */
export const RECONNECT_CAP_MS = 5000;

/** A ping is sent this often; the socket is closed when the pong does not arrive in `PONG_TIMEOUT_MS`. */
export const PING_INTERVAL_MS = 5000;

/** See `PING_INTERVAL_MS`. */
export const PONG_TIMEOUT_MS = 3000;

/** Status, log and event batches are released at this interval. */
const LIST_DRAIN_MS = 100;

/** Server close codes (spec 06) that mean "do not retry with the same settings". */
export const FATAL_CLOSE_CODES: ReadonlySet<number> = new Set([4002]);

/** Minimal WebSocket surface the service uses (the browser `WebSocket` satisfies it; tests pass a fake). */
export interface SocketLike {
    /** `WebSocket.OPEN` is 1. */
    readyState: number;
    /** Opened. */
    onopen: ((event: Event) => void) | null;
    /** Text frame. */
    onmessage: ((event: MessageEvent) => void) | null;
    /** Closed (with the close code). */
    onclose: ((event: CloseEvent) => void) | null;
    /** Transport error (a close follows). */
    onerror: ((event: Event) => void) | null;
    /** Sends one frame. */
    send(data: string): void;
    /** Closes the socket. */
    close(code?: number, reason?: string): void;
}

/** Creates a socket for a URL. */
export type SocketFactory = (url: string) => SocketLike;

/** Timer functions (injectable for tests). */
export interface TimerApi {
    /** `setTimeout`. */
    set_timeout(callback: () => void, ms: number): unknown;
    /** `clearTimeout`. */
    clear_timeout(handle: unknown): void;
    /** Milliseconds, monotonic enough for ping timing. */
    now(): number;
    /** A number in [0, 1) for jitter. */
    random(): number;
}

/** One `resolution` message (generated contract). */
export type ResolutionMessage = Extract<ServerMessage, { type: 'resolution' }>;

/** One `workpiece_changes` message (generated contract). */
export type WorkpieceChanges = Extract<ServerMessage, { type: 'workpiece_changes' }>;

/** One `board_log` message (generated contract). */
export type BoardLogMessage = Extract<ServerMessage, { type: 'board_log' }>;

/** One `board_files_changed` message (generated contract). */
export type BoardFilesMessage = Extract<ServerMessage, { type: 'board_files_changed' }>;

/** Handlers of one subscription; only the one matching the topic kind is called. */
export interface TopicHandlers {
    /** `machine_state` messages; queue of one, the latest snapshot wins. */
    on_snapshot?: (snapshot: Snapshot, seq: number) => void;
    /** `warning` messages. */
    on_warning?: (warning: SessionWarning) => void;
    /** Probe contact and release measurements. */
    on_probe_result?: (event: Extract<ServerMessage, { type: 'probe_result' }>) => void;
    /** Electrical pin levels for the session. */
    on_inputs?: (inputs: Extract<ServerMessage, { type: 'input_state' }>['inputs']) => void;
    /** An explicit gap before the next retained electrical input state. */
    on_input_gap?: (dropped: number | null) => void;
    /** `session_state` messages. */
    on_session_state?: (state: string) => void;
    /** `workpiece_changes` messages (matched by session and workpiece id, which the message carries). */
    on_workpiece_changes?: (message: WorkpieceChanges) => void;
    /** `board_status` messages, one per changed board. */
    on_board_status?: (board: BoardView) => void;
    /** Latest status of an individual supervised process. */
    on_process_status?: (process: ProcessStatus) => void;
    /** `workshop_changed` messages: the workshop is at a new revision, read it again. */
    on_workshop_changed?: (workshop_id: string, revision: number) => void;
    /** `board_log` messages. */
    on_board_log?: (message: BoardLogMessage) => void;
    /** `board_files_changed` messages. */
    on_board_files?: (message: BoardFilesMessage) => void;
    /** `compatibility_updated` messages: the machine whose report is out of date. */
    on_compatibility?: (machine_id: string) => void;
    /** `job_progress` messages, one per changed job. */
    on_job?: (job: JobView) => void;
    /** `resolution` messages (flow state and resolution statistics). */
    on_resolution?: (message: ResolutionMessage) => void;
    /** Subscription refused (for example `session_not_found`). */
    on_error?: (code: string, message: string) => void;
    /** Subscription data was lost or replaced. Called before any retained messages. */
    on_gap?: (gap: TopicGap) => void;
}

/** Construction options. */
export interface WebSocketServiceOptions {
    /** Absolute `ws://` or `wss://` URL of `/api/v1/ws`. */
    url: string;
    /** Socket constructor. */
    socket_factory: SocketFactory;
    /** Timers. */
    timers?: TimerApi;
    /** Animation-frame scheduler, injectable for deterministic tests. */
    request_frame?: (callback: () => void) => void;
    /** Client name sent in `hello`. */
    client_name?: string;
    diagnostics?: DiagnosticsService;
}

/** One registered subscription (kept across reconnects). */
interface Registration {
    /** Client id, stable when the same topic resubscribes after reconnect. */
    id: string;
    /** The topic. */
    topic: Topic;
    /** Its handlers. */
    handlers: TopicHandlers;
    /** Server id after `subscribed`; null while (re)subscribing. */
    subscription_id: string | null;
    /** Bounded state and events received since the last drain. */
    inbox: SocketInbox;
}

/** Browser timers. */
const browser_timers: TimerApi = {
    set_timeout: (callback, ms) => setTimeout(callback, ms),
    clear_timeout: handle => clearTimeout(handle as ReturnType<typeof setTimeout>),
    now: () => performance.now(),
    random: () => Math.random(),
};

/** Uses the browser frame clock, or a microtask when running outside a browser. */
function browser_frame(callback: () => void): void {
    if (typeof requestAnimationFrame === 'function') requestAnimationFrame(callback);
    else queueMicrotask(callback);
}

/** Delay before reconnect attempt `attempt` (0-based), before jitter. */
export function reconnect_base_delay(attempt: number): number {
    return RECONNECT_DELAYS_MS[attempt] ?? RECONNECT_CAP_MS;
}

/**
 * The single WebSocket to the bench: `hello`, typed subscriptions kept in a registry and re-sent after every
 * `welcome`, reconnect with backoff, heartbeat, and bounded delivery on the UI's frame and event clocks.
 */
export class WebSocketService {
    private readonly url: string;
    private readonly socket_factory: SocketFactory;
    private readonly timers: TimerApi;
    private readonly request_frame: (callback: () => void) => void;
    private readonly client_name: string;
    private readonly diagnostics: DiagnosticsService | undefined;
    private readonly registry: Map<string, Registration> = new Map();
    private readonly state_listeners: Set<(state: ConnectionState) => void> = new Set();
    private socket: SocketLike | null = null;
    private state: ConnectionState = 'idle';
    private attempt = 0;
    private next_id = 0;
    private is_stopped = true;
    private is_welcomed = false;
    /** The latest view hint per session, sent again after every reconnect. */
    private readonly view_hints: Map<string, ViewHint> = new Map();
    private reconnect_timer: unknown = null;
    private ping_timer: unknown = null;
    private pong_timer: unknown = null;
    private list_timer: unknown = null;
    private frame_pending = false;

    /** Creates the service (not connected). */
    public constructor(options: WebSocketServiceOptions) {
        this.url = options.url;
        this.socket_factory = options.socket_factory;
        this.timers = options.timers ?? browser_timers;
        this.request_frame = options.request_frame ?? browser_frame;
        this.client_name = options.client_name ?? 'smoothie-bench-ui';
        this.diagnostics = options.diagnostics;
    }

    /** Current connection state. */
    public get connection_state(): ConnectionState {
        return this.state;
    }

    /** Calls `listener` on every state change; returns the unregister function. */
    public on_state(listener: (state: ConnectionState) => void): () => void {
        this.state_listeners.add(listener);
        return () => this.state_listeners.delete(listener);
    }

    /** Opens the connection (idempotent). */
    public connect(): void {
        if (!this.is_stopped) {
            return;
        }
        this.is_stopped = false;
        this.attempt = 0;
        this.open('connecting');
    }

    /** Closes the connection and stops reconnecting; subscriptions stay registered for a later `connect`. */
    public disconnect(): void {
        this.is_stopped = true;
        this.is_welcomed = false;
        this.clear_timers();
        const socket = this.socket;
        this.socket = null;
        this.clear_pending_subscriptions();
        if (socket !== null) {
            this.detach_socket(socket);
            socket.close(1000, 'client_closed');
        }
        this.set_state('closed');
    }

    /** Registers a subscription to one topic (sent now when welcomed, and again after every reconnect). */
    public subscribe(topic: Topic, handlers: TopicHandlers): () => void {
        this.next_id += 1;
        const id = `c${this.next_id}`;
        this.registry.set(id, { id, topic, handlers, subscription_id: null, inbox: new SocketInbox() });
        if (this.is_welcomed) {
            this.send({ type: 'subscribe', id, topics: [topic] });
        }
        return () => this.unsubscribe(id);
    }

    /** Sends a view hint now (when welcomed) and again after every reconnect (`ViewHintSink`). */
    public send_view_hint(session_id: string, hint: ViewHint): void {
        this.view_hints.set(session_id, hint);
        if (this.is_welcomed) {
            this.send({ type: 'view_hint', session_id, hint });
        }
    }

    /** Forget only this viewer's camera, preserving any newer viewer of the same session. */
    public forget_view_hint(session_id: string, client_id: string): void {
        if (this.view_hints.get(session_id)?.client_id === client_id) this.view_hints.delete(session_id);
    }

    /** Number of registered subscriptions (tests and diagnostics). */
    public get subscription_count(): number {
        return this.registry.size;
    }

    /** Drops a subscription. */
    private unsubscribe(id: string): void {
        this.diagnostics?.remove_subscription(id);
        if (this.registry.delete(id) && this.is_welcomed) {
            this.send({ type: 'unsubscribe', id });
        }
    }

    /** Creates a socket and wires its handlers. */
    private open(state: ConnectionState): void {
        this.set_state(state);
        this.is_welcomed = false;
        let socket: SocketLike;
        try {
            socket = this.socket_factory(this.url);
        } catch (error: unknown) {
            console.error('Error in WebSocketService.ts:open, cannot create the socket', error);
            this.schedule_reconnect();
            return;
        }
        this.socket = socket;
        socket.onopen = () => {
            if (socket === this.socket) this.send({ type: 'hello', client: this.client_name, api_version: API_VERSION });
        };
        socket.onmessage = event => {
            if (socket === this.socket) this.on_text(event.data);
        };
        socket.onerror = () => undefined;
        socket.onclose = event => this.on_close(socket, event.code);
    }

    private detach_socket(socket: SocketLike): void {
        socket.onopen = null;
        socket.onmessage = null;
        socket.onerror = null;
        socket.onclose = null;
    }

    private clear_pending_subscriptions(): void {
        for (const registration of this.registry.values()) {
            registration.subscription_id = null;
            registration.inbox = new SocketInbox();
        }
    }

    /** Handles a close: reconnect unless stopped or the code is fatal. */
    private on_close(socket: SocketLike, code: number): void {
        if (socket !== this.socket) {
            return;
        }
        this.socket = null;
        this.is_welcomed = false;
        this.detach_socket(socket);
        this.clear_timers();
        this.clear_pending_subscriptions();
        if (this.is_stopped || FATAL_CLOSE_CODES.has(code)) {
            this.is_stopped = true;
            this.set_state('closed');
            return;
        }
        this.schedule_reconnect();
    }

    /** Schedules the next attempt with backoff and jitter. */
    private schedule_reconnect(): void {
        this.set_state('reconnecting');
        const base = reconnect_base_delay(this.attempt);
        const delay = Math.min(RECONNECT_CAP_MS, base * (0.8 + 0.4 * this.timers.random()));
        this.attempt += 1;
        this.reconnect_timer = this.timers.set_timeout(() => {
            this.reconnect_timer = null;
            if (!this.is_stopped) {
                this.open('reconnecting');
            }
        }, delay);
    }

    /** Parses, validates and dispatches one text frame; invalid frames are logged and dropped. */
    private on_text(data: unknown): void {
        this.diagnostics?.websocket_frame(data);
        let parsed: unknown;
        try {
            parsed = JSON.parse(String(data));
        } catch (error: unknown) {
            this.diagnostics?.schema_mismatch();
            console.error('Error in WebSocketService.ts:on_text, frame is not JSON', error);
            return;
        }
        if (!is_server_message(parsed)) {
            this.diagnostics?.schema_mismatch();
            console.error('Error in WebSocketService.ts:on_text, frame does not match the contract', parsed);
            return;
        }
        this.dispatch(parsed);
    }

    /** Routes one validated message. */
    private dispatch(message: ServerMessage): void {
        if ('seq' in message && 'subscription_id' in message) {
            const registration = this.find(message.subscription_id);
            if (registration === undefined) return;
            this.diagnostics?.topic_event(registration.id, registration.topic.kind);
            registration.inbox.push(message);
            this.schedule_drain(registration.topic);
            return;
        }
        switch (message.type) {
            case 'welcome':
                if (this.is_welcomed) return;
                this.is_welcomed = true;
                this.attempt = 0;
                for (const [id, registration] of this.registry) {
                    this.send({ type: 'subscribe', id, topics: [registration.topic] });
                }
                for (const [session_id, hint] of this.view_hints) {
                    this.send({ type: 'view_hint', session_id, hint });
                }
                this.schedule_ping();
                this.set_state('open');
                return;
            case 'subscribed': {
                const registration = this.registry.get(message.id);
                if (registration !== undefined) {
                    registration.subscription_id = message.subscription_id;
                }
                return;
            }
            case 'error': {
                const registration = message.id === null ? undefined : this.registry.get(message.id);
                if (registration !== undefined && message.id !== null) {
                    this.registry.delete(message.id);
                    this.diagnostics?.remove_subscription(message.id);
                    this.invoke(() => registration.handlers.on_error?.(message.error.code, message.error.message));
                } else if (message.error.code === 'simulator_stalled') {
                    // A busy simulator answers late; the next view hint or command replaces the one that timed out, and the
                    // flow banner already tells the player the simulation is behind.
                    console.warn('WebSocketService.ts:dispatch, the simulator was too busy to answer in time', message.error);
                } else {
                    console.error('Error in WebSocketService.ts:dispatch, server error', message.error);
                }
                return;
            }
            case 'pong':
                if (this.pong_timer !== null) {
                    this.timers.clear_timeout(this.pong_timer);
                    this.pong_timer = null;
                }
                this.schedule_ping();
                return;
        }
    }

    /** The registration owning a server subscription id. */
    private find(subscription_id: string): Registration | undefined {
        for (const registration of this.registry.values()) {
            if (registration.subscription_id === subscription_id) {
                return registration;
            }
        }
        return undefined;
    }

    /** Schedules one drain for the frame topics, or one for the other topics. */
    private schedule_drain(topic: Topic): void {
        if (this.is_frame_topic(topic)) {
            if (this.frame_pending) return;
            this.frame_pending = true;
            this.request_frame(() => {
                this.frame_pending = false;
                this.drain(true);
            });
            return;
        }
        if (this.list_timer !== null) return;
        this.list_timer = this.timers.set_timeout(() => {
            this.list_timer = null;
            this.drain(false);
        }, LIST_DRAIN_MS);
    }

    /** The renderer consumes current machine state and tile changes once per displayed frame. */
    private is_frame_topic(topic: Topic): boolean {
        return topic.kind === 'machine_state' || topic.kind === 'workpiece_changes';
    }

    /** Delivers still-registered messages in order, even if a callback removes its registration or throws. */
    private drain(is_frame: boolean): void {
        for (const [id, registration] of [...this.registry]) {
            if (this.is_frame_topic(registration.topic) !== is_frame || !this.registry.has(id)) continue;
            const { handlers, inbox } = registration;
            const { gap, messages } = inbox.drain();
            if (gap !== null) {
                this.diagnostics?.topic_event(id, registration.topic.kind, gap.missed);
                this.invoke(() => handlers.on_gap?.(gap));
                if (registration.topic.kind === 'inputs') this.invoke(() => handlers.on_input_gap?.(gap.reason === 'reset' ? null : gap.missed));
            }
            for (const message of messages) {
                if (!this.registry.has(id) || registration.inbox !== inbox) break;
                this.invoke(() => this.deliver(handlers, message));
            }
        }
    }

    /** Dispatches a validated queued event to its consumer. */
    private deliver(handlers: TopicHandlers, message: TopicPush): void {
        switch (message.type) {
            case 'machine_state': handlers.on_snapshot?.(message.snapshot, message.seq); return;
            case 'warning': handlers.on_warning?.(message.warning); return;
            case 'probe_result': handlers.on_probe_result?.(message); return;
            case 'input_state': handlers.on_inputs?.(message.inputs); return;
            case 'input_gap': handlers.on_input_gap?.(message.dropped); return;
            case 'session_state': handlers.on_session_state?.(message.state); return;
            case 'board_status': handlers.on_board_status?.(message.board); return;
            case 'process_status': handlers.on_process_status?.(message.process); return;
            case 'workshop_changed': handlers.on_workshop_changed?.(message.workshop_id, message.revision); return;
            case 'board_log': handlers.on_board_log?.(message); return;
            case 'board_files_changed': handlers.on_board_files?.(message); return;
            case 'compatibility_updated': handlers.on_compatibility?.(message.machine_id); return;
            case 'job_progress': handlers.on_job?.(message.job); return;
            case 'workpiece_changes': handlers.on_workpiece_changes?.(message); return;
            case 'resolution': handlers.on_resolution?.(message); return;
        }
    }

    /** A component error must never suppress events for another registration. */
    private invoke(callback: () => void): void {
        try {
            callback();
        } catch (error: unknown) {
            console.error('Error in WebSocketService.ts:invoke, topic handler failed', error);
        }
    }

    /** Sends a ping after `PING_INTERVAL_MS` and arms the pong timeout. */
    private schedule_ping(): void {
        if (this.ping_timer !== null) {
            this.timers.clear_timeout(this.ping_timer);
        }
        this.ping_timer = this.timers.set_timeout(() => {
            this.ping_timer = null;
            this.send({ type: 'ping', t: this.timers.now() });
            this.pong_timer = this.timers.set_timeout(() => {
                this.pong_timer = null;
                this.socket?.close(4000, 'pong_timeout');
            }, PONG_TIMEOUT_MS);
        }, PING_INTERVAL_MS);
    }

    /** Sends a typed message when the socket is open. */
    private send(message: ClientMessage): void {
        if (this.socket !== null && this.socket.readyState === 1) {
            this.socket.send(JSON.stringify(message));
        }
    }

    /** Clears every timer. */
    private clear_timers(): void {
        for (const handle of [this.reconnect_timer, this.ping_timer, this.pong_timer, this.list_timer]) {
            if (handle !== null) {
                this.timers.clear_timeout(handle);
            }
        }
        this.reconnect_timer = null;
        this.ping_timer = null;
        this.pong_timer = null;
        this.list_timer = null;
    }

    /** Updates the state and notifies listeners. */
    private set_state(state: ConnectionState): void {
        if (this.state === state) {
            return;
        }
        this.state = state;
        for (const listener of this.state_listeners) {
            this.invoke(() => listener(state));
        }
    }
}
