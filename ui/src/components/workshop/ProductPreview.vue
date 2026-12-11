<template>
  <div class="preview">
    <canvas ref="canvas" width="320" height="220" tabindex="0" role="img" :aria-label="`3D preview of ${entry.name}. Drag or use the left and right arrows to turn it.`" data-testid="product-preview" :data-turn="Math.round(turn_deg)"
      @pointerdown="start" @pointermove="drag" @pointerup="last_x = null" @pointercancel="last_x = null" @keydown.left.prevent="turn_by(-15)" @keydown.right.prevent="turn_by(15)" />
    <p v-if="is_unavailable" class="preview__none">This browser cannot draw a 3D preview.</p>
  </div>
</template>

<script setup lang="ts">
// External
import * as THREE from 'three';
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';

// Ours
import type { ShopEntry } from '@shared-types/generated';
import { build_item_visual, dispose_visual } from '../../three/workshop/item_visual';

/** Inputs. */
interface Props {
    /** The product shown. */
    entry: ShopEntry;
}
const props = defineProps<Props>();

const canvas = ref<HTMLCanvasElement | null>(null);
const is_unavailable = ref(false);
const turn_deg = ref(30);
const last_x = ref<number | null>(null);

let renderer: THREE.WebGLRenderer | null = null;
let model: THREE.Group | null = null;
const scene = new THREE.Scene();
const camera = new THREE.PerspectiveCamera(35, 320 / 220, 0.001, 100);

function draw(): void {
    if (renderer === null || model === null) return;
    model.rotation.y = THREE.MathUtils.degToRad(turn_deg.value);
    renderer.render(scene, camera);
}

function show(): void {
    if (model !== null) { scene.remove(model); dispose_visual(model); }
    model = build_item_visual(props.entry);
    scene.add(model);
    // The camera backs off until the whole item fits, whatever its size.
    const box = new THREE.Box3().setFromObject(model);
    const centre = box.getCenter(new THREE.Vector3());
    const radius = Math.max(0.005, box.getSize(new THREE.Vector3()).length() / 2);
    camera.position.set(centre.x, centre.y + radius * 1.8, centre.z + radius * 3);
    camera.lookAt(centre);
    draw();
}

function turn_by(deg: number): void { turn_deg.value = (turn_deg.value + deg + 360) % 360; draw(); }
function start(event: PointerEvent): void { last_x.value = event.clientX; canvas.value?.setPointerCapture(event.pointerId); }
function drag(event: PointerEvent): void {
    if (last_x.value === null) return;
    turn_by(event.clientX - last_x.value);
    last_x.value = event.clientX;
}

onMounted(() => {
    if (canvas.value === null) return;
    try {
        renderer = new THREE.WebGLRenderer({ canvas: canvas.value, antialias: true, alpha: true });
    } catch {
        is_unavailable.value = true;
        return;
    }
    const sun = new THREE.DirectionalLight(0xffffff, 2);
    sun.position.set(1, 2, 1);
    scene.add(new THREE.AmbientLight(0xffffff, 1), sun);
    show();
});
watch(() => props.entry.id, show);
onBeforeUnmount(() => {
    if (model !== null) dispose_visual(model);
    renderer?.dispose();
    renderer?.forceContextLoss();
});
</script>

<style scoped>
.preview canvas { max-width: 100%; touch-action: none; cursor: grab; background: #c9ced6; border-radius: 6px; }
.preview__none { margin: 0; }
</style>
