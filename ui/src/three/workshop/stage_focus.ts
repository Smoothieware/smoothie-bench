// External
import * as THREE from 'three';

/** The layer the machine in view (and what is fitted to it) is drawn on, besides the room's own layer 0: the silhouette mask sees only this one. */
export const STAGE_LAYER = 1;

const VERTEX = /* glsl */ `
varying vec2 v_uv;
void main() { v_uv = uv; gl_Position = vec4(position.xy, 0.0, 1.0); }
`;

/**
 * The silhouette mask is white where the machine is drawn. Its mip levels hold the share of the machine inside ever larger
 * windows around a pixel, so the highest level that still sees any of it says how far the pixel is from the machine, in every
 * direction. The further away, the more the picture is blurred (by reading its own mip levels) and darkened.
 */
const FRAGMENT = /* glsl */ `
uniform sampler2D t_color;
uniform sampler2D t_mask;
uniform vec2 u_pixel;
uniform float u_amount;
uniform float u_max_lod;
uniform float u_blur_px;
uniform float u_dim;
uniform float u_studio;
uniform float u_reach;
uniform float u_mask_levels;
varying vec2 v_uv;

void main() {
    float near = 0.0;
    for (int k = 0; k < 9; k++) {
        if (float(k) >= u_mask_levels) break;
        float share = textureLod(t_mask, v_uv, float(k)).r;
        near = max(near, share * pow(u_reach, float(k)));
    }
    float away = smoothstep(0.0, 1.0, 1.0 - clamp(near * 1.35, 0.0, 1.0)) * u_amount;
    vec3 sum = texture2D(t_color, v_uv).rgb;
    float total = 1.0;
    if (away > 0.003) {
        float lod = away * u_max_lod;
        for (int i = 1; i < 21; i++) {
            float fraction = float(i) / 21.0;
            float angle = float(i) * 2.399963;
            vec2 offset = vec2(cos(angle), sin(angle)) * sqrt(fraction) * away * u_blur_px * u_pixel;
            sum += textureLod(t_color, v_uv + offset, lod).rgb;
            total += 1.0;
        }
    }
    vec3 color = sum / total;
    color *= 1.0 - (1.0 - u_dim) * away;
    if (u_studio != 0.0) {
        float silhouette = textureLod(t_mask, v_uv, 0.0).r;
        float sweep = smoothstep(0.08, 0.68, v_uv.y);
        float contact = exp(-24.0 * (v_uv.x - 0.50) * (v_uv.x - 0.50) * 0.3364 - 100.0 * (v_uv.y - 0.18) * (v_uv.y - 0.18));
        vec3 paper = u_studio > 0.0 ? mix(vec3(0.73), vec3(0.99), sweep) : mix(vec3(0.045,0.055,0.07), vec3(0.004), sweep);
        color = mix(color, paper * (1.0 - contact * 0.36), (1.0 - silhouette) * u_amount);
    }
    gl_FragColor = vec4(color, 1.0);
    #include <colorspace_fragment>
}
`;

/** How fast the focus comes in and goes out, per second (a share of the remaining way). */
const EASE_PER_SECOND = 9;

/**
 * The machine view's backdrop: everything away from the machine's outline is blurred and darkened, more the further away it is,
 * in every direction. The room is drawn into an offscreen target, the machine alone into a silhouette mask, and the two are
 * put together on the screen. Outside the machine view it costs nothing: the scene is drawn straight to the screen.
 */
export class StageFocus {
    private amount = 0;
    private last_ms = performance.now();
    private colour: THREE.WebGLRenderTarget | null = null;
    private mask: THREE.WebGLRenderTarget | null = null;
    private readonly quad: THREE.Mesh;
    private readonly material: THREE.ShaderMaterial;
    private readonly white = new THREE.MeshBasicMaterial({ color: 0xffffff });
    private readonly screen_camera = new THREE.OrthographicCamera(-1, 1, 1, -1, 0, 1);
    private readonly screen_scene = new THREE.Scene();

    public constructor(private readonly renderer: THREE.WebGLRenderer) {
        // Instance colours encode surface material, never partial coverage of a solid tile.
        this.white.onBeforeCompile = shader => {
            shader.fragmentShader = shader.fragmentShader.replace('#include <color_fragment>', '');
        };
        this.material = new THREE.ShaderMaterial({
            vertexShader: VERTEX, fragmentShader: FRAGMENT, depthTest: false, depthWrite: false,
            uniforms: {
                t_color: { value: null }, t_mask: { value: null }, u_pixel: { value: new THREE.Vector2() },
                u_amount: { value: 0 }, u_max_lod: { value: 4.5 }, u_blur_px: { value: 46 }, u_dim: { value: 0.12 }, u_studio: { value: 0 },
                u_reach: { value: 0.93 }, u_mask_levels: { value: 8 },
            },
        });
        this.quad = new THREE.Mesh(new THREE.PlaneGeometry(2, 2), this.material);
        this.quad.frustumCulled = false;
        this.screen_scene.add(this.quad);
    }

