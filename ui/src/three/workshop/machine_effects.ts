// External
import * as THREE from 'three';

// Ours
import type { MachineDefinition, PeripheralView } from '@shared-types/generated';
import type { MachineView } from '../MachineView';
import { panel_frame } from '../../workshop/panel_frames';
import { RotorPhase, direction_sign, rim_strength } from '../../workshop/rotor_phase';

/**
 * What moves or lights up besides the joints, from the tags the model puts on its parts (`material_name`):
 * `spin:<peripheral>` turns while that peripheral runs, `turn:<joint>:<deg per mm>` turns with a joint (lead screws),
 * `glow:<peripheral>` lights up while it is on (`power` whenever the machine is on).
 */

const SPIN_RAD_PER_S = 40;

interface Rotor { rim?: THREE.Mesh<THREE.RingGeometry, THREE.MeshBasicMaterial>; pivot: THREE.Group; axis: THREE.Vector3; source: string; per_mm: number | null; joint_index: number; phase: RotorPhase; is_measured: boolean }
interface Lamp { material: THREE.MeshStandardMaterial; source: string }
interface Display { canvas: HTMLCanvasElement; texture: THREE.CanvasTexture; label: string; aspect: number; seen: number }

const HOME_TILES = ['Jog', 'Setup', 'Programs', 'Job', 'Settings', 'Stop'];

/** A miniature of smoothie-control's home screen: dark glass when the machine is off, lit tiles when it is on. */
function draw_display(display: Display, is_on: boolean): void {
    const { canvas, texture } = display;
    const ctx = canvas.getContext('2d');
    if (ctx === null) return;
    const { width: w, height: h } = canvas;
    ctx.fillStyle = is_on ? '#0e1422' : '#05070b';
    ctx.fillRect(0, 0, w, h);
    if (is_on) {
        ctx.fillStyle = '#9fb4d8';
        ctx.font = `${Math.round(h * 0.09)}px sans-serif`;
        ctx.textBaseline = 'middle';
        ctx.fillText('MACHINE STATE', w * 0.05, h * 0.09);
        ctx.fillStyle = '#e8eefc';
        ctx.font = `bold ${Math.round(h * 0.13)}px sans-serif`;
        ctx.fillText('Starting…', w * 0.05, h * 0.24);
        const cols = 3, gap = w * 0.03, tw = (w * 0.9 - gap * (cols - 1)) / cols, th = h * 0.26;
        HOME_TILES.forEach((name, i) => {
            const x = w * 0.05 + (i % cols) * (tw + gap), y = h * 0.4 + Math.floor(i / cols) * (th + gap);
            ctx.fillStyle = name === 'Stop' ? '#5a2328' : '#27324d';
            ctx.beginPath(); ctx.roundRect(x, y, tw, th, h * 0.04); ctx.fill();
            ctx.fillStyle = '#e8eefc';
            ctx.font = `${Math.round(h * 0.085)}px sans-serif`;
            ctx.textAlign = 'center';
            ctx.fillText(name, x + tw / 2, y + th / 2);
            ctx.textAlign = 'left';
        });
    }
    texture.needsUpdate = true;
}

export class MachineEffects {
    /** The tool tracks the stationary chuck axis while material turns around it. */
    public readonly stationary_mount: THREE.Matrix4;
    private readonly work_frame: THREE.Group;
    private readonly work_rotation = new THREE.Matrix4();
    private readonly rotors: Rotor[] = [];
    private readonly lamps: Lamp[] = [];
    private readonly displays: Display[] = [];
    private running: ReadonlySet<string> = new Set();
    /** Numeric readings of the rotating sources last applied: speed and direction, so a speed change reaches the rotor without an on/off edge. */
    private readings = new Map<string, string>();
    private seconds_since_sample = 0;
    /** The simulation is paused: rotors freeze at their authoritative angle. */
    public is_paused = false;
    /** Reduced motion keeps indicators and joint travel but suppresses continuous decorative rotation. */
    public is_reduced_motion = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

    public constructor(view: MachineView, private readonly definition: MachineDefinition, private readonly item_id: string | null = null) {
        this.work_frame = view.part_frame;
        this.stationary_mount = view.part_frame.matrix.clone();
        for (const link of definition.tree.links) {
            const group = view.link_group(link.link_id);
            if (group === undefined) continue;
            const tagged = new Map<string, THREE.Mesh[]>();
            for (const child of group.children) {
                const tag = child.userData.tag as string | null | undefined;
                if (child instanceof THREE.Mesh && tag) tagged.set(tag, [...(tagged.get(tag) ?? []), child]);
            }
            for (const [tag, meshes] of tagged) this.bind(group, tag, meshes);
        }
    }

