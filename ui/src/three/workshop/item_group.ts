// External
import * as THREE from 'three';

// Ours
import type { Item, ShopEntry } from '@shared-types/generated';
import { label_sprite } from './bench_build';
import { build_hanger } from './hanger_visual';
import { fit_rotating_cutter } from './fitted_tool_poses';
import { pen } from './models/plotter';
import { build_item_visual } from './item_visual';
import { build_plate_visual } from './plate_face';
import { build_parcel_visual, parcel_source } from './parcel';
import { build_stack_light, stack_light_state } from './stack_light';
import { build_hood, has_hood } from './laptop_lid';
import { build_power_rocker, has_switch } from './power_rocker';
import { build_operator_panel } from './operator_panel';
import { mount_controls } from './control_mount';
import { cast_shadows } from './room_world';
import { build_hold_marks } from './tool_rail';
import type { Vec3 } from './workshop_layout';

/** The reel rests on an axle through its bore, 15 mm clear of the bench. */
function spool_stand(height: number, depth: number): THREE.Group {
    const stand = new THREE.Group();
    stand.name = 'spool_stand';
    const steel = new THREE.MeshStandardMaterial({ color: 0x566774, metalness: 0.45, roughness: 0.38 });
    const rise = height / 2 + 0.015;
    const foot = new THREE.Mesh(new THREE.BoxGeometry(0.13, 0.008, depth + 0.05), steel);
    foot.position.y = -rise + 0.004;
    const upright = new THREE.Mesh(new THREE.BoxGeometry(0.032, rise, 0.012), steel);
    upright.position.set(0, -rise / 2, -depth / 2 - 0.012);
    const axle = new THREE.Mesh(new THREE.CylinderGeometry(0.024, 0.024, depth + 0.04, 32), steel);
    axle.rotation.x = Math.PI / 2;
    stand.add(foot, upright, axle);
    return stand;
}

/** One item as it stands in the room: its look, its name tag, a machine's stack light, a hung thing's hanger. */
export function build_item_group(item: Item, entry: ShopEntry, centre: Vec3, is_tagged: boolean): THREE.Group {
    const h = entry.size_mm[2] / 1000;
    const group = new THREE.Group();
    group.name = `item:${item.item_id}`;
    const mount = typeof item.location !== 'string' && 'on_machine' in item.location ? item.location.on_machine.mount : null;
    if (mount === 'tool_mount' && entry.compat.includes('holder:pen')) {
        const instrument = pen(entry);
        instrument.rotation.z = -Math.PI / 2;
        instrument.position.y = -new THREE.Box3().setFromObject(instrument).min.y;
        group.add(instrument);
    } else group.add(entry.id === 'name_plate' ? build_plate_visual(item, entry) : entry.kind === 'parcel' ? build_parcel_visual(parcel_source(item, entry)) : build_item_visual(entry));
    if (mount === 'spool') group.add(spool_stand(h, entry.size_mm[1] / 1000));
    if (mount === 'tool_mount' || (mount && typeof mount === 'object' && 'changer_slot' in mount)) {
        fit_rotating_cutter(group, h);
    }
    const tag = label_sprite(item.name + (item.state.powered ? ' (on)' : ''));
    tag.name = 'label';
    tag.position.set(0, h / 2 + 0.06, 0);
    tag.visible = is_tagged;
    group.add(tag);
    const is_machine = typeof item.kind !== 'string' && 'machine' in item.kind;
    if (entry.kind === 'machine') group.add(build_stack_light(stack_light_state(item)));
    if (is_machine) group.add(build_operator_panel(item.state.powered));
    else if (has_switch(item)) group.add(build_power_rocker(entry.size_mm, item.state.powered));
    if (has_hood(item.catalogue_id)) group.add(build_hood(entry.size_mm));
    if (typeof item.location !== 'string' && 'wall' in item.location) group.add(build_hanger(item.location.wall.hanger, h, entry.size_mm[1] / 1000));
    if (item.kind === 'stock' && typeof item.location !== 'string' && 'on_machine' in item.location) group.add(build_hold_marks(item.state.hold, item.size_mm ?? entry.size_mm));
    cast_shadows(group);
    mount_controls(group, `model:${entry.id}`);
    group.position.set(centre.x, centre.y, centre.z);
    if (typeof item.location !== 'string' && 'surface' in item.location) group.rotation.y = -(item.location.surface.yaw_deg * Math.PI) / 180;
    if (typeof item.location !== 'string' && 'drawer' in item.location) group.rotation.y = -(item.location.drawer.yaw_deg * Math.PI) / 180;
    group.userData = { item_id: item.item_id, on_wall: typeof item.location !== 'string' && 'wall' in item.location };
    return group;
}
