<template>
  <div class="config-viewer">
    <div class="config-viewer__tools">
      <InputText v-model="query" size="small" type="search" :aria-label="`Search ${name}`" placeholder="Search" @keydown.enter.prevent="step" />
      <span v-if="query.trim()" role="status">{{ matches.length }} matching lines</span>
      <Button v-if="matches.length" size="small" text label="Next match" @click="step" />
      <nav v-if="sections.length" :aria-label="`Sections of ${name}`">
        <Button v-for="section in sections" :key="section.number" size="small" text :label="section.value.trim()" @click="go(section.number)" />
      </nav>
    </div>
    <ol ref="list" class="config-viewer__lines" :data-testid="`viewer-${file}`">
      <li
        v-for="line in lines" :key="line.number" :data-line="line.number" :data-kind="line.kind"
        :class="{ 'config-viewer__line--linked': line.number === current, 'config-viewer__line--match': found.has(line.number) }"
      ><code><span v-if="line.key" class="config-viewer__key">{{ line.key }}</span><span :class="`config-viewer__${line.kind}`">{{ line.value }}</span><span class="config-viewer__comment">{{ line.comment }}</span></code></li>
    </ol>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import { computed, nextTick, ref, useTemplateRef, watch } from 'vue';

// Ours
import { config_lines, matching_lines } from './config_lines';

/** A card file with highlighting, search, an outline of its sections and a linked line. */
const props = defineProps<{ file: string; name: string; text: string; linked_line: number | null }>();

const list = useTemplateRef<HTMLOListElement>('list');
const query = ref('');
const current = ref<number | null>(null);
const lines = computed(() => config_lines(props.text));
const sections = computed(() => lines.value.filter(line => line.kind === 'section'));
const matches = computed(() => matching_lines(lines.value, query.value));
const found = computed(() => new Set(matches.value));

/** Marks a line and scrolls the file to it. */
function go(number: number): void {
    current.value = number;
    void nextTick(() => list.value?.querySelector(`[data-line="${number}"]`)?.scrollIntoView?.({ block: 'center' }));
}

/** Goes to the next match after the marked line, wrapping around. */
function step(): void {
    const next = matches.value.find(number => number > (current.value ?? 0)) ?? matches.value[0];
    if (next !== undefined) go(next);
}

// Side effect only: scroll to the line a link names.
watch(() => props.linked_line, number => {
    if (number !== null) go(number);
}, { immediate: true });
</script>

<style scoped>
.config-viewer__tools, .config-viewer__tools nav { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem; }
.config-viewer__lines { max-height: 24rem; overflow: auto; border: 1px solid var(--p-content-border-color); border-radius: 6px; padding-left: 4rem; }
.config-viewer__lines li { content-visibility: auto; contain-intrinsic-block-size: auto 1.4em; }
.config-viewer__lines code { white-space: pre; }
.config-viewer__section { color: var(--p-primary-color); font-weight: 600; }
.config-viewer__key { color: var(--p-cyan-400); }
.config-viewer__comment { color: var(--p-text-muted-color); }
.config-viewer__line--match { background: var(--p-content-hover-background); }
.config-viewer__line--linked { background: var(--p-highlight-background); }
</style>
