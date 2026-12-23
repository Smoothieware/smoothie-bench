<template>
  <PanelScreenRunners :directory="directory" :focused="focused_item" />
  <svg v-if="line" class="leader" aria-hidden="true">
    <line v-bind="line" stroke="white" stroke-width="2" />
    <circle :cx="line.x1" :cy="line.y1" r="4" fill="white" />
  </svg>
  <aside v-if="screen !== null" class="control-dock" :style="{ width: `${dock_px}px` }" role="dialog" aria-label="Machine control screen" data-testid="control-dock" tabindex="-1" @keydown.esc="on_element_escape">
    <div class="control-dock__grip" role="separator" aria-label="Control screen width" aria-orientation="vertical" tabindex="0"
      :aria-valuemin="control.minimum_px" :aria-valuemax="control.maximum_px" :aria-valuenow="dock_px" :aria-valuetext="`${dock_px} pixels`"
      title="Drag to resize. Double click to reset." @pointerdown="size.start" @pointermove="size.move" @pointerup="size.end" @pointercancel="size.end"
      @lostpointercapture="size.end" @dblclick="size.reset" @keydown.left.stop.prevent="size.adjust(16)" @keydown.right.stop.prevent="size.adjust(-16)" @keydown.home.stop.prevent="size.reset" />
    <header class="control-dock__bar">
      <strong>{{ machine?.name ?? definition?.name ?? 'Control screen' }} · {{ screen.size }}&Prime; touch screen</strong>
      <span :data-state="link_state" data-testid="control-dock-state">{{ state_text }}</span>
      <a v-if="url" :href="url" target="_blank" rel="noopener" class="control-dock__pop" aria-label="Open the control screen in its own tab" data-testid="control-dock-popout"><IconExternalLink :size="16" aria-hidden="true" /></a>
      <Button size="small" text rounded aria-label="Close the control screen (Esc)" data-testid="control-dock-close" @click="close"><IconX :size="16" aria-hidden="true" /></Button>
    </header>
    <p v-if="control.notice !== null" class="control-dock__note" role="status" data-testid="control-dock-notice">{{ control.notice }}</p>
    <p v-if="staged === false || problem" class="control-dock__note" role="alert" data-testid="control-dock-missing">
      {{ problem || 'The control screen software is unavailable. Check that tools/stage_control.sh has been run.' }}
      <Button size="small" text label="Retry" @click="retry" />
    </p>
    <p v-else-if="state_text === 'machine off'" class="control-dock__note" role="status" data-testid="control-dock-off">Switch the machine on to connect its screen.</p>
    <p v-else-if="held" class="control-dock__note" role="status">{{ held }}</p>
    <p v-else-if="link_state === 'disconnected'" class="control-dock__note" role="status">Waiting for the board. <Button size="small" text label="Reload screen" @click="retry" /></p>
    <div class="control-dock__frame" :style="{ aspectRatio: `${screen.width} / ${screen.height}` }">
      <span v-if="link_state === 'loading interface'" class="control-dock__loading" role="status">Loading the machine’s control screens…</span>
      <iframe v-if="url" :key="frame_key" ref="frame" :src="url" :inert="link_state === 'loading interface'" title="smoothie-control touch screen" allow="fullscreen" data-testid="control-dock-frame" />
    </div>
  </aside>
</template>

<script setup lang="ts">
// External
import { IconExternalLink, IconX } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';

// Ours
import type { BoardView } from '@shared-types/generated';
import { use_control_display } from '../../workshop/use_control_display';
import { use_dock_size } from '../../workshop/use_dock_size';
import { use_control_screen_store } from '../../stores/control_screen';
import { use_workshop_store } from '../../stores/workshop';
import { CONTROL_SCREENS } from '../../workshop/control_screen';
import { use_panel_buttons } from '../../workshop/use_panel_buttons';
import PanelScreenRunners from './PanelScreenRunners.vue';

/** Inputs. */
interface Props {
    anchor?: () => { x: number; y: number } | null | undefined;
    /** The machine whose panel carries the screen, when the page knows it (the room names it by the click). */
    machine_id?: string;
    session_id?: string;
    session_board?: string;
    directory?: ReadonlyMap<string, BoardView>;
    focused_item?: string;
    shortcuts?: boolean;
    /** False when the page's single Escape chain closes this dock, so one press is never taken twice. */
    owns_escape?: boolean;
}
const props = defineProps<Props>();
const control = use_control_screen_store();
const store = use_workshop_store();
const frame = ref<HTMLIFrameElement | null>(null);
const screen = computed(() => control.screen);
const dock_px = computed(() => control.dock_px);
const size = use_dock_size(() => props.machine_id);
const { machine, definition, url, frame_key, staged, problem, held, link_state, state_text, retry } = use_control_display(props);

const line = ref<{ x1: number; y1: number; x2: number; y2: number } | null>(null);
/** Track the actual display while orbiting, resizing or moving the machine. */
watch(frame, (element, _, cleanup) => {
    line.value = null;
    if (!element || !props.anchor) return;
    let animation = 0;
    function project(): void {
        const point = props.anchor?.();
        const rect = element?.getBoundingClientRect();
        line.value = point && rect && point.x < rect.left
            ? { x1: point.x, y1: point.y, x2: rect.left, y2: rect.top + rect.height / 2 } : null;
        animation = requestAnimationFrame(project);
    }
    project();
    cleanup(() => cancelAnimationFrame(animation));
});