    /** Ease in on entry. Once the subject is gone there is no silhouette to blur around. */
    public step(is_on: boolean, is_reduced_motion: boolean): boolean {
        const now = performance.now();
        const seconds = Math.min(0.1, (now - this.last_ms) / 1000);
        this.last_ms = now;
        if (!is_on) { this.amount = 0; return false; }
        const goal = 1;
        if (this.amount === goal) return false;
        this.amount = is_reduced_motion ? goal : Math.abs(goal - this.amount) < 0.01 ? goal : this.amount + (goal - this.amount) * Math.min(1, EASE_PER_SECOND * seconds);
        return this.amount !== goal;
    }

    /** The effect's strength now, 0 (off) to 1 (full). */
    public get strength(): number { return this.amount; }

    /** Draws the scene: straight to the screen when the effect is off, through the backdrop when it is on. */
    /** Choose the paper sweep without changing the lighting on the model. */
    public backdrop(mode: number): void { this.material.uniforms.u_studio!.value = mode; }

    public render(scene: THREE.Scene, camera: THREE.PerspectiveCamera): void {
        if (this.amount <= 0.002) { this.renderer.render(scene, camera); return; }
        const size = this.renderer.getDrawingBufferSize(new THREE.Vector2());
        const [colour, mask] = this.targets_for(size);
        const previous = this.renderer.getRenderTarget();
        try {
            this.renderer.setRenderTarget(colour);
            this.renderer.render(scene, camera);
            this.draw_mask(scene, camera, mask);
        } finally {
            this.renderer.setRenderTarget(previous);
        }
        const uniforms = this.material.uniforms as Record<string, { value: unknown }>;
        uniforms.t_color!.value = colour.texture;
        uniforms.t_mask!.value = mask.texture;
        (uniforms.u_pixel!.value as THREE.Vector2).set(1 / size.x, 1 / size.y);
        uniforms.u_amount!.value = this.amount;
        uniforms.u_blur_px!.value = 46 * (size.y / 900);
        uniforms.u_mask_levels!.value = Math.min(8, Math.floor(Math.log2(Math.max(mask.width, mask.height))));
        this.renderer.render(this.screen_scene, this.screen_camera);
    }

    /** The machine alone, in white on black, seen by the same camera. */
    private draw_mask(scene: THREE.Scene, camera: THREE.PerspectiveCamera, mask: THREE.WebGLRenderTarget): void {
        const [background, override, layers, shadows] = [scene.background, scene.overrideMaterial, camera.layers.mask, this.renderer.shadowMap.autoUpdate];
        const clear = this.renderer.getClearColor(new THREE.Color());
        const clear_alpha = this.renderer.getClearAlpha();
        try {
            scene.background = null;
            scene.overrideMaterial = this.white;
            camera.layers.set(STAGE_LAYER);
            this.renderer.shadowMap.autoUpdate = false;
            this.renderer.setClearColor(0x000000, 1);
            this.renderer.setRenderTarget(mask);
            this.renderer.render(scene, camera);
        } finally {
            scene.background = background;
            scene.overrideMaterial = override;
            camera.layers.mask = layers;
            this.renderer.shadowMap.autoUpdate = shadows;
            this.renderer.setClearColor(clear, clear_alpha);
        }
    }

    private targets_for(size: THREE.Vector2): [THREE.WebGLRenderTarget, THREE.WebGLRenderTarget] {
        if (this.colour !== null && this.mask !== null && this.colour.width === size.x && this.colour.height === size.y) return [this.colour, this.mask];
        this.colour?.dispose();
        this.mask?.dispose();
        const mipmapped = { generateMipmaps: true, minFilter: THREE.LinearMipmapLinearFilter, magFilter: THREE.LinearFilter };
        this.colour = new THREE.WebGLRenderTarget(size.x, size.y, { samples: 4, colorSpace: THREE.SRGBColorSpace, ...mipmapped });
        this.mask = new THREE.WebGLRenderTarget(Math.max(2, size.x), Math.max(2, size.y), mipmapped);
        return [this.colour, this.mask];
    }

    public dispose(): void {
        this.colour?.dispose();
        this.mask?.dispose();
        this.white.dispose();
        this.quad.geometry.dispose();
        this.material.dispose();
    }
}
