// Ours
import type { ViewCamera, ViewHint, ViewportPx } from '@shared-types/generated';
import type { TimerApi } from './WebSocketService';

/** Where view hints go (the WebSocket service; tests pass a recorder). */
export interface ViewHintSink {
    /** Sends a hint for a session now, and again after every reconnect. */
    send_view_hint(session_id: string, hint: ViewHint): void;
}

/** Shortest gap between two hints, ms (at most 10 per second). */
export const VIEW_HINT_MIN_GAP_MS = 100;
/** Renew a still-visible camera halfway through the simulator's ten-second view lifetime. */
const VIEW_REFRESH_MS = 5000;
/** A move smaller than this fraction of the eye-to-target distance is not sent. */
export const VIEW_HINT_MOVE_FRACTION = 0.005;
/** A turn smaller than this is not sent, degrees. */
export const VIEW_HINT_TURN_DEG = 0.5;

type Vec3 = [number, number, number];

/** Length of a vector. */
function length(v: Vec3): number {
    return Math.hypot(v[0], v[1], v[2]);
}

/** `a - b`. */
function sub(a: Vec3, b: Vec3): Vec3 {
    return [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
}

/** Angle between two directions, degrees (0 when either is zero). */
function angle_deg(a: Vec3, b: Vec3): number {
    const la = length(a);
    const lb = length(b);
    if (la === 0 || lb === 0) {
        return 0;
    }
    const cos = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / (la * lb);
    return (Math.acos(Math.min(1, Math.max(-1, cos))) * 180) / Math.PI;
}

/** The scalar zoom of a camera (field of view or visible height). */
function zoom_of(camera: ViewCamera): number {
    return camera.kind === 'perspective' ? camera.fov_y_deg : camera.height_mm;
}

/**
 * Whether `next` differs enough from `previous` to be worth a hint: a different camera kind or viewport, the eye
 * or target moved more than 0.5% of the viewing distance, the view turned more than 0.5 degrees, or the zoom
 * changed more than 0.5%.
 */
export function camera_changed(previous: ViewHint, next: ViewHint): boolean {
    const a = previous.camera;
    const b = next.camera;
    if (a.kind !== b.kind || previous.frame !== next.frame) {
        return true;
    }
    if (previous.viewport_px.width !== next.viewport_px.width || previous.viewport_px.height !== next.viewport_px.height) {
        return true;
    }
    const distance = Math.max(1e-9, length(sub(a.position, a.target)));
    if (previous.focus_point && next.focus_point) {
        if (length(sub(previous.focus_point, next.focus_point)) > VIEW_HINT_MOVE_FRACTION * distance) return true;
    } else if (previous.focus_point !== next.focus_point) return true;
    const moved = Math.max(length(sub(a.position, b.position)), length(sub(a.target, b.target)));
    if (moved > VIEW_HINT_MOVE_FRACTION * distance) {
        return true;
    }
    if (angle_deg(sub(a.target, a.position), sub(b.target, b.position)) > VIEW_HINT_TURN_DEG || angle_deg(a.up, b.up) > VIEW_HINT_TURN_DEG) {
        return true;
    }
    const za = zoom_of(a);
    return Math.abs(zoom_of(b) - za) > VIEW_HINT_MOVE_FRACTION * Math.max(1e-9, Math.abs(za));
}

/** Construction options of `ViewService`. */
export interface ViewServiceOptions {
    /** Where hints go. */
    sink: ViewHintSink;
    /** This page's client id (stable for the page lifetime). */
    client_id: string;
    /** Timers (fake in tests). */
    timers: TimerApi;
}

/**
 * Turns camera changes into throttled `view_hint` messages (spec 12 section 12.10, plan 12 AR-20): small moves are
 * ignored, at most 10 hints per second leave, and a trailing send guarantees the final pose of an interaction
 * reaches the server within 100 ms of the camera settling. `seq` increases for the page lifetime, so the server
 * drops stale hints after a reconnect.
 */
export class ViewService {
    private readonly sink: ViewHintSink;
    private readonly client_id: string;
    private readonly timers: TimerApi;
    private seq = 0;
    private last_sent: ViewHint | null = null;
    private last_session: string | null = null;
    private last_sent_at = -Infinity;
    private pending: { session_id: string; hint: ViewHint } | null = null;
    private timer: unknown = null;

    /** Creates the service. */
    public constructor(options: ViewServiceOptions) {
        this.sink = options.sink;
        this.client_id = options.client_id;
        this.timers = options.timers;
    }

    /** The last hint sent (tests and diagnostics). */
    public get last_hint(): ViewHint | null {
        return this.last_sent;
    }

    /**
     * Offers the current camera of `session_id`. Zero-size viewports are ignored; a hint is sent at once when the
     * last one is at least 100 ms old, otherwise at the end of that 100 ms.
     */
    public submit_camera(session_id: string, camera: ViewCamera, viewport: ViewportPx, frame: 'machine' | 'part', focus_point?: [number, number, number]): void {
        if (viewport.width <= 0 || viewport.height <= 0) {
            return;
        }
        const hint: ViewHint = {
            client_id: this.client_id, camera, viewport_px: viewport, frame, focus_point: focus_point ?? null, seq: this.seq,
        };
        if (session_id === this.last_session && this.last_sent !== null
            && this.timers.now() - this.last_sent_at < VIEW_REFRESH_MS && !camera_changed(this.last_sent, hint)) {
            this.pending = null;
            return;
        }
        this.pending = { session_id, hint };
        const wait = this.last_sent_at + VIEW_HINT_MIN_GAP_MS - this.timers.now();
        if (wait <= 0) {
            this.flush();
        } else if (this.timer === null) {
            this.timer = this.timers.set_timeout(() => {
                this.timer = null;
                this.flush();
            }, wait);
        }
    }

    /** Sends the pending hint, if any. */
    private flush(): void {
        const pending = this.pending;
        if (pending === null) {
            return;
        }
        this.pending = null;
        this.seq += 1;
        const hint = { ...pending.hint, seq: this.seq };
        this.last_session = pending.session_id;
        this.last_sent = hint;
        this.last_sent_at = this.timers.now();
        this.sink.send_view_hint(pending.session_id, hint);
    }

    /** Stops the trailing timer (page teardown). */
    public dispose(): void {
        this.last_session = null;
        if (this.timer !== null) {
            this.timers.clear_timeout(this.timer);
            this.timer = null;
        }
        this.pending = null;
    }
}
