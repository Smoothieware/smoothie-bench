// Ours
import type { AudioLike, NodeLike } from './audio';
import { CUES } from './cues';
import type { Cue, SoundGroup } from './cues';
import { load_volumes, loudness_of } from './preferences';
import type { Noise, Tone } from './voices';

/** A waveform as the amplitude of each harmonic it contains. */
export type PartialStack = readonly { readonly order: number; readonly amplitude: number }[];

/** A resonance of whatever carries the sound: it stays put while the pitch moves. */
export interface BodyResonance {
    hz: number;
    gain_db: number;
    q: number;
}

/** A continuous machine sound: a pitched part and/or a hiss, held until changed or stopped. */
export interface LoopSpec {
    id: string;
    /** Whose volume it follows. */
    group: SoundGroup;
    hz: number;
    wave: OscillatorType | PartialStack | null;
    gain: number;
    hiss_hz: number | null;
    hiss_gain: number;
    /** Resonances the pitched part passes through. */
    body?: readonly BodyResonance[];
    /** For something that spins up and down: how fast its pitch follows, and the share of it heard at the very start and end. */
    ramp?: { glide_s: number; rest_ratio: number };
    /** Heard instead when the loop starts: a burst at its own pitch that ends by itself. The loop proper begins with the next spec. */
    onset?: { hz: number; gain: number; seconds: number };
}

interface RunningLoop {
    stop(at: number): void;
    update(spec: LoopSpec, volume: number, at: number): void;
    burst(onset: NonNullable<LoopSpec['onset']>, volume: number, at: number): void;
}

const QUIET = 0.0001;
/** Seconds a loop takes to follow a change, so that pitch and loudness glide. */
const GLIDE_S = 0.08;
/** Seconds a burst takes to reach its pitch and loudness. */
const ATTACK_S = 0.012;
/** Seconds it rings on, which also softens the gap when the motor turns out to be still moving. */
const RELEASE_S = 0.05;
const NOISE_SECONDS = 1;
/** Seconds a sample of a continuous sound lasts. */
const SAMPLE_S = 0.8;

/** Plays cues and loops when enabled; a browser that blocks audio until a gesture simply stays quiet. */
export class SoundPlayer {
    private context: AudioLike | null = null;
    private noise_buffer: unknown = null;
    /** The spec each loop started with: callers repeat a reading until a newer one arrives, and that must not end its burst. */
    private readonly onsets = new Map<string, LoopSpec>();
    private readonly waves = new Map<PartialStack, unknown>();
    private readonly loops = new Map<string, RunningLoop>();
    /** Kept apart from the loops, so that trying a sound does not stop the machines that are running. */
    private sampled: RunningLoop[] = [];
    /** How many cues have been played; lets the generic button click give way to a specific sound. */
    public played = 0;

    public constructor(private readonly create: () => AudioLike | null, public enabled = true) {}

