// External
import {
    AmbientLight,
    Box3,
    Color,
    DirectionalLight,
    GridHelper,
    Group,
    HemisphereLight,
    Object3D,
    PerspectiveCamera,
    Plane,
    Raycaster,
    Scene,
    Vector2,
    Vector3,
    WebGLRenderer,
} from 'three';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';

// Ours
import type { ViewCamera, ViewportPx } from '@shared-types/generated';
import type { QualityProfile } from './quality_profiles';

/** Highest device pixel ratio used, to bound GPU cost on dense screens (spec 07). */
export const MAX_PIXEL_RATIO = 2;

/** Background of the 3D view (dark mode). */
const BACKGROUND = 0x15171a;

/** A saved camera: position and orbit target in Three.js world coordinates. */
export interface CameraPose {
    /** Camera position. */
    position: [number, number, number];
    /** Orbit target. */
    target: [number, number, number];
}

/** Checks a stored camera pose. */
export function is_camera_pose(value: unknown): value is CameraPose {
    const is_vec = (v: unknown): boolean => Array.isArray(v) && v.length === 3 && v.every(n => Number.isFinite(n));
    return typeof value === 'object' && value !== null && is_vec((value as CameraPose).position)
        && is_vec((value as CameraPose).target);
}

/** Pixel ratio actually used for a device ratio. */
export function capped_pixel_ratio(device_ratio: number, cap = MAX_PIXEL_RATIO): number {
    return Math.min(cap, Math.max(1, Number.isFinite(device_ratio) ? device_ratio : 1));
}

/**
 * Owns the WebGL renderer, camera, orbit controls, lights and the render loop of the machine view. No Vue
 * imports: `MachineCanvas.vue` creates it, forwards resizes and calls `dispose()` on unmount.
 * The machine frame is Z up in mm; `machine_root` turns it into Three.js Y up once.
 */
export class MachineScene {
    /** Parent of the machine objects, in the machine frame (Z up). */
    public readonly machine_root: Group = new Group();
    private readonly scene: Scene = new Scene();
    private readonly camera: PerspectiveCamera = new PerspectiveCamera(45, 1, 1, 50000);
    private readonly pointer_ray = new Raycaster();
    private renderer: WebGLRenderer;
    private readonly controls: OrbitControls;
    private readonly grid: GridHelper;
    private readonly sun = new DirectionalLight(0xffffff, 1.6);
    private context_listener: ((lost: boolean) => void) | null = null;
    private context_events: AbortController | null = null;
    private profile: QualityProfile | null;
    private device_pixel_ratio: number;
    private frame_handle: number | null = null;
    private on_frame: ((now_ms: number) => boolean) | null = null;
    private is_in_view = true;
    private needs_render = true;
    private readonly on_controls_change = (): void => this.invalidate();

    /** Creates the renderer inside `container`. */
    public constructor(container: HTMLElement, device_pixel_ratio: number, profile: QualityProfile | null = null) {
        this.profile = profile;
        this.device_pixel_ratio = device_pixel_ratio;
        this.renderer = this.create_renderer(profile);
        container.appendChild(this.renderer.domElement);
        this.scene.background = new Color(BACKGROUND);
        this.scene.matrixAutoUpdate = false;
        this.machine_root.rotation.x = -Math.PI / 2;
        this.machine_root.updateMatrix();
        this.machine_root.matrixAutoUpdate = false;
        this.scene.add(this.machine_root);
        this.scene.add(new HemisphereLight(0xdde4ff, 0x202020, 1.2));
        this.scene.add(new AmbientLight(0xffffff, 0.25));
        this.sun.position.set(400, 900, 600);
        this.sun.shadow.normalBias = 0.1;
        this.sun.shadow.mapSize.set(1024, 1024);
        this.scene.add(this.sun, this.sun.target);
        this.configure_profile();
        this.grid = new GridHelper(1000, 20, 0x3a4048, 0x262a30);
        this.grid.matrixAutoUpdate = false;
        this.scene.add(this.grid);
        this.camera.position.set(700, 600, 700);
        this.controls = new OrbitControls(this.camera, this.renderer.domElement);
        this.controls.enableDamping = true;
        this.controls.target.set(150, 0, -150);
        this.controls.addEventListener('change', this.on_controls_change);
    }

