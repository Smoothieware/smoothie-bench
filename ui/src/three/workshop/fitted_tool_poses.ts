// External
import * as THREE from 'three';

// Ours
import type { ShopEntry, Workshop } from '@shared-types/generated';
import { assembly_of, spindle_item } from '../../workshop/spindle_contents';
import { seat_lathe_item } from './lathe_fittings';
import { guide_filament } from './filament_guide';
import { slot_world } from './rack_slots';
import { drawbar_holder } from './models/probing';

/** Orient the loose model once. The holder and cutting edge share a tip datum. */
export function fit_rotating_cutter(group: THREE.Group, height_m: number): void {
    const cutter = group.getObjectByName('spinning_tool');
    if (!cutter || group.getObjectByName('drawbar_holder')) return;
    cutter.rotation.x = Math.PI;
    const shank = cutter.getObjectByName('shank');
    const width = shank ? new THREE.Box3().setFromObject(shank).getSize(new THREE.Vector3()).x : 0.006;
    const holder = drawbar_holder(Math.min(12, width * 1000));
    holder.position.y = -height_m / 2;
    holder.visible = false;
    group.add(holder);
}

interface FittedTools {
    meshes: ReadonlyMap<string, THREE.Group>;
    items: Workshop['items'];
    catalogue: ReadonlyMap<string, ShopEntry>;
    carried(id: string): boolean;
}

/** Keep a fitted cutter with its spindle or rack slot as its host moves. */
export function update_fitted_tool_poses({ meshes, items, catalogue, carried }: FittedTools): void {
    // A fitted cutter travels with its spindle, never with the machine bounding box.
    for (const [id, group] of meshes) {
        const item = items[id];
        if (!item || carried(id) || !group.parent) continue;
        const location = item.location; if (typeof location === 'string' || !('on_machine' in location)) continue;
        const { mount, machine } = location.on_machine;
        if (typeof mount === 'object' && 'work_area' in mount && items[machine]?.catalogue_id.startsWith('lathe_machine_')) {
            const bed = meshes.get(machine);
            if (bed) seat_lathe_item(bed, group, item.catalogue_id);
            continue;
        }
        const stock = meshes.get(group.userData.gripped_stock);
        if (stock && !carried(group.userData.gripped_stock)) {
            group.position.copy(stock.position);
            group.quaternion.copy(stock.quaternion);
            continue;
        }
        if (mount === 'spool') {
            const printer = meshes.get(machine);
            if (printer) guide_filament(printer, group);
            continue;
        }
        if (typeof mount === 'object' && 'feeder' in mount) {
            const frame = meshes.get(machine);
            const anchor = frame?.getObjectByName(`pickup:${mount.feeder.lane}`);
            if (anchor && frame) {
                // Align the tray's outer pocket with the nozzle pickup, in machine mm.
                const offset = item.catalogue_id.endsWith('_tray_feeder') ? new THREE.Vector3(-55, -11, -5) : new THREE.Vector3();
                group.position.copy(group.parent.worldToLocal(anchor.localToWorld(offset)));
                group.rotation.y = frame.rotation.y;
            }
            continue;
        }
        if (mount === 'tool_mount' && catalogue.get(item.catalogue_id)?.compat.includes('holder:pen')) {
            const point = meshes.get(machine)?.getObjectByName('tool_tip:pen');
            group.visible = !!point;
            if (point) group.position.copy(group.parent.worldToLocal(point.getWorldPosition(new THREE.Vector3())));
            continue;
        }
        if (mount === 'tool_mount' && item.catalogue_id.startsWith('lathe_tooling_')) {
            const frame = meshes.get(machine);
            const tip = frame?.getObjectByName('tool_tip:turning');
            if (frame && tip) {
                const axial = /boring|centre_drill/.test(item.catalogue_id);
                const length = catalogue.get(item.catalogue_id)?.size_mm[0] ?? 0;
                group.quaternion.copy(frame.quaternion);
                group.rotateY(axial ? Math.PI : -Math.PI / 2);
                group.position.copy(group.parent.worldToLocal(tip.getWorldPosition(new THREE.Vector3())));
                group.translateX(-length / 2000);
            }
            continue;
        }
        if (item.kind !== 'tool') continue;
        const assembly = assembly_of(machine, id);
        const in_spindle = assembly ? assembly.owner === 'spindle' : spindle_item(Object.values(items).filter((one): one is NonNullable<typeof one> => one !== undefined), entry_id => catalogue.get(entry_id), location.on_machine.machine)?.item_id === id;
        const where = in_spindle ? 'tool_mount' : location.on_machine.mount;
        const host = meshes.get(location.on_machine.machine);
        if (!host || (where !== 'tool_mount' && !(typeof where === 'object' && 'changer_slot' in where))) continue;
        const entry = catalogue.get(item.catalogue_id);
        const height = entry?.size_mm[2] ?? 0;
        const has_fork = host.getObjectByName('drawbar_fork') !== undefined;
        const holder = group.children.find(child => child.name === 'drawbar_holder');
        if (holder) {
            holder.visible = has_fork;
            const rotor = where === 'tool_mount' ? host.getObjectByName('spin:spindle') : undefined;
            group.rotation.y = rotor?.rotation.z ?? 0;
        }
        let tip: THREE.Vector3 | null;
        if (assembly && typeof assembly.owner === 'object') {
            const frame = host.getObjectByName('link:frame');
            tip = frame?.localToWorld(new THREE.Vector3(...assembly.owner.dropped)) ?? null;
        } else if (where === 'tool_mount') {
            tip = host.getObjectByName(`tool_tip:${assembly?.spindle_id ?? 'spindle'}`)?.getWorldPosition(new THREE.Vector3()) ?? null;
        } else if (assembly) {
            tip = host.getObjectByName(`slot:${assembly.changer_id}:${assembly.slot_id}`)?.getWorldPosition(new THREE.Vector3()) ?? null;
        } else {
            tip = slot_world(host, where.changer_slot.n);
        }
        if (!tip) continue;
        // The spherical probe reports its centre. Cutters report their lowest edge.
        const radius = entry?.sim_tool === 'probe_tip_2mm' ? 0.001 : 0;
        tip.y += height / 2000 - radius;
        group.position.copy(group.parent.worldToLocal(tip));
    }
}
