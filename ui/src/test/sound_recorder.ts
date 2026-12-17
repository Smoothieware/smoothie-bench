import type { AudioLike, ParamLike } from '../sound/audio';

/** An audio context that records what was scheduled instead of playing it. */
export function recording_audio(): { audio: AudioLike; starts: number[]; stops: number[]; gains: number[]; targets: [value: number, at: number][] } {
    const starts: number[] = [];
    const stops: number[] = [];
    const gains: number[] = [];
    /** Every gain glide: its goal and when it begins. */
    const targets: [value: number, at: number][] = [];
    const param = (values?: number[]): ParamLike => ({
        setValueAtTime: value => { values?.push(value); },
        exponentialRampToValueAtTime: () => undefined,
        linearRampToValueAtTime: value => { values?.push(value); },
        setTargetAtTime: (value, at) => { if (values) targets.push([value, at]); },
    });
    const source = { connect: () => undefined, start: (at: number) => { starts.push(at); }, stop: (at: number) => { stops.push(at); } };
    const audio: AudioLike = {
        currentTime: 1, sampleRate: 100, destination: {},
        createOscillator: () => ({ ...source, type: 'sine', frequency: param(), setPeriodicWave: () => undefined }),
        createBufferSource: () => ({ ...source, buffer: null, loop: false }),
        createBiquadFilter: () => ({ type: 'bandpass', frequency: param(), Q: param(), gain: param(), connect: () => undefined }),
        createPeriodicWave: () => ({}),
        createGain: () => ({ gain: param(gains), connect: () => undefined }),
        createBuffer: (_channels, length) => ({ getChannelData: () => new Float32Array(length) }),
    };
    return { audio, starts, stops, gains, targets };
}
