<template>
  <span class="copyable-url">
    <IconNetwork v-if="is_lan" :size="14" aria-label="Reachable from the network" />
    <code ref="text">{{ url }}</code>
    <Button size="small" text :aria-label="`Copy ${url}`" @click="void copy()"><IconCopy :size="14" /></Button>
    <a v-if="url.startsWith('http')" :href="url" target="_blank" rel="noopener">open</a>
    <small v-if="note" role="status">{{ note }}</small>
  </span>
</template>

<script setup lang="ts">
// External
import { IconCopy, IconNetwork } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { ref, watch } from 'vue';

/** An address to point control software at, with copy and open. */
const props = withDefaults(defineProps<{ url: string; is_lan?: boolean }>(), { is_lan: false });
const text = ref<HTMLElement | null>(null);
const note = ref('');
watch(() => props.url, () => { note.value = ''; });

/** Copies the address; without clipboard access the text is selected for a manual copy. */
async function copy(): Promise<void> {
    const url = props.url;
    try {
        await navigator.clipboard.writeText(url);
        if (props.url === url) note.value = 'Copied';
    } catch {
        if (props.url !== url) return;
        if (text.value) window.getSelection()?.selectAllChildren(text.value);
        note.value = 'Press Ctrl+C';
    }
}
</script>

<style scoped>
.copyable-url { display: inline-flex; align-items: center; gap: 0.35rem; white-space: nowrap; }
</style>
