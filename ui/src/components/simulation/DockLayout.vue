<template>
  <div class="dock-layout">
    <div class="dock-layout__row" :style="columns">
      <aside v-show="is_open('left_open')" class="dock-layout__side dock-layout__side--left" data-testid="left-dock"><slot name="left" /></aside>
      <DockHandle v-show="layout.left_open" edge="left" :size="layout.left" label="Resize the left panels" @resize="size => change({ left: size })" />
      <div class="dock-layout__view"><slot /></div>
      <DockHandle v-show="layout.right_open" edge="right" :size="layout.right" label="Resize the right panels" @resize="size => change({ right: size })" />
      <aside v-show="is_open('right_open')" class="dock-layout__side dock-layout__side--right" data-testid="right-dock"><slot name="right" /></aside>
    </div>
    <div class="dock-layout__toggles">
      <Button
        v-for="dock in DOCKS" :key="dock.key" size="small" text :data-testid="`toggle-${dock.name}-dock`"
        :aria-pressed="is_open(dock.key)" :label="`${is_open(dock.key) ? 'Hide' : 'Show'} ${dock.name} panels`"
        @click="toggle(dock.key)"
      />
    </div>
    <DockHandle v-show="is_open('bottom_open')" edge="bottom" :size="layout.bottom" :min="120" :max="600" label="Resize the bottom panel" @resize="size => change({ bottom: size })" />
    <div v-show="is_open('bottom_open')" class="dock-layout__bottom" :style="{ height: `${layout.bottom}px` }" data-testid="bottom-dock"><slot name="bottom" /></div>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, onBeforeUnmount, ref } from 'vue';

// Ours
import { read_preference, write_preference } from '../../services/local_preferences';
import DockHandle from '../common/DockHandle.vue';
import { DEFAULT_DOCKS, is_dock_sizes, type DockSizes } from './dock_sizes';

/** The 3D view between a left and a right dock, above a bottom dock; sizes and visibility are remembered. */
const DOCKS = [{ key: 'left_open', name: 'left' }, { key: 'right_open', name: 'right' }, { key: 'bottom_open', name: 'bottom' }] as const;
const layout = ref<DockSizes>(read_preference('simulation.docks', is_dock_sizes) ?? DEFAULT_DOCKS);

/** At narrow widths the side docks are drawers over the view: closed until asked for, one at a time, not remembered. */
const narrow_query = window.matchMedia?.('(max-width: 900px)');
const is_narrow = ref(narrow_query?.matches ?? false);
const drawer = ref<'left_open' | 'right_open' | null>(null);
const follow_width = (event: MediaQueryListEvent): void => { is_narrow.value = event.matches; drawer.value = null; };
narrow_query?.addEventListener('change', follow_width);
onBeforeUnmount(() => narrow_query?.removeEventListener('change', follow_width));

function is_open(key: keyof DockSizes & `${string}_open`): boolean {
    return is_narrow.value && key !== 'bottom_open' ? drawer.value === key : layout.value[key];
}

function toggle(key: 'left_open' | 'right_open' | 'bottom_open'): void {
    if (is_narrow.value && key !== 'bottom_open') drawer.value = drawer.value === key ? null : key;
    else change({ [key]: !layout.value[key] });
}

const columns = computed(() => {
    const side = (open: boolean, size: number): string => (open ? `${size}px 6px` : '0 0');
    const right = layout.value.right_open ? `6px ${layout.value.right}px` : '0 0';
    return { '--columns': `${side(layout.value.left_open, layout.value.left)} minmax(0, 1fr) ${right}` };
});

function change(part: Partial<DockSizes>): void {
    layout.value = { ...layout.value, ...part };
    write_preference('simulation.docks', layout.value);
}
</script>

<style scoped>
.dock-layout { flex: 1; display: flex; flex-direction: column; min-height: 0; }
.dock-layout__row { flex: 1; display: grid; grid-template-columns: var(--columns); grid-template-rows: minmax(0, 1fr); min-height: 16rem; }
/* Hidden docks leave their grid cell, so each part names its column. */
.dock-layout__row > :nth-child(1) { grid-column: 1; grid-row: 1; }
.dock-layout__row > :nth-child(2) { grid-column: 2; grid-row: 1; }
.dock-layout__row > :nth-child(3) { grid-column: 3; grid-row: 1; }
.dock-layout__row > :nth-child(4) { grid-column: 4; grid-row: 1; }
.dock-layout__row > :nth-child(5) { grid-column: 5; grid-row: 1; }
.dock-layout__view { position: relative; min-width: 0; min-height: 0; }
.dock-layout__side { display: flex; flex-direction: column; gap: 1rem; padding: 0.75rem; overflow-y: auto; background: #181b1f; min-width: 0; }
.dock-layout__toggles { display: flex; justify-content: flex-end; flex-wrap: wrap; background: #1b1e22; }
.dock-layout__bottom { flex: none; overflow-y: auto; background: #181b1f; }
@media (max-width: 900px) {
  .dock-layout__row { grid-template-columns: minmax(0, 1fr); position: relative; }
  .dock-layout__row > .dock-layout__view { grid-column: 1; }
  .dock-layout__row > .dock-layout__side { position: absolute; top: 0; bottom: 0; width: min(20rem, 85%); z-index: 5; box-shadow: 0 0 1rem #000a; }
  .dock-layout__row > .dock-layout__side--left { left: 0; }
  .dock-layout__row > .dock-layout__side--right { right: 0; }
  .dock-layout__bottom { max-height: 20vh; }
}
</style>
