// External
import type * as THREE from 'three';

// Ours
import { ResolutionScaler } from './resolution_scaler';

/** Longest wait for parallel shader compilation before drawing anyway (and compiling the rest the old blocking way). */
const WARM_LIMIT_MS = 1500;
/** While only the camera moves, the shadow map is still redrawn every this many frames. */
const SHADOW_REFRESH_FRAMES = 12;
/** Motion reasons that move only the camera: the sun and the room stand still, so the shadow map stays valid. */
const CAMERA_REASONS = new Set(['is_gliding', 'is_focusing']);

/**
 * What each workshop frame may skip or cheapen, the way games budget a frame:
 * - shaders of new things compile in parallel (KHR_parallel_shader_compile) while frames wait;
 * - the shadow map is redrawn only when something besides the camera moved (static shadows);
 * - moving frames are drawn with fewer pixels when frames come too slowly (dynamic resolution).
 * It also keeps the development counters of drawn frames by reason and of shadow redraws.
 */
export class FrameBudget {
    private warming_since: number | null = null;
    private is_warm_again = false;
    private camera_frames = 0;
    private ratio: number;
    private readonly resolution: ResolutionScaler;
    /** Development counters: drawn frames per motion reason, and drawn frames that redrew the shadow map. */
    public readonly reasons: Record<string, number> = {};
    public shadow_renders = 0;

    /** Takes over the renderer's shadow updates; `wake` asks the room for another frame. */
    public constructor(private readonly renderer: THREE.WebGLRenderer, private readonly wake: () => void) {
        renderer.shadowMap.autoUpdate = false;
        renderer.shadowMap.needsUpdate = true;
        this.ratio = renderer.getPixelRatio();
        this.resolution = new ResolutionScaler(this.ratio);
    }

    /** The screen's pixel ratio changed (window moved to another screen). */
    public set_full_ratio(ratio: number): void { this.resolution.set_full(ratio); }

    /** Something in the room changed: the next drawn frame redraws the shadow map. */
    public invalidate_shadows(): void { this.renderer.shadowMap.needsUpdate = true; }

    /**
     * Compiles the programs of anything new in the scene in parallel instead of letting the next draw compile them
     * synchronously (which held the main thread for up to two seconds while the room loaded). Calls made while a
     * compile runs are merged into one more pass after it.
     */
    public warm(scene: THREE.Scene, camera: THREE.Camera): void {
        if (this.warming_since !== null) { this.is_warm_again = true; return; }
        this.warming_since = performance.now();
        let pending: Set<THREE.Material>;
        try {
            pending = this.renderer.compile(scene, camera); // Starts every new program; with the extension, linking runs in parallel.
        } catch (error: unknown) {
            console.error('Error in frame_budget.ts:warm, cannot start compiling shaders', error);
            pending = new Set();
        }
        // Like `compileAsync`, but a material disposed by a rebuild while it compiles is simply done (three's own check throws on it).
        const check = (): void => {
            for (const material of pending) if (this.is_ready(material)) pending.delete(material);
            if (pending.size > 0 && this.is_warming) { setTimeout(check, 10); return; }
            this.warming_since = null;
            this.wake();
            if (this.is_warm_again) { this.is_warm_again = false; this.warm(scene, camera); }
        };
        check();
    }

    /** Whether a material's program can be used without waiting (true for a material that no longer has one). */
    private is_ready(material: THREE.Material): boolean {
        const { properties } = this.renderer;
        if (!properties.has(material)) return true;
        const program = (properties.get(material) as { currentProgram?: { isReady?: () => boolean } }).currentProgram;
        return program?.isReady?.() !== false;
    }

    /** Whether drawing should wait for shaders still compiling (never longer than WARM_LIMIT_MS). */
    public get is_warming(): boolean { return this.warming_since !== null && performance.now() - this.warming_since < WARM_LIMIT_MS; }

    /**
     * Plans one animation frame: decides whether the shadow map must be redrawn and at which pixel ratio to draw.
     * A frame where only the camera moves keeps the last shadow map; every SHADOW_REFRESH_FRAMES-th such frame refreshes
     * it anyway, so a change nothing reported is late by a few frames at most. Asks for a frame when a rested picture
     * must be drawn sharp again.
     */
    public plan(motion: Readonly<Record<string, boolean>>, is_carrying: boolean, interval_ms: number, now_ms: number): void {
        const reasons = Object.entries(motion).filter(([, is_on]) => is_on).map(([reason]) => reason);
        const is_camera_only = reasons.length > 0 && !is_carrying && reasons.every(reason => CAMERA_REASONS.has(reason));
        if (!is_camera_only || (this.camera_frames += 1) % SHADOW_REFRESH_FRAMES === 0) this.renderer.shadowMap.needsUpdate = true;
        const is_moving = reasons.length > 0;
        this.ratio = this.resolution.step(interval_ms, is_moving, now_ms);
        if (!is_moving && this.ratio !== this.renderer.getPixelRatio()) this.wake();
    }

    /** Called right before a planned frame is drawn: applies its pixel ratio (only here, as resizing clears the canvas). */
    public before_draw(motion: Readonly<Record<string, boolean>>): void {
        if (this.ratio !== this.renderer.getPixelRatio()) this.renderer.setPixelRatio(this.ratio);
        if (!import.meta.env.DEV) return;
        for (const [reason, is_on] of Object.entries(motion)) if (is_on) this.reasons[reason] = (this.reasons[reason] ?? 0) + 1;
        if (this.renderer.shadowMap.needsUpdate) this.shadow_renders += 1;
    }
}