    /** Plays one cue; returns whether anything was scheduled. */
    public play(cue: Cue): boolean {
        if (!this.enabled) return false;
        const { group, voices } = CUES[cue];
        const volume = loudness_of(load_volumes(), group);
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

    /** Plays a short sample of continuous sounds, in place of the sample before it. */
    public sample(specs: readonly LoopSpec[]): void {
        if (!this.enabled) return;
        const volumes = load_volumes();
        const wanted = specs.filter(spec => loudness_of(volumes, spec.group) > 0);
        if (wanted.length === 0 && this.sampled.length === 0) return;
        const context = this.audio();
        if (context === null) return;
        const now = context.currentTime;
        for (const old of this.sampled) old.stop(now);
        this.sampled = wanted.map(spec => {
            const sample = this.start_loop(context, spec);
            sample.update(spec, loudness_of(volumes, spec.group), now);
            sample.stop(now + SAMPLE_S);
            return sample;
        });
        this.played += 1;
    }

    /** Makes exactly these loops audible: new ones start, kept ones glide, the others fade out. */
    public set_loops(specs: readonly LoopSpec[]): void {
        const volumes = load_volumes();
        const wanted = this.enabled ? specs.filter(spec => loudness_of(volumes, spec.group) > 0) : [];
        if (wanted.length === 0 && this.loops.size === 0) return;
        const context = this.audio();
        if (context === null) return;
        const now = context.currentTime;
        for (const [id, loop] of this.loops) {
            if (wanted.some(spec => spec.id === id)) continue;
            loop.stop(now);
            this.loops.delete(id);
            this.onsets.delete(id);
        }
        for (const spec of wanted) {
            const volume = loudness_of(volumes, spec.group);
            const running = this.loops.get(spec.id);
            if (running === undefined) {
                const started = this.start_loop(context, spec);
                this.loops.set(spec.id, started);
                if (spec.onset) started.burst(spec.onset, volume, now); else started.update(spec, volume, now);
                this.onsets.set(spec.id, spec);
            } else if (spec.onset === undefined || this.onsets.get(spec.id) !== spec) running.update(spec, volume, now);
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

    /** The browser's form of a waveform, built once. The phases are spread so that the tones do not peak together. */
    private periodic_wave(context: AudioLike, partials: PartialStack): unknown {
        const known = this.waves.get(partials);
        if (known !== undefined) return known;
        const size = Math.max(...partials.map(partial => partial.order)) + 1;
        const real = new Float32Array(size);
        const imag = new Float32Array(size);
        for (const [index, { order, amplitude }] of partials.entries()) {
            const phase = Math.PI * index * index / partials.length;
            real[order] = amplitude * Math.sin(phase);
            imag[order] = amplitude * Math.cos(phase);
        }
        const wave = context.createPeriodicWave(real, imag, { disableNormalization: true });
        this.waves.set(partials, wave);
        return wave;
    }

    private resonance(context: AudioLike, { hz, gain_db, q }: BodyResonance, now: number): ReturnType<AudioLike['createBiquadFilter']> {
        const filter = context.createBiquadFilter();
        filter.type = 'peaking';
        filter.frequency.setValueAtTime(hz, now);
        filter.gain.setValueAtTime(gain_db, now);
        filter.Q.setValueAtTime(q, now);
        return filter;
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
            if (typeof spec.wave === 'string') oscillator.type = spec.wave; else oscillator.setPeriodicWave(this.periodic_wave(context, spec.wave));
            oscillator.frequency.setValueAtTime(spec.hz * (spec.ramp?.rest_ratio ?? 1), now);
            pitched = silent_gain();
            this.chain(context, [oscillator, ...(spec.body ?? []).map(band => this.resonance(context, band, now)), pitched]);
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
        let pitch = spec.hz;
        return {
            update: (next, volume, at) => {
                pitch = next.hz;
                oscillator?.frequency.setTargetAtTime(next.hz, at, next.ramp?.glide_s ?? GLIDE_S);
                pitched?.gain.setTargetAtTime(next.gain * volume, at, GLIDE_S);
                if (next.hiss_hz !== null) filter?.frequency.setTargetAtTime(next.hiss_hz, at, GLIDE_S);
                hiss?.gain.setTargetAtTime(next.hiss_gain * volume, at, GLIDE_S);
            },
            burst: (onset, volume, at) => {
                pitch = onset.hz;
                oscillator?.frequency.setTargetAtTime(onset.hz, at, ATTACK_S);
                pitched?.gain.setTargetAtTime(onset.gain * volume, at, ATTACK_S);
                pitched?.gain.setTargetAtTime(0, at + onset.seconds, RELEASE_S);
            },
            stop: at => {
                if (spec.ramp) oscillator?.frequency.setTargetAtTime(pitch * spec.ramp.rest_ratio, at, GLIDE_S);
                for (const gain of gains) gain.gain.setTargetAtTime(0, at, GLIDE_S);
                for (const source of sources) source.stop(at + GLIDE_S * 5);
            },
        };
    }
}
