// External
import * as THREE from 'three';

// Ours
import { daylight_at } from './daylight';
import type { DaylightMode } from './daylight';
import { brick, noise_at, paint, wood } from './textures';

/** Where the room's walls stand, from the span of the benches in it. */
export interface RoomSpan {
    left: number; right: number; back: number; height: number;
    /** The ends of the bench row: wall things hang just past them, so the bench view sees them. */
    bench_left: number; bench_right: number;
}

/** The span of a room around benches reaching from `left` to `right` (metres); never smaller than a small shed. */
export function room_span(left: number, right: number, deepest: number): RoomSpan {
    const middle = (left + right) / 2;
    const half = Math.max(2.2, (right - left) / 2 + 1.3);
    return { left: middle - half, right: middle + half, back: -deepest / 2 - 0.08, height: 3.2, bench_left: left, bench_right: right };
}

/** The angles of the hour and minute hands, radians clockwise from twelve. */
export function clock_angles(hours: number, minutes: number): { hour: number; minute: number } {
    const minute = (minutes / 60) * Math.PI * 2;
    return { hour: (((hours % 12) + minutes / 60) / 12) * Math.PI * 2, minute };
}

const flat = (color: number, roughness = 0.85): THREE.MeshStandardMaterial => new THREE.MeshStandardMaterial({ color, roughness });

function box(w: number, h: number, d: number, material: THREE.Material, x: number, y: number, z: number): THREE.Mesh {
    const mesh = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), material);
    mesh.position.set(x, y, z);
    mesh.castShadow = true;
    mesh.receiveShadow = true;
    return mesh;
}

/** A pinned drawing: a coloured sheet with a few lines on it. */
function poster(seed: number, tint: string): THREE.Mesh {
    const map = paint(256, 340, context => {
        context.fillStyle = tint; context.fillRect(0, 0, 256, 340);
        context.strokeStyle = 'rgba(255,255,255,0.85)'; context.lineWidth = 4;
        context.strokeRect(14, 14, 228, 312);
        for (let i = 0; i < 6; i += 1) {
            context.beginPath();
            context.arc(60 + noise_at(seed + i) * 140, 70 + noise_at(seed + i * 5) * 200, 12 + noise_at(seed * 3 + i) * 50, 0, Math.PI * 2);
            context.stroke();
        }
    });
    return new THREE.Mesh(new THREE.PlaneGeometry(0.36, 0.48), new THREE.MeshStandardMaterial({ map, roughness: 0.9 }));
}

/**
 * Everything around the benches: floor, walls, window, clock, hanging lamps, shelves, posters. Scenery only: it is never
 * picked, never a drop target, and shows nothing the simulator would have to agree with.
 */
export class RoomShell {
    public readonly group = new THREE.Group();
    private span_key = '';
    private mode: DaylightMode = 'clock';
    private hands: { hour: THREE.Object3D; minute: THREE.Object3D } | null = null;
    private readonly sky = new THREE.MeshBasicMaterial({ color: 0x9fd0ff });
    private readonly glow = new THREE.MeshBasicMaterial({ color: 0xffe7b0 });
    private lights: THREE.PointLight[] = [];

    public constructor(private readonly clock: () => Date = () => new Date()) {
        this.group.name = 'shell';
    }

    /** Rebuilds the room when the benches change its size. */
    public fit(span: RoomSpan): void {
        const key = `${span.left.toFixed(2)}:${span.right.toFixed(2)}:${span.back.toFixed(2)}`;
        if (key === this.span_key) return;
        this.span_key = key;
        this.clear();
        this.floor_and_walls(span);
        this.window_and_clock(span);
        this.lamps(span);
        this.furniture(span);
        for (const child of this.group.children) {
            if (child instanceof THREE.Mesh || child instanceof THREE.Group) child.userData.obstruction = child instanceof THREE.Mesh && child.geometry instanceof THREE.PlaneGeometry ? 'face' : 'furniture';
        }
        this.tick(this.mode);
    }

