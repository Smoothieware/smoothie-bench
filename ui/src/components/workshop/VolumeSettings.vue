<template>
  <fieldset class="volumes" data-testid="volume-settings">
    <legend>Volume</legend>
    <label v-for="(group, name) in SOUND_GROUPS" :key="name" class="volumes__row">
      <span>{{ group.label }}</span>
      <input type="range" min="0" max="1" step="0.1" :value="volumes[name]" :data-testid="`volume-${name}`" @change="set(name, Number(($event.target as HTMLInputElement).value))">
    </label>
  </fieldset>
</template>

<script setup lang="ts">
// External
import { ref } from 'vue';

// Ours
import { SOUND_GROUPS, SoundPlayer, browser_audio, load_volumes, save_volumes } from '../../workshop/sound';
import type { SoundGroup } from '../../workshop/sound';

const volumes = ref(load_volumes());
const preview = new SoundPlayer(browser_audio);

/** Saves one volume and plays a sample of that group at the new level. */
function set(group: SoundGroup, value: number): void {
    volumes.value = { ...volumes.value, [group]: value };
    save_volumes(volumes.value);
    const cue = SOUND_GROUPS[group].cues[0];
    if (cue !== undefined) preview.play(cue);
}
</script>

<style scoped>
.volumes { border: 0; padding: 0; margin: 0.5rem 0; }
.volumes__row { display: flex; justify-content: space-between; gap: 0.5rem; align-items: center; }
</style>
