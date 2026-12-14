<template>
  <div class="computer" role="dialog" aria-modal="true" aria-label="Computer screen" data-testid="computer" @keydown.esc="on_escape">
    <div class="computer__laptop">
      <div class="computer__screen pixel-os" :style="CURSORS">
        <div ref="desktop" class="computer__desktop" data-testid="desktop" @pointerdown="on_desktop_press">
          <DesktopWallpaper />
          <div ref="icon_layer" class="computer__icons">
            <button v-for="entry in apps" :key="entry.id" type="button" class="computer__icon" :class="{ 'computer__icon--selected': selected === entry.id }" :data-testid="`icon-${entry.id}`" @click="open(entry.id)">
              <PixelSprite :sprite="app_icon(entry.id)" :scale="3" /><span class="computer__icon-label">{{ entry.title }}</span>
            </button>
          </div>
          <DesktopWindow
            v-for="entry in state.windows"
            v-show="!entry.is_minimised"
            :id="entry.id"
            :key="entry.id"
            :data-window-id="entry.id"
            :title="title_of(entry.id)"
            :icon="app_icon(entry.id)"
            :rect="entry.rect"
            :z="entry.z"
            :is_focused="state.focused === entry.id"
            :is_maximised="entry.is_maximised"
            @focus="focus(entry.id)"
            @minimise="state = minimise_window(state, entry.id)"
            @maximise="state = toggle_maximise(state, entry.id)"
            @close="close(entry.id)"
            @drag="(kind, from, delta) => drag(entry.id, kind, from, delta)"
          >
            <template v-if="source_of(entry.id)?.kind === 'slot'"><slot :name="entry.id" /></template>
            <iframe v-else-if="source_of(entry.id)?.kind === 'page'" class="computer__page" :title="title_of(entry.id)" :src="page_url(entry.id)" />
            <FeedsSpeedsApp v-else-if="entry.id === 'feeds'" />
            <NotesApp v-else-if="entry.id === 'notes'" />
            <CalculatorApp v-else-if="entry.id === 'calculator'" />
          </DesktopWindow>
        </div>
        <DesktopTaskbar ref="taskbar" :apps="apps" :windows="state.windows" :focused="state.focused" :now="now" @open="open" @task="on_task" @show_desktop="state = minimise_all(state)" @close_lid="emit('close')" />
        <div class="computer__glass" aria-hidden="true" />
      </div>
      <div class="computer__chin">
        <span class="computer__led" aria-hidden="true" />
        <span class="computer__brand">{{ device_name }}</span>
        <button type="button" class="computer__lid" data-testid="computer-close" @click="emit('close')">Close lid (Esc)</button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import { computed, inject, onBeforeUnmount, onMounted, ref } from 'vue';

// Ours
import CalculatorApp from './CalculatorApp.vue';
import { bench_sound } from '../../sound';
import DesktopTaskbar from './desktop/DesktopTaskbar.vue';
import DesktopWallpaper from './desktop/DesktopWallpaper.vue';
import DesktopWindow from './desktop/DesktopWindow.vue';
import FeedsSpeedsApp from './FeedsSpeedsApp.vue';
import NotesApp from './NotesApp.vue';
import PixelSprite from './desktop/PixelSprite.vue';
import { ARROW_CURSOR, HAND_CURSOR, app_icon } from '../../workshop/pixel_art/desktop_icons';
import { close_window, empty_desktop, focus_window, minimise_all, minimise_window, move_window, open_window, resize_window, toggle_maximise, window_of } from '../../workshop/desktop_windows';
import type { DesktopArea, DesktopRect, DesktopState } from '../../workshop/desktop_windows';
import { embed_url, visible_apps } from '../../workshop/computer_apps';
import type { AppSource } from '../../workshop/computer_apps';
import { sprite_cursor } from '../../workshop/pixel_art/sprite';
import { ui_preferences_key } from '../../stores/ui_preferences';
import '../../styles/pixel_os.css';

/** Inputs. */
interface Props {
    /** The control-software icon appears after the first machine order and stays (plan 20 section 20.3). */
    has_control: boolean;
    /** Name printed under the screen. */
    device_name?: string;
}
const props = withDefaults(defineProps<Props>(), { device_name: 'Laptop' });
const emit = defineEmits<{ close: [] }>();

/** The pixel mouse pointers, handed to the theme as CSS variables. */
const CURSORS = {
    '--px-cursor-arrow': sprite_cursor(ARROW_CURSOR, 2, { x: 0, y: 0 }, 'default'),
    '--px-cursor-hand': sprite_cursor(HAND_CURSOR, 2, { x: 5, y: 0 }, 'pointer'),
};

