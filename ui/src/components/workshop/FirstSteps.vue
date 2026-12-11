<template>
  <aside v-if="!hidden" class="steps" aria-label="First steps" data-testid="first-steps">
    <header><strong>First steps</strong> <small>{{ done_count }} of {{ steps.length }}</small>
      <Button size="small" text aria-label="Hide the first steps" data-testid="steps-hide" @click="emit('hide')"><IconX :size="14" /></Button>
    </header>
    <ol>
      <li v-for="step in steps" :key="step.id" :class="{ 'steps__done': step.done }" :data-testid="`step-${step.id}`">
        <IconCircleCheck v-if="step.done" :size="14" aria-label="done" /><IconCircle v-else :size="14" aria-label="to do" /> {{ step.text }}
      </li>
    </ol>
  </aside>
</template>

<script setup lang="ts">
// External
import { IconCircle, IconCircleCheck, IconX } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed } from 'vue';

// Ours
import type { FirstStep } from '../../workshop/first_steps';

/** Inputs. */
interface Props {
    /** The steps and their progress. */
    steps: readonly FirstStep[];
    /** The player hid the list. */
    hidden: boolean;
}
const props = defineProps<Props>();
const emit = defineEmits<{ hide: [] }>();
const done_count = computed(() => props.steps.filter(step => step.done).length);
</script>

<style scoped>
.steps { position: absolute; left: 0.75rem; bottom: 0.75rem; width: 17rem; background: rgba(34, 37, 44, 0.92); padding: 0.5rem 0.75rem; border-radius: 8px; font-size: 0.85rem; }
.steps header { display: flex; align-items: center; gap: 0.5rem; }
.steps header button { margin-left: auto; }
.steps ol { list-style: none; margin: 0.25rem 0 0; padding: 0; display: grid; gap: 0.2rem; }
.steps__done { opacity: 0.55; text-decoration: line-through; }
</style>
