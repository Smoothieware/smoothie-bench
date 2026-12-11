<template>
  <section data-testid="board-config-section">
    <h2><component :is="icon" :size="20" /> {{ label }}</h2>
    <p>The files on the board's card. To use your own config.ini, copy it into the card folder or upload it through the board's web service.</p>
    <BoardPicker />
    <template v-if="store.selected_board">
      <article v-for="item in FILES" :key="item.file">
        <h3>{{ item.name }}</h3>
        <p v-if="!store.files[item.file]">Not on the card.</p>
        <p v-else>
          {{ store.files[item.file]!.is_loaded_by_firmware ? 'This is what the running firmware loaded.' : 'The running firmware has not loaded this version.' }}
        </p>
        <ul v-if="store.files[item.file]">
          <li v-for="(found, index) in [...store.files[item.file]!.diagnostics, ...store.files[item.file]!.module_policy]" :key="index">
            Line {{ found.line }}: {{ found.message }}
          </li>
        </ul>
        <ConfigViewer
          v-if="store.files[item.file]" :file="item.file" :name="item.name" :text="store.files[item.file]!.text"
          :linked_line="item.file === 'config' ? linked_line : null"
        />
        <Button size="small" outlined :label="confirming === item.file ? `Confirm: replace ${item.name}` : `Generate ${item.name} from the machine`" @click="generate(item.file)" />
      </article>
      <h3>Backups</h3>
      <p v-if="store.backups.length === 0">No backups yet.</p>
      <ul>
        <li v-for="entry in store.backups" :key="entry.name">
          {{ entry.name }}, {{ entry.size_bytes }} bytes, {{ entry.created_at.replace('T', ' ').replace('Z', ' UTC') }}
          <Button size="small" text :label="confirming === entry.name ? 'Confirm restore' : 'Restore'" @click="restore(entry)" />
        </li>
      </ul>
    </template>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, ref, watch } from 'vue';
import type { Component } from 'vue';
import type { BackupEntry } from '@shared-types/generated';
import { useRoute } from 'vue-router';

// Ours
import { use_compatibility_store } from '../../../stores/compatibility';
import type { CardFile } from '../../../stores/compatibility';
import BoardPicker from '../compatibility/BoardPicker.vue';
import ConfigViewer from '../compatibility/ConfigViewer.vue';

/** The card files of a board, with generation and backups. */
defineProps<{ label: string; icon: Component }>();

const FILES: { file: CardFile; name: string }[] = [{ file: 'config', name: 'config.ini' }, { file: 'simulation_ini', name: 'simulation.ini' }];
const store = use_compatibility_store();
const confirming = ref<string | null>(null);
const route = useRoute();
/** The `config.ini` line a link points at, from the address. */
const linked_line = computed(() => Number(route.query.line) || null);
// Side effect only: show the board a link or palette entry names, once the machine's boards are known.
watch(() => [route.query.board, store.board_ids.join()], () => {
    const wanted = route.query.board;
    if (typeof wanted === 'string' && wanted !== store.selected_board && store.board_ids.includes(wanted)) void store.select_board(wanted);
}, { immediate: true });

/** True on the second click on the same thing. */
function is_confirmed(key: string): boolean {
    const is_second = confirming.value === key;
    confirming.value = is_second ? null : key;
    return is_second;
}

/** Replaces a file with a generated one, on the second click. */
function generate(file: CardFile): void {
    if (!store.files[file] || is_confirmed(file)) void store.generate(file);
}

/** Restores a backup, on the second click. */
function restore(entry: BackupEntry): void {
    if (is_confirmed(entry.name)) void store.restore(entry);
}
</script>

<style scoped>
h2 { display: flex; align-items: center; gap: 0.5rem; }
</style>
