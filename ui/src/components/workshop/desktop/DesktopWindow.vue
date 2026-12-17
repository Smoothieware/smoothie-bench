<template>
  <section class="window" :class="{ 'window--focused': is_focused, 'window--maximised': is_maximised, 'window--moving': is_moving }" :style="placement_style" :data-testid="`window-${id}`" role="region" :aria-label="title" @pointerdown.capture="emit('focus')" @focusin="remember">
    <header ref="title_bar" tabindex="-1" class="window__title" @pointerdown="start_move" @dblclick="emit('maximise')">
      <PixelSprite :sprite="icon" :scale="1" />
      <strong class="window__name px-pixel-type">{{ title }}</strong>
      <button type="button" class="window__control" aria-label="Minimise" title="Minimise" :data-testid="`minimise-${id}`" @pointerdown.stop @click="emit('minimise')"><PixelSprite :sprite="GLYPHS.minimise" /></button>
      <button type="button" class="window__control" :aria-label="is_maximised ? 'Restore size' : 'Maximise'" :title="is_maximised ? 'Restore size' : 'Maximise'" :data-testid="`maximise-${id}`" @pointerdown.stop @click="emit('maximise')"><PixelSprite :sprite="is_maximised ? GLYPHS.restore : GLYPHS.maximise" /></button>
      <button type="button" class="window__control window__control--close" aria-label="Close window" title="Close window" :data-testid="`close-${id}`" @pointerdown.stop @click="emit('close')"><PixelSprite :sprite="GLYPHS.close" /></button>
    </header>
    <div class="window__body pixel-os__content">
      <slot />
    </div>
    <span v-if="!is_maximised" class="window__grip" aria-hidden="true" @pointerdown.stop="start_resize"><PixelSprite :sprite="GLYPHS.grip" /></span>
  </section>
</template>

<script setup lang="ts">
// External
import { computed, onBeforeUnmount, provide, ref } from 'vue';

// Ours
import PixelSprite from './PixelSprite.vue';
import { GLYPHS } from '../../../workshop/pixel_art/desktop_icons';
import type { PixelSprite as Sprite } from '../../../workshop/pixel_art/sprite';
import type { DesktopRect } from '../../../workshop/desktop_windows';
import { desktop_surface } from '../../../workshop/desktop_surface';

/** Inputs. */
interface Props {
    /** App id, used in the test ids. */
    id: string;
    title: string;
    icon: Sprite;
    rect: DesktopRect;
    z: number;
    is_focused: boolean;
    is_maximised: boolean;
    /** Minimised, or fully covered by a maximised window. */
    is_hidden?: boolean;
}
const props = defineProps<Props>();
const emit = defineEmits<{
    focus: [];
    minimise: [];
    maximise: [];
    close: [];
    /** A drag of the title bar or the grip, as the distance from where it started. */
    drag: [kind: 'move' | 'resize', from: DesktopRect, delta: { x: number; y: number }];
    /** The pointer let go of the title bar or the grip. */
    drag_end: [];
}>();

const title_bar = ref<HTMLElement | null>(null);
const title_presses = ref(0);
provide(desktop_surface, { is_active: computed(() => props.is_focused && !props.is_hidden), is_hidden: computed(() => props.is_hidden), title_presses });

let last_focused: HTMLElement | null = null;
/** Remembers where the keys were, so that coming back to the window finds the same place. */
function remember(event: FocusEvent): void { if (event.target instanceof HTMLElement) last_focused = event.target; }
/** Puts the keys back inside the window: where they were, or on the title bar when that is gone. */
function focus_inside(): void {
    const is_usable = last_focused !== null && last_focused.isConnected && !last_focused.matches(':disabled');
    (is_usable ? last_focused : title_bar.value)?.focus({ preventScroll: true });
    if (is_usable && document.activeElement !== last_focused) title_bar.value?.focus({ preventScroll: true });
}
defineExpose({ focus_inside });

const is_moving = ref(false);
let release_drag: (() => void) | null = null;
onBeforeUnmount(() => release_drag?.());
const placement_style = computed(() => (props.is_maximised
    ? { zIndex: props.z }
    : { left: `${props.rect.x}px`, top: `${props.rect.y}px`, width: `${props.rect.width}px`, height: `${props.rect.height}px`, zIndex: props.z }));

