<template>
  <div ref="panel" class="ring" :class="{ 'ring--below': is_below }" role="toolbar" :aria-label="`Controls for ${name}`" :style="{ left: `${x}px`, top: `${is_below ? bottom : y}px` }" data-testid="item-ring">
    <span class="ring__name">{{ name }}<small v-if="state !== ''"> {{ state }}</small></span>
    <span class="ring__buttons">
      <button v-if="can_move" type="button" title="Move with the arrows" aria-label="Move" data-testid="ring-move" @click="emit('act', 'move')"><IconArrowsMove :size="16" /></button>
      <button v-if="can_turn" type="button" title="Turn left 5 degrees (Shift: an eighth of a turn)" aria-label="Turn left" data-testid="ring-left" @click="emit('act', $event.shiftKey ? 'left_eighth' : 'left')"><IconRotate :size="16" /></button>
      <button v-if="can_turn" type="button" title="Turn right 5 degrees (Shift: an eighth of a turn)" aria-label="Turn right" data-testid="ring-right" @click="emit('act', $event.shiftKey ? 'rotate_eighth' : 'rotate')"><IconRotateClockwise :size="16" /></button>
      <button v-if="can_turn" type="button" title="Face the front again" aria-label="Reset turn" data-testid="ring-reset-turn" @click="emit('act', 'reset_turn')"><IconCompass :size="16" /></button>
      <button type="button" title="Info" aria-label="Info" data-testid="ring-info" @click="emit('act', 'info')"><IconInfoCircle :size="16" /></button>
      <button type="button" title="More actions" aria-label="More actions" data-testid="ring-more" @click="emit('act', 'more')"><IconDots :size="16" /></button>
    </span>
  </div>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';
import { IconArrowsMove, IconCompass, IconDots, IconInfoCircle, IconRotate, IconRotateClockwise } from '@tabler/icons-vue';

// Ours
import { dock_occluders, keep_on_screen } from '../../workshop/keep_on_screen';
import type { ItemAction } from '../../workshop/item_actions';

/** The name, state and small controls floating over the item under the pointer (plan 21 part 4). */
/** Pixels the name tag needs between the top of the machine and the top of the canvas. */
const TAG_ROOM_PX = 90;
const props = defineProps<{ name: string; state: string; x: number; y: number; bottom: number; can_move: boolean; can_turn: boolean }>();
/** Height the tag needs above the machine; with less room than that it goes under the machine's foot instead, never over the machine. */
const is_below = computed(() => props.y < TAG_ROOM_PX);
const panel = keep_on_screen<HTMLElement>(dock_occluders);
defineExpose({ panel });
const emit = defineEmits<{ act: [action: ItemAction] }>();
</script>

<style scoped>
.ring { position: fixed; z-index: 11; transform: translate(-50%, calc(-100% - 1.6rem)); display: grid; justify-items: center; gap: 0.25rem; background: rgba(34, 37, 44, 0.95); border: 1px solid #444a55; border-radius: 8px; padding: 0.3rem 0.5rem; font-size: 0.8rem; white-space: nowrap; }
.ring--below { transform: translate(-50%, 3.2rem); }
.ring small { opacity: 0.65; }
.ring__buttons { display: flex; gap: 0.2rem; }
.ring button { display: grid; place-items: center; width: 1.8rem; height: 1.8rem; background: #2c3039; border: 0; border-radius: 50%; color: inherit; cursor: pointer; }
.ring button:hover, .ring button:focus-visible { background: #3a4050; }
</style>