const preferences = inject(ui_preferences_key, undefined);
const apps = computed(() => visible_apps(props.has_control, preferences?.value.developer_mode));
const state = ref<DesktopState>(empty_desktop());
/** The icon last clicked, drawn highlighted as on a real desktop. */
const selected = ref<string | null>(null);
const desktop = ref<HTMLElement | null>(null);
const icon_layer = ref<HTMLElement | null>(null);
const taskbar = ref<InstanceType<typeof DesktopTaskbar> | null>(null);

const now = ref(new Date());
const timer = window.setInterval(() => { now.value = new Date(); }, 15000);
function on_message(event: MessageEvent): void {
    const data = event.data as { type?: string } | null;
    if (event.origin !== window.location.origin || data?.type !== 'workshop-escape') return;
    const frame = Array.from(document.querySelectorAll<HTMLIFrameElement>('.computer__page')).find(page => page.contentWindow === event.source);
    step_back(frame?.closest<HTMLElement>('[data-window-id]')?.dataset.windowId ?? null);
}
/** A click into an embedded page never reaches this document; the page taking the focus is the sign of it. */
function on_blur(): void {
    window.setTimeout(() => {
        const owner = document.activeElement instanceof HTMLIFrameElement ? document.activeElement.closest<HTMLElement>('[data-window-id]') : null;
        const id = owner?.dataset.windowId;
        if (id !== undefined && state.value.focused !== id) state.value = focus_window(state.value, id);
    }, 0);
}
onMounted(() => { window.addEventListener('message', on_message); window.addEventListener('blur', on_blur); });
onBeforeUnmount(() => { window.clearInterval(timer); window.removeEventListener('message', on_message); window.removeEventListener('blur', on_blur); });

/** The free desktop, measured now (the screen follows the browser window's size). */
function area(): DesktopArea {
    const box = desktop.value;
    // The icons themselves, not their grid box: a column-flow grid can report the whole desktop as its width.
    const icons = Array.from(icon_layer.value?.children ?? []) as HTMLElement[];
    const icons_right = Math.max(0, ...icons.map(icon => (icon_layer.value?.offsetLeft ?? 0) + icon.offsetLeft + icon.offsetWidth));
    return { width: box?.clientWidth ?? 960, height: box?.clientHeight ?? 560, icons_right };
}

function source_of(id: string): AppSource | undefined { return apps.value.find(entry => entry.id === id)?.source; }
function page_url(id: string): string { const source = source_of(id); return source?.kind === 'page' ? embed_url(source.path) : ''; }
function title_of(id: string): string { return apps.value.find(entry => entry.id === id)?.title ?? id; }

/** Opens an app's window, or brings it forward when it is already open. */
function open(id: string): void {
    selected.value = id;
    if (window_of(state.value, id) === undefined) bench_sound.play('window_open');
    state.value = open_window(state.value, id, area());
}
function focus(id: string): void { if (state.value.focused !== id) state.value = focus_window(state.value, id); }
function close(id: string): void { bench_sound.play('window_close'); state.value = close_window(state.value, id); }
/** A taskbar button: forward when behind or minimised, minimised when already in front, as on a real taskbar. */
function on_task(id: string): void {
    taskbar.value?.close_menu();
    state.value = state.value.focused === id ? minimise_window(state.value, id) : focus_window(state.value, id);
}
function drag(id: string, kind: 'move' | 'resize', from: DesktopRect, delta: { x: number; y: number }): void {
    state.value = kind === 'move' ? move_window(state.value, id, from, delta, area()) : resize_window(state.value, id, from, delta, area());
}
/** A press on the bare desktop folds the start menu, clears the icon highlight and takes the focus from the windows. */
function on_desktop_press(event: PointerEvent): void {
    taskbar.value?.close_menu();
    const target = event.target as Element;
    if (target.closest('[data-window-id]') !== null) return;
    if (target.closest('button') === null) selected.value = null;
    state.value = { ...state.value, focused: null };
}
/** Escape from a key press inside the computer. */
function on_escape(event: KeyboardEvent): void {
    const owner = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-window-id]') : null;
    if (step_back(owner?.dataset.windowId ?? null)) event.stopPropagation();
}
/** Escape folds the start menu, else minimises the window the keys are in, else closes the computer; true when it stayed open. */
function step_back(window_id: string | null): boolean {
    if (taskbar.value?.close_menu() === true) return true;
    if (window_id !== null && window_of(state.value, window_id)?.is_minimised === false) { state.value = minimise_window(state.value, window_id); return true; }
    emit('close');
    return false;
}
</script>

<style scoped>
.computer { position: absolute; inset: 0; display: grid; place-items: center; background: rgba(8, 9, 18, 0.78); z-index: 15; }

