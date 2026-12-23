<template>
  <nav class="plate" data-camera-cover="top" aria-label="Machine camera" :style="{ maxWidth: 'calc(100% - ' + (covered + 16) + 'px)' }">
    <button type="button" title="Leave Machine View (Esc)" aria-label="Leave Machine View" data-testid="machine-view-leave" @click="emit('exit')"><IconArrowBackUp /></button>
    <button v-if="previous" type="button" :title="'Previous · ' + previous.label + ' (Page Up)'" :aria-label="'Previous machine ' + previous.label" @pointerdown="pressed = previous.id" @click="visit($event, previous.id)"><IconChevronLeft /></button>
    <strong :title="name">{{ name }}</strong>
    <button v-if="next" type="button" :title="'Next · ' + next.label + ' (Page Down)'" :aria-label="'Next machine ' + next.label" @pointerdown="pressed = next.id" @click="visit($event, next.id)"><IconChevronRight /></button>
    <button type="button" title="Front and fit (Home)" aria-label="Front and fit" @click="emit('action', 'home')"><IconHome /></button>
    <button type="button" :title="auto ? 'Auto camera is on: keeps the workpiece in view' : 'Auto camera: frame the workpiece'" :aria-pressed="auto" aria-label="Auto camera" data-testid="machine-view-auto" @click="emit('action', 'auto')"><IconViewfinder /></button>
    <button type="button" :title="problem ?? (following ? 'Stop following (F)' : 'Follow the endmill / nozzle (F)')" :aria-disabled="!!problem" :aria-pressed="following" aria-label="Follow tool" @click="!problem && emit('action', 'follow')"><IconCrosshair /></button>
    <button v-if="detail" type="button" :title="'Focus ' + detail" :aria-label="'Focus ' + detail" @click="emit('action', 'focus')"><IconZoomIn /></button>
    <button v-for="mode in backgrounds" :key="mode.name" type="button" :title="mode.name" :aria-label="mode.name" :aria-pressed="backdrop === mode.value" @click="emit('background', mode.value)"><component :is="mode.icon" /></button>
    <button type="button" :title="sound ? 'Mute sound' : 'Enable sound'" :aria-label="sound ? 'Mute sound' : 'Enable sound'" @click="emit('mute')"><IconVolume v-if="sound"/><IconVolumeOff v-else/></button>
    <button type="button" title="Settings" aria-label="Settings" @click="emit('settings')"><IconSettings /></button>
  </nav>
</template>

<script setup lang="ts">
// External
import { IconArrowBackUp, IconSettings, IconVolume, IconVolumeOff, IconBlur, IconSun, IconMoon, IconChevronLeft, IconChevronRight, IconHome, IconCrosshair, IconZoomIn, IconViewfinder } from '@tabler/icons-vue';

// Ours
import type { Destination } from '../../workshop/machine_destinations';

const backgrounds = [{ name: 'Blur workshop', icon: IconBlur, value: 0 }, { name: 'White backdrop', icon: IconSun, value: 1 }, { name: 'Dark backdrop', icon: IconMoon, value: -1 }];
defineProps<{ sound?: boolean; backdrop?: number; name: string; previous?: Destination; next?: Destination; covered: number; problem: string | null; following: boolean; auto: boolean; detail: string | null }>();
const emit = defineEmits<{ exit: []; background: [mode: number]; mute: []; settings: []; visit: [id: string]; action: [name: 'home' | 'follow' | 'focus' | 'auto'] }>();
let pressed: string | null = null;
/** A changed ordering between press and release must not select a different machine. */
function visit(event: MouseEvent, id: string): void {
    if (!event.detail || pressed === id) emit('visit', id);
    pressed = null;
}
</script>

<style scoped>
.plate { position: absolute; left: 8px; top: 8px; z-index: 8; display: flex; align-items: center; flex-wrap: wrap; padding: 3px; border: 1px solid #15191b; border-radius: 6px; background: linear-gradient(#51585a,#32373b); box-shadow: inset 0 1px #ffffff42,0 2px 4px #0006; color: #fff3d8; }
strong { max-width: 13rem; min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; font: 600 0.81rem system-ui; padding: 0 5px; text-shadow: 0 1px #111; }
button { display: grid; place-items: center; border: 0; border-radius: 3px; width: 36px; height: 36px; background: transparent; color: inherit; cursor: pointer; }
button:hover, button:focus-visible, button[aria-pressed=true] { color: #ffce75; background: #171d21; box-shadow: inset 0 2px 3px #0007; }
button[aria-disabled=true] { color: #c1c6c7; cursor: help; }
svg { width: 20px; height: 20px; filter: drop-shadow(0 1px #111); }
</style>