    /** Creates a drawing context with the preset's antialiasing and the stock section clipping support. */
    private create_renderer(profile: QualityProfile | null): WebGLRenderer {
        const renderer = new WebGLRenderer({
            antialias: profile?.is_antialiasing_enabled ?? true, powerPreference: 'high-performance',
        });
        renderer.setPixelRatio(capped_pixel_ratio(this.device_pixel_ratio, profile?.pixel_ratio_cap));
        renderer.localClippingEnabled = true;
        const canvas = renderer.domElement;
        canvas.dataset.testid = 'machine-canvas';
        canvas.setAttribute('role', 'img');
        canvas.setAttribute('aria-label', '3D machine viewport');
        return renderer;
    }

    /** Applies mutable graphics settings to the current context. */
    private configure_profile(): void {
        const shadow_enabled = this.profile?.is_shadow_enabled === true;
        this.sun.castShadow = shadow_enabled;
        this.renderer.shadowMap.enabled = shadow_enabled;
        this.renderer.shadowMap.autoUpdate = false;
        this.invalidate_shadows();
        const canvas = this.renderer.domElement;
        if (this.profile !== null) canvas.dataset.graphicsQuality = this.profile.quality_id;
    }

    /** Changes quality in place, replacing only the WebGL context when its creation attributes change. */
    public apply_profile(profile: QualityProfile): void {
        if (profile === this.profile) return;
        const old = this.renderer;
        const size = old.getSize(new Vector2());
        if (profile.is_antialiasing_enabled !== (this.profile?.is_antialiasing_enabled ?? true)) {
            const replacement = this.create_renderer(profile);
            const canvas = replacement.domElement;
            const description = old.domElement.getAttribute('aria-describedby');
            if (description !== null) canvas.setAttribute('aria-describedby', description);
            this.context_events?.abort();
            this.controls.disconnect();
            old.domElement.replaceWith(canvas);
            this.controls.domElement = canvas;
            this.controls.connect();
            this.renderer = replacement;
            this.bind_context_events();
            this.sun.shadow.map?.dispose();
            this.sun.shadow.map = null;
            old.dispose();
            old.forceContextLoss();
        }
        this.profile = profile;
        this.configure_profile();
        this.resize(size.x, size.y, this.device_pixel_ratio);
    }

    /** Associates the canvas with the current spoken simulation state. */
    public describe(id: string): void {
        this.renderer.domElement.setAttribute('aria-describedby', id);
    }

    /** Stops camera easing when the operating system requests reduced motion. */
    public set_reduced_motion(enabled: boolean): void {
        this.controls.enableDamping = !enabled;
    }

    /** Observes WebGL context lifecycle on the renderer's own canvas. */
    public on_context_change(listener: (lost: boolean) => void): () => void {
        this.context_listener = listener;
        this.bind_context_events();
        return () => {
            this.context_listener = null;
            this.context_events?.abort();
        };
    }

    /** Connects the graphics context events to the current canvas. */
    private bind_context_events(): void {
        this.context_events?.abort();
        const listener = this.context_listener;
        if (listener === null) return;
        const event_lifetime = new AbortController();
        this.context_events = event_lifetime;
        const canvas = this.renderer.domElement;
        const lost = (event: Event): void => { event.preventDefault(); listener(true); };
        const restored = (): void => listener(false);
        canvas.addEventListener('webglcontextlost', lost, { signal: event_lifetime.signal });
        canvas.addEventListener('webglcontextrestored', restored, { signal: event_lifetime.signal });
    }

    /** Resizes the drawing buffer and camera to the container size in CSS pixels. */
    public resize(width: number, height: number, device_pixel_ratio: number): void {
        if (width <= 0 || height <= 0) {
            return;
        }
        this.device_pixel_ratio = device_pixel_ratio;
        const ratio = capped_pixel_ratio(device_pixel_ratio, this.profile?.pixel_ratio_cap);
        if (ratio !== this.renderer.getPixelRatio()) this.renderer.setPixelRatio(ratio);
        // The container sizes the canvas in CSS. Changing its CSS size here can re-trigger the observer.
        this.renderer.setSize(width, height, false);
        this.camera.aspect = width / height;
        this.canvas_size = [width, height];
        this.apply_view_shift();
        this.invalidate();
    }

    /** Pixels of the right side that something else (the control-screen dock) covers. */
    private view_shift_px = 0;
    private canvas_size: [number, number] = [0, 0];

    /** Moves the picture left by half of `shift_px`, so the machine stays centred in the part of the view that is still free. */
    public set_view_shift(shift_px: number): void {
        this.view_shift_px = Math.max(0, shift_px);
        this.apply_view_shift();
        this.invalidate();
    }

