<template>
  <div>
    <label class="diff__mode"><input v-model="is_side_by_side" type="checkbox" data-testid="diff-side-by-side"> Side by side</label>
    <div v-if="is_side_by_side" class="diff diff--columns" data-testid="diff-columns">
      <table>
        <thead><tr><th scope="col">Before</th><th scope="col">After</th></tr></thead>
        <tbody>
          <tr v-for="(row, index) in side_by_side(lines)" :key="index">
            <td :class="row.left?.kind">{{ row.left ? `${SIGNS[row.left.kind]} ${row.left.text}` : '' }}</td>
            <td :class="row.right?.kind">{{ row.right ? `${SIGNS[row.right.kind]} ${row.right.text}` : '' }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <pre v-else class="diff"><span v-for="(line, index) in lines" :key="index" :class="line.kind">{{ SIGNS[line.kind] }} {{ line.text }}
</span></pre>
  </div>
</template>

<script setup lang="ts">
// External
import { ref } from 'vue';

// Ours
import { side_by_side } from '../../format/side_by_side';
import type { ComparedLine } from '../../format/side_by_side';

/** A line comparison, unified or in two columns, with a sign beside each line so that colour is not the only cue. */
defineProps<{ lines: readonly ComparedLine[] }>();
const is_side_by_side = ref(false);
const SIGNS = { same: ' ', removed: '-', added: '+', header: ' ' } as const;
</script>

<style scoped>
.diff { max-height: 16rem; overflow: auto; }
.diff__mode { font-size: .85rem; }
.diff--columns table { width: 100%; table-layout: fixed; border-collapse: collapse; font-family: monospace; font-size: .82rem; }
.diff--columns td, .diff--columns th { text-align: left; vertical-align: top; white-space: pre-wrap; overflow-wrap: anywhere; padding: 0 .4rem; }
.removed { color: var(--p-red-400); }
.added { color: var(--p-green-400); }
.header { color: var(--p-text-muted-color); }
</style>