    private bind(group: THREE.Group, tag: string, meshes: THREE.Mesh[]): void {
        const [kind, source = '', rate] = tag.split(':');
        if (kind === 'screen') { for (const mesh of meshes) this.add_display(mesh, tag); return; }
        if (kind === 'glow') {
            for (const mesh of meshes) this.lamps.push({ material: mesh.material as THREE.MeshStandardMaterial, source });
            return;
        }
        if (kind !== 'spin' && kind !== 'turn') return;
        // Screws each turn on their own axis; the parts of one fan or spindle turn together.
        const sets = kind === 'turn' ? meshes.map(mesh => [mesh]) : [meshes];
        for (const set of sets) {
            const centre = new THREE.Vector3();
            for (const mesh of set) centre.add(new THREE.Vector3().setFromMatrixPosition(mesh.matrix));
            centre.divideScalar(set.length);
            // A cylinder is built along its own Z: its pose says which way the shaft points.
            const axis = new THREE.Vector3(0, 0, 1).transformDirection(set[0]!.matrix);
            const pivot = new THREE.Group();
            pivot.name = tag;
            pivot.position.copy(centre);
            for (const mesh of set) {
                mesh.matrix.premultiply(new THREE.Matrix4().makeTranslation(-centre.x, -centre.y, -centre.z));
                pivot.add(mesh);
            }
            group.add(pivot);
            const spindle = kind === 'spin' && this.definition.peripherals.some(p => p.type === 'spindle' && p.peripheral_id === source);
            const rim = spindle ? spindle_rim(set[0]!, axis) : undefined;
            if (rim) pivot.add(rim);
            this.rotors.push({ rim,
                pivot, axis, source, per_mm: kind === 'turn' ? Number(rate) || 0 : null, phase: new RotorPhase(), is_measured: false,
                // Looked up once at binding: a per-frame search for every screw is wasted work.
                joint_index: kind === 'turn' ? this.definition.tree.joints.findIndex(joint => joint.joint_id === source) : -1,
            });
        }
    }

    /** Puts a lit picture of smoothie-control's home screen on the front face of a panel's touch screen (same tag, so it stays clickable). */
    private add_display(mesh: THREE.Mesh, tag: string): void {
        const box = mesh.geometry as THREE.BoxGeometry;
        const { width, height, depth } = box.parameters;
        const canvas = document.createElement('canvas');
        canvas.width = 512; canvas.height = Math.max(64, Math.round(512 * depth / width));
        const texture = new THREE.CanvasTexture(canvas);
        texture.colorSpace = THREE.SRGBColorSpace;
        const plane = new THREE.Mesh(new THREE.PlaneGeometry(width * 0.96, depth * 0.96), new THREE.MeshBasicMaterial({ map: texture, toneMapped: false }));
        // The box is built in the model's own frame (front = -Y): a plane turned 90 degrees about X faces the front, upright.
        plane.rotation.x = Math.PI / 2;
        plane.position.y = -(height / 2 + 0.5);
        plane.userData.tag = tag;
        mesh.add(plane);
        const display = { canvas, texture, label: tag, aspect: width / depth, seen: -1 };
        this.displays.push(display);
        draw_display(display, false);
    }

    /** What the machine's peripherals report; true when what is running changed. */
    public set_peripherals(peripherals: readonly PeripheralView[], is_powered: boolean, sim_time_us: number | null = null): boolean {
        const running = new Set(peripherals.filter(one => one.is_on).map(one => one.peripheral_id));
        if (is_powered) running.add('power');
        for (const rotor of this.rotors) {
            if (rotor.is_measured && !peripherals.some(p => p.peripheral_id === rotor.source)) {
                rotor.phase.reset_baseline();
                if (rotor.rim) rotor.rim.visible = false;
            }
        }
        const readings = new Map<string, string>();
        for (const one of peripherals) {
            const rotor = this.rotors.find(candidate => candidate.source === one.peripheral_id && candidate.per_mm === null);
            if (rotor === undefined) continue;
            const rpm = one.spindle && !one.is_on && Math.abs(one.value) < 1 ? 0 : one.value;
            const signed = one.spindle ? rpm * direction_sign(one.spindle.clockwise) : rpm;
            readings.set(one.peripheral_id, `${signed}|${one.spindle?.clockwise ?? ''}|${one.spindle?.cutting_ready ?? ''}`);
            if (one.kind === 'spindle' && sim_time_us !== null) {
                for (const each of this.rotors) if (each.source === one.peripheral_id && each.per_mm === null) {
                    each.is_measured = true;
                    each.phase.observe(signed, sim_time_us);
                    if (each.rim) {
                        each.rim.visible = !this.is_reduced_motion && signed !== 0;
                        each.rim.material.opacity = .22 * rim_strength(signed);
                    }
                }
                this.seconds_since_sample = 0;
            }
        }
        const same_set = running.size === this.running.size && [...running].every(id => this.running.has(id));
        const same_readings = readings.size === this.readings.size && [...readings].every(([id, text]) => this.readings.get(id) === text);
        if (same_set && same_readings) return false;
        this.readings = readings;
        if (same_set) return true;
        this.running = running;
        for (const display of this.displays) { display.seen = -1; draw_display(display, running.has('power')); }
        for (const { material, source } of this.lamps) {
            material.emissive.copy(material.color);
            material.emissiveIntensity = running.has(source) ? 0.9 : 0;
        }
        return true;
    }

