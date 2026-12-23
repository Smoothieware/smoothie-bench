<template>
  <div class="panel-runners" aria-hidden="true" inert data-testid="panel-runners">
    <!-- inert, and focus is handed back on blur: a panel page must never keep the workshop's keys. -->
    <iframe v-for="runner in runners" :key="`${runner.item_id}|${runner.url}`" ref="frames" :data-item="runner.item_id" :src="runner.url" :style="{ width: `${runner.width}px`, height: `${runner.height}px` }"
      title="Live machine screen (shown on the machine's panel)" tabindex="-1" />
  </div>
</template>

<script setup lang="ts">
// External
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';

// Ours
import type { BoardView } from '@shared-types/generated';
import { use_panel_runners } from '../../workshop/use_panel_runners';

/** Inputs. */
interface Props { directory?: ReadonlyMap<string, BoardView>; focused?: string }
const props = defineProps<Props>();
const frames = ref<HTMLIFrameElement[]>([]);
const { runners, on_message, forget } = use_panel_runners(() => props.directory, () => props.focused);

const listen = (event: MessageEvent): void => on_message(event, frames.value);
/** A panel page that focuses itself (inert does not stop it) would swallow the room's keys: hand focus back. */
const reclaim = (): void => {
    setTimeout(() => {
        const active = document.activeElement;
        if (active instanceof HTMLIFrameElement && frames.value.includes(active)) { active.blur(); window.focus(); }
    }, 0);
};
watch(runners, () => forget());
onMounted(() => { window.addEventListener('message', listen); window.addEventListener('blur', reclaim); });
onBeforeUnmount(() => { window.removeEventListener('message', listen); window.removeEventListener('blur', reclaim); });
</script>

<style scoped>
/* Drawn off screen but really laid out, so the page inside keeps rendering. */
.panel-runners { position: fixed; left: -4000px; top: 0; pointer-events: none; opacity: 1; }
.panel-runners iframe { border: 0; display: block; }
</style>