/* The laptop's lid: graphite plastic with stepped pixel corners. */
.computer__laptop {
  --corner: polygon(8px 0, calc(100% - 8px) 0, calc(100% - 8px) 4px, calc(100% - 4px) 4px, calc(100% - 4px) 8px, 100% 8px, 100% calc(100% - 8px), calc(100% - 4px) calc(100% - 8px), calc(100% - 4px) calc(100% - 4px), calc(100% - 8px) calc(100% - 4px), calc(100% - 8px) 100%, 8px 100%, 8px calc(100% - 4px), 4px calc(100% - 4px), 4px calc(100% - 8px), 0 calc(100% - 8px), 0 8px, 4px 8px, 4px 4px, 8px 4px);
  /* The laptop fills the view but for a thin margin, so the room still shows around it. */
  width: calc(100% - 2rem);
  height: calc(100% - 2rem);
  display: flex;
  flex-direction: column;
  padding: 14px 14px 0;
  background: #2b2e3b;
  box-shadow: inset 4px 4px 0 #474b5e, inset -4px -4px 0 #17181f;
  clip-path: var(--corner);
}

.computer__screen {
  position: relative;
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: #0d1024;
  border: 4px solid #101118;
  box-shadow: 0 0 0 2px #3c4052;
}

.computer__desktop { position: relative; flex: 1; min-height: 0; overflow: hidden; }

/* Icons stand in columns down the left edge, top to bottom then left to right. */
.computer__icons {
  position: absolute;
  top: 0;
  left: 0;
  bottom: 0;
  display: grid;
  grid-auto-flow: column;
  grid-template-rows: repeat(auto-fill, 6.75rem);
  grid-auto-columns: 7.25rem;
  width: max-content;
  gap: 0.25rem 0.5rem;
  padding: 0.75rem;
  align-content: start;
}
.computer__icon {
  display: grid;
  justify-items: center;
  align-content: start;
  gap: 0.3rem;
  padding: 0.3rem 0.2rem;
  color: var(--px-text);
  font: inherit;
  background: none;
  border: 0;
}
.computer__icon :deep(svg) { filter: drop-shadow(2px 2px 0 rgba(6, 7, 16, 0.75)); }
.computer__icon-label {
  max-width: 100%;
  padding: 0 0.25rem;
  text-align: center;
  font-weight: 600;
  line-height: 1.2;
  /* Labels sit on the wallpaper, so they get a hard pixel shadow instead of a soft one. */
  text-shadow: 2px 2px 0 var(--px-ink);
}
.computer__icon:hover .computer__icon-label { background: rgba(12, 14, 26, 0.55); }
.computer__icon--selected .computer__icon-label { background: var(--px-teal-dark); text-shadow: none; outline: var(--px) dotted var(--px-text); outline-offset: 0; }
.computer__icon:focus-visible { outline: none; }
.computer__icon:focus-visible .computer__icon-label { outline: var(--px) dotted var(--px-amber); outline-offset: 0; }
.computer__icon:active :deep(svg) { transform: translate(2px, 2px); }

.computer__page { flex: 1; min-height: 20rem; width: 100%; border: 0; background: var(--px-night); }

/* The glass: faint scanlines and a hard highlight along the top-left, over everything but never in the way. */
.computer__glass {
  position: absolute;
  inset: 0;
  z-index: 20000;
  pointer-events: none;
  background: repeating-linear-gradient(180deg, transparent 0 2px, rgba(4, 5, 12, 0.1) 2px 4px);
  box-shadow: inset 2px 2px 0 rgba(242, 230, 201, 0.06);
}

/* The bezel under the screen, with the power light and the lid button. */
.computer__chin {
  display: flex;
  align-items: center;
  gap: 0.6rem;
  height: 2.5rem;
  padding: 0 0.5rem;
  font-family: 'Pixelify Sans', ui-monospace, monospace;
  -webkit-font-smoothing: none;
  color: #8d91a6;
}
.computer__led { width: 6px; height: 6px; background: #7fd17a; box-shadow: 0 0 0 2px #1d3a22; }
.computer__brand { margin-right: auto; letter-spacing: 0.04em; }
.computer__lid {
  height: 1.75rem;
  padding: 0 0.75rem;
  font: inherit;
  color: #d9d6e0;
  background: #393d4f;
  border: 2px solid #101118;
  box-shadow: inset 2px 2px 0 #565b72, inset -2px -2px 0 #1b1c25;
  cursor: pointer;
}
.computer__lid:hover { background: #474b60; }
.computer__lid:active { box-shadow: inset 2px 2px 0 #1b1c25, inset -2px -2px 0 #565b72; }
.computer__lid:focus-visible { outline: 2px dotted #f2a541; outline-offset: 2px; }
</style>
