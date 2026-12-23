// External
import * as THREE from 'three';

/** What a machine's stack light shows: dark when off, green when it is on, amber when it carries a warning. */
export type StackLightState = 'off' | 'ready' | 'warning';

/** The state a machine's item stands for. */
export function stack_light_state(item: { state: { powered: boolean; warning?: string | null } }): StackLightState {
    if (!item.state.powered) return 'off';
    return item.state.warning !== undefined && item.state.warning !== null && item.state.warning !== '' ? 'warning' : 'ready';
}

const LAMPS: readonly { color: number; lit_for: StackLightState }[] = [
    { color: 0xe24b3b, lit_for: 'off' }, // red is never lit by the item state: alarms come from the control app
    { color: 0xf0b429, lit_for: 'warning' },
    { color: 0x3fbf5f, lit_for: 'ready' },
];

/** Height of the tower from its foot plate to its cap, in metres (before the mount scales it to the machine). */
export const STACK_LIGHT_HEIGHT = 0.2;
/** Half the side of the foot plate, in metres: the footprint the mount needs flat. */
export const STACK_LIGHT_FOOT = 0.02;

/**
 * A signal tower as bolted to industrial machines: a square foot plate, a steel tube, three stacked lenses (red on top,
 * amber, green below) and a black cap. The origin is the underside of the foot plate, +y up, so the mount only has to
 * put that point on a surface.
 */
export function build_stack_light(state: StackLightState): THREE.Group {
    const group = new THREE.Group();
    group.name = 'stack_light';
    const steel = new THREE.MeshStandardMaterial({ color: 0x8a9096, roughness: 0.4, metalness: 0.8 });
    const black = new THREE.MeshStandardMaterial({ color: 0x1b1d21, roughness: 0.6 });
    const foot = new THREE.Mesh(new THREE.BoxGeometry(STACK_LIGHT_FOOT * 2, 0.006, STACK_LIGHT_FOOT * 2), black);
    foot.position.y = 0.003;
    group.add(foot);
    for (const sx of [-1, 1]) for (const sz of [-1, 1]) {
        const bolt = new THREE.Mesh(new THREE.CylinderGeometry(0.0028, 0.0028, 0.003, 6), steel);
        bolt.position.set(sx * 0.014, 0.0075, sz * 0.014);
        group.add(bolt);
    }
    const tube_height = 0.06;
    const tube = new THREE.Mesh(new THREE.CylinderGeometry(0.0095, 0.0095, tube_height, 14), steel);
    tube.position.y = 0.006 + tube_height / 2;
    group.add(tube);
    const collar = new THREE.Mesh(new THREE.CylinderGeometry(0.0225, 0.0225, 0.008, 18), black);
    collar.position.y = 0.006 + tube_height + 0.004;
    group.add(collar);
    const stripe = new THREE.Mesh(new THREE.BoxGeometry(.012, .003, .001), new THREE.MeshStandardMaterial({ color: 0xb5ffca }));
    stripe.name = 'running_stripe';
    stripe.userData.ignore_pick = true;
    stripe.visible = false;
    stripe.position.set(0, .087, .023);
    group.add(stripe);
    const lens_height = 0.0255;
    const first = 0.006 + tube_height + 0.008;
    // The lowest lamp of the list is the lowest on the tower: green at the bottom, red on top.
    [...LAMPS].reverse().forEach((lamp, index) => {
        const is_lit = lamp.lit_for === state && lamp.lit_for !== 'off';
        const material = new THREE.MeshStandardMaterial({
            color: lamp.color, emissive: is_lit ? lamp.color : 0x000000, emissiveIntensity: is_lit ? 1.6 : 0, roughness: 0.35,
            transparent: !is_lit, opacity: is_lit ? 1 : 0.55,
        });
        const lens = new THREE.Mesh(new THREE.CylinderGeometry(0.0225, 0.0225, lens_height, 20), material);
        lens.position.y = first + index * (lens_height + 0.0015) + lens_height / 2;
        lens.name = `lens:${lamp.color.toString(16)}`;
        group.add(lens);
    });
    const top = first + LAMPS.length * (lens_height + 0.0015);
    const cap = new THREE.Mesh(new THREE.CylinderGeometry(0.0225, 0.0225, 0.007, 18), black);
    cap.position.y = top + 0.0035;
    group.add(cap);
    const dome = new THREE.Mesh(new THREE.SphereGeometry(0.0225, 18, 6, 0, Math.PI * 2, 0, Math.PI / 2), black);
    dome.position.y = top + 0.007;
    group.add(dome);
    return group;
}
