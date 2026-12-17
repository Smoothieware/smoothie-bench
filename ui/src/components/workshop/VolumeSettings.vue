<template>
  <fieldset class="volumes" data-testid="volume-settings">
    <legend>Volume</legend>
    <p v-if="is_muted" class="volumes__notice" data-testid="volumes-muted">
      All sounds are muted. <button type="button" @click="set_muted(false)">Unmute</button>
    </p>
    <p v-else-if="!is_workshop_sound_on" class="volumes__notice">Sound is turned off in the workshop's settings.</p>
    <label v-for="(label, name) in SLIDERS" :key="name" class="volumes__row" :class="{ 'volumes__row--master': name === 'master' }">
      <span>{{ label }}</span>
      <input
        type="range" min="0" :max="LOUDEST" step="0.05" :value="volumes[name]" :aria-valuetext="percent(volumes[name])" :data-testid="`volume-${name}`"
        @input="set(name, Number(($event.target as HTMLInputElement).value))" @change="try_out(name)"
      >
      <output>{{ percent(volumes[name]) }}</output>
    </label>
    <button type="button" class="volumes__button" data-testid="volumes-reset" @click="reset">All back to 100 %</button>
    <details data-testid="sound-list">
      <summary>Try every sound</summary>
      <div class="volumes__sounds">
        <button v-for="(loops, name) in LOOP_SAMPLES" :key="name" type="button" class="volumes__button" :data-testid="`sound-${name}`" @click="bench_sound.sample(loops ?? [])">{{ SOUND_GROUPS[name] }}</button>
        <button v-for="(cue, name) in CUES" :key="name" type="button" class="volumes__button" :data-testid="`sound-${name}`" @click="bench_sound.play(name)">{{ cue.label }}</button>
      </div>
    </details>
  </fieldset>
</template>

<script setup lang="ts">
// External
import { ref } from 'vue';

// Ours
import { bench_sound, is_muted, is_workshop_sound_on, set_muted } from '../../sound';
import { CUES, SOUND_GROUPS } from '../../sound/cues';
import type { Cue } from '../../sound/cues';
import { LOOP_SAMPLES } from '../../sound/machine_sounds';
import { LOUDEST, load_volumes, save_volumes } from '../../sound/preferences';
import type { Volumes } from '../../sound/preferences';

const SLIDERS: Record<keyof Volumes, string> = { master: 'Everything', ...SOUND_GROUPS };

const volumes = ref(load_volumes());

const percent = (volume: number): string => `${Math.round(volume * 100)} %`;

/** Saves one volume; machines that are running follow it at their next reading. */
function set(name: keyof Volumes, value: number): void {
    volumes.value = { ...volumes.value, [name]: value };
    save_volumes(volumes.value);
}

function reset(): void {
    for (const name of Object.keys(SLIDERS) as (keyof Volumes)[]) set(name, 1);
}

/** Plays a sample of that kind of sound at the new level. */
function try_out(name: keyof Volumes): void {
    const loops = name === 'master' ? undefined : LOOP_SAMPLES[name];
    if (loops !== undefined) { bench_sound.sample(loops); return; }
    const cue = name === 'master' ? 'success' : (Object.keys(CUES) as Cue[]).find(candidate => CUES[candidate].group === name);
    if (cue !== undefined) bench_sound.play(cue);
}
</script>

<style scoped>
.volumes { display: grid; gap: 0.35rem; border: 0; padding: 0; margin: 0.5rem 0; min-width: 0; }
.volumes__notice { margin: 0; opacity: 0.8; }
.volumes__sounds { display: flex; flex-wrap: wrap; gap: 0.25rem; max-height: 12rem; overflow: auto; margin-top: 0.4rem; }
.volumes__button, .volumes__notice button { justify-self: start; background: #2a2f38; color: inherit; border: 1px solid #444a55; border-radius: 4px; padding: 0.15rem 0.4rem; cursor: pointer; }
.volumes__row { display: grid; grid-template-columns: 1fr 6.5rem 3.6rem; gap: 0.5rem; align-items: center; }
.volumes__row input { width: 100%; min-width: 0; }
.volumes__row output { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
.volumes__row--master { font-weight: 600; }
</style>
