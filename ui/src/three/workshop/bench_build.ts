// External
import * as THREE from 'three';

// Ours
import { WORKSHOP_TUNING } from '../../workshop/tuning';
import { build_cabinet } from './bench_cabinet';
import { wall_top_y } from './workshop_layout';
import type { DrawerPose } from './bench_cabinet';
import type { BenchFrame } from './workshop_layout';

/** Name-tag textures by text, shared between rebuilds (marked shared so disposing a tag keeps them). */
const LABELS = new Map<string, THREE.CanvasTexture>();
/** Past this many distinct names new tags get their own texture again (disposed with the tag). */
const LABEL_CACHE_SIZE = 512;

/** A text sprite floating over an item; its texture is drawn once per distinct text. */
export function label_sprite(text: string): THREE.Sprite {
    let map = LABELS.get(text);
    if (map === undefined) {
        map = label_texture(text);
        if (LABELS.size < LABEL_CACHE_SIZE) { map.userData.shared = true; LABELS.set(text, map); }
    }
    const sprite = new THREE.Sprite(new THREE.SpriteMaterial({ map, depthTest: false, sizeAttenuation: false }));
    sprite.scale.set(0.1, 0.025, 1);
    return sprite;
}

/** Draws one name tag. */
function label_texture(text: string): THREE.CanvasTexture {
    const canvas = document.createElement('canvas');
    canvas.width = 256; canvas.height = 64;
    const context = canvas.getContext('2d');
    if (context !== null) {
        context.fillStyle = 'rgba(20,22,26,0.75)'; context.fillRect(0, 0, 256, 64);
        context.fillStyle = '#e9ecf1'; context.font = '24px sans-serif'; context.textAlign = 'center'; context.textBaseline = 'middle';
        context.fillText(text.slice(0, 22), 128, 32);
    }
    return new THREE.CanvasTexture(canvas);
}

/** One hole of the pegboard, repeated over the wall. */
export function make_pegboard_texture(): THREE.CanvasTexture {
    const canvas = document.createElement('canvas');
    canvas.width = 32; canvas.height = 32;
    const context = canvas.getContext('2d');
    if (context !== null) {
        context.fillStyle = '#8a7a60'; context.fillRect(0, 0, 32, 32);
        context.fillStyle = '#2b251c'; context.beginPath(); context.arc(16, 16, 4, 0, Math.PI * 2); context.fill();
    }
    const texture = new THREE.CanvasTexture(canvas);
    texture.wrapS = THREE.RepeatWrapping; texture.wrapT = THREE.RepeatWrapping;
    return texture;
}

/** The furniture of one bench: top, closed cabinet with its drawers (one may be pulled out), or a machine table's legs, and the pegboard. */
export function build_bench(frame: BenchFrame, pegboard: THREE.Texture, pose: DrawerPose): THREE.Group {
    const group = new THREE.Group();
    group.name = `bench:${frame.slot_id}`;
    const wood = new THREE.MeshStandardMaterial({ color: 0xb08a5a, roughness: 0.7 });
    const top = new THREE.Mesh(new THREE.BoxGeometry(frame.width, WORKSHOP_TUNING.top_thickness_m, frame.depth), wood);
    top.position.set(frame.left_x + frame.width / 2, frame.height - WORKSHOP_TUNING.top_thickness_m / 2, 0);
    top.name = 'top';
    group.add(top);
    if (frame.leg_m > 0) {
        // A machine table: four square aluminium legs and a frame under the wooden top.
        const metal = new THREE.MeshStandardMaterial({ color: 0xb9c0c8, metalness: 0.6, roughness: 0.4 });
        const leg_height = frame.height - WORKSHOP_TUNING.top_thickness_m;
        const inset = frame.leg_m / 2 + 0.02;
        for (const sx of [-1, 1]) for (const sz of [-1, 1]) {
            const leg = new THREE.Mesh(new THREE.BoxGeometry(frame.leg_m, leg_height, frame.leg_m), metal);
            leg.position.set(frame.left_x + frame.width / 2 + sx * (frame.width / 2 - inset), leg_height / 2, sz * (frame.depth / 2 - inset));
            leg.name = 'stand-frame';
            group.add(leg);
        }
        for (const sz of [-1, 1]) {
            const rail = new THREE.Mesh(new THREE.BoxGeometry(frame.width - 2 * inset, frame.leg_m, frame.leg_m), metal);
            rail.position.set(frame.left_x + frame.width / 2, leg_height - frame.leg_m / 2, sz * (frame.depth / 2 - inset));
            rail.name = 'stand-frame';
            group.add(rail);
        }
    }
    const wall_height = frame.wall_rows * WORKSHOP_TUNING.wall_pitch_m;
    const wall_texture = pegboard.clone();
    wall_texture.needsUpdate = true;
    wall_texture.repeat.set(frame.wall_columns, frame.wall_rows);
    const wall = new THREE.Mesh(new THREE.PlaneGeometry(frame.wall_columns * WORKSHOP_TUNING.wall_pitch_m, wall_height), new THREE.MeshStandardMaterial({ map: wall_texture }));
    wall.position.set(frame.left_x + (frame.wall_columns * WORKSHOP_TUNING.wall_pitch_m) / 2, wall_top_y(frame) - wall_height / 2, -frame.depth / 2 + 0.01);
    wall.name = 'wall';
    group.add(wall);
    // A bench is a closed cabinet; a machine table keeps its open legs.
    if (frame.leg_m === 0) build_cabinet(frame, pose, group);
    for (const child of group.children) child.userData.obstruction = child === wall ? 'face' : 'furniture';
    return group;
}
