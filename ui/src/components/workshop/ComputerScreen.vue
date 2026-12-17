<template>
  <div class="computer" role="dialog" aria-modal="true" aria-label="Computer screen" data-testid="computer" @click.self="emit('close')" @keydown.esc.stop="on_escape">
    <div class="computer__laptop">
      <div ref="lit" class="computer__screen pixel-os" :style="CURSORS">
        <div ref="desktop" tabindex="-1" class="computer__desktop" data-testid="desktop" @pointerdown="on_desktop_press">
          <DesktopWallpaper />
          <div ref="icon_layer" class="computer__icons">
            <button v-for="entry in apps" :key="entry.id" type="button" class="computer__icon" :class="{ 'computer__icon--selected': selected === entry.id }" :data-testid="`icon-${entry.id}`" @click="open(entry.id, $event)">
              <PixelSprite :sprite="app_icon(entry.id)" :scale="3" /><span class="computer__icon-label">{{ entry.title }}</span>
            </button>
          </div>
          <DesktopWindow
            v-for="entry in state.windows"
            :ref="element => keep_window(entry.id, element)"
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
            :is_hidden="is_hidden(state, entry.id)"
            @focus="session.focus(entry.id)"
            @minimise="minimise(entry.id)"
            @maximise="session.maximise(entry.id)"
            @close="close(entry.id)"
            @drag="(kind, from, delta) => session.drag(entry.id, { kind, from, delta })"
            @drag_end="session.drag_end"
          >
            <template v-if="!session.is_started(entry.id)" />
            <template v-else-if="source_of(entry.id)?.kind === 'slot'"><slot :name="entry.id" :open_app="open" /></template>
            <iframe v-else-if="source_of(entry.id)?.kind === 'page'" class="computer__page" :title="title_of(entry.id)" :src="page_url(entry.id)" />
            <FeedsSpeedsApp v-else-if="entry.id === 'feeds'" />
            <NotesApp v-else-if="entry.id === 'notes'" />
            <CalculatorApp v-else-if="entry.id === 'calculator'" />
          </DesktopWindow>
        </div>
        <DesktopTaskbar ref="taskbar" :apps="apps" :windows="state.windows" :focused="state.focused" :now="now" @open="open" @task="on_task" @show_desktop="session.show_desktop" @close_lid="emit('shut')" />
        <div v-if="is_dropping" class="computer__drop" role="status" data-testid="computer-drop">
          <strong>{{ drop_label === undefined ? 'Drop to open without a machine' : `Drop to edit for ${drop_label}` }}</strong>
          <span>One G-code file, up to 4 MiB. It opens as a local draft: nothing is saved to a card and nothing starts.</span>
        </div>
        <div v-if="notice !== null" class="computer__notice" data-testid="computer-notice">
          <p role="status">{{ notice }}</p>
          <button type="button" class="computer__lid" aria-label="Dismiss this message" data-testid="computer-notice-close" @click="emit('dismiss')">OK</button>
        </div>
        <div class="computer__glass" aria-hidden="true" />
      </div>
      <div class="computer__chin">
        <span class="computer__led" aria-hidden="true" />
        <span class="computer__brand">{{ device_name }}</span>
        <button v-if="can_pair && state.windows.length > 1" type="button" class="computer__lid" title="Tile the two most recently used programs" data-testid="computer-pair" @click="session.pair">Tile two</button>
        <button type="button" class="computer__lid" data-testid="computer-back" @click="emit('close')">Back to room</button>
        <button type="button" class="computer__lid" data-testid="computer-close" @click="emit('shut')">Close lid</button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import { computed, inject, nextTick, onBeforeUnmount, onMounted, ref } from 'vue';
import type { ComponentPublicInstance } from 'vue';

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
import { window_of } from '../../workshop/desktop_windows';
import type { DesktopArea } from '../../workshop/desktop_windows';
import { is_hidden } from '../../workshop/desktop_restore';
import { use_desktop_session } from '../../workshop/use_desktop_session';
import { use_services } from '../../services';
import { embed_url, visible_apps } from '../../workshop/computer_apps';
import type { AppSource } from '../../workshop/computer_apps';
import { sprite_cursor } from '../../workshop/pixel_art/sprite';
import { ui_preferences_key } from '../../stores/ui_preferences';
import '../../styles/pixel_os.css';

