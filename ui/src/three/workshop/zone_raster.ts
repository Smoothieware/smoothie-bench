// External
import * as THREE from 'three';

// Ours
import { is_core_part } from './part_role';
import type { BedQuad } from './work_beds';

/** One texel of the raster: nothing, a part that steps up to the machine, or a part that only selects it. */
export const NONE = 0, CORE = 1, FRAME = 2;

/** The layer the machine's meshes borrow for the instant of a raster. */
const LAYER = 29;

/** Whether something between the node and the room hides it from a click: invisible, faded, or the floating name tag. */
function is_unclickable(node: THREE.Object3D): boolean {
    for (let at: THREE.Object3D | null = node; at !== null; at = at.parent) if (!at.visible || at.userData.is_faded === true || at.name === 'label') return true;
    return false;
}

/**
 * What a click on each pixel would hit, drawn by the graphics card in one tiny pass: the machine's own meshes (and what lies
 * on it) are painted flat, red for the model and what lies on it, blue for the rest, then read back. Nearest surface wins, as in
 * a click, and the rest of the room neither hides nor adds anything.
 */
export class ZoneRaster {
    private target: THREE.WebGLRenderTarget | null = null;
    private readonly core = new THREE.MeshBasicMaterial({ color: 0xff0000, side: THREE.DoubleSide });
    private readonly frame = new THREE.MeshBasicMaterial({ color: 0x0000ff, side: THREE.DoubleSide });

    public constructor(private readonly renderer: THREE.WebGLRenderer, private readonly scene: THREE.Scene) {}

    /** Texels row by row from the top; `width` by `height` of them cover the whole view. */
    public draw(camera: THREE.Camera, machine: THREE.Object3D, lying_on: readonly THREE.Object3D[], bed: BedQuad | null, width: number, height: number): Uint8Array {
        if (this.target === null || this.target.width !== width || this.target.height !== height) {
            this.target?.dispose();
            this.target = new THREE.WebGLRenderTarget(width, height, { depthBuffer: true });
        }
        const painted: Array<{ mesh: THREE.Mesh; material: THREE.Material | THREE.Material[]; mask: number }> = [];
        const paint = (root: THREE.Object3D, is_core: boolean): void => root.traverse(node => {
            if (!(node instanceof THREE.Mesh) || is_unclickable(node)) return;
            painted.push({ mesh: node, material: node.material, mask: node.layers.mask });
            node.material = is_core || is_core_part(node) ? this.core : this.frame;
            node.layers.set(LAYER);
        });
        paint(machine, false);
        for (const item of lying_on) paint(item, true);
        // The work surface itself is the machine's core wherever its model draws no part of it.
        const surface = bed === null ? null : new THREE.Mesh(new THREE.PlaneGeometry(bed.half_x_m * 2, bed.half_z_m * 2), this.core);
        if (surface !== null && bed !== null) {
            surface.rotation.set(-Math.PI / 2, 0, 0);
            surface.rotation.order = 'YXZ';
            surface.rotation.y = bed.turn;
            surface.position.set(bed.x, bed.y, bed.z);
            surface.layers.set(LAYER);
            this.scene.add(surface);
        }
        const { renderer, scene } = this;
        const [background, fog, override, mask] = [scene.background, scene.fog, scene.overrideMaterial, camera.layers.mask];
        const colour = renderer.getClearColor(new THREE.Color());
        const [alpha, auto_clear, shadows, previous] = [renderer.getClearAlpha(), renderer.autoClear, renderer.shadowMap.autoUpdate, renderer.getRenderTarget()];
        const pixels = new Uint8Array(width * height * 4);
        try {
            scene.background = null; scene.fog = null; scene.overrideMaterial = null;
            camera.layers.set(LAYER);
            renderer.shadowMap.autoUpdate = false;
            renderer.autoClear = true;
            renderer.setClearColor(0x000000, 0);
            renderer.setRenderTarget(this.target);
            renderer.render(scene, camera);
            renderer.readRenderTargetPixels(this.target, 0, 0, width, height, pixels);
        } finally {
            renderer.setRenderTarget(previous);
            renderer.setClearColor(colour, alpha);
            renderer.autoClear = auto_clear;
            renderer.shadowMap.autoUpdate = shadows;
            camera.layers.mask = mask;
            [scene.background, scene.fog, scene.overrideMaterial] = [background, fog, override];
            if (surface !== null) { this.scene.remove(surface); surface.geometry.dispose(); }
            for (const { mesh, material, mask: was } of painted) { mesh.material = material; mesh.layers.mask = was; }
        }
        const zones = new Uint8Array(width * height);
        for (let y = 0; y < height; y += 1) for (let x = 0; x < width; x += 1) {
            const at = ((height - 1 - y) * width + x) * 4;
            zones[y * width + x] = (pixels[at] ?? 0) > 128 ? CORE : (pixels[at + 2] ?? 0) > 128 ? FRAME : NONE;
        }
        return zones;
    }

    public dispose(): void { this.target?.dispose(); this.core.dispose(); this.frame.dispose(); }
}
