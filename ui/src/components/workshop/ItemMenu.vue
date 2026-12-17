<template>
  <ul ref="panel" class="workshop-menu" role="menu" :aria-label="`Actions for ${name}`" :style="{ left: `${x}px`, top: `${y}px` }" data-testid="item-menu" @keydown.esc.stop="emit('close')">
    <li v-for="entry in entries" :key="entry.action" role="none"><button type="button" role="menuitem" :data-testid="`menu-${entry.action}`" @click="emit('act', entry.action)">{{ entry.label }}</button></li>
    <li role="none"><button type="button" role="menuitem" @click="emit('close')">Cancel</button></li>
  </ul>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import { dock_occluders, keep_on_screen } from '../../workshop/keep_on_screen';
import type { ItemAbilities, ItemAction } from '../../workshop/item_actions';

/** The actions offered on an item (right click, Menu key or Shift+F10). */
const props = defineProps<{ name: string; x: number; y: number; abilities: ItemAbilities }>();
const panel = keep_on_screen<HTMLElement>(dock_occluders);
defineExpose({ panel });
const emit = defineEmits<{ act: [action: ItemAction]; close: [] }>();

const entries = computed(() => {
    const can = props.abilities;
    const all: ReadonlyArray<[boolean, ItemAction, string]> = [
        [true, 'open', 'Open or use'],
        [can.can_move, 'move', 'Move with the arrows'],
        [can.can_turn, 'rotate', 'Turn 5 degrees'],
        [can.can_turn, 'rotate_eighth', 'Turn an eighth of a turn'],
        [can.can_turn, 'reset_turn', 'Face the front again'],
        [true, 'info', 'Info'],
        [true, 'rename', 'Rename'],
        [can.can_duplicate, 'duplicate', 'Order another'],
        [can.can_put_away, 'put_away', 'Put away'],
        [can.can_pin, 'pin', can.is_pinned ? 'Forget its home' : 'Pin this as its home'],
        [true, 'trash', 'Put in the trash'],
    ];
    return all.filter(([is_offered]) => is_offered).map(([, action, label]) => ({ action, label }));
});
</script>

<style scoped>
.workshop-menu { position: fixed; z-index: 14; list-style: none; margin: 0; padding: 0.25rem; background: #2c3039; border: 1px solid #444a55; border-radius: 6px; display: grid; min-width: 11rem; max-height: calc(100vh - 16px); overflow-y: auto; }
.workshop-menu button { width: 100%; text-align: left; background: none; border: 0; color: inherit; padding: 0.4rem 0.6rem; border-radius: 4px; cursor: pointer; }
.workshop-menu button:hover, .workshop-menu button:focus-visible { background: #3a4050; }
</style>
