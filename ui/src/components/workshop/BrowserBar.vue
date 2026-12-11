<template>
  <nav class="bar" aria-label="Browser" data-testid="browser-bar">
    <Button size="small" text aria-label="Back" :disabled="index === 0" data-testid="browser-back" @click="step(-1)"><IconArrowLeft :size="16" /></Button>
    <Button size="small" text aria-label="Forward" :disabled="index >= history.length - 1" data-testid="browser-forward" @click="step(1)"><IconArrowRight :size="16" /></Button>
    <Button size="small" text aria-label="Home" data-testid="browser-home" @click="emit('go', `${SHOP_HOST}/`)"><IconHome :size="16" /></Button>
    <Button size="small" text aria-label="Reload" data-testid="browser-reload" @click="emit('reload')"><IconRefresh :size="16" /></Button>
    <form class="bar__form" @submit.prevent="emit('go', typed)">
      <InputText v-model="typed" class="bar__address" aria-label="Address" data-testid="browser-address" />
    </form>
    <Button v-for="mark in BOOKMARKS" :key="mark.address" size="small" text :label="mark.label" :data-testid="`bookmark-${mark.label.toLowerCase()}`" @click="emit('go', mark.address)" />
  </nav>
</template>

<script setup lang="ts">
// External
import { IconArrowLeft, IconArrowRight, IconHome, IconRefresh } from '@tabler/icons-vue';
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import { ref, watch } from 'vue';

// Ours
import { SHOP_HOST } from '../../workshop/shop_address';

const BOOKMARKS = [
    { label: 'Orders', address: `${SHOP_HOST}/orders` },
    { label: 'Saved', address: `${SHOP_HOST}/wishlist` },
    { label: 'Help', address: `${SHOP_HOST}/help` },
];

/** Inputs. */
interface Props {
    /** The address of the page now shown. */
    address: string;
}
const props = defineProps<Props>();
const emit = defineEmits<{ go: [address: string]; reload: [] }>();

const history = ref<string[]>([props.address]);
const index = ref(0);
const typed = ref(props.address);

watch(() => props.address, address => {
    typed.value = address;
    if (history.value[index.value] === address) return;
    history.value = [...history.value.slice(0, index.value + 1), address];
    index.value = history.value.length - 1;
});

function step(delta: number): void {
    const next = history.value[index.value + delta];
    if (next === undefined) return;
    index.value += delta;
    emit('go', next);
}
</script>

<style scoped>
.bar { display: flex; flex-wrap: wrap; align-items: center; gap: 0.25rem; }
.bar__form { flex: 1; min-width: 12rem; }
.bar__address { width: 100%; }
</style>