    /** Moves the clock hands and re-tints the window and lamps. */
    public tick(mode: DaylightMode): void {
        this.mode = mode;
        const now = this.clock();
        const hour = now.getHours() + now.getMinutes() / 60;
        const look_hour = mode === 'day' ? 12 : mode === 'night' ? 0 : hour;
        const darkness = 1 - Math.min(1, Math.max(0, (daylight_at(look_hour).hemisphere - 0.55) / 0.55));
        this.sky.color.setHex(0xa8d4ff).lerp(new THREE.Color(0x0e1630), darkness);
        this.glow.color.setHex(0x6a6458).lerp(new THREE.Color(0xffe7b0), 0.35 + darkness * 0.65);
        for (const light of this.lights) light.intensity = 0.5 + darkness * 1.6;
        const angles = clock_angles(now.getHours(), now.getMinutes());
        if (this.hands !== null) { this.hands.hour.rotation.z = -angles.hour; this.hands.minute.rotation.z = -angles.minute; }
    }

    private floor_and_walls(span: RoomSpan): void {
        const width = span.right - span.left;
        const middle = (span.left + span.right) / 2;
        const planks = wood([150, 112, 78], 8);
        planks.repeat.set(width / 1.6, 3);
        const floor = new THREE.Mesh(new THREE.PlaneGeometry(width, 5), new THREE.MeshStandardMaterial({ map: planks, roughness: 0.8 }));
        floor.rotation.x = -Math.PI / 2;
        floor.position.set(middle, 0.001, span.back + 2.5);
        floor.receiveShadow = true;
        const bricks = brick();
        bricks.repeat.set(width / 1.6, span.height / 1.6);
        const wall = new THREE.Mesh(new THREE.PlaneGeometry(width, span.height), new THREE.MeshStandardMaterial({ map: bricks, roughness: 0.95 }));
        wall.position.set(middle, span.height / 2, span.back);
        wall.receiveShadow = true;
        this.group.add(floor, wall);
        for (const [x, turn] of [[span.left, Math.PI / 2], [span.right, -Math.PI / 2]] as const) {
            const side = new THREE.Mesh(new THREE.PlaneGeometry(5, span.height), flat(0x4a525a, 0.95));
            side.position.set(x, span.height / 2, span.back + 2.5);
            side.rotation.y = turn;
            side.receiveShadow = true;
            this.group.add(side);
        }
        this.group.add(box(width, 0.09, 0.03, flat(0x2b2f35), middle, 0.045, span.back + 0.015));
    }

    private window_and_clock(span: RoomSpan): void {
        const frame = flat(0xd8d2c4, 0.6);
        const x = span.bench_right + 0.52;
        const z = span.back + 0.02;
        const pane = new THREE.Mesh(new THREE.PlaneGeometry(0.72, 0.62), this.sky);
        pane.position.set(x, 1.7, span.back + 0.006);
        this.group.add(pane,
            box(0.8, 0.05, 0.05, frame, x, 2.03, z), box(0.86, 0.06, 0.1, frame, x, 1.37, z + 0.02),
            box(0.05, 0.66, 0.05, frame, x - 0.38, 1.7, z), box(0.05, 0.66, 0.05, frame, x + 0.38, 1.7, z),
            box(0.025, 0.62, 0.03, frame, x, 1.7, z), box(0.72, 0.025, 0.03, frame, x, 1.7, z));
        const clock = new THREE.Group();
        clock.position.set(span.bench_left - 0.3, 1.88, span.back + 0.04);
        const face = new THREE.Mesh(new THREE.CircleGeometry(0.17, 40), flat(0xf1ece0, 0.5));
        const rim = new THREE.Mesh(new THREE.TorusGeometry(0.17, 0.017, 10, 40), flat(0x23262c, 0.4));
        clock.add(face, rim);
        for (let i = 0; i < 12; i += 1) {
            const angle = (i / 12) * Math.PI * 2;
            clock.add(box(0.008, 0.026, 0.004, flat(0x23262c), Math.sin(angle) * 0.135, Math.cos(angle) * 0.135, 0.004));
            const mark = clock.children[clock.children.length - 1];
            if (mark !== undefined) mark.rotation.z = -angle;
        }
        const hand = (length: number, width: number, color: number, lift: number): THREE.Group => {
            const pivot = new THREE.Group();
            pivot.position.z = lift;
            pivot.add(box(width, length, 0.004, flat(color), 0, length / 2 - 0.012, 0));
            clock.add(pivot);
            return pivot;
        };
        this.hands = { hour: hand(0.09, 0.016, 0x23262c, 0.01), minute: hand(0.13, 0.01, 0xb03a2e, 0.016) };
        this.group.add(clock);
    }

