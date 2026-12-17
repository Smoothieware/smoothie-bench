<template>
  <section class="settings" aria-label="Workshop settings" data-testid="workshop-settings">
    <header><strong>Workshop settings</strong>
      <Button size="small" text aria-label="Close the settings" @click="emit('close')"><IconX :size="14" /></Button>
    </header>
    <label v-for="option in OPTIONS" :key="option.key" class="settings__row">
      <input type="checkbox" :checked="settings[option.key]" :data-testid="`setting-${option.key}`" @change="emit('change', option.key, ($event.target as HTMLInputElement).checked)" />
      <span><strong>{{ option.label }}</strong><small>{{ option.help }}</small></span>
    </label>
    <label class="settings__row"><strong>Interface size</strong>
      <select :value="settings.interface_scale_percent" data-testid="setting-interface-scale" @change="emit('change', 'interface_scale_percent', Number(($event.target as HTMLSelectElement).value))">
        <option v-for="percent in INTERFACE_SCALES" :key="percent" :value="percent">{{ percent }} %</option>
      </select>
    </label>
    <label class="settings__row"><strong>Room light</strong>
      <select v-model="daylight_mode" data-testid="setting-daylight">
        <option value="clock">Follow the clock</option>
        <option value="day">Always day</option>
        <option value="night">Always night</option>
      </select>
    </label>
    <label><input v-model="skip_unboxing" type="checkbox" data-testid="setting-skip-unboxing"> Open parcels as they arrive</label>
    <VolumeSettings v-if="settings.sound" />
    <Button v-if="settings.steps_hidden" size="small" text label="Show the first steps again" @click="emit('change', 'steps_hidden', false)" />
  </section>
</template>

<script setup lang="ts">
// External
import { IconX } from '@tabler/icons-vue';
import Button from 'primevue/button';

// Ours
import VolumeSettings from './VolumeSettings.vue';
import { skip_unboxing } from '../../workshop/unboxing_preference';
import { daylight_mode } from '../../workshop/daylight_preference';
import { INTERFACE_SCALES } from '../../workshop/interface_scale';
import type { WorkshopSettings } from '@shared-types/generated';

type BoolKey = 'autoglue' | 'quick_add' | 'skip_unboxing' | 'reduced_motion' | 'sound' | 'confirm_delete' | 'high_contrast';
const OPTIONS: ReadonlyArray<{ key: BoolKey; label: string; help: string }> = [
    { key: 'high_contrast', label: 'High-contrast outlines', help: 'Thick yellow edges around the item under the pointer and the selected one.' },
    { key: 'sound', label: 'Sound', help: 'Sound effects for handling, switches, running machines, the shop and warnings. Volumes are below.' },
    { key: 'reduced_motion', label: 'Reduced motion', help: 'The camera jumps instead of gliding; animations are skipped.' },
    { key: 'skip_unboxing', label: 'Open parcels with one click', help: 'Skips the tape-cutting step.' },
    { key: 'quick_add', label: 'Quick add', help: 'Orders arrive on the bench already unpacked.' },
    { key: 'autoglue', label: 'Glue things put down on a work area', help: 'A part set on a machine table stays put until you free it.' },
    { key: 'confirm_delete', label: 'Ask before deleting for good', help: 'Items go to the trash first either way.' },
];

/** Inputs. */
interface Props {
    /** Current values. */
    settings: WorkshopSettings;
}
defineProps<Props>();
const emit = defineEmits<{ change: [key: keyof WorkshopSettings, value: boolean | number]; close: [] }>();
</script>

<style scoped>
.settings { position: absolute; right: 0.75rem; top: 6.25rem; width: 20rem; display: grid; gap: 0.5rem; background: rgba(34, 37, 44, 0.96); padding: 0.75rem; border-radius: 8px; z-index: 12; max-height: calc(100% - 7.25rem); overflow-y: auto; }
.settings header { display: flex; align-items: center; }
.settings header button { margin-left: auto; }
.settings__row { display: flex; gap: 0.5rem; align-items: flex-start; }
.settings__row select { margin-left: auto; background: #2c3039; color: inherit; border: 1px solid #444a55; border-radius: 4px; }
.settings__row small { display: block; opacity: 0.65; }
</style>