    /** Draws the newest picture of the running smoothie-control screen on the panel's display; true when one was drawn. */
    private show_live_frames(): boolean {
        if (this.item_id === null || this.displays.length === 0 || !this.running.has('power')) return false;
        const frame = panel_frame(this.item_id);
        if (frame === undefined) return false;
        let is_drawn = false;
        for (const display of this.displays) {
            if (display.seen === frame.version) continue;
            display.seen = frame.version;
            display.canvas.getContext('2d')?.drawImage(frame.image, 0, 0, display.canvas.width, display.canvas.height);
            display.texture.needsUpdate = true;
            is_drawn = true;
        }
        return is_drawn;
    }

    /** True while only a fan or spindle turns on its own: the scene then needs far fewer pictures a second than for real motion. */
    public is_spinning = false;
    private next_panel_update_ms = 0;

    /** Turns the rotors; true when something other than a free-running fan changed. */
    public advance(seconds: number, joint_values: readonly number[], now_ms = performance.now(), is_close = true): boolean {
        this.is_spinning = false;
        // In the room the ordinary idle draw picks up panel pictures. Only the panel in close view
        // needs to request the faster drawing rate.
        if (is_close || now_ms >= this.next_panel_update_ms) {
            this.next_panel_update_ms = now_ms + 250;
            this.is_spinning = this.show_live_frames() && is_close;
        }
        this.seconds_since_sample += seconds;
        for (const rotor of this.rotors) {
            if (rotor.per_mm !== null) {
                // A proportional lead screw stays tied to joint travel, not wall time, in every motion mode.
                rotor.pivot.setRotationFromAxisAngle(rotor.axis, THREE.MathUtils.degToRad((joint_values[rotor.joint_index] ?? 0) * rotor.per_mm));
            } else if (this.is_reduced_motion) {
                continue;
            } else if (rotor.is_measured) {
                // Spindles turn by the speed the simulation reports, so a coasting spindle with is_on false still turns.
                const angle = rotor.phase.displayed_rad(this.seconds_since_sample, this.is_paused);
                rotor.pivot.setRotationFromAxisAngle(rotor.axis, angle);
                if (this.definition.peripherals.some(p => p.type === 'spindle' && p.peripheral_id === rotor.source && p.tool_mount === 'turning')) {
                    this.work_frame.matrix.multiplyMatrices(this.stationary_mount, this.work_rotation.makeRotationZ(angle));
                    this.work_frame.matrixWorldNeedsUpdate = true;
                }
                if (rotor.phase.speed_rpm !== 0 && !this.is_paused) this.is_spinning = true;
            } else if (this.running.has(rotor.source)) {
                rotor.pivot.rotateOnAxis(rotor.axis, SPIN_RAD_PER_S * seconds);
                this.is_spinning = true;
            }
        }
        // Free-running rotors are reported through is_spinning, so they never count as a change here.
        return false;
    }
}

/** A translucent edge on the spindle face masks high-speed aliasing without taking hits. */
function spindle_rim(mesh: THREE.Mesh, axis: THREE.Vector3): THREE.Mesh<THREE.RingGeometry, THREE.MeshBasicMaterial> {
    mesh.geometry.computeBoundingBox();
    const size = mesh.geometry.boundingBox!.getSize(new THREE.Vector3());
    const radius = Math.max(.001, Math.min(size.x, size.y) * .5);
    const rim = new THREE.Mesh(new THREE.RingGeometry(radius * .91, radius * 1.025, 32),
        new THREE.MeshBasicMaterial({ color: 0xefefff, transparent: true, depthWrite: false, side: THREE.DoubleSide }));
    rim.quaternion.setFromUnitVectors(new THREE.Vector3(0, 0, 1), axis);
    rim.position.setFromMatrixPosition(mesh.matrix).addScaledVector(axis, size.z * .5 + .0001);
    rim.visible = false;
    rim.userData.ignore_pick = true;
    rim.raycast = () => undefined;
    return rim;
}