/** Follows the pointer until it is released; the pointer is captured, so iframes below it cannot swallow the moves. */
function track(event: PointerEvent, kind: 'move' | 'resize'): void {
    if (event.button !== 0 || is_moving.value) return;
    const target = event.currentTarget as HTMLElement;
    const from = { ...props.rect };
    const start = { x: event.clientX, y: event.clientY };
    target.setPointerCapture(event.pointerId);
    is_moving.value = true;
    const on_move = (moved: PointerEvent): void => {
        if (moved.pointerId === event.pointerId) emit('drag', kind, from, { x: moved.clientX - start.x, y: moved.clientY - start.y });
    };
    const on_up = (ended?: PointerEvent): void => {
        if (ended && ended.pointerId !== event.pointerId) return;
        release_drag = null;
        is_moving.value = false;
        emit('drag_end');
        target.removeEventListener('lostpointercapture', on_up);
        target.removeEventListener('pointermove', on_move);
        target.removeEventListener('pointerup', on_up);
        target.removeEventListener('pointercancel', on_up);
    };
    release_drag = on_up;
    target.addEventListener('lostpointercapture', on_up);
    target.addEventListener('pointermove', on_move);
    target.addEventListener('pointerup', on_up);
    target.addEventListener('pointercancel', on_up);
}

/** Starts moving the window by its title bar (not when it fills the desktop). */
function start_move(event: PointerEvent): void { title_presses.value += 1; if (!props.is_maximised) track(event, 'move'); }
/** Starts resizing the window by its grip. */
function start_resize(event: PointerEvent): void { emit('focus'); track(event, 'resize'); }
</script>

<style scoped>
.window {
  position: absolute;
  display: flex;
  flex-direction: column;
  min-width: 0;
  background: var(--px-face);
  border: var(--px) solid var(--px-ink);
  box-shadow: var(--px-bevel-out), var(--px-drop);
  padding: var(--px);
  max-width: 100%;
  max-height: 100%;
  animation: window-open 160ms steps(4, end);
}
.window--maximised { inset: 0; box-shadow: var(--px-bevel-out); }
.window--moving { will-change: left, top; }
.window--moving .window__body { pointer-events: none; }

.window__title {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  height: 1.75rem;
  padding: 0 var(--px) 0 0.4rem;
  background: var(--px-title-idle);
  color: var(--px-text-dim);
  user-select: none;
  touch-action: none;
  outline: none;
}
.window__title:focus-visible { box-shadow: inset 0 0 0 var(--px) var(--px-text); }
/* The lit title bar of the focused window: two flat teal bands, a stepped gradient as a 16-colour card would draw. */
.window--focused .window__title { background: linear-gradient(90deg, var(--px-teal-dark) 0 55%, #249a8f 55% 80%, var(--px-teal) 80%); color: var(--px-text); }
.window__name { flex: 1; min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; font-size: 1.125rem; font-weight: 600; }

.window__control {
  display: grid;
  place-items: center;
  width: 1.5rem;
  height: 1.25rem;
  padding: 0;
  background: var(--px-face-raised);
  border: var(--px) solid var(--px-ink);
  box-shadow: var(--px-bevel-out);
}
.window__control:hover { background: var(--px-hilite); }
.window__control:active { box-shadow: var(--px-bevel-in); }
.window__control:active :deep(svg) { transform: translate(var(--px), var(--px)); }
.window__control--close { background: #8e3530; box-shadow: inset var(--px) var(--px) 0 var(--px-red), inset calc(-1 * var(--px)) calc(-1 * var(--px)) 0 #4d1a17; margin-left: var(--px); }
.window__control--close:hover { background: var(--px-red); }

.window__body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  margin-top: var(--px);
  padding: 0.6rem 0.75rem;
  background: var(--px-night);
  box-shadow: var(--px-bevel-in);
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.window__grip { position: absolute; right: var(--px); bottom: var(--px); width: 16px; height: 16px; cursor: nwse-resize; touch-action: none; opacity: 0.7; }

@keyframes window-open {
  from { transform: scale(0.85); opacity: 0.4; }
  to { transform: none; opacity: 1; }
}
</style>
