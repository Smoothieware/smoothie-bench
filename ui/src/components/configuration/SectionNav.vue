<template>
  <nav class="section-nav" aria-label="Machine builder sections" @keydown.down.prevent="step($event, 1)" @keydown.up.prevent="step($event, -1)">
    <router-link to="/configuration/machines" class="section-nav__link"><IconList :size="16" /> Machines</router-link>
    <router-link
      v-for="item in BUILDER_SECTIONS" :key="item.section_id" :to="`/configuration/${item.section_id}`"
      class="section-nav__link" :data-testid="`nav-${item.section_id}`"
    >
      <component :is="item.icon" :size="16" /> {{ item.label }}
      <span class="section-nav__badges">
        <span v-if="badges.get(item.section_id)?.errors" class="section-nav__errors" :aria-label="`${badges.get(item.section_id)?.errors} errors`">
          <IconCircleX :size="14" />{{ badges.get(item.section_id)?.errors }}
        </span>
        <span v-if="badges.get(item.section_id)?.warnings" class="section-nav__warnings" :aria-label="`${badges.get(item.section_id)?.warnings} warnings`">
          <IconAlertTriangle :size="14" />{{ badges.get(item.section_id)?.warnings }}
        </span>
        <IconCheck v-if="is_checked && !badges.has(item.section_id) && has_content(item)" :size="14" class="section-nav__clean" aria-label="no findings" />
      </span>
    </router-link>
  </nav>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle, IconCheck, IconCircleX, IconList } from '@tabler/icons-vue';
import { computed } from 'vue';

// Ours
import { use_definition_editor_store } from '../../stores/definition_editor';
import { BUILDER_SECTIONS, section_badges } from './section_registry';
import type { BuilderSection } from './section_registry';

const editor = use_definition_editor_store();
const badges = computed(() => section_badges(editor.report, editor.definition));
const is_checked = computed(() => editor.report !== null && editor.definition !== null);

/** Moves the focus to the next or previous section link, wrapping around. */
function step(event: KeyboardEvent, by: number): void {
    const links = Array.from((event.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('a'));
    const at = links.indexOf(document.activeElement as HTMLElement);
    links[(at + by + links.length) % links.length]?.focus();
}

/** Whether a section edits part of the definition (libraries do not get a clean mark). */
function has_content(item: BuilderSection): boolean {
    return item.members.length > 0 || item.peripherals.length > 0;
}
</script>

<style scoped>
.section-nav { display: flex; flex-direction: column; gap: 0.1rem; min-width: 13rem; }
.section-nav__link { display: flex; align-items: center; gap: 0.5rem; padding: 0.35rem 0.5rem; border-radius: 4px; color: var(--p-text-color); text-decoration: none; font-size: 0.9rem; }
.section-nav__link.router-link-active { background: var(--p-content-hover-background); }
.section-nav__badges { display: inline-flex; gap: 0.4rem; margin-left: auto; }
.section-nav__errors, .section-nav__warnings { display: inline-flex; align-items: center; gap: 0.15rem; }
.section-nav__errors { color: var(--p-red-400); }
.section-nav__warnings { color: var(--p-orange-400); }
.section-nav__clean { color: var(--p-green-400); }
</style>
