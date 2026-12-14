<template>
  <svg class="pixel-sprite" :width="size.width * scale" :height="size.height * scale" :viewBox="`0 0 ${size.width} ${size.height}`" shape-rendering="crispEdges" aria-hidden="true" focusable="false">
    <rect v-for="(run, index) in runs" :key="index" :x="run.x" :y="run.y" :width="run.width" height="1" :fill="run.color" />
  </svg>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import { sprite_runs, sprite_size } from '../../../workshop/pixel_art/sprite';
import type { PixelSprite } from '../../../workshop/pixel_art/sprite';

/** Inputs. */
interface Props {
    /** The picture to draw. */
    sprite: PixelSprite;
    /** Screen pixels per sprite pixel; whole numbers only, so every pixel stays square and sharp. */
    scale?: number;
}
const props = withDefaults(defineProps<Props>(), { scale: 2 });

const size = computed(() => sprite_size(props.sprite));
const runs = computed(() => sprite_runs(props.sprite));
</script>

<style scoped>
.pixel-sprite { display: block; flex-shrink: 0; }
</style>
