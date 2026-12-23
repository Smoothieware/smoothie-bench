// Ours
import { SOUND_GROUPS } from './cues';
import type { SoundGroup } from './cues';

/**
 * Sound preferences of this browser: the overall and group volumes, the header mute button and a copy of the workshop's Sound
 * setting, so that pages which never load the workshop stay quiet too.
 */
export type Volumes = Record<SoundGroup | 'master', number>;
/** Sliders go past normal loudness (1), because how loud a sound should be is a matter of taste and speakers. */
export const LOUDEST = 2;
/** Groups that were once a single one, whose saved volume they take over. */
const FORMERLY_RUNNING: readonly SoundGroup[] = ['motors', 'tools', 'fans', 'impacts'];
const VOLUME_KEY = 'workshop.volumes';
const MUTE_KEY = 'sound.muted';
const WORKSHOP_KEY = 'sound.workshop_enabled';

function read(key: string): string | null {
    try {
        return globalThis.localStorage?.getItem(key) ?? null;
    } catch {
        return null;
    }
}

function write(key: string, value: string): void {
    try {
        globalThis.localStorage?.setItem(key, value);
    } catch {
        // A private window may refuse storage; the choice then lasts until reload.
    }
}

export function load_volumes(): Volumes {
    const volumes = Object.fromEntries(['master', ...Object.keys(SOUND_GROUPS)].map(group => [group, 1])) as Volumes;
    try {
        const saved = JSON.parse(read(VOLUME_KEY) ?? '{}') as Partial<Volumes & { running: number }>;
        for (const group of Object.keys(volumes) as (keyof Volumes)[]) {
            const value = saved[group] ?? (group !== 'master' && FORMERLY_RUNNING.includes(group) ? saved.running : undefined);
            if (typeof value === 'number') volumes[group] = Math.max(0, Math.min(LOUDEST, value));
        }
    } catch {
        // Unreadable storage keeps full volume.
    }
    return volumes;
}

/** How loud a group plays once the overall volume is applied. */
export const loudness_of = (volumes: Volumes, group: SoundGroup): number => volumes[group] * volumes.master;

const volume_events = new EventTarget();

/** Subscribe to committed volume changes within this tab. */
export function on_volume_change(listener: () => void): () => void {
    volume_events.addEventListener('change', listener);
    return () => volume_events.removeEventListener('change', listener);
}

/** Store the volume and update active sounds. */
export function save_volumes(volumes: Volumes): void {
    write(VOLUME_KEY, JSON.stringify(volumes));
    volume_events.dispatchEvent(new Event('change'));
}
export const load_muted = (): boolean => read(MUTE_KEY) === 'true';
export const save_muted = (muted: boolean): void => write(MUTE_KEY, String(muted));
export const load_workshop_enabled = (): boolean => read(WORKSHOP_KEY) !== 'false';
export const save_workshop_enabled = (enabled: boolean): void => write(WORKSHOP_KEY, String(enabled));