    private apply_view_shift(): void {
        const [width, height] = this.canvas_size;
        if (this.view_shift_px > 0 && width > 0) this.camera.setViewOffset(width, height, this.view_shift_px / 2, 0, width, height);
        else this.camera.clearViewOffset();
        this.camera.updateProjectionMatrix();
    }

    /** The `userData.tag` of the nearest machine mesh under a pointer position, or null when it is untagged or nothing is hit. */
    public pick_tag(client_x: number, client_y: number): string | null {
        const ray = this.ray_at(client_x, client_y);
        if (!ray) return null;
        this.machine_root.updateMatrixWorld(true);
        const hit = ray.intersectObject(this.machine_root, true).find(item => (item.object as { isMesh?: boolean }).isMesh);
        const tag: unknown = hit?.object.userData.tag;
        return typeof tag === 'string' ? tag : null;
    }

    /** Points the camera at the machine's bounding box. */
    public frame_machine(): void {
        this.scene.updateMatrixWorld(true);
        const box = new Box3().setFromObject(this.machine_root);
        if (box.isEmpty()) {
            return;
        }
        const center = box.getCenter(new Vector3());
        const size = box.getSize(new Vector3()).length();
        this.controls.target.copy(center);
        this.camera.position.copy(center).add(new Vector3(0.8, 0.7, 0.9).multiplyScalar(size));
        this.grid.position.y = box.min.y;
        this.grid.updateMatrix();
        this.sun.target.position.copy(center);
        this.sun.position.copy(center).add(new Vector3(0.4, 0.9, 0.6).multiplyScalar(size * 2));
        const shadow_camera = this.sun.shadow.camera;
        shadow_camera.left = -size;
        shadow_camera.right = size;
        shadow_camera.bottom = -size;
        shadow_camera.top = size;
        shadow_camera.far = size * 4;
        shadow_camera.updateProjectionMatrix();
        this.invalidate_shadows();
        this.controls.update();
    }

    /** The drawing surface, for tools that need its clicks. */
    public set_grid_shown(shown: boolean): void {
        this.grid.visible = shown;
        this.invalidate();
    }

    public get canvas(): HTMLCanvasElement {
        return this.renderer.domElement;
    }

    /** Looks at the same spot, at the same distance, from a machine-frame direction. */
    public set_view(preset: 'top' | 'front' | 'right' | 'iso'): void {
        // World axes: machine X is X, machine Z is Y, machine Y is -Z.
        const direction = { top: [0, 1, 0.0001], front: [0, 0, 1], right: [1, 0, 0], iso: [0.8, 0.7, 0.9] }[preset] as [number, number, number];
        const distance = this.camera.position.distanceTo(this.controls.target);
        this.camera.position.copy(this.controls.target).add(new Vector3(...direction).setLength(distance));
        this.controls.update();
        this.invalidate();
    }

    /** Moves the view so a machine-frame point is at its centre. */
    public look_at_machine_point(point_mm: [number, number, number]): void {
        this.machine_root.updateMatrixWorld(true);
        const next = this.machine_root.localToWorld(new Vector3(...point_mm));
        this.camera.position.add(next.clone().sub(this.controls.target));
        this.controls.target.copy(next);
        this.controls.update();
        this.invalidate();
    }

    /** Hides everything above `offset_mm` on a machine axis, or shows it all again. */
    public set_section(section: { axis: 0 | 1 | 2; offset_mm: number } | null): void {
        this.machine_root.updateMatrixWorld(true);
        const normal = new Vector3().setComponent(section?.axis ?? 0, -1);
        this.renderer.clippingPlanes = section ? [new Plane(normal, section.offset_mm).applyMatrix4(this.machine_root.matrixWorld)] : [];
        this.invalidate();
    }

    /** The machine-frame point of the machine surface under a pointer position. */
    public pick_point(client_x: number, client_y: number): Vector3 | null {
        const ray = this.ray_at(client_x, client_y);
        if (!ray) return null;
        this.machine_root.updateMatrixWorld(true);
        const hit = ray.intersectObject(this.machine_root, true).find(item => (item.object as { isMesh?: boolean }).isMesh);
        return hit ? this.machine_root.worldToLocal(hit.point.clone()) : null;
    }

    /** The current camera (for saving). */
    public camera_pose(): CameraPose {
        const p = this.camera.position;
        const t = this.controls.target;
        return { position: [p.x, p.y, p.z], target: [t.x, t.y, t.z] };
    }