/** Inputs. */
interface Props {
    /** The control-software icon appears after the first machine order and stays (plan 20 section 20.3). */
    has_control: boolean;
    /** The laptop in the room; its windows are kept under this name. */
    laptop_id?: string;
    /** Name printed under the screen. */
    device_name?: string;
    /** A file from the real desktop is being dragged over the page. */
    is_dropping?: boolean;
    /** The machine and bench a dropped program would be for; none when no live machine is linked. */
    drop_label?: string;
    /** Something to tell the player on the laptop itself. */
    notice?: string | null;
}
const props = withDefaults(defineProps<Props>(), { device_name: 'Laptop', laptop_id: undefined, drop_label: undefined, notice: null });
const emit = defineEmits<{ close: []; shut: []; file_drag: []; dismiss: [] }>();

/** The pixel mouse pointers, handed to the theme as CSS variables. */
const CURSORS = {
    '--px-cursor-arrow': sprite_cursor(ARROW_CURSOR, 2, { x: 0, y: 0 }, 'default'),
    '--px-cursor-hand': sprite_cursor(HAND_CURSOR, 2, { x: 5, y: 0 }, 'pointer'),
};

const preferences = inject(ui_preferences_key, undefined);
const apps = computed(() => visible_apps(props.has_control, preferences?.value.developer_mode));
const allowed = computed(() => new Set(apps.value.map(entry => entry.id)));
const session = use_desktop_session({ laptop_id: props.laptop_id, allowed: () => allowed.value, measure: area, storage: use_services().workshop_desktops });
const { state, can_pair } = session;
/** The icon last clicked, drawn highlighted as on a real desktop. */
const selected = ref<string | null>(null);
const desktop = ref<HTMLElement | null>(null);
/** The lit screen inside the laptop's frame: the only place a file can be dropped. */
const lit = ref<HTMLElement | null>(null);
const icon_layer = ref<HTMLElement | null>(null);
const taskbar = ref<InstanceType<typeof DesktopTaskbar> | null>(null);

const now = ref(new Date());
const timer = window.setInterval(() => { now.value = new Date(); }, 15000);
function on_message(event: MessageEvent): void {
    const data = event.data as { type?: string } | null;
    if (event.origin !== window.location.origin || (data?.type !== 'workshop-escape' && data?.type !== 'workshop-file-drag')) return;
    const frame = Array.from(desktop.value?.querySelectorAll<HTMLIFrameElement>('.computer__page') ?? []).find(page => page.contentWindow === event.source);
    if (!frame) return;
    if (data.type === 'workshop-file-drag') { emit('file_drag'); return; }
    step_back(frame?.closest<HTMLElement>('[data-window-id]')?.dataset.windowId ?? null);
}
/** A click into an embedded page never reaches this document; the page taking the focus is the sign of it. */
function on_blur(): void {
    window.clearTimeout(blur_timer);
    blur_timer = window.setTimeout(() => {
        const owner = document.activeElement instanceof HTMLIFrameElement ? document.activeElement.closest<HTMLElement>('[data-window-id]') : null;
        const id = owner?.dataset.windowId;
        if (owner && desktop.value?.contains(owner) && id !== undefined) session.focus(id);
    }, 0);
}
let blur_timer = 0;
let observer: ResizeObserver | null = null;
onMounted(() => {
    window.addEventListener('message', on_message);
    window.addEventListener('blur', on_blur);
    desktop.value?.focus({ preventScroll: true });
    session.resized();
    // Keeps even minimised windows reachable after rotating the display.
    if (desktop.value && typeof ResizeObserver !== 'undefined') {
        observer = new ResizeObserver(session.resized);
        observer.observe(desktop.value);
    }
});
onBeforeUnmount(() => {
    observer?.disconnect();
    window.clearTimeout(blur_timer);
    window.clearInterval(timer);
    window.removeEventListener('message', on_message);
    window.removeEventListener('blur', on_blur);
});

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

