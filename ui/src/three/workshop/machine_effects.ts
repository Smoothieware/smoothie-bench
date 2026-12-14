// External
import * as THREE from 'three';

// Ours
import type { MachineDefinition, PeripheralView } from '@shared-types/generated';
import type { MachineView } from '../MachineView';

/**
 * What moves or lights up besides the joints, from the tags the model puts on its parts (`material_name`):
 * `spin:<peripheral>` turns while that peripheral runs, `turn:<joint>:<deg per mm>` turns with a joint (lead screws),
 * `glow:<peripheral>` lights up while it is on (`power` whenever the machine is on).
 */

const SPIN_RAD_PER_S = 40;

interface Rotor { pivot: THREE.Group; axis: THREE.Vector3; source: string; per_mm: number | null }
interface Lamp { material: THREE.MeshStandardMaterial; source: string }
interface Display { canvas: HTMLCanvasElement; texture: THREE.CanvasTexture; label: string; aspect: number }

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
        ctx.fillText('Idle', w * 0.05, h * 0.24);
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
    private readonly rotors: Rotor[] = [];
    private readonly lamps: Lamp[] = [];
    private readonly displays: Display[] = [];
    private running: ReadonlySet<string> = new Set();

    public constructor(view: MachineView, private readonly definition: MachineDefinition) {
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
            pivot.position.copy(centre);
            for (const mesh of set) {
                mesh.matrix.premultiply(new THREE.Matrix4().makeTranslation(-centre.x, -centre.y, -centre.z));
                pivot.add(mesh);
            }
            group.add(pivot);
            this.rotors.push({ pivot, axis, source, per_mm: kind === 'turn' ? Number(rate) || 0 : null });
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
        const display = { canvas, texture, label: tag, aspect: width / depth };
        this.displays.push(display);
        draw_display(display, false);
    }

    /** What the machine's peripherals report; true when what is running changed. */
    public set_peripherals(peripherals: readonly PeripheralView[], is_powered: boolean): boolean {
        const running = new Set(peripherals.filter(one => one.is_on).map(one => one.peripheral_id));
        if (is_powered) running.add('power');
        if (running.size === this.running.size && [...running].every(id => this.running.has(id))) return false;
        this.running = running;
        for (const display of this.displays) draw_display(display, running.has('power'));
        for (const { material, source } of this.lamps) {
            material.emissive.copy(material.color);
            material.emissiveIntensity = running.has(source) ? 0.9 : 0;
        }
        return true;
    }

    /** Turns the rotors; true while any of them runs. */
    public advance(seconds: number, joint_values: readonly number[]): boolean {
        let is_running = false;
        for (const rotor of this.rotors) {
            if (rotor.per_mm !== null) {
                const index = this.definition.tree.joints.findIndex(joint => joint.joint_id === rotor.source);
                rotor.pivot.setRotationFromAxisAngle(rotor.axis, THREE.MathUtils.degToRad((joint_values[index] ?? 0) * rotor.per_mm));
            } else if (this.running.has(rotor.source)) {
                rotor.pivot.rotateOnAxis(rotor.axis, SPIN_RAD_PER_S * seconds);
                is_running = true;
            }
        }
        return is_running;
    }
}
