// Ours
import type { LoopSpec } from '../sound/player';
import type { Cue } from '../sound/cues';
import { room_mix, type RoomEmitter, type RoomListener } from '../sound/room_mix';

export interface RoomAudioReading {
    expires_at: number;
    listener: RoomListener;
    emitters: readonly RoomEmitter[];
}

interface RoomEffectsOptions {
    now(): number;
    read(): RoomAudioReading | null;
    publish(loops: readonly LoopSpec[]): void;
    play?(cue: Cue): void;
}

/** Owns the workshop mix and one deadline for rate limiting or stale-reading retirement. */
export class RoomEffects {
    private timer: ReturnType<typeof setTimeout> | null = null;
    private deadline = Infinity;
    private last_mix = -Infinity;
    private published = '';
    private retained = new Set<string>();
    private readonly heard = new Set<string>();

    public constructor(private readonly options: RoomEffectsOptions) {}

    /** A sampled peripheral edge is heard once, including when a session reconnects. */
    public notify(key: string, cue: Cue): void {
        if (this.heard.has(key)) return;
        this.heard.add(key);
        if (this.heard.size > 256) this.heard.delete(this.heard.values().next().value!);
        this.options.play?.(cue);
    }

    /** Use the room's existing camera frames and telemetry notifications. */
    public update(immediate = false): void {
        const now = this.options.now();
        if (!immediate && now - this.last_mix < 50) {
            this.schedule(this.last_mix + 50);
            return;
        }
        const reading = this.options.read();
        if (reading === null) { this.clear(); return; }
        this.last_mix = now;
        const loops = room_mix(reading.listener, reading.emitters, this.retained);
        const signature = JSON.stringify(loops);
        if (signature !== this.published) {
            this.published = signature;
            this.retained = new Set(loops.map(loop => loop.id));
            this.options.publish(loops);
        }
        this.cancel();
        this.schedule(reading.expires_at);
    }

    /** Reapply group volume to an otherwise unchanged mix. */
    public refresh_volume(): void {
        this.published = '';
        this.update(true);
    }

    /** Hide or dispose without leaving a queued mix. */
    public clear(): void {
        this.cancel();
        this.last_mix = -Infinity;
        this.retained.clear();
        if (this.published !== '' && this.published !== '[]') this.options.publish([]);
        this.published = '';
    }

    /** Schedule only the earliest pending change. */
    private schedule(at: number): void {
        if (at >= this.deadline) return;
        this.cancel();
        this.deadline = at;
        this.timer = setTimeout(() => {
            this.timer = null;
            this.deadline = Infinity;
            this.update(true);
        }, Math.max(0, at - this.options.now()));
    }

    /** Retire the existing deadline. */
    private cancel(): void {
        if (this.timer !== null) clearTimeout(this.timer);
        this.timer = null;
        this.deadline = Infinity;
    }
}