const windows = new Map<string, InstanceType<typeof DesktopWindow>>();
/** Keeps the window components, to put the keys back inside one. */
function keep_window(id: string, element: Element | ComponentPublicInstance | null): void {
    if (element === null) windows.delete(id);
    else windows.set(id, element as InstanceType<typeof DesktopWindow>);
}
/** After an activation by key, the keys go on inside the window. A mouse leaves the focus where it clicked. */
function follow_keys(id: string, event?: Event): void {
    if (event instanceof MouseEvent && event.detail === 0) void nextTick(() => windows.get(id)?.focus_inside());
}

/** Opens an app's window, or brings it forward when it is already open. */
function open(id: string, event?: Event): void {
    selected.value = id;
    if (window_of(state.value, id) === undefined) bench_sound.play('window_open');
    session.open(id);
    follow_keys(id, event);
}
defineExpose({ open: (id: string): void => open(id), lit });
/** Hides a window; the keys stay on the desktop instead of getting lost. */
function minimise(id: string): void { session.minimise(id); desktop.value?.focus({ preventScroll: true }); }
function close(id: string): void { bench_sound.play('window_close'); session.close(id); desktop.value?.focus({ preventScroll: true }); }
/** A taskbar button: forward when behind or minimised, minimised when already in front, as on a real taskbar. */
function on_task(id: string, event?: Event): void {
    taskbar.value?.close_menu();
    if (state.value.focused === id) { session.minimise(id); return; }
    session.focus(id);
    follow_keys(id, event);
}
/** A press on the bare desktop folds the start menu, clears the icon highlight and takes the focus from the windows. */
function on_desktop_press(event: PointerEvent): void {
    taskbar.value?.close_menu();
    const target = event.target as Element;
    if (target.closest('[data-window-id]') !== null) return;
    if (target.closest('button') === null) selected.value = null;
    session.blur();
}
/** Escape from a key press inside the computer. */
function on_escape(event: KeyboardEvent): void {
    const owner = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-window-id]') : null;
    step_back(owner?.dataset.windowId ?? null);
}
/** Escape folds the start menu, else minimises the window the keys are in, else closes the computer; true when it stayed open. */
function step_back(window_id: string | null): boolean {
    if (taskbar.value?.close_menu() === true) return true;
    if (window_id !== null && window_of(state.value, window_id)?.is_minimised === false) { minimise(window_id); return true; }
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
  /* Clip, not hidden: focus or a search must never scroll the screen out of its frame. */
  overflow: clip;
  background: #0d1024;
  border: 4px solid #101118;
  box-shadow: 0 0 0 2px #3c4052;
}

.computer__desktop { outline: none; position: relative; flex: 1; min-height: 0; overflow: clip; }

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
  max-width: 100%;
  overflow: auto;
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

/* Over every window and embedded page while a file is dragged, so that the drop lands here and not in one of them. */
.computer__drop {
  position: absolute;
  inset: 0;
  z-index: 19999;
  display: grid;
  place-content: center;
  justify-items: center;
  gap: 0.5rem;
  padding: 1rem;
  text-align: center;
  background: rgba(12, 14, 26, 0.88);
  outline: 4px dashed var(--px-teal);
  outline-offset: -16px;
}
.computer__drop strong { font-size: 1.4rem; overflow-wrap: anywhere; }

/* A message from the laptop, above its windows and clear of the taskbar. */
.computer__notice {
  position: absolute;
  right: 0.75rem;
  bottom: 3.5rem;
  z-index: 19998;
  display: flex;
  align-items: center;
  gap: 0.75rem;
  max-width: min(32rem, calc(100% - 1.5rem));
  padding: 0.6rem 0.75rem;
  background: var(--px-face-raised);
  border: var(--px) solid var(--px-ink);
  box-shadow: var(--px-bevel-out);
}
.computer__notice p { flex: 1; margin: 0; overflow-wrap: anywhere; }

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
.computer__brand { min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; margin-right: auto; letter-spacing: 0.04em; }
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
@media (max-width: 640px), (max-height: 480px) {
  .computer__laptop { width: 100%; height: 100%; padding: 4px 4px 0; }
  .computer__chin { gap: 0.3rem; padding: 0 0.25rem; }
  .computer__brand, .computer__led { display: none; }
  .computer__lid { padding: 0 0.35rem; white-space: nowrap; }
  .computer__icons { grid-template-rows: repeat(auto-fill, 6.25rem); }
}
</style>
