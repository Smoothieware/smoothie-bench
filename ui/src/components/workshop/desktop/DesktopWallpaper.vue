<template>
  <div ref="frame" class="desktop-wallpaper" aria-hidden="true">
    <svg class="desktop-wallpaper__art" :width="WALLPAPER_SIZE.width * scale" :height="WALLPAPER_SIZE.height * scale" :viewBox="`0 0 ${WALLPAPER_SIZE.width} ${WALLPAPER_SIZE.height}`" shape-rendering="crispEdges" focusable="false">
      <defs>
        <pattern v-for="color in dither_colors" :id="pattern_id(color)" :key="color" width="2" height="2" patternUnits="userSpaceOnUse">
          <rect x="0" y="0" width="1" height="1" :fill="color" />
          <rect x="1" y="1" width="1" height="1" :fill="color" />
        </pattern>
      </defs>
      <rect v-for="(shape, index) in shapes" :key="index" :x="shape.x" :y="shape.y" :width="shape.width" :height="shape.height" :fill="shape.dither ? `url(#${pattern_id(shape.color)})` : shape.color" />
    </svg>
  </div>
</template>

<script setup lang="ts">
// External
import { onBeforeUnmount, onMounted, ref } from 'vue';

// Ours
import { WALLPAPER_SIZE, wallpaper_shapes } from '../../../workshop/pixel_art/wallpaper';

const shapes = wallpaper_shapes();
const dither_colors = [...new Set(shapes.filter(shape => shape.dither).map(shape => shape.color))];
const frame = ref<HTMLElement | null>(null);
/** Whole screen pixels per wallpaper pixel: the smallest that covers the desktop, so every pixel stays square. */
const scale = ref(3);
const observer = new ResizeObserver(entries => {
    const box = entries[0]?.contentRect;
    if (box !== undefined) scale.value = Math.max(1, Math.ceil(Math.max(box.width / WALLPAPER_SIZE.width, box.height / WALLPAPER_SIZE.height)));
});
onMounted(() => { if (frame.value !== null) observer.observe(frame.value); });
onBeforeUnmount(() => observer.disconnect());

/** The id of the checkerboard pattern of a colour. */
function pattern_id(color: string): string { return `wallpaper-dither-${color.slice(1)}`; }
</script>

<style scoped>
.desktop-wallpaper { position: absolute; inset: 0; overflow: hidden; background: #0d1024; }
/* Anchored to the bench line: cropping takes sky off the top and the sides, never the machines. */
.desktop-wallpaper__art { position: absolute; left: 50%; bottom: 0; transform: translateX(-50%); display: block; }
</style>
