/** The slice of the Web Audio API the player uses (so tests can supply a recorder). */
export interface ParamLike {
    setValueAtTime(value: number, at: number): void;
    exponentialRampToValueAtTime(value: number, at: number): void;
    linearRampToValueAtTime(value: number, at: number): void;
    setTargetAtTime(value: number, at: number, time_constant: number): void;
}

/** Anything a source or filter can feed. */
export interface NodeLike {
    connect(node: unknown): void;
    disconnect?(): void;
}

export interface SourceLike extends NodeLike {
    onended?: (() => void) | null;
    stop(at: number): void;
}

export interface OscillatorLike extends SourceLike {
    type: OscillatorType;
    frequency: ParamLike;
    setPeriodicWave(wave: unknown): void;
    start(at: number): void;
    stop(at: number): void;
}

export interface NoiseLike extends SourceLike {
    buffer: unknown;
    loop: boolean;
    start(at: number): void;
    stop(at: number): void;
}

export interface FilterLike extends NodeLike {
    type: BiquadFilterType;
    frequency: ParamLike;
    Q: ParamLike;
    gain: ParamLike;
}

export interface GainLike extends NodeLike {
    gain: ParamLike;
}

export interface BufferLike {
    getChannelData(channel: number): Float32Array;
}

export interface AudioLike {
    currentTime: number;
    sampleRate: number;
    destination: unknown;
    state?: string;
    resume?: () => Promise<void>;
    createOscillator(): OscillatorLike;
    /** A repeating waveform from the cosine and sine amplitude of each harmonic. */
    createPeriodicWave(real: Float32Array, imag: Float32Array, constraints: { disableNormalization: boolean }): unknown;
    createGain(): GainLike;
    createStereoPanner?(): NodeLike & { pan: ParamLike };
    createBiquadFilter(): FilterLike;
    createBufferSource(): NoiseLike;
    createBuffer(channels: number, length: number, sample_rate: number): BufferLike;
}

/** The browser's audio context, or null where there is none. */
export function browser_audio(): AudioLike | null {
    const ctor = (globalThis as { AudioContext?: new () => AudioLike }).AudioContext;
    return ctor === undefined ? null : new ctor();
}
