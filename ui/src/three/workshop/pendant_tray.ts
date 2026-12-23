// External
import * as THREE from 'three';

// Ours
import { tray_position } from '../../persistence/ui_preferences';

interface Tray {
    key: string;
    group: THREE.Group;
    centre: THREE.Vector3;
    span: THREE.Vector3;
    yaw: number;
    changed: boolean;
}
const UP = new THREE.Vector3(0, 1, 0);

/** Convert the proposed centre to fractions, leaving half the casing inside each edge. */
export function fractions(tray: Tray, world: THREE.Vector3): [number, number] {
    const local = world.clone().sub(tray.centre).applyAxisAngle(UP, -tray.yaw);
    const bound = (x: number, span: number): number => span > 0 ? THREE.MathUtils.clamp(.5 + x / span, 0, 1) : .5;
    return [bound(local.x, tray.span.x), bound(local.z, tray.span.z)];
}

/** Apply a pose in the tray's frame, including on turned machines. */
function place(tray: Tray, [x, z]: [number, number]): void {
    tray.group.position.set((x - .5) * tray.span.x, 0, (z - .5) * tray.span.z).applyAxisAngle(UP, tray.yaw).add(tray.centre);
    tray.group.updateMatrixWorld(true);
}

/** One movable handwheel on the current stage. Never writes a workshop location. */
export class PendantTray {
    private tray?: Tray;
    private held?: { origin: THREE.Vector3; offset: THREE.Vector3; plane: THREE.Plane; x: number; y: number; moved: boolean };

    public constructor(private readonly wake: () => void) {}

    /** Forget the old binding before a rebuild or relink. */
    public clear(): void { this.cancel(); this.tray = undefined; }

    /** Ignore a late read after pickup or replacement. */
    public bind(key: string, group: THREE.Group, span: THREE.Vector3): void {
        const tray: Tray = { key, group, span, centre: group.position.clone(), yaw: group.rotation.y, changed: false };
        this.tray = tray;
        void tray_position(key).then(pose => {
            if (this.tray !== tray || tray.changed || !Array.isArray(pose) || pose.length !== 2 || !pose.every(v => Number.isFinite(v) && v >= 0 && v <= 1)) return;
            place(tray, pose);
            this.wake();
        });
    }

    /** Only the casing can lift, leaving keys and wheel clickable. */
    public press(group: THREE.Group | undefined, mesh: string | null, point: THREE.Vector3, event: MouseEvent): boolean {
        if (!this.tray || this.tray.group !== group || !['body', 'face', 'shell', 'case', 'tablet_body', 'centre_body'].includes(mesh ?? '')) return false;
        this.tray.changed = true;
        const origin = group.position.clone();
        this.held = { origin, offset: origin.clone().sub(point), plane: new THREE.Plane(UP, -point.y), x: event.clientX, y: event.clientY, moved: false };
        return true;
    }

    /** Retain the grip offset so a corner grab never snaps to the centre. */
    public move(ray: THREE.Ray, event: MouseEvent): boolean {
        const held = this.held;
        if (!held || !this.tray) return false;
        if (!held.moved && Math.hypot(event.clientX - held.x, event.clientY - held.y) < 5) return true;
        const point = ray.intersectPlane(held.plane, new THREE.Vector3());
        if (point) { held.moved = true; place(this.tray, fractions(this.tray, point.add(held.offset))); this.wake(); }
        return true;
    }

    /** Return the casing to its last committed position on capture loss. */
    public cancel(): void {
        if (this.held && this.tray) { this.tray.group.position.copy(this.held.origin); this.wake(); }
        this.held = undefined;
    }

    /** A stationary release opens the linked pendant. */
    public finish(open: (id: string) => void): boolean {
        if (!this.held || !this.tray) return false;
        const moved = this.held.moved;
        this.held = undefined;
        if (moved) void tray_position(this.tray.key, fractions(this.tray, this.tray.group.position));
        else open(this.tray.group.userData.item_id);
        return true;
    }

    /** Keyboard placement uses the same footprint and storage as a drag. */
    public nudge(dx: number, dz: number): void {
        if (!this.tray || this.held) return;
        const tray = this.tray;
        const [x, z] = fractions(tray, tray.group.position);
        tray.changed = true;
        place(tray, [THREE.MathUtils.clamp(x + dx, 0, 1), THREE.MathUtils.clamp(z + dz, 0, 1)]);
        void tray_position(tray.key, fractions(tray, tray.group.position));
        this.wake();
    }
}
