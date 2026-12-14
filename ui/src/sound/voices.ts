/** A pitched sound: start offset and length in seconds, frequency in Hz (optionally gliding to `to_hz`), wave and loudness. */
export interface Tone {
    kind: 'tone';
    at: number;
    length: number;
    hz: number;
    to_hz?: number;
    wave: OscillatorType;
    gain: number;
}

/** A burst of filtered noise: the body of thuds, clicks, cardboard, air and water. */
export interface Noise {
    kind: 'noise';
    at: number;
    length: number;
    filter: BiquadFilterType;
    hz: number;
    to_hz?: number;
    q: number;
    gain: number;
    /** Seconds to reach full loudness; absent means a hard hit. */
    attack?: number;
}

export type Voice = Tone | Noise;

/** A pitched voice. */
export function tone(at: number, length: number, hz: number, gain: number, wave: OscillatorType = 'sine', to_hz?: number): Tone {
    return { kind: 'tone', at, length, hz, gain, wave, ...(to_hz === undefined ? {} : { to_hz }) };
}

/** Extra shape of a noise burst. */
export interface NoiseShape {
    filter?: BiquadFilterType;
    to_hz?: number;
    q?: number;
    attack?: number;
}

/** A filtered noise voice. */
export function noise(at: number, length: number, hz: number, gain: number, shape: NoiseShape = {}): Noise {
    return { kind: 'noise', at, length, hz, gain, filter: shape.filter ?? 'bandpass', q: shape.q ?? 1, ...(shape.to_hz === undefined ? {} : { to_hz: shape.to_hz }), ...(shape.attack === undefined ? {} : { attack: shape.attack }) };
}

/** The same voices repeated `count` times, `step` seconds apart (ratchets, ticking, tearing). */
export function repeat(count: number, step: number, voices: (index: number) => Voice[]): Voice[] {
    return Array.from({ length: count }, (_, index) => voices(index).map(voice => ({ ...voice, at: voice.at + index * step }))).flat();
}
