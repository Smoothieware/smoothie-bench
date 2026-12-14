// External
import * as THREE from 'three';

// Ours
import { build_cat, build_mug, build_trophies, cat_spots, fill_mug, show_cups, SIPS } from './room_life';
import { paint } from './textures';
import type { RoomSpan } from './room_shell';

/** The things in the room that are controls: each does by hand what a button did. */
export type PropName = 'bin' | 'switch' | 'radio' | 'stop' | 'note' | 'cat' | 'mug' | 'trophies';

/** What the props show: the room's own state, never invented. */
export interface PropState {
    /** Things lying in the bin. */
    trashed: number;
    /** Whether any machine is switched on (the stop mushroom lights up). */
    is_powered: boolean;
    is_muted: boolean;
    /** First steps done and total. */
    done: number;
    total: number;
    /** Achievements earned and possible. */
    cups: number;
    places: number;
}

/** The words a prop shows when the pointer rests on it. */
export function prop_hint(name: PropName, state: PropState): string {
    switch (name) {
        case 'bin': return state.trashed > 0 ? `Bin (${state.trashed}): click to rummage` : 'Bin: drop things here';
        case 'switch': return 'Light switch';
        case 'radio': return state.is_muted ? 'Radio: sound is off' : 'Radio: sound is on';
        case 'stop': return state.is_powered ? 'Hit to stop all machines' : 'Stop button: nothing is running';
        case 'note': return `To do: ${state.done} of ${state.total}`;
        case 'cat': return 'The workshop cat';
        case 'mug': return 'Coffee';
        case 'trophies': return `Trophies: ${state.cups} of ${state.places}`;
    }
}

const flat = (color: number, roughness = 0.7, metalness = 0.1): THREE.MeshStandardMaterial => new THREE.MeshStandardMaterial({ color, roughness, metalness });

function mesh(geometry: THREE.BufferGeometry, material: THREE.Material, x = 0, y = 0, z = 0, name = 'part'): THREE.Mesh {
    const node = new THREE.Mesh(geometry, material);
    node.position.set(x, y, z);
    node.name = name;
    node.castShadow = true;
    node.receiveShadow = true;
    return node;
}

function note_texture(done: number, total: number): THREE.CanvasTexture {
    return paint(256, 320, context => {
        context.fillStyle = '#f4e48a'; context.fillRect(0, 0, 256, 320);
        context.fillStyle = '#33291a'; context.font = 'bold 36px cursive'; context.textAlign = 'center';
        context.fillText('To do', 128, 52);
        const words = ['order a thing', 'open the box', 'unpack a machine', 'power it up', 'tidy up'];
        context.font = '24px cursive'; context.textAlign = 'left';
        words.slice(0, total).forEach((word, index) => {
            const y = 104 + index * 44;
            context.fillText(word, 52, y);
            context.strokeStyle = '#33291a'; context.lineWidth = 3; context.strokeRect(18, y - 20, 22, 22);
            if (index < done) {
                context.strokeStyle = '#a8322a'; context.beginPath(); context.moveTo(20, y - 10); context.lineTo(30, y); context.lineTo(46, y - 28); context.stroke();
                context.beginPath(); context.moveTo(50, y - 8); context.lineTo(232, y - 10); context.stroke();
            }
        });
    });
}

/** One of each prop, built once and moved when the room changes size. */
export class RoomProps {
    public readonly group = new THREE.Group();
    private readonly props = new Map<PropName, THREE.Group>();
    private state: PropState = { trashed: 0, is_powered: false, is_muted: false, done: 0, total: 5, cups: 0, places: 8 };
    private hovered: PropName | null = null;
    private note_key = '';
    private spots: THREE.Vector3[] = [];
    private spot = 0;
    private sips = SIPS;

    public constructor() {
        this.group.name = 'props';
        for (const [name, built] of [['bin', this.bin()], ['switch', this.light_switch()], ['radio', this.radio()], ['stop', this.stop()], ['note', this.note()], ['cat', build_cat()], ['mug', build_mug()], ['trophies', build_trophies(this.state.places)]] as const) {
            built.name = `prop:${name}`;
            this.props.set(name, built);
            this.group.add(built);
        }
        this.set_state(this.state);
        fill_mug(this.props.get('mug')!, this.sips);
    }