function close(): void { control.close(); }

/** The page inside the frame may talk back: Esc closes the dock. */
function on_message(event: MessageEvent): void {
    if (event.origin !== window.location.origin || event.source !== frame.value?.contentWindow) return;
    const data: unknown = event.data;
    if (typeof data !== 'object' || data === null) return;
    const message = data as { type?: unknown; state?: unknown };
    if (message.type === 'control.escape') close();
    else if (message.type === 'control.connection') {
        link_state.value = message.state === 'connected' || message.state === 'disconnected' ? message.state : 'connecting';
    }
}

/** An Escape inside the dock closes it when this dock owns Escape. */
function on_element_escape(): void { if (props.owns_escape !== false) close(); }

/** Esc steps back: it closes the dock before the room reacts to it. */
function on_escape(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || !control.is_open || props.owns_escape === false) return;
    if (props.shortcuts === false) return;
    event.preventDefault();
    event.stopPropagation();
    close();
}

/** C toggles the dock: it closes an open one and reopens the last closed one (never while typing). */
function on_shortcut(event: KeyboardEvent): void {
    if (event.key.toLowerCase() !== 'c' || event.ctrlKey || event.metaKey || event.altKey) return;
    const target = event.target as HTMLElement | null;
    if (target !== null && (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName))) return;
    if (props.shortcuts === false || event.repeat || event.defaultPrevented) return;
    if (control.is_open) close();
    else if (props.focused_item) control.open(control.screen_for(props.focused_item, CONTROL_SCREENS[0]), props.focused_item);
    else if (props.machine_id) control.open(CONTROL_SCREENS[0]);
    else {
        const id = control.last_closed?.machine_id;
        const item = id ? store.workshop?.items[id] : null;
        if (!item || item.location === 'trash' || !control.reopen()) return;
    }
    event.preventDefault();
}

use_panel_buttons(() => props.directory, () => props.session_id, () => props.focused_item);

const on_resize = (): void => control.set_viewport(window.innerWidth);
onMounted(() => { if (import.meta.env.DEV) (window as unknown as { __control?: unknown }).__control = { press: (name: string, id: string) => control.press_button(name, id) };
    window.addEventListener('message', on_message); window.addEventListener('keydown', on_escape, true); window.addEventListener('keydown', on_shortcut); window.addEventListener('resize', on_resize); on_resize(); if (props.machine_id && !store.workshop) void store.load(); });
onBeforeUnmount(() => {
    window.removeEventListener('message', on_message);
    window.removeEventListener('keydown', on_escape, true);
    window.removeEventListener('keydown', on_shortcut);
    window.removeEventListener('resize', on_resize);
    control.close();
});
</script>

<style scoped>
.control-dock__grip { position: absolute; inset: 0 auto 0 0; width: .9rem; cursor: ew-resize; touch-action: none; display: grid; place-items: center; }
.control-dock__grip::after { content: ''; width: 4px; height: 3.5rem; border-radius: 3px; background: #89929d; }
.control-dock__grip:hover::after, .control-dock__grip:focus-visible::after { background: #8be5cd; }
.leader { position: fixed; inset: 0; width: 100%; height: 100%; pointer-events: none; z-index: 10; filter: drop-shadow(0 1px 2px #000); }
.control-dock { position: fixed; top: 3.2rem; right: .75rem; z-index: 11; box-sizing: border-box; padding-left: .9rem; max-height: calc(100dvh - 4rem); overflow: auto; color: white; }
.control-dock__bar { display: flex; align-items: center; width: fit-content; margin-left: auto; background: #101820; border-radius: .6rem .6rem 0 0; }
.control-dock__bar strong, .control-dock__bar span { position: absolute; clip-path: inset(50%); width: 1px; height: 1px; overflow: hidden; }
/* Status changes must never move a touch target under the pointer. */
.control-dock { display: grid; grid-template-columns: minmax(0, 1fr); }
.control-dock__note { order: 1; background: #101820; padding: .5rem; }
.control-dock__pop { color: inherit; display: inline-flex; padding: 0.3rem; }
.control-dock__note { margin: 0; font-size: 0.8rem; opacity: 0.85; }
.control-dock__frame { flex: 0 0 auto; width: 100%; background: #000; border-radius: 0.5rem; overflow: hidden; border: 0.35rem solid #050505; box-sizing: border-box; }
.control-dock__frame iframe { width: 100%; height: 100%; border: 0; display: block; }
.control-dock__frame {
    position: relative;
    /* Keep composited touchscreen layers inside the bezel during redraws. */
    contain: paint;
    isolation: isolate;
    clip-path: inset(0 round 5px);
}
.control-dock__loading { position: absolute; inset: 0; display: grid; place-items: center; padding: 1rem; text-align: center; color: #eef6ff; background: #101820; }
</style>
