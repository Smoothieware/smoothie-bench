<template>
  <nav class="workshop__hud" aria-label="Workshop navigation">
      <Button size="small" text :disabled="level === 'overview'" aria-label="Back" data-testid="workshop-back" @click="emit('back')"><IconArrowBackUp :size="16" /> Back</Button>
      <Button size="small" text :disabled="bench_index === 0" aria-label="Previous bench" data-testid="workshop-prev" @click="emit('go', bench_index - 1)"><IconChevronLeft :size="16" /></Button>
      <Button size="small" text aria-label="Whole row" title="Whole row: see every bench (M with nothing selected)" :aria-pressed="level === 'row'" data-testid="workshop-row" @click="emit('row')"><IconMap :size="16" /></Button>
      <Button size="small" text aria-label="Reset view" title="Reset view" data-testid="workshop-reset-view" @click="emit('reset_view')"><IconFocus2 :size="16" /></Button>
      <span class="workshop__focus" data-testid="workshop-focus" title="Drag sideways to move this bench along the row" @pointerdown="emit('drag_start', $event)" @pointerup="emit('drag_end', $event)">{{ focus_label }}</span>
      <Button size="small" text :disabled="busy || !history?.[0]" aria-label="Undo" :title="history?.[0] ? 'Undo ' + history[0] : 'Nothing to undo'" data-testid="workshop-undo" @click="emit('undo')"><IconArrowBackUp :size="16" /></Button>
      <Button size="small" text :disabled="busy || !history?.[1]" aria-label="Redo" :title="history?.[1] ? 'Redo ' + history[1] : 'Nothing to redo'" data-testid="workshop-redo" @click="emit('redo')"><IconArrowForwardUp :size="16" /></Button>
      <BenchName :slot_id="slot_id" />
      <Button size="small" text :disabled="bench_index >= bench_count - 1" aria-label="Next bench" data-testid="workshop-next" @click="emit('go', bench_index + 1)"><IconChevronRight :size="16" /></Button>
      <template v-if="level === 'drawers'">
        <Button v-for="n in drawer_count" :key="n" size="small" :text="open_drawer_index !== n - 1" :label="`Drawer ${n}`" :aria-pressed="open_drawer_index === n - 1" :data-testid="`workshop-drawer-${n}`" @click="emit('drawer', n - 1)" />
      <Button size="small" text :disabled="open_drawer_index < 0" aria-label="Tidy the open drawer" title="Tidy the open drawer: pack what is in it row by row" data-testid="workshop-tidy-drawer" @click="emit('tidy')"><IconLayoutGrid :size="16" /></Button>
      </template>
      <Button v-if="parcel_count > 0" size="small" :aria-label="`Open parcels (${parcel_count})`" :title="`Open parcels (${parcel_count})`" data-testid="workshop-parcels" @click="emit('parcel')"><IconPackage :size="16" /> {{ parcel_count }}</Button>
      <Button v-if="has_loose_things" size="small" text aria-label="Put away" title="Put away: hang or file the loose things on this bench" data-testid="workshop-put-away" @click="emit('put_away')"><IconArchive :size="16" /></Button>
      <Button size="small" text aria-label="Add a bench on the left" data-testid="workshop-add-left" @click="emit('add', 'left')"><IconPlus :size="16" /> Bench left</Button>
      <Button size="small" text :disabled="bench_index === 0" aria-label="Move this bench to the left" data-testid="workshop-bench-left" title="Move this bench to the left" @click="emit('move', 'left')"><IconArrowBarToLeft :size="16" /></Button>
      <Button size="small" text :disabled="bench_index >= bench_count - 1" aria-label="Move this bench to the right" data-testid="workshop-bench-right" title="Move this bench to the right" @click="emit('move', 'right')"><IconArrowBarToRight :size="16" /></Button>
      <Button size="small" text aria-label="Add a bench on the right" data-testid="workshop-add-right" @click="emit('add', 'right')"><IconPlus :size="16" /> Bench right</Button>
      <Button v-if="parcel_count > 1" size="small" text :label="`Open all parcels (${parcel_count})`" data-testid="open-all-parcels" @click="emit('open_all')" />
      <Button size="small" text aria-label="Trash" :aria-expanded="is_trash_open" data-testid="workshop-trash-toggle" @click="emit('toggle', 'trash')"><IconTrash :size="16" /> Trash<span v-if="trash_count > 0"> ({{ trash_count }})</span></Button>
      <Button size="small" text aria-label="Keyboard shortcuts" title="Keyboard shortcuts" :aria-expanded="is_help_open" data-testid="workshop-help-toggle" @click="emit('toggle', 'help')"><IconKeyboard :size="16" /></Button>
      <Button size="small" text aria-label="Settings" title="Settings" :aria-expanded="is_settings_open" data-testid="workshop-settings-toggle" @click="emit('toggle', 'settings')"><IconSettings :size="16" /></Button>
  </nav>
</template>

<script setup lang="ts">
// External
import { IconArchive, IconLayoutGrid, IconArrowBarToLeft, IconArrowBarToRight, IconArrowBackUp, IconArrowForwardUp, IconChevronLeft, IconChevronRight, IconFocus2, IconMap, IconKeyboard, IconPackage, IconPlus, IconSettings, IconTrash } from '@tabler/icons-vue';
import Button from 'primevue/button';

// Ours
import type { FocusLevel } from '../../workshop/tuning';
import BenchName from './BenchName.vue';

/** The strip of room controls over the workshop. */
interface Props {
    history?: readonly (string | null)[] | undefined;
    busy?: boolean;
    level: FocusLevel;
    bench_index: number;
    bench_count: number;
    focus_label: string;
    slot_id: string | null;
    drawer_count: number;
    open_drawer_index: number;
    parcel_count: number;
    has_loose_things: boolean;
    trash_count: number;
    is_trash_open: boolean;
    is_help_open: boolean;
    is_settings_open: boolean;
}
defineProps<Props>();
const emit = defineEmits<{
    undo: []; redo: []; back: []; go: [index: number]; row: []; reset_view: []; drag_start: [event: PointerEvent]; drag_end: [event: PointerEvent];
    drawer: [index: number]; tidy: []; parcel: []; put_away: []; add: [side: 'left' | 'right']; move: [side: 'left' | 'right']; open_all: []; toggle: [panel: 'trash' | 'help' | 'settings'];
}>();
</script>

<style scoped>
.workshop__hud { pointer-events: none; } /* the bar itself lets clicks through to the room (the bench's name plate sits under it); its controls still take them */
.workshop__hud > :deep(*) { pointer-events: auto; }
.workshop__focus { cursor: ew-resize; touch-action: none; user-select: none; }
.workshop__hud { position: absolute; top: 0.5rem; left: 0.5rem; right: 0.5rem; display: flex; align-items: center; gap: 0.25rem; flex-wrap: wrap; background: rgba(24, 26, 31, 0.78); padding: 0.25rem 0.5rem; border-radius: 8px; }
</style>
