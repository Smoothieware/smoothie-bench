// External
import * as THREE from 'three';

// Ours
import { paint_plate } from './bench_dressing';
import { panel_of } from '../../workshop/plate_style';
import type { PlateLook, Stencil } from '../../workshop/plate_style';

/** The plate on the desk: width and depth in metres (the same 6.4 : 1 as the plate on the wall) and thickness. */
export const PLATE_W = 0.6;
export const PLATE_D = PLATE_W / 6.4;
export const PLATE_T = 0.012;
/** Where the plate lies on the desk (x right, z towards the player, y up from the desk top). */
export const PLATE_AT = new THREE.Vector3(0, PLATE_T / 2, 0.1);
export const CUP_AT = new THREE.Vector3(0.56, 0, -0.14);
export const PEN_LEN = 0.17;
/** Panels in the pile are smaller than the plate. */
export const PILE_SCALE = 0.55;

/** A tiny deterministic random generator, so the pile always falls the same way. */
export function seeded(seed: number): () => number {
    let state = seed;
    return () => { state = (state * 16807) % 2147483647; return state / 2147483647; };
}

export function canvas_texture(canvas: HTMLCanvasElement): THREE.CanvasTexture {
    const texture = new THREE.CanvasTexture(canvas);
    texture.colorSpace = THREE.SRGBColorSpace;
    texture.anisotropy = 8;
    return texture;
}

/** Planks with grain, painted on a canvas. */
export function wood_texture(): THREE.CanvasTexture {
    const canvas = document.createElement('canvas');
    canvas.width = 1024; canvas.height = 1024;
    const g = canvas.getContext('2d');
    if (g === null) return canvas_texture(canvas);
    const random = seeded(7);
    for (let plank = 0; plank < 4; plank += 1) {
        const top = plank * 256;
        g.fillStyle = `hsl(${24 + random() * 8}, ${40 + random() * 12}%, ${28 + random() * 9}%)`;
        g.fillRect(0, top, 1024, 256);
        for (let line = 0; line < 90; line += 1) {
            const y = top + random() * 256;
            g.strokeStyle = random() < 0.5 ? `rgba(40,22,8,${0.05 + random() * 0.12})` : `rgba(210,160,100,${0.04 + random() * 0.08})`;
            g.lineWidth = 0.5 + random() * 2.2;
            g.beginPath(); g.moveTo(0, y);
            g.bezierCurveTo(300, y + (random() - 0.5) * 16, 700, y + (random() - 0.5) * 16, 1024, y + (random() - 0.5) * 8);
            g.stroke();
        }
        g.fillStyle = 'rgba(18,9,3,0.6)'; g.fillRect(0, top, 1024, 3);
    }
    return canvas_texture(canvas);
}

/** The desk top, with a little edge, lying with its top face at y = 0. */
export function build_desk(): THREE.Mesh {
    const top = new THREE.MeshStandardMaterial({ map: wood_texture(), roughness: 0.78 });
    const side = new THREE.MeshStandardMaterial({ color: 0x4a2f18, roughness: 0.9 });
    const desk = new THREE.Mesh(new THREE.BoxGeometry(1.7, 0.08, 1.05), [side, side, top, side, side, side]);
    desk.position.y = -0.04;
    desk.receiveShadow = true;
    desk.name = 'desk';
    return desk;
}

/** A flat slab (plate or panel) whose top shows a look; the sides are the panel's edge colour. */
export function build_slab(width: number, depth: number, thickness: number, text: string, look: PlateLook): { mesh: THREE.Mesh; canvas: HTMLCanvasElement } {
    const canvas = document.createElement('canvas');
    canvas.width = 768; canvas.height = 120;
    paint_plate(canvas, text, look);
    const edge = new THREE.MeshStandardMaterial({ color: panel_of(look).edge, roughness: 0.6 });
    const top = new THREE.MeshStandardMaterial({ map: canvas_texture(canvas), roughness: 0.55 });
    const mesh = new THREE.Mesh(new THREE.BoxGeometry(width, thickness, depth), [edge, edge, top, edge, edge, edge]);
    mesh.castShadow = true; mesh.receiveShadow = true;
    return { mesh, canvas };
}

