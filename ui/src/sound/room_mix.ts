// Ours
import { ROOM_VOICE_LIMIT, type LoopSpec } from './player';

type Position = readonly [number, number, number];

export interface RoomEmitter {
    id: string;
    centre: Position;
    loops: readonly LoopSpec[];
}

export interface RoomListener {
    position: Position;
    right: Position;
}

/** Attenuate and position the most audible voices, reserving one slot per machine where possible. */
export function room_mix(listener: RoomListener, emitters: readonly RoomEmitter[], retained: ReadonlySet<string>): LoopSpec[] {
    const groups = emitters.map(emitter => {
        const x = emitter.centre[0] - listener.position[0];
        const y = emitter.centre[1] - listener.position[1];
        const z = emitter.centre[2] - listener.position[2];
        const distance = Math.hypot(x, y, z);
        if (!Number.isFinite(distance)) return [];
        const gain = 1 / (1 + (Math.max(0, distance - 0.75) / 2.5) ** 2);
        const raw_pan = distance < 0.1 ? 0 : (x * listener.right[0] + y * listener.right[1] + z * listener.right[2]) / distance;
        const pan = Math.abs(raw_pan) < 0.02 ? 0 : Math.max(-0.85, Math.min(0.85, raw_pan));
        return emitter.loops.flatMap(loop => {
            const peak = gain * (Math.max(loop.gain, loop.onset?.gain ?? 0) + loop.hiss_gain);
            if (!(peak > 0) || !Number.isFinite(peak)) return [];
            return [{ loop, peak, gain, pan, emitter: emitter.id, priority: peak * (retained.has(loop.id) ? 1.15 : 1) }];
        }).sort(compare).slice(0, 4);
    });
    const first = groups.flatMap(group => group.slice(0, 1)).sort(compare);
    const rest = groups.flatMap(group => group.slice(1)).sort(compare);
    const selected = [...first, ...rest].slice(0, ROOM_VOICE_LIMIT);
    const total = selected.reduce((sum, entry) => sum + entry.peak, 0);
    const headroom = total > 0.35 ? 0.35 / total : 1;
    return selected.map(({ loop, gain, pan }) => {
        const scale = gain * headroom;
        return { ...loop, pan, gain: loop.gain * scale, hiss_gain: loop.hiss_gain * scale,
            ...(loop.onset ? { onset_source: loop.onset, onset: { ...loop.onset, gain: loop.onset.gain * scale } } : {}) };
    });
}

interface RankedVoice {
    priority: number;
    emitter: string;
    loop: LoopSpec;
}

/** Give equal-gain voices a stable order across readings. */
function compare(a: RankedVoice, b: RankedVoice): number {
    return b.priority - a.priority || a.emitter.localeCompare(b.emitter) || a.loop.id.localeCompare(b.loop.id);
}
