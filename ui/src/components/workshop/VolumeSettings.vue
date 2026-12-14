<template>
  <fieldset class="volumes" data-testid="volume-settings">
    <legend>Volume</legend>
    <label v-for="(label, name) in SOUND_GROUPS" :key="name" class="volumes__row">
      <span>{{ label }}</span>
      <input type="range" min="0" max="1" step="0.1" :value="volumes[name]" :data-testid="`volume-${name}`" @change="set(name, Number(($event.target as HTMLInputElement).value))">
    </label>
    <details data-testid="sound-list">
      <summary>Try every sound</summary>
      <div class="volumes__sounds">
        <button v-for="(cue, name) in CUES" :key="name" type="button" :data-testid="`sound-${name}`" @click="bench_sound.play(name)">{{ cue.label }}</button>
      </div>
    </details>
  </fieldset>
</template>

<script setup lang="ts">
// External
import { ref } from 'vue';

// Ours
import { bench_sound } from '../../sound';
import { CUES, SOUND_GROUPS } from '../../sound/cues';
import type { Cue, SoundGroup } from '../../sound/cues';
import { load_volumes, save_volumes } from '../../sound/preferences';

const volumes = ref(load_volumes());

/** Saves one volume and plays a sample of that group at the new level. */
function set(group: SoundGroup, value: number): void {
    volumes.value = { ...volumes.value, [group]: value };
    save_volumes(volumes.value);
    const sample = (Object.keys(CUES) as Cue[]).find(name => CUES[name].group === group);
    if (sample !== undefined) bench_sound.play(sample);
}
</script>

<style scoped>
.volumes { border: 0; padding: 0; margin: 0.5rem 0; }
.volumes__sounds { display: flex; flex-wrap: wrap; gap: 0.25rem; max-height: 12rem; overflow: auto; margin-top: 0.4rem; }
.volumes__sounds button { background: #2a2f38; color: inherit; border: 1px solid #444a55; border-radius: 4px; padding: 0.15rem 0.4rem; cursor: pointer; }
.volumes__row { display: flex; justify-content: space-between; gap: 0.5rem; align-items: center; }
</style>