    /** Restores a saved camera. */
    public set_camera_pose(pose: CameraPose): void {
        this.camera.position.set(...pose.position);
        this.controls.target.set(...pose.target);
        this.controls.update();
    }

    /** A world-space ray through a pointer position in the rendered canvas. */
    public ray_at(client_x: number, client_y: number): Raycaster | null {
        const bounds = this.renderer.domElement.getBoundingClientRect();
        if (!(bounds.width > 0 && bounds.height > 0)) return null;
        const point = new Vector2(
            2 * (client_x - bounds.left) / bounds.width - 1,
            1 - 2 * (client_y - bounds.top) / bounds.height,
        );
        this.pointer_ray.setFromCamera(point, this.camera);
        return this.pointer_ray;
    }

    /**
     * The camera in the machine frame (Z up, mm) for view hints: the three.js world is converted through the inverse
     * of `machine_root`'s world matrix.
     */
    public view_camera(): { camera: ViewCamera; viewport_px: ViewportPx } {
        return this.camera_in(this.machine_root);
    }

    /** The camera in the local frame of `object` (the workpiece view's tiles for client decimation, plan 12 AR-22). */
    public camera_in(object: Object3D): { camera: ViewCamera; viewport_px: ViewportPx } {
        object.updateWorldMatrix(true, false);
        const inverse = object.matrixWorld.clone().invert();
        const position = this.camera.position.clone().applyMatrix4(inverse);
        const target = this.controls.target.clone().applyMatrix4(inverse);
        const up = this.camera.up.clone().transformDirection(inverse);
        const size = this.renderer.getSize(new Vector2());
        return {
            camera: {
                kind: 'perspective', position: [position.x, position.y, position.z], target: [target.x, target.y, target.z],
                up: [up.x, up.y, up.z], fov_y_deg: this.camera.fov,
            },
            viewport_px: { width: Math.round(size.x), height: Math.round(size.y) },
        };
    }

    /** Calls `listener` on every camera move (view hints; the hint service throttles). */
    public on_camera_move(listener: () => void): () => void {
        this.controls.addEventListener('change', listener);
        return () => this.controls.removeEventListener('change', listener);
    }

    /** Calls `controls` change listeners (camera saving). */
    public on_camera_change(listener: () => void): () => void {
        this.controls.addEventListener('end', listener);
        return () => this.controls.removeEventListener('end', listener);
    }

    /** Schedules a redraw for a changed scene property, even if the simulator and camera are idle. */
    public invalidate(): void {
        this.needs_render = true;
    }

    /** Rebuilds the shadow map after a machine link or its light moves. Stock surfaces only receive shadows. */
    public invalidate_shadows(): void {
        this.renderer.shadowMap.needsUpdate = this.renderer.shadowMap.enabled;
        this.invalidate();
    }

    /** Starts frame updates; the callback returns true when simulation or overlay geometry changed. */
    public start(on_frame: (now_ms: number) => boolean): void {
        this.on_frame = on_frame;
        if (this.frame_handle !== null) {
            return;
        }
        this.invalidate_shadows();
        const loop = (now: number): void => {
            this.frame_handle = requestAnimationFrame(loop);
            if (!this.is_in_view || document.hidden) return;
            const scene_changed = this.on_frame?.(now) ?? false;
            this.controls.update();
            if (scene_changed || this.needs_render) {
                this.needs_render = false;
                this.renderer.render(this.scene, this.camera);
            }
        };
        this.frame_handle = requestAnimationFrame(loop);
    }

    /** Avoids scene work when the canvas is scrolled out of view. */
    public set_in_view(is_in_view: boolean): void {
        this.is_in_view = is_in_view;
        if (is_in_view) this.invalidate();
    }

    /** Pauses drawing while the graphics context is unavailable. */
    public pause(): void {
        if (this.frame_handle !== null) {
            cancelAnimationFrame(this.frame_handle);
            this.frame_handle = null;
        }
        this.on_frame = null;
    }

    /** Stops the loop, frees GPU resources and removes the canvas. */
    public dispose(): void {
        this.pause();
        this.context_events?.abort();
        this.controls.removeEventListener('change', this.on_controls_change);
        this.controls.dispose();
        this.sun.shadow.dispose();
        this.grid.geometry.dispose();
        (Array.isArray(this.grid.material) ? this.grid.material : [this.grid.material]).forEach(m => m.dispose());
        this.renderer.dispose();
        this.renderer.forceContextLoss();
        this.renderer.domElement.remove();
        this.scene.clear();
    }
}
