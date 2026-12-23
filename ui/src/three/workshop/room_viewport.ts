// External
import * as THREE from 'three';

// Ours
import type { FocusLevel } from '../../workshop/tuning';
import { StageFocus } from './stage_focus';
import { ViewShift } from '../panel_pick';
import { pose_for } from './camera_levels';
import { parcel_pose } from './machine_view';
import type { MachineStage } from './machine_stage';
import type { RoomCamera } from './room_camera';
import type { BenchFrame } from './workshop_layout';

interface Layout {
    frames: readonly BenchFrame[];
    bench_index: number;
    level: FocusLevel;
    drawer: (slot: string) => number;
    view: { kind: 'machine' | 'parcel'; item_id: string } | null;
}

interface ViewportHost {
    canvas: HTMLCanvasElement;
    renderer: THREE.WebGLRenderer;
    scene: THREE.Scene;
    eye: RoomCamera;
    stage: MachineStage;
    navigation: import('./machine_navigation').MachineNavigation;
    ready: (id: string) => boolean;
    groups: ReadonlyMap<string, THREE.Group>;
    size: (id: string) => readonly [number, number, number] | undefined;
    layout: () => Layout;
    wake: () => void;
}

/** One projection and one free rectangle for glides, resizes, dock changes and orbit gestures. */
export class RoomViewport {
    private readonly ring = new THREE.Mesh(new THREE.RingGeometry(0.82, 1, 48),
        new THREE.MeshBasicMaterial({ color: 0xffcd6c, transparent: true, depthTest: false, depthWrite: false }));
    private readonly shift: ViewShift;
    private readonly focus: StageFocus;

    public constructor(private readonly host: ViewportHost) {
        this.ring.renderOrder = 10000;
        this.ring.visible = false;
        host.scene.add(this.ring);
        this.shift = new ViewShift(() => host.eye.camera);
        this.focus = new StageFocus(host.renderer);
    }

    /** The same active set drives the mask, the fades and picking. */
    public step(): boolean {
        const { eye, stage, navigation } = this.host;
        const changed = this.focus.step(stage.targets.length > 0, eye.is_reduced_motion);
        const before = this.ring.visible;
        const elapsed = performance.now() - navigation.ring_start;
        this.ring.visible = navigation.active && !eye.is_reduced_motion && elapsed >= 0 && elapsed < 250;
        if (this.ring.visible) {
            this.ring.position.copy(eye.displayed().target);
            this.ring.quaternion.copy(eye.camera.quaternion);
            this.ring.scale.setScalar(eye.camera.position.distanceTo(this.ring.position) * 0.022);
            this.ring.material.opacity = 1 - elapsed / 250;
        }
        return changed || stage.obstructions.pending || this.ring.visible || before;
    }

    /** Never draw a stale mask after exit, even for a photo before the next animation frame. */
    public draw(): void {
        const { renderer, stage, scene, eye } = this.host;
        if (stage.targets.length) {
            stage.obstructions.update(eye.displayed(), eye.camera, stage.diagonal, performance.now());
            stage.draw(() => this.focus.render(scene, eye.camera));
        }
        else { this.ring.visible = false; renderer.render(scene, eye.camera); }
    }

    /** Capture the exact presentation used by the room (a PNG unless asked otherwise, full size unless `width` is less). */
    public photo(type = 'image/png', width?: number): string {
        this.draw();
        const { canvas } = this.host;
        if (width === undefined || width >= canvas.width) return canvas.toDataURL(type, 0.75);
        // Scaled down in the same task, before the drawing buffer is cleared.
        const small = document.createElement('canvas');
        small.width = width; small.height = Math.round(canvas.height * width / canvas.width);
        small.getContext('2d')?.drawImage(canvas, 0, 0, small.width, small.height);
        return small.toDataURL(type, 0.75);
    }

    /** Release the offscreen buffers before the renderer. */
    /** Update only this camera's backdrop. */
    public backdrop(mode: number): void { this.focus.backdrop(mode); }

    public dispose(): void { this.ring.removeFromParent(); this.ring.geometry.dispose(); this.ring.material.dispose(); this.focus.dispose(); }

    /** Hidden tabs and collapsed hosts have no usable aspect ratio. Keep the last good one. */
    public resize(): void {
        const { canvas, renderer, eye } = this.host;
        const width = canvas.clientWidth, height = canvas.clientHeight;
        if (!width || !height) return;
        renderer.setSize(width, height, false);
        eye.camera.aspect = width / height;
        this.shift.apply(width, height);
        this.aim(true);
    }

    /** A live bezel drag must track the pointer without starting another glide. */
    public cover(px: number): void {
        if (px === this.host.eye.covered_px) return;
        this.host.eye.covered_px = px;
        this.shift.set(px);
        this.aim(true);
    }

    /** Fit the current subject without rebuilding its geometry or changing the player's orbit. */
    public aim(instant = false): void {
        const { eye, wake } = this.host;
        const { frames, bench_index, level, view, drawer } = this.host.layout();
        const frame = frames[bench_index];
        if (!frame) return;
        const fov = eye.camera.fov, aspect = this.shift.free_aspect;
        const parcel = view?.kind === 'parcel' ? this.host.groups.get(view.item_id) : undefined;
        const size = view?.kind === 'parcel' ? this.host.size(view.item_id) : undefined;
        if (view?.kind === 'machine') {
            const height = this.host.canvas.clientHeight;
            this.host.navigation.layout(aspect * height, height, this.host.ready(view.item_id));
            wake();
            return;
        }
        const pose = parcel && size ? parcel_pose(parcel.position, size, fov, aspect)
            : pose_for(level, frame, fov, aspect, frames, drawer(frame.slot_id));
        if (instant) eye.jump(pose);
        else eye.go(pose);
        wake();
    }
}
