// External
import { ref } from 'vue';

// Ours
import { browser_audio } from './audio';
import { SoundPlayer } from './player';
import { load_muted, load_workshop_enabled, save_muted, save_workshop_enabled } from './preferences';

/** The one player of the application: one audio context, shared by every page on purpose. */
export const bench_sound = new SoundPlayer(browser_audio, !load_muted() && load_workshop_enabled());

function apply(): void {
    bench_sound.enabled = !load_muted() && load_workshop_enabled();
    if (!bench_sound.enabled) bench_sound.set_loops([]);
}

/** Whether the player muted the application: the header button and the workshop's radio share it. */
export const is_muted = ref(load_muted());

/** Whether the workshop's Sound setting is on. */
export const is_workshop_sound_on = ref(load_workshop_enabled());

export function set_muted(muted: boolean): void {
    save_muted(muted);
    is_muted.value = muted;
    apply();
}

/** The workshop's Sound setting, as last read from the server. */
export function set_workshop_enabled(enabled: boolean): void {
    save_workshop_enabled(enabled);
    is_workshop_sound_on.value = enabled;
    apply();
}
