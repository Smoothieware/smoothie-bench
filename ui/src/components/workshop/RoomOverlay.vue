<template>
  <div ref="root" class="room">
    <span class="room__spoken" role="status">{{ hint?.refusal ?? '' }}</span>
    <p v-if="hint !== null" ref="hint_box" class="room__hint" data-testid="room-hint" :style="placed('hint', hint)">{{ hint.text }}</p>
    <form v-if="tag !== null" ref="tag_box" :key="tag.item_id" class="room__tag" :style="placed('tag', tag)" @submit.prevent="emit('name', text)" @keydown.stop @keydown.esc.prevent="emit('name', null)">
      <input ref="field" v-model="text" maxlength="80" aria-label="Name on the tag" data-testid="name-tag" @blur="emit('name', text)">
    </form>
    <ol class="room__toasts" aria-live="polite">
      <li v-for="toast in toasts" :key="toast.id" class="room__toast" :class="{ 'room__toast--plain': toast.detail === '' }" :data-testid="`achievement-${toast.id}`">
        <IconTrophy v-if="toast.detail !== ''" :size="28" aria-hidden="true" />
        <span><strong>{{ toast.title }}</strong><small>{{ toast.detail }}</small></span>
      </li>
    </ol>
  </div>
</template>

<script setup lang="ts">
// External
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { IconTrophy } from '@tabler/icons-vue';

// Ours
import type { Achievement } from '../../workshop/achievements';
import { dock_occluders } from '../../workshop/keep_on_screen';
import { place_box } from '../../workshop/overlay_place';

/** What floats over the room: the words under the pointer and the milestones. */
interface Props {
    hint: { text: string; x: number; y: number; refusal?: string | null } | null;
    toasts: readonly Achievement[];
    tag: { item_id: string; name: string; x: number; y: number } | null;
}
const props = defineProps<Props>();
/** The new name, or null when the pen is put down. */
const emit = defineEmits<{ name: [text: string | null] }>();
const text = ref('');
const field = ref<HTMLInputElement | null>(null);
const root = ref<HTMLElement | null>(null);
const hint_box = ref<HTMLElement | null>(null);
const tag_box = ref<HTMLElement | null>(null);
/** Where each floating box goes, measured once per animation frame whatever changed (size, scale, zoom, dock, text). */
const spots = ref<Record<'hint' | 'tag', { left: number; top: number } | null>>({ hint: null, tag: null });
let frame = 0;
/** Asks for one measurement on the next frame; any number of requests before it share it. */
function schedule(): void {
    if (frame !== 0) return;
    frame = requestAnimationFrame(() => { frame = 0; measure(); });
}
/** Reads the host, the dock and the boxes, then places both boxes inside the usable area. */
function measure(): void {
    const host = root.value?.getBoundingClientRect();
    if (host === undefined) return;
    const facts = { host, viewport: { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight }, occluders: dock_occluders() };
    const next = { hint: null as { left: number; top: number } | null, tag: null as { left: number; top: number } | null };
    if (props.hint !== null && hint_box.value !== null) next.hint = place_box(facts, props.hint, { width: hint_box.value.offsetWidth, height: hint_box.value.offsetHeight }, 34);
    if (props.tag !== null && tag_box.value !== null) next.tag = place_box(facts, props.tag, { width: tag_box.value.offsetWidth, height: tag_box.value.offsetHeight });
    const same = (a: { left: number; top: number } | null, b: { left: number; top: number } | null): boolean => a === b || (a !== null && b !== null && a.left === b.left && a.top === b.top);
    if (!same(next.hint, spots.value.hint) || !same(next.tag, spots.value.tag)) spots.value = next;
}
/** The inline style for a box: its measured spot, or a spot from the anchor until the first measurement. */
function placed(which: 'hint' | 'tag', point: { x: number; y: number }): Record<string, string> {
    const spot = spots.value[which];
    return spot === null ? { left: `${point.x}px`, top: `${point.y}px`, visibility: 'hidden' } : { left: `${spot.left}px`, top: `${spot.top}px` };
}
let observer: ResizeObserver | null = null;
onMounted(() => {
    observer = new ResizeObserver(schedule);
    if (root.value !== null) observer.observe(root.value);
    window.addEventListener('resize', schedule);
    window.visualViewport?.addEventListener('resize', schedule);
});
onBeforeUnmount(() => {
    observer?.disconnect();
    window.removeEventListener('resize', schedule);
    window.visualViewport?.removeEventListener('resize', schedule);
    if (frame !== 0) cancelAnimationFrame(frame);
});
watch([() => props.hint, () => props.tag], async () => { await nextTick(); schedule(); }, { deep: true });
watch(() => props.tag, async tag => {
    if (tag === null) return;
    text.value = tag.name;
    await nextTick();
    field.value?.select();
});
</script>

<style scoped>
.room { container-type: inline-size; position: absolute; inset: 0; pointer-events: none; overflow: hidden; z-index: 4; }
.room__spoken { position: absolute; clip-path: inset(50%); width: 1px; height: 1px; overflow: hidden; }
.room__hint, .room__tag { box-sizing: border-box; max-width: min(25rem, 96%);  }
.room__tag { position: absolute; pointer-events: auto; background: #fff4d6; border: 2px solid #3a2413; border-radius: 6px; padding: 0.35rem 0.5rem 0.35rem 1.4rem; box-shadow: 0 4px 0 rgba(0, 0, 0, 0.35); }
.room__tag::before { content: ''; position: absolute; left: 0.5rem; top: 50%; width: 0.45rem; height: 0.45rem; margin-top: -0.22rem; border-radius: 50%; background: #3a2413; }
.room__tag input { border: 0; border-bottom: 2px dashed #3a2413; background: transparent; color: #2b1d0c; font: 700 1rem cursive; width: min(14rem, 72vw); }
.room__hint { pointer-events: none; white-space: pre-line; position: absolute; margin: 0; width: max-content; overflow-wrap: anywhere; font-variant-numeric: tabular-nums; background: #fff4d6; color: #2b1d0c; border: 2px solid #3a2413; border-radius: 10px; padding: 0.25rem 0.6rem; font-weight: 600; font-size: 0.85rem; box-shadow: 0 4px 0 rgba(0, 0, 0, 0.35); }
.room__toasts { position: absolute; top: var(--toast-top, 3.5rem); left: 1rem; justify-items: start; display: grid; gap: 0.5rem; margin: 0; padding: 0; list-style: none; }
.room__toast { display: flex; align-items: center; gap: 0.75rem; background: linear-gradient(180deg, #3b3220, #251f14); border: 2px solid #e0b64a; border-radius: 12px; padding: 0.55rem 1.1rem; color: #ffe9a8; box-shadow: 0 6px 24px rgba(0, 0, 0, 0.5); animation: pop 0.45s cubic-bezier(0.2, 1.6, 0.4, 1); }
.room__toast--plain { background: #fff4d6; border-color: #3a2413; color: #2b1d0c; }
.room__toast small { display: block; color: #d9cfae; }
@keyframes pop { from { transform: translateY(-1.5rem) scale(0.6); opacity: 0; } }
</style>
