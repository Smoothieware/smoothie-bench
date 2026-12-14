// Ours
import { SOUND_GROUPS } from './cues';
import type { SoundGroup } from './cues';

/**
 * Sound preferences of this browser: group volumes, the header mute button and a copy of the workshop's Sound
 * setting, so that pages which never load the workshop stay quiet too.
 */
export type Volumes = Record<SoundGroup, number>;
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
    const volumes = Object.fromEntries(Object.keys(SOUND_GROUPS).map(group => [group, 1])) as Volumes;
    try {
        const saved = JSON.parse(read(VOLUME_KEY) ?? '{}') as Partial<Volumes>;
        for (const group of Object.keys(volumes) as SoundGroup[]) {
            const value = saved[group];
            if (typeof value === 'number') volumes[group] = Math.max(0, Math.min(1, value));
        }
    } catch {
        // Unreadable storage keeps full volume.
    }
    return volumes;
}

export const save_volumes = (volumes: Volumes): void => write(VOLUME_KEY, JSON.stringify(volumes));
export const load_muted = (): boolean => read(MUTE_KEY) === 'true';
export const save_muted = (muted: boolean): void => write(MUTE_KEY, String(muted));
export const load_workshop_enabled = (): boolean => read(WORKSHOP_KEY) !== 'false';
export const save_workshop_enabled = (enabled: boolean): void => write(WORKSHOP_KEY, String(enabled));