/** The mug that holds the pens. */
export function build_cup(): THREE.Group {
    const group = new THREE.Group();
    const clay = new THREE.MeshStandardMaterial({ color: 0x2f6f73, roughness: 0.5, side: THREE.DoubleSide });
    const wall = new THREE.Mesh(new THREE.CylinderGeometry(0.047, 0.04, 0.095, 32, 1, true), clay);
    wall.position.y = 0.0475; wall.castShadow = true; wall.receiveShadow = true;
    const floor = new THREE.Mesh(new THREE.CircleGeometry(0.04, 32), clay);
    floor.rotation.x = -Math.PI / 2; floor.position.y = 0.004;
    const rim = new THREE.Mesh(new THREE.TorusGeometry(0.047, 0.003, 8, 32), clay);
    rim.rotation.x = Math.PI / 2; rim.position.y = 0.095;
    group.add(wall, floor, rim);
    group.position.copy(CUP_AT);
    return group;
}

/** A marker pen: barrel, cap, clip and tip; it is centred on its middle, the writing tip points to -Y. */
export function build_pen(ink: string): THREE.Group {
    const group = new THREE.Group();
    const colour = new THREE.Color(ink);
    const barrel = new THREE.MeshStandardMaterial({ color: colour, roughness: 0.4 });
    const dark = new THREE.MeshStandardMaterial({ color: 0x1b1d21, roughness: 0.5 });
    const metal = new THREE.MeshStandardMaterial({ color: 0xc8ccd2, roughness: 0.25, metalness: 0.8 });
    const body = new THREE.Mesh(new THREE.CylinderGeometry(0.0085, 0.0085, 0.12, 20), barrel);
    body.position.y = 0.002;
    const grip = new THREE.Mesh(new THREE.CylinderGeometry(0.0075, 0.0095, 0.03, 20), dark);
    grip.position.y = -0.058;
    const tip = new THREE.Mesh(new THREE.ConeGeometry(0.006, 0.02, 16), barrel);
    tip.rotation.x = Math.PI; tip.position.y = -0.083;
    const cap = new THREE.Mesh(new THREE.CylinderGeometry(0.0092, 0.0092, 0.024, 20), dark);
    cap.position.y = 0.074;
    const clip = new THREE.Mesh(new THREE.BoxGeometry(0.002, 0.04, 0.003), metal);
    clip.position.set(0.0098, 0.05, 0);
    group.add(body, grip, tip, cap, clip);
    group.traverse(part => { if (part instanceof THREE.Mesh) part.castShadow = true; });
    return group;
}

/** Where a pen lies for a tip position and an axis (tip to cap). */
export function pen_pose(tip: THREE.Vector3, axis: THREE.Vector3): { position: THREE.Vector3; quaternion: THREE.Quaternion } {
    const direction = axis.clone().normalize();
    return { position: tip.clone().addScaledVector(direction, PEN_LEN / 2), quaternion: new THREE.Quaternion().setFromUnitVectors(new THREE.Vector3(0, 1, 0), direction) };
}

/** A pen leaning in the cup; the chosen pen stands higher out of it. */
export function pen_rest(index: number, count: number, raised: number): { position: THREE.Vector3; quaternion: THREE.Quaternion } {
    const angle = (index / count) * Math.PI * 2 + 0.4;
    const tilt = 0.14 + 0.05 * ((index * 5) % 3);
    const axis = new THREE.Vector3(Math.sin(tilt) * Math.cos(angle), Math.cos(tilt), Math.sin(tilt) * Math.sin(angle));
    const tip = new THREE.Vector3(CUP_AT.x + Math.cos(angle) * 0.014, 0.012, CUP_AT.z + Math.sin(angle) * 0.014).addScaledVector(axis, 0.05 * raised);
    return pen_pose(tip, axis);
}

/** A stencil: a grey plastic square with the lettering face shown on it. */
export function build_stencil(stencil: Stencil): THREE.Mesh {
    const canvas = document.createElement('canvas');
    canvas.width = 256; canvas.height = 256;
    const g = canvas.getContext('2d');
    if (g !== null) {
        g.fillStyle = '#aeb7c0'; g.fillRect(0, 0, 256, 256);
        g.strokeStyle = '#7d868f'; g.lineWidth = 8; g.strokeRect(4, 4, 248, 248);
        g.fillStyle = '#1f2329'; g.textAlign = 'center'; g.textBaseline = 'middle';
        g.font = `${stencil.is_italic ? 'italic ' : ''}${stencil.weight} 130px ${stencil.family}`;
        g.fillText('Aa', 128, 120);
        g.font = '22px sans-serif'; g.fillText(stencil.name, 128, 230);
    }
    const mesh = new THREE.Mesh(new THREE.BoxGeometry(0.12, 0.004, 0.12), new THREE.MeshStandardMaterial({ map: canvas_texture(canvas), roughness: 0.35 }));
    mesh.castShadow = true; mesh.receiveShadow = true;
    return mesh;
}
