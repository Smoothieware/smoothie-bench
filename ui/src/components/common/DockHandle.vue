<template>
  <div
    class="dock-handle" :class="`dock-handle--${edge}`" role="separator" tabindex="0"
    :aria-orientation="edge === 'bottom' ? 'horizontal' : 'vertical'" :aria-label="label"
    :aria-valuemin="min" :aria-valuemax="max" :aria-valuenow="size" :data-testid="`dock-handle-${edge}`"
    @pointerdown="start" @keydown="on_key"
  />
</template>

<script setup lang="ts">
// External
import { onBeforeUnmount } from 'vue';

/** The draggable inner edge of a dock on one side of its area; the arrow keys resize it too. */
const props = withDefaults(defineProps<{ size: number; label: string; edge: 'left' | 'right' | 'bottom'; min?: number; max?: number }>(), { min: 200, max: 720 });
const emit = defineEmits<{ resize: [size: number] }>();
const STEP_PX = 24;
/** Arrow keys that make the dock larger and smaller. */
const KEYS = { left: ['ArrowRight', 'ArrowLeft'], right: ['ArrowLeft', 'ArrowRight'], bottom: ['ArrowUp', 'ArrowDown'] } as const;
const set = (size: number): void => emit('resize', Math.min(props.max, Math.max(props.min, Math.round(size))));
let drag: AbortController | null = null;

function on_key(event: KeyboardEvent): void {
    const [grow, shrink] = KEYS[props.edge];
    if (event.key !== grow && event.key !== shrink) return;
    event.preventDefault();
    set(props.size + (event.key === grow ? STEP_PX : -STEP_PX));
}

/** Follows the pointer until it is released. */
function start(event: PointerEvent): void {
    event.preventDefault();
    const from = { x: event.clientX, y: event.clientY, size: props.size };
    drag?.abort();
    drag = new AbortController();
    window.addEventListener('pointermove', moved => {
        const change = props.edge === 'left' ? moved.clientX - from.x : props.edge === 'right' ? from.x - moved.clientX : from.y - moved.clientY;
        set(from.size + change);
    }, { signal: drag.signal });
    window.addEventListener('pointerup', () => drag?.abort(), { signal: drag.signal });
}

onBeforeUnmount(() => drag?.abort());
</script>

<style scoped>
.dock-handle { background: #262a30; touch-action: none; }
.dock-handle--left, .dock-handle--right { cursor: col-resize; }
.dock-handle--bottom { cursor: row-resize; height: 6px; flex: none; }
.dock-handle:hover, .dock-handle:focus-visible { background: var(--p-primary-color); }
@media (max-width: 900px) { .dock-handle { display: none; } }
</style>
