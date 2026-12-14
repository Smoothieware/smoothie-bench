// External
import * as THREE from 'three';

// Ours
import type { RoomSpan } from './room_shell';

/** The living and sentimental things of the room: a cat, a mug of coffee and a shelf of trophies. */
export const SIPS = 4;

const flat = (color: number, roughness = 0.8, metalness = 0.05): THREE.MeshStandardMaterial => new THREE.MeshStandardMaterial({ color, roughness, metalness });

function mesh(geometry: THREE.BufferGeometry, material: THREE.Material, x = 0, y = 0, z = 0, name = 'part'): THREE.Mesh {
    const node = new THREE.Mesh(geometry, material);
    node.position.set(x, y, z);
    node.name = name;
    node.castShadow = true;
    return node;
}

/** Where the cat likes to be: the floor by the bench, the rug, the window sill. */
export function cat_spots(span: RoomSpan): THREE.Vector3[] {
    return [
        new THREE.Vector3(span.bench_right + 0.56, 0, 0.3),
        new THREE.Vector3(span.bench_left - 0.24, 0, 0.42),
        new THREE.Vector3(span.bench_right + 0.38, 1.4, span.back + 0.11),
    ];
}

export function build_cat(): THREE.Group {
    const group = new THREE.Group();
    const fur = flat(0xd9822b, 0.95);
    const dark = flat(0x4a2a12, 0.9);
    const body = mesh(new THREE.SphereGeometry(0.09, 20, 14), fur, 0, 0.065, 0, 'body');
    body.scale.set(1.35, 0.75, 0.95);
    const head = new THREE.Group();
    head.name = 'head';
    head.position.set(0.115, 0.1, 0.035);
    head.add(mesh(new THREE.SphereGeometry(0.052, 18, 12), fur));
    for (const side of [-1, 1]) {
        head.add(mesh(new THREE.ConeGeometry(0.018, 0.04, 4), fur, 0, 0.052, side * 0.028),
            mesh(new THREE.BoxGeometry(0.004, 0.004, 0.016), dark, 0.05, 0.006, side * 0.02, 'eye'));
    }
    head.add(mesh(new THREE.SphereGeometry(0.008, 8, 6), flat(0xd96a6a), 0.052, -0.012, 0));
    const tail = mesh(new THREE.TorusGeometry(0.095, 0.017, 8, 24, Math.PI * 1.1), dark, -0.03, 0.022, 0.02, 'tail');
    tail.rotation.set(Math.PI / 2, 0, Math.PI * 0.7);
    group.add(body, head, tail);
    return group;
}

/** Breathing and a lazy tail; `seconds` is any steadily rising clock. */
export function breathe(cat: THREE.Object3D, seconds: number): void {
    const body = cat.getObjectByName('body');
    if (body !== undefined) body.scale.y = 0.75 + Math.sin(seconds * 2.2) * 0.04;
    const tail = cat.getObjectByName('tail');
    if (tail !== undefined) tail.rotation.z = Math.PI * 0.7 + Math.sin(seconds * 0.9) * 0.18;
}

export function build_mug(): THREE.Group {
    const group = new THREE.Group();
    const china = flat(0x2f7f9e, 0.35);
    const shell = mesh(new THREE.CylinderGeometry(0.04, 0.036, 0.09, 24, 1, true), china, 0, 0.045, 0);
    (shell.material as THREE.MeshStandardMaterial).side = THREE.DoubleSide;
    group.add(shell, mesh(new THREE.TorusGeometry(0.025, 0.007, 8, 20), china, 0.045, 0.045, 0),
        mesh(new THREE.CircleGeometry(0.036, 24).rotateX(-Math.PI / 2), flat(0x3a2113, 0.2), 0, 0.08, 0, 'coffee'));
    return group;
}

/** How full the mug looks with `sips` left. */
export function fill_mug(mug: THREE.Object3D, sips: number): void {
    const coffee = mug.getObjectByName('coffee');
    if (coffee === undefined) return;
    coffee.visible = sips > 0;
    coffee.position.y = 0.012 + (sips / SIPS) * 0.068;
}

/** A shelf with room for `places` cups; the unearned ones are only outlines of dust. */
export function build_trophies(places: number): THREE.Group {
    const group = new THREE.Group();
    group.add(mesh(new THREE.BoxGeometry(places * 0.056 + 0.04, 0.022, 0.13), flat(0x5a3d24, 0.6), 0, 0, 0));
    const gold = flat(0xe8b84a, 0.25, 0.85);
    for (let i = 0; i < places; i += 1) {
        const x = (i - (places - 1) / 2) * 0.056;
        const cup = new THREE.Group();
        cup.name = 'cup';
        cup.position.set(x, 0.011, 0);
        cup.add(mesh(new THREE.CylinderGeometry(0.016, 0.022, 0.012, 16), flat(0x2a2a30), 0, 0.006, 0),
            mesh(new THREE.CylinderGeometry(0.005, 0.005, 0.025, 8), gold, 0, 0.025, 0),
            mesh(new THREE.CylinderGeometry(0.026, 0.01, 0.04, 20), gold, 0, 0.056, 0));
        group.add(mesh(new THREE.CircleGeometry(0.02, 16).rotateX(-Math.PI / 2), flat(0x80705c, 1), x, 0.013, 0), cup);
    }
    return group;
}

export function show_cups(shelf: THREE.Object3D, count: number): void {
    shelf.children.filter(child => child.name === 'cup').forEach((cup, index) => { cup.visible = index < count; });
}
