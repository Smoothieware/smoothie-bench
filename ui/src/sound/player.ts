// Ours
import type { AudioLike, NodeLike } from './audio';
import { CUES } from './cues';
import type { Cue } from './cues';
import { load_volumes } from './preferences';
import type { Noise, Tone } from './voices';

/** A continuous machine sound: a pitched part and/or a hiss, held until changed or stopped. */
export interface LoopSpec {
    id: string;
    hz: number;
    wave: OscillatorType | null;
    gain: number;
    hiss_hz: number | null;
    hiss_gain: number;
}

interface RunningLoop {
    stop(at: number): void;
    update(spec: LoopSpec, volume: number, at: number): void;
}

const QUIET = 0.0001;
/** Seconds a loop takes to follow a change, so that pitch and loudness glide. */
const GLIDE_S = 0.08;
const NOISE_SECONDS = 1;

/** Plays cues and loops when enabled; a browser that blocks audio until a gesture simply stays quiet. */
export class SoundPlayer {
    private context: AudioLike | null = null;
    private noise_buffer: unknown = null;
    private readonly loops = new Map<string, RunningLoop>();
    /** How many cues have been played; lets the generic button click give way to a specific sound. */
    public played = 0;

    public constructor(private readonly create: () => AudioLike | null, public enabled = true) {}

    /** Plays one cue; returns whether anything was scheduled. */
    public play(cue: Cue): boolean {
        if (!this.enabled) return false;
        const { group, voices } = CUES[cue];
        const volume = load_volumes()[group];
        if (volume <= 0) return false;
        const context = this.audio();
        if (context === null) return false;
        const now = context.currentTime;
        for (const voice of voices) {
            if (voice.kind === 'tone') this.tone(context, voice, now, volume); else this.noise(context, voice, now, volume);
        }
        this.played += 1;
        return true;
    }

    /** Wakes a context the browser suspended until the first gesture. */
    public unlock(): void {
        if (this.context?.state === 'suspended') void this.context.resume?.();
    }

    /** Makes exactly these loops audible: new ones start, kept ones glide, the others fade out. */
    public set_loops(specs: readonly LoopSpec[]): void {
        const volume = this.enabled ? load_volumes().running : 0;
        const wanted = volume > 0 ? specs : [];
        if (wanted.length === 0 && this.loops.size === 0) return;
        const context = this.audio();
        if (context === null) return;
        const now = context.currentTime;
        for (const [id, loop] of this.loops) {
            if (wanted.some(spec => spec.id === id)) continue;
            loop.stop(now);
            this.loops.delete(id);
        }
        for (const spec of wanted) {
            const running = this.loops.get(spec.id) ?? this.start_loop(context, spec);
            this.loops.set(spec.id, running);
            running.update(spec, volume, now);
        }
    }

    private audio(): AudioLike | null {
        this.context ??= this.create();
        this.unlock();
        return this.context;
    }

    private noise_source(context: AudioLike): ReturnType<AudioLike['createBufferSource']> {
        if (this.noise_buffer === null) {
            const buffer = context.createBuffer(1, context.sampleRate * NOISE_SECONDS, context.sampleRate);
            const samples = buffer.getChannelData(0);
            for (let index = 0; index < samples.length; index += 1) samples[index] = Math.random() * 2 - 1;
            this.noise_buffer = buffer;
        }
        const source = context.createBufferSource();
        source.buffer = this.noise_buffer;
        source.loop = true;
        return source;
    }

    private tone(context: AudioLike, voice: Tone, now: number, volume: number): void {
        const start = now + voice.at;
        const oscillator = context.createOscillator();
        oscillator.type = voice.wave;
        oscillator.frequency.setValueAtTime(voice.hz, start);
        if (voice.to_hz !== undefined) oscillator.frequency.exponentialRampToValueAtTime(voice.to_hz, start + voice.length);
        const envelope = this.envelope(context, voice.gain * volume, start, voice.length);
        this.chain(context, [oscillator, envelope]);
        oscillator.start(start);
        oscillator.stop(start + voice.length + 0.02);
    }

    private noise(context: AudioLike, voice: Noise, now: number, volume: number): void {
        const start = now + voice.at;
        const source = this.noise_source(context);
        const filter = context.createBiquadFilter();
        filter.type = voice.filter;
        filter.Q.setValueAtTime(voice.q, start);
        filter.frequency.setValueAtTime(voice.hz, start);
        if (voice.to_hz !== undefined) filter.frequency.exponentialRampToValueAtTime(voice.to_hz, start + voice.length);
        const envelope = this.envelope(context, voice.gain * volume, start, voice.length, voice.attack);
        this.chain(context, [source, filter, envelope]);
        source.start(start);
        source.stop(start + voice.length + 0.02);
    }

    private envelope(context: AudioLike, peak: number, start: number, length: number, attack?: number): ReturnType<AudioLike['createGain']> {
        const envelope = context.createGain();
        if (attack === undefined) {
            envelope.gain.setValueAtTime(peak, start);
        } else {
            envelope.gain.setValueAtTime(QUIET, start);
            envelope.gain.linearRampToValueAtTime(peak, start + attack);
        }
        envelope.gain.exponentialRampToValueAtTime(QUIET, start + length);
        return envelope;
    }

    private chain(context: AudioLike, nodes: NodeLike[]): void {
        nodes.forEach((node, index) => node.connect(nodes[index + 1] ?? context.destination));
    }

    private start_loop(context: AudioLike, spec: LoopSpec): RunningLoop {
        const now = context.currentTime;
        const sources: { stop(at: number): void }[] = [];
        const gains: ReturnType<AudioLike['createGain']>[] = [];
        const silent_gain = (): ReturnType<AudioLike['createGain']> => {
            const gain = context.createGain();
            gain.gain.setValueAtTime(0, now);
            gains.push(gain);
            return gain;
        };
        let oscillator: ReturnType<AudioLike['createOscillator']> | null = null;
        let pitched: ReturnType<AudioLike['createGain']> | null = null;
        let filter: ReturnType<AudioLike['createBiquadFilter']> | null = null;
        let hiss: ReturnType<AudioLike['createGain']> | null = null;
        if (spec.wave !== null) {
            oscillator = context.createOscillator();
            oscillator.type = spec.wave;
            oscillator.frequency.setValueAtTime(spec.hz, now);
            pitched = silent_gain();
            this.chain(context, [oscillator, pitched]);
            oscillator.start(now);
            sources.push(oscillator);
        }
        if (spec.hiss_hz !== null) {
            const source = this.noise_source(context);
            filter = context.createBiquadFilter();
            filter.type = 'bandpass';
            filter.frequency.setValueAtTime(spec.hiss_hz, now);
            hiss = silent_gain();
            this.chain(context, [source, filter, hiss]);
            source.start(now);
            sources.push(source);
        }
        return {
            update: (next, volume, at) => {
                oscillator?.frequency.setTargetAtTime(next.hz, at, GLIDE_S);
                pitched?.gain.setTargetAtTime(next.gain * volume, at, GLIDE_S);
                if (next.hiss_hz !== null) filter?.frequency.setTargetAtTime(next.hiss_hz, at, GLIDE_S);
                hiss?.gain.setTargetAtTime(next.hiss_gain * volume, at, GLIDE_S);
            },
            stop: at => {
                for (const gain of gains) gain.gain.setTargetAtTime(0, at, GLIDE_S);
                for (const source of sources) source.stop(at + GLIDE_S * 5);
            },
        };
    }
}
