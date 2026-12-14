<template>
  <div class="room">
    <p v-if="hint !== null" class="room__hint" data-testid="room-hint" :style="{ left: `${hint.x}px`, top: `${hint.y}px` }">{{ hint.text }}</p>
    <form v-if="tag !== null" :key="tag.item_id" class="room__tag" :style="{ left: `${tag.x}px`, top: `${tag.y}px` }" @submit.prevent="emit('name', text)" @keydown.stop @keydown.esc.prevent="emit('name', null)">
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
import { nextTick, ref, watch } from 'vue';
import { IconTrophy } from '@tabler/icons-vue';

// Ours
import type { Achievement } from '../../workshop/achievements';

/** What floats over the room: the words under the pointer and the milestones. */
interface Props {
    hint: { text: string; x: number; y: number } | null;
    toasts: readonly Achievement[];
    tag: { item_id: string; name: string; x: number; y: number } | null;
}
const props = defineProps<Props>();
/** The new name, or null when the pen is put down. */
const emit = defineEmits<{ name: [text: string | null] }>();
const text = ref('');
const field = ref<HTMLInputElement | null>(null);
watch(() => props.tag, async tag => {
    if (tag === null) return;
    text.value = tag.name;
    await nextTick();
    field.value?.select();
});
</script>

<style scoped>
.room { position: absolute; inset: 0; pointer-events: none; overflow: hidden; z-index: 4; }
.room__tag { position: absolute; transform: translate(-50%, calc(-100% - 20px)) rotate(-2deg); pointer-events: auto; background: #fff4d6; border: 2px solid #3a2413; border-radius: 6px; padding: 0.35rem 0.5rem 0.35rem 1.4rem; box-shadow: 0 4px 0 rgba(0, 0, 0, 0.35); }
.room__tag::before { content: ''; position: absolute; left: 0.5rem; top: 50%; width: 0.45rem; height: 0.45rem; margin-top: -0.22rem; border-radius: 50%; background: #3a2413; }
.room__tag input { border: 0; border-bottom: 2px dashed #3a2413; background: transparent; color: #2b1d0c; font: 700 1rem cursive; width: 14rem; }
.room__hint { position: absolute; margin: 0; transform: translate(-50%, calc(-100% - 14px)); white-space: nowrap; background: #fff4d6; color: #2b1d0c; border: 2px solid #3a2413; border-radius: 10px; padding: 0.25rem 0.6rem; font-weight: 600; font-size: 0.85rem; box-shadow: 0 4px 0 rgba(0, 0, 0, 0.35); }
.room__toasts { position: absolute; top: 3.5rem; left: 1rem; justify-items: start; display: grid; gap: 0.5rem; margin: 0; padding: 0; list-style: none; }
.room__toast { display: flex; align-items: center; gap: 0.75rem; background: linear-gradient(180deg, #3b3220, #251f14); border: 2px solid #e0b64a; border-radius: 12px; padding: 0.55rem 1.1rem; color: #ffe9a8; box-shadow: 0 6px 24px rgba(0, 0, 0, 0.5); animation: pop 0.45s cubic-bezier(0.2, 1.6, 0.4, 1); }
.room__toast--plain { background: #fff4d6; border-color: #3a2413; color: #2b1d0c; }
.room__toast small { display: block; color: #d9cfae; }
@keyframes pop { from { transform: translateY(-1.5rem) scale(0.6); opacity: 0; } }
</style>