    /** Where each prop stands for a room: left wall things at the left end, the bin and stop button at the right. */
    public fit(span: RoomSpan): void {
        const wall = span.back + 0.04;
        this.props.get('bin')?.position.set(span.bench_right + 0.27, 0, 0.34);
        this.props.get('stop')?.position.set(span.bench_right + 0.5, 0, 0.02);
        this.props.get('note')?.position.set(span.bench_left - 0.24, 1.14, wall - 0.02);
        this.props.get('switch')?.position.set(span.bench_left - 0.26, 1.5, wall - 0.02);
        this.props.get('radio')?.position.set(span.bench_left - 0.72, 1.374, span.back + 0.1);
        this.props.get('trophies')?.position.set(span.bench_left - 0.7, 1.66, span.back + 0.09);
        this.props.get('mug')?.position.set(span.bench_right + 0.76, 1.4, span.back + 0.09);
        this.spots = cat_spots(span);
        this.props.get('cat')?.position.copy(this.spots[this.spot]!);
    }

    public set_state(state: PropState): void {
        this.state = state;
        const bin = this.props.get('bin');
        bin?.children.filter(child => child.name === 'junk').forEach((child, index) => { child.visible = index < state.trashed; });
        const cap = this.props.get('stop')?.getObjectByName('cap');
        if (cap instanceof THREE.Mesh) (cap.material as THREE.MeshStandardMaterial).emissive.setHex(state.is_powered ? 0x5a0b06 : 0x000000);
        const dial = this.props.get('radio')?.getObjectByName('dial');
        if (dial instanceof THREE.Mesh) (dial.material as THREE.MeshStandardMaterial).emissive.setHex(state.is_muted ? 0x000000 : 0x2f9d62);
        const shelf = this.props.get('trophies');
        if (shelf !== undefined) show_cups(shelf, state.cups);
        const key = `${state.done}/${state.total}`;
        const sheet = this.props.get('note')?.getObjectByName('sheet');
        if (key !== this.note_key && sheet instanceof THREE.Mesh) {
            this.note_key = key;
            const material = sheet.material as THREE.MeshStandardMaterial;
            material.map?.dispose();
            material.map = note_texture(state.done, state.total);
            material.needsUpdate = true;
        }
    }

    /** The cat's next favourite place. */
    public next_spot(): THREE.Vector3 | null {
        if (this.spots.length === 0) return null;
        this.spot = (this.spot + 1) % this.spots.length;
        return this.spots[this.spot]!.clone();
    }

    /** Drinks one sip; an empty mug is filled again. */
    public sip(): void {
        this.sips = this.sips === 0 ? SIPS : this.sips - 1;
        fill_mug(this.props.get('mug')!, this.sips);
    }

    public get cat(): THREE.Object3D { return this.props.get('cat')!; }
    public get mug(): THREE.Object3D { return this.props.get('mug')!; }

    public hint(name: PropName): string { return prop_hint(name, this.state); }

    /** The prop under the pointer. */
    public pick(ray: THREE.Raycaster): PropName | null {
        let node: THREE.Object3D | null = ray.intersectObjects(this.group.children, true)[0]?.object ?? null;
        while (node !== null && !node.name.startsWith('prop:')) node = node.parent;
        return node === null ? null : (node.name.slice('prop:'.length) as PropName);
    }

    /** Lifts the hovered prop a little; true when that changed. */
    public hover(name: PropName | null): boolean {
        if (name === this.hovered) return false;
        this.props.get(this.hovered as PropName)?.scale.setScalar(1);
        this.hovered = name;
        if (name !== null) this.props.get(name)?.scale.setScalar(1.08);
        return true;
    }

