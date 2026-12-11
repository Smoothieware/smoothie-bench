<template>
  <div class="computer" role="dialog" aria-modal="true" aria-label="Computer screen" data-testid="computer" @keydown.esc="on_escape">
    <div class="computer__frame">
      <header class="computer__bar">
        <span>{{ device_name }}</span>
        <Button text size="small" label="Close (Esc)" data-testid="computer-close" @click="emit('close')" />
      </header>
      <div v-show="active === null" class="computer__desktop" data-testid="desktop">
        <button v-for="entry in apps" :key="entry.id" type="button" class="computer__icon" :data-testid="`icon-${entry.id}`" @click="open(entry.id)">
          <component :is="icon_of(entry.id)" :size="36" aria-hidden="true" /><span>{{ entry.title }}</span>
        </button>
      </div>
      <div v-for="entry in apps.filter(candidate => opened.includes(candidate.id))" v-show="active === entry.id" :key="entry.id" class="computer__window" :data-testid="`window-${entry.id}`" role="region" :aria-label="entry.title">
        <div class="computer__titlebar">
          <strong>{{ entry.title }}</strong>
          <Button text size="small" label="Minimise" :data-testid="`minimise-${entry.id}`" @click="active = null" />
          <Button text size="small" label="Close window" :data-testid="`close-${entry.id}`" @click="close(entry.id)" />
        </div>
        <slot v-if="entry.source.kind === 'slot'" :name="entry.id" />
        <iframe v-else-if="entry.source.kind === 'page'" class="computer__page" :title="entry.title" :src="embed_url(entry.source.path)" />
        <FeedsSpeedsApp v-else-if="entry.id === 'feeds'" />
        <NotesApp v-else-if="entry.id === 'notes'" />
        <CalculatorApp v-else-if="entry.id === 'calculator'" />
      </div>
      <footer class="computer__taskbar" aria-label="Taskbar">
        <Button size="small" text :severity="active === null ? 'primary' : 'secondary'" label="Desktop" data-testid="taskbar-desktop" @click="active = null" />
        <Button v-for="id in opened" :key="id" size="small" text :label="title_of(id)" :aria-pressed="active === id" :data-testid="`task-${id}`" @click="active = id" />
        <time class="computer__clock" data-testid="clock" :datetime="now.toISOString()">{{ clock }}</time>
      </footer>
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import { IconCalculator, IconCamera, IconCpu, IconDeviceDesktopCog, IconFileText, IconListSearch, IconPlayerRecord, IconSettings, IconTools, IconWorld, IconCube3dSphere } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';

// Ours
import CalculatorApp from './CalculatorApp.vue';
import FeedsSpeedsApp from './FeedsSpeedsApp.vue';
import NotesApp from './NotesApp.vue';
import { embed_url, visible_apps } from '../../workshop/computer_apps';

/** Inputs. */
interface Props {
    /** The control-software icon appears after the first machine order and stays (plan 20 section 20.3). */
    has_control: boolean;
    /** Name shown in the title bar. */
    device_name?: string;
}
const props = withDefaults(defineProps<Props>(), { device_name: 'Laptop' });
const emit = defineEmits<{ close: [] }>();

const apps = computed(() => visible_apps(props.has_control));
const opened = ref<string[]>([]);
const active = ref<string | null>(null);
const now = ref(new Date());
const timer = window.setInterval(() => { now.value = new Date(); }, 15000);
function on_message(event: MessageEvent): void {
    const data = event.data as { type?: string } | null;
    if (event.origin === window.location.origin && data?.type === 'workshop-escape') on_escape(new KeyboardEvent('keydown', { key: 'Escape' }));
}
onMounted(() => window.addEventListener('message', on_message));
onBeforeUnmount(() => { window.clearInterval(timer); window.removeEventListener('message', on_message); });
const clock = computed(() => now.value.toTimeString().slice(0, 5));
const ICONS = { browser: IconWorld, control: IconDeviceDesktopCog, inventory: IconListSearch, simulation: IconCube3dSphere, builder: IconTools, boards: IconCpu, recordings: IconPlayerRecord, settings: IconSettings, feeds: IconCalculator, notes: IconFileText, camera: IconCamera } as const;

function icon_of(id: string): unknown { return ICONS[id as keyof typeof ICONS] ?? IconFileText; }
function title_of(id: string): string { return apps.value.find(entry => entry.id === id)?.title ?? id; }
function open(id: string): void { if (!opened.value.includes(id)) opened.value.push(id); active.value = id; }
function close(id: string): void { opened.value = opened.value.filter(candidate => candidate !== id); if (active.value === id) active.value = null; }
/** Escape leaves the open window for the desktop first, then closes the computer. */
function on_escape(event: KeyboardEvent): void {
    if (active.value !== null) { event.stopPropagation(); active.value = null; }
    else emit('close');
}
</script>

<style scoped>
.computer { position: absolute; inset: 0; display: grid; place-items: center; background: rgba(10, 11, 14, 0.75); z-index: 15; }
.computer__frame { width: min(60rem, 96%); height: min(38rem, 90%); background: #1f2229; border: 6px solid #444a55; border-radius: 10px; display: flex; flex-direction: column; overflow: hidden; }
.computer__bar { display: flex; justify-content: space-between; align-items: center; padding: 0.25rem 0.75rem; background: #2c3039; }
.computer__desktop { flex: 1; display: flex; gap: 1rem; padding: 1.25rem; flex-wrap: wrap; align-content: flex-start; }
.computer__icon { display: grid; justify-items: center; gap: 0.25rem; width: 6.5rem; padding: 0.5rem; background: none; border: 1px solid transparent; color: inherit; border-radius: 6px; cursor: pointer; }
.computer__icon:hover, .computer__icon:focus-visible { border-color: #5a82b4; background: #2a3342; }
.computer__window { flex: 1; min-height: 0; display: flex; flex-direction: column; gap: 0.4rem; padding: 0.5rem 0.75rem; overflow: auto; }
.computer__titlebar { display: flex; align-items: center; gap: 0.5rem; }
.computer__titlebar strong { margin-right: auto; }
.computer__page { flex: 1; min-height: 20rem; width: 100%; border: 0; background: #14161a; border-radius: 6px; }
.computer__taskbar { display: flex; align-items: center; gap: 0.25rem; padding: 0.15rem 0.5rem; background: #2c3039; }
.computer__clock { margin-left: auto; font-variant-numeric: tabular-nums; opacity: 0.85; }
</style>
