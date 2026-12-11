/** Named sound cues of the workshop. Every cue is synthesized, so the product ships no audio files. */
export type Cue = 'pick' | 'drop' | 'refuse' | 'open' | 'order' | 'power_on' | 'power_off' | 'click';

/** One tone of a cue: start offset and length in seconds, frequency in Hz (optionally gliding to `to_hz`), wave and loudness 0..1. */
export interface Tone {
    at: number;
    length: number;
    hz: number;
    to_hz?: number;
    wave: OscillatorType;
    gain: number;
}

/** The tones that make up each cue. */
export const CUES: Readonly<Record<Cue, readonly Tone[]>> = {
    pick: [{ at: 0, length: 0.07, hz: 520, to_hz: 700, wave: 'triangle', gain: 0.12 }],
    drop: [{ at: 0, length: 0.09, hz: 300, to_hz: 180, wave: 'sine', gain: 0.18 }],
    refuse: [{ at: 0, length: 0.12, hz: 200, wave: 'square', gain: 0.08 }, { at: 0.13, length: 0.16, hz: 150, wave: 'square', gain: 0.08 }],
    open: [{ at: 0, length: 0.1, hz: 400, to_hz: 800, wave: 'triangle', gain: 0.12 }],
    order: [{ at: 0, length: 0.08, hz: 660, wave: 'sine', gain: 0.12 }, { at: 0.09, length: 0.14, hz: 880, wave: 'sine', gain: 0.12 }],
    power_on: [{ at: 0, length: 0.35, hz: 110, to_hz: 330, wave: 'sawtooth', gain: 0.07 }],
    power_off: [{ at: 0, length: 0.35, hz: 330, to_hz: 90, wave: 'sawtooth', gain: 0.07 }],
    click: [{ at: 0, length: 0.03, hz: 900, wave: 'square', gain: 0.05 }],
};

/** Groups of cues with their own volume. */
export type SoundGroup = 'handling' | 'machines' | 'shop' | 'warnings';
export const SOUND_GROUPS: Readonly<Record<SoundGroup, { label: string; cues: readonly Cue[] }>> = {
    handling: { label: 'Picking up and putting down', cues: ['pick', 'drop', 'open', 'click'] },
    machines: { label: 'Machines', cues: ['power_on', 'power_off'] },
    shop: { label: 'Shop', cues: ['order'] },
    warnings: { label: 'Refusals', cues: ['refuse'] },
};

/** Volume of each group, 0..1. This is a preference of this browser, so it is kept here rather than on the server. */
export type Volumes = Record<SoundGroup, number>;
const VOLUME_KEY = 'workshop.volumes';

export function load_volumes(): Volumes {
    const volumes: Volumes = { handling: 1, machines: 1, shop: 1, warnings: 1 };
    try {
        const saved = JSON.parse(globalThis.localStorage.getItem(VOLUME_KEY) ?? '{}') as Partial<Volumes>;
        for (const group of Object.keys(volumes) as SoundGroup[]) {
            const value = saved[group];
            if (typeof value === 'number') volumes[group] = Math.max(0, Math.min(1, value));
        }
    } catch {
        // Unreadable storage keeps full volume.
    }
    return volumes;
}

export function save_volumes(volumes: Volumes): void {
    try {
        globalThis.localStorage.setItem(VOLUME_KEY, JSON.stringify(volumes));
    } catch {
        // A private window may refuse storage; the volume then lasts until reload.
    }
}

/** The slice of the Web Audio API the player uses (so tests can supply a recorder). */
export interface AudioLike {
    currentTime: number;
    destination: unknown;
    state?: string;
    resume?: () => Promise<void>;
    createOscillator(): {
        type: OscillatorType;
        frequency: { setValueAtTime(value: number, at: number): void; exponentialRampToValueAtTime(value: number, at: number): void };
        connect(node: unknown): void;
        start(at: number): void;
        stop(at: number): void;
    };
    createGain(): {
        gain: { setValueAtTime(value: number, at: number): void; exponentialRampToValueAtTime(value: number, at: number): void };
        connect(node: unknown): void;
    };
}

/** Plays cues when enabled; a browser that blocks audio until a gesture simply stays quiet. */
export class SoundPlayer {
    private context: AudioLike | null = null;

    public constructor(private readonly create: () => AudioLike | null, public enabled = true) {}

    /** Plays one cue; returns whether any tone was scheduled. */
    public play(cue: Cue): boolean {
        if (!this.enabled) return false;
        const group = (Object.keys(SOUND_GROUPS) as SoundGroup[]).find(name => SOUND_GROUPS[name].cues.includes(cue));
        const volume = group === undefined ? 1 : load_volumes()[group];
        if (volume <= 0) return false;
        this.context ??= this.create();
        const context = this.context;
        if (context === null) return false;
        if (context.state === 'suspended') void context.resume?.();
        const now = context.currentTime;
        for (const tone of CUES[cue]) {
            const oscillator = context.createOscillator();
            const envelope = context.createGain();
            oscillator.type = tone.wave;
            oscillator.frequency.setValueAtTime(tone.hz, now + tone.at);
            if (tone.to_hz !== undefined) oscillator.frequency.exponentialRampToValueAtTime(tone.to_hz, now + tone.at + tone.length);
            envelope.gain.setValueAtTime(tone.gain * volume, now + tone.at);
            envelope.gain.exponentialRampToValueAtTime(0.0001, now + tone.at + tone.length);
            oscillator.connect(envelope);
            envelope.connect(context.destination);
            oscillator.start(now + tone.at);
            oscillator.stop(now + tone.at + tone.length + 0.02);
        }
        return true;
    }
}

/** The browser's audio context, or null where there is none. */
export function browser_audio(): AudioLike | null {
    const ctor = (globalThis as { AudioContext?: new () => AudioLike }).AudioContext;
    return ctor === undefined ? null : new ctor();
}