    /** The moving part of a prop (the mushroom cap, the switch lever), for a press animation. */
    public part_of(name: PropName): THREE.Object3D | null {
        return this.props.get(name)?.getObjectByName(name === 'stop' ? 'cap' : name === 'switch' ? 'lever' : name === 'bin' ? 'lid' : 'dial') ?? null;
    }

    private bin(): THREE.Group {
        const group = new THREE.Group();
        const steel = flat(0x6d7883, 0.45, 0.6);
        const shell = mesh(new THREE.CylinderGeometry(0.17, 0.14, 0.4, 24, 1, true), steel, 0, 0.2, 0, 'shell');
        (shell.material as THREE.MeshStandardMaterial).side = THREE.DoubleSide;
        group.add(shell, mesh(new THREE.CircleGeometry(0.14, 24).rotateX(-Math.PI / 2), steel, 0, 0.005, 0),
            mesh(new THREE.TorusGeometry(0.17, 0.012, 8, 32).rotateX(Math.PI / 2), steel, 0, 0.4, 0, 'lid'));
        for (let i = 0; i < 6; i += 1) {
            const junk = mesh(new THREE.IcosahedronGeometry(0.05, 0), flat(i % 2 === 0 ? 0xd9d4c7 : 0xa87c4f, 1), Math.cos(i * 2.1) * 0.07, 0.31 + (i % 3) * 0.035, Math.sin(i * 2.1) * 0.07, 'junk');
            junk.rotation.set(i, i * 2, i * 3);
            group.add(junk);
        }
        return group;
    }

    private light_switch(): THREE.Group {
        const group = new THREE.Group();
        group.add(mesh(new THREE.BoxGeometry(0.13, 0.18, 0.02), flat(0xe6e1d5, 0.5)), mesh(new THREE.BoxGeometry(0.045, 0.085, 0.03), flat(0xbab4a6, 0.4), 0, 0, 0.018, 'lever'));
        return group;
    }

    private radio(): THREE.Group {
        const group = new THREE.Group();
        group.add(mesh(new THREE.BoxGeometry(0.28, 0.15, 0.1), flat(0xb5543c, 0.5), 0, 0.075, 0));
        for (let i = 0; i < 5; i += 1) group.add(mesh(new THREE.BoxGeometry(0.13, 0.008, 0.005), flat(0x2a1a14), -0.05, 0.04 + i * 0.02, 0.052));
        group.add(mesh(new THREE.CylinderGeometry(0.03, 0.03, 0.02, 20).rotateX(Math.PI / 2), flat(0xe9e2cf, 0.4), 0.08, 0.075, 0.058, 'dial'));
        const aerial = mesh(new THREE.CylinderGeometry(0.003, 0.003, 0.22, 6), flat(0xc8ccd2, 0.3, 0.8), 0.1, 0.24, -0.02);
        aerial.rotation.z = -0.5;
        group.add(aerial);
        return group;
    }

    private stop(): THREE.Group {
        const group = new THREE.Group();
        group.add(mesh(new THREE.CylinderGeometry(0.025, 0.03, 0.85, 12), flat(0x3a3f47, 0.5, 0.5), 0, 0.425, 0),
            mesh(new THREE.CylinderGeometry(0.14, 0.17, 0.03, 24), flat(0x2a2e34), 0, 0.015, 0),
            mesh(new THREE.BoxGeometry(0.17, 0.1, 0.14), flat(0xf0c419, 0.5), 0, 0.9, 0),
            mesh(new THREE.SphereGeometry(0.075, 24, 12, 0, Math.PI * 2, 0, Math.PI / 2), flat(0xd42a1e, 0.3), 0, 0.95, 0, 'cap'));
        return group;
    }

    private note(): THREE.Group {
        const group = new THREE.Group();
        group.add(mesh(new THREE.PlaneGeometry(0.26, 0.325), flat(0xffffff, 0.95), 0, 0, 0.004, 'sheet'),
            mesh(new THREE.SphereGeometry(0.016, 12, 8), flat(0xc0392b, 0.3), 0, 0.14, 0.014));
        group.rotation.z = -0.04;
        return group;
    }
}
