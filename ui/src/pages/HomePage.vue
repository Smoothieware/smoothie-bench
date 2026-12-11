<template>
  <main><p>Opening...</p></main>
</template>

<script setup lang="ts">
// External
import { onMounted } from 'vue';
import { useRouter } from 'vue-router';

// Ours
import { use_services } from '../services';

/** `/`: the first-run page while there is no machine or no board, else the simulation. */
const services = use_services();
const router = useRouter();

onMounted(async () => {
    const answer = await services.system.setup_status();
    // The reader may have left while the answer was on its way.
    if (router.currentRoute.value.path !== '/') return;
    await router.replace(answer.is_ok && answer.value.is_first_run ? '/welcome' : '/simulation');
});
</script>
