import * as THREE from 'three';
import { STAGE_LAYER } from './stage_focus';

/** The reel spins, but the tangent point stays on the machine frame. All distances in this group are metres. */
export function guide_filament(host: THREE.Group, supply: THREE.Group): void {
    const reel = host.getObjectByName('spin:extruder');
    const tip = host.getObjectByName('tool_tip:hotend');
    if (!reel || !tip || !reel.parent) return;
    // A drive roller alone is not a spool. Measure the flanges in machine millimetres.
    const radius = Math.max(...reel.children.map(mesh => {
        if (!(mesh instanceof THREE.Mesh)) return 0;
        mesh.geometry.computeBoundingBox();
        return mesh.geometry.boundingBox.getSize(new THREE.Vector3()).x / 2;
    }));
    if (radius < 35) return;
    for (const child of supply.children) if (child.name !== 'filament_guide') child.visible = false;
    const start = supply.worldToLocal(reel.getWorldPosition(new THREE.Vector3()));
    const tangent = new THREE.Vector3(0, 0, radius * 0.00082).applyQuaternion(host.getWorldQuaternion(new THREE.Quaternion()));
    start.add(tangent.applyQuaternion(supply.getWorldQuaternion(new THREE.Quaternion()).invert()));
    const inlet = host.getObjectByName('filament_inlet');
    const end = supply.worldToLocal((inlet ?? tip).getWorldPosition(new THREE.Vector3()));
    if (!inlet) end.y += 0.093;
    const old = supply.getObjectByName('filament_guide');
    if (old instanceof THREE.Mesh && old.userData.end?.distanceToSquared(end) < 1e-8 && old.userData.start?.distanceToSquared(start) < 1e-8) return;
    const bend = Math.max(0.06, start.distanceTo(end) * 0.38);
    // A side-mounted spool feeds upward over the frame, a top-mounted spool feeds downward.
    const rise = start.y < end.y ? end.y - start.y + bend : -bend;
    const path = new THREE.CubicBezierCurve3(start, start.clone().add(new THREE.Vector3(0, rise, 0)),
        end.clone().add(new THREE.Vector3(0, bend, 0)), end);
    const tube = new THREE.TubeGeometry(path, 32, 0.002, 8, false);
    const guide = old instanceof THREE.Mesh ? old : new THREE.Mesh(tube, new THREE.MeshStandardMaterial({ color: 0xf2eee3, roughness: 0.34 }));
    if (!old) {
        guide.name = 'filament_guide';
        guide.layers.enable(STAGE_LAYER);
        supply.add(guide);
    } else {
        guide.geometry.dispose();
        guide.geometry = tube;
    }
    guide.userData = { start, end };
}
