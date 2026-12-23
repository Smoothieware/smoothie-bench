// External
import * as THREE from 'three';

/** Positions in machine millimetres. Axial fittings sit on the bed centreline.
 * A follower moves with the saddle and a steady rest stays at mid-span. */
const seats: Record<string, [string, number, number, number]> = {
    quick_change_tool_post: ['cross_slide', 0, 65, 24],
    centre_height_gauge: ['frame', -6, -45, -35],
    drill_chuck_on_taper: ['frame', 63, 0, 0],
    die_holder: ['frame', 94, 0, 0],
    tap_guide: ['frame', 36, 0, 0],
    chuck_key: ['frame', -222, 0, 75],
    jaw_set: ['frame', -195, 0, 34],
    change_gears: ['frame', -316, -100, -12],
    belt: ['frame', -324, 100, -12],
    carriage_stop: ['frame', -145, -89, -77],
    chip_guard: ['frame', -135, -72, 63],
    tailstock: ['frame', 113, 0, -43],
    live_centre: ['frame', 51, 0, 0],
    dead_centre: ['frame', 51, 0, 0],
    steady_rest: ['frame', -100, 0, -22],
    follow_rest: ['carriage', -38, 0, -22],
};

/** Workshop meshes live in metres under the room. Keep their picking surfaces
 * on the same transform as the machine, including before the board starts. */
export function seat_lathe_item(host: THREE.Group, group: THREE.Group, id: string): void {
    if (!group.parent) return;
    if (id.startsWith('lathe_bar_')) {
        const part = host.getObjectByName('part_frame');
        if (!part) return;
        group.position.copy(group.parent.worldToLocal(part.localToWorld(new THREE.Vector3(0, 0, 100))));
        group.quaternion.copy(host.quaternion);
        group.rotateZ(-Math.PI / 2);
        return;
    }
    const name = id.replace(/^(lathe_tooling_|rotary_holding_)/, '');
    const head = name.endsWith('_chuck') || name === 'faceplate';
    const seat = head ? ['frame', -222, 0, 0] as const : seats[name];
    if (!seat) return;
    const [link, x, y, z] = seat;
    const frame = host.getObjectByName('link:' + link);
    if (!frame) return;
    group.position.copy(group.parent.worldToLocal(frame.localToWorld(new THREE.Vector3(x, y, z))));
    group.quaternion.copy(host.quaternion);
    if (head) {
        const rotor = host.getObjectByName('spin:spindle');
        if (rotor) group.rotateX(rotor.rotation.x);
    }
}
