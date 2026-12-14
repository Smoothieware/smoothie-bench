// External
import * as THREE from 'three';

// Ours
import { MM, works } from './kit';
import { COMPUTER_RULES } from './computers';
import { CUTTER_RULES } from './cutters';
import { HOLDING_RULES } from './holding';
import { HAND_TOOL_RULES } from './handtools';
import { MEASURING_RULES } from './measuring';
import { ELECTRONICS_RULES } from './electronics';
import { CONSUMABLE_RULES } from './consumables';
import { FURNITURE_RULES } from './furniture';
import { MISC_RULES } from './misc';
import { PENDANT_RULES } from './pendant';
import { PENDANT_EXTRA_RULES } from './pendants_extra';
import { MACHINE_RULES } from './machines';
import { STOCK_RULES } from './stock';
import { SHOPFLOOR_RULES } from './shopfloor';
import { PROCESS_RULES } from './process';
import { PRINTING_RULES } from './printing';
import type { Dims, ModelRule, ModelSource } from './types';

/** Every model rule, first match wins. */
export const MODEL_RULES: readonly ModelRule[] = [...PENDANT_RULES, ...COMPUTER_RULES, ...CUTTER_RULES, ...HOLDING_RULES, ...PRINTING_RULES, ...HAND_TOOL_RULES, ...MEASURING_RULES, ...PROCESS_RULES, ...ELECTRONICS_RULES, ...CONSUMABLE_RULES, ...SHOPFLOOR_RULES, ...FURNITURE_RULES, ...STOCK_RULES, ...MISC_RULES, ...PENDANT_EXTRA_RULES, ...MACHINE_RULES];

/** The rule that draws an entry, or undefined when only the generic primitive does. */
export function rule_for(source: ModelSource): ModelRule | undefined {
    return MODEL_RULES.find(rule => rule.match(source));
}

/** Scales a model down (never up) so it sits inside its size box, then centres it on the box. */
function fit(group: THREE.Group, { w, h, d }: Dims): void {
    const box = new THREE.Box3().setFromObject(group);
    const size = box.getSize(new THREE.Vector3());
    const scale = Math.min(1, (w * 1.001) / size.x, (h * 1.001) / size.y, (d * 1.001) / size.z);
    if (scale < 1) group.scale.multiplyScalar(scale);
    const fitted = new THREE.Box3().setFromObject(group);
    const centre = fitted.getCenter(new THREE.Vector3());
    group.position.set(-centre.x, -h / 2 - fitted.min.y, -centre.z);
}

/** The detailed model of an entry inside a wrapper group that centres it on its size box, or null when it has none. */
export function build_model(source: ModelSource): THREE.Group | null {
    const rule = rule_for(source);
    if (rule === undefined) return null;
    const dims: Dims = { w: source.size_mm[0] * MM, h: source.size_mm[2] * MM, d: source.size_mm[1] * MM };
    const inner = rule.build(source, dims);
    fit(inner, dims);
    const wrapper = new THREE.Group();
    wrapper.name = rule.name === 'machine' ? 'visual:machine' : `visual:model:${rule.name}`;
    wrapper.userData['pose'] = rule.pose ?? { az: -38, el: 24 };
    let has_mech = false;
    inner.traverse(n => { if (n.userData['mech'] !== undefined) has_mech = true; });
    if (has_mech || rule.name === 'machine') wrapper.add(inner);
    else {
        // a passive object (stock, a hanger, a card): the player can still pick it up and turn it over to inspect it
        const turntable = new THREE.Group();
        turntable.name = 'inspect';
        turntable.add(inner);
        works(turntable, { kind: 'spin', axis: 'y', per_click_rad: Math.PI / 4 });
        wrapper.add(turntable);
    }
    return wrapper;
}
