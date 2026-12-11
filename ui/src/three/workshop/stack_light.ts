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

/** A small tower light for the top corner of a machine whose body is `height_m` tall and `width_m` wide. */
export function build_stack_light(state: StackLightState, height_m: number, width_m: number): THREE.Group {
    const group = new THREE.Group();
    group.name = 'stack_light';
    const pole = new THREE.Mesh(new THREE.CylinderGeometry(0.006, 0.006, 0.09, 8), new THREE.MeshStandardMaterial({ color: 0x555a63 }));
    pole.position.y = 0.045;
    group.add(pole);
    LAMPS.forEach((lamp, index) => {
        const is_lit = lamp.lit_for === state && lamp.lit_for !== 'off';
        const material = new THREE.MeshStandardMaterial({
            color: lamp.color, emissive: is_lit ? lamp.color : 0x000000, emissiveIntensity: is_lit ? 1.6 : 0, roughness: 0.5,
            transparent: !is_lit, opacity: is_lit ? 1 : 0.35,
        });
        const disc = new THREE.Mesh(new THREE.CylinderGeometry(0.016, 0.016, 0.022, 14), material);
        disc.position.y = 0.012 + (LAMPS.length - 1 - index) * 0.026 + 0.07;
        group.add(disc);
    });
    group.position.set(width_m / 2 - 0.03, height_m / 2, 0);
    return group;
}