    private lamps(span: RoomSpan): void {
        const count = Math.max(1, Math.round((span.right - span.left) / 2.4));
        const step = (span.right - span.left) / count;
        const shade = new THREE.MeshStandardMaterial({ color: 0x2f6d5a, roughness: 0.4, metalness: 0.3, side: THREE.DoubleSide });
        for (let i = 0; i < count; i += 1) {
            const x = span.left + step * (i + 0.5);
            const cord = box(0.008, 0.5, 0.008, flat(0x15161a), x, span.height - 0.25, 0.1);
            const cone = new THREE.Mesh(new THREE.ConeGeometry(0.17, 0.13, 28, 1, true), shade);
            cone.position.set(x, span.height - 0.54, 0.1);
            const bulb = new THREE.Mesh(new THREE.SphereGeometry(0.04, 16, 12), this.glow);
            bulb.position.set(x, span.height - 0.59, 0.1);
            const light = new THREE.PointLight(0xffdca0, 1, 3.5, 1.2);
            light.position.set(x, span.height - 0.65, 0.25);
            this.lights.push(light);
            this.group.add(cord, cone, bulb, light);
        }
    }

    private furniture(span: RoomSpan): void {
        const wall_z = span.back + 0.1;
        const plank = flat(0x7a5a3a, 0.7);
        const carton = flat(0xa87c4f, 0.9);
        for (const y of [0.98, 1.36]) {
            const x = span.bench_left - 0.72;
            this.group.add(box(0.7, 0.025, 0.2, plank, x, y, wall_z));
            for (let i = 0; i < 4; i += 1) {
                const size = 0.07 + noise_at(y * 10 + i) * 0.08;
                this.group.add(box(size, size, size, i % 2 === 0 ? carton : flat(0x3b6ea5, 0.5), x - 0.25 + i * 0.17, y + 0.012 + size / 2, wall_z));
            }
        }
        const left = poster(4, '#2d4a6b');
        left.position.set(span.bench_right + 0.72, 0.95, span.back + 0.012);
        const right = poster(11, '#6b3d2d');
        right.position.set(span.bench_right + 0.28, 0.92, span.back + 0.012);
        right.rotation.z = 0.03;
        const rug = new THREE.Mesh(new THREE.CircleGeometry(0.75, 48), flat(0x7c3b34, 1));
        rug.rotation.x = -Math.PI / 2;
        rug.scale.y = 0.55;
        rug.position.set((span.left + span.right) / 2, 0.004, 0.85);
        rug.receiveShadow = true;
        this.group.add(left, right, rug);
    }

    private clear(): void {
        this.group.traverse(node => {
            if (!(node instanceof THREE.Mesh)) return;
            node.geometry.dispose();
            for (const material of [node.material].flat() as THREE.MeshStandardMaterial[]) {
                if (material !== (this.sky as THREE.Material) && material !== (this.glow as THREE.Material)) { material.map?.dispose(); material.dispose(); }
            }
        });
        this.group.clear();
        this.lights = [];
        this.hands = null;
    }
}
