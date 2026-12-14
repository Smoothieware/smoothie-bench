// External
import * as THREE from 'three';

// Ours
import type { LampRig } from './task_lamp';
import type { JointName } from './task_lamp_pose';

/** What the pointer says over each grip. */
export const GRIP_WORDS: Record<JointName, string> = {
    yaw: 'Drag around the base to swing the whole lamp',
    shoulder: 'Drag to raise or lower the lower arm',
    elbow: 'Drag to bend the elbow',
    tilt: 'Drag to tilt the shade',
};

const GLOW = 0xffc24a;
const DIM = 0.6;

/** The joint a grip (or one of its parts) belongs to, or null for anything else. */
export function grip_of(object: THREE.Object3D): JointName | null {
    for (let node: THREE.Object3D | null = object; node !== null; node = node.parent) {
        const joint = (node.userData as { grip?: JointName }).grip;
        if (joint !== undefined) return joint;
    }
    return null;
}

function ring(joint: JointName, radius: number, material: THREE.Material): THREE.Group {
    const grip = new THREE.Group();
    grip.name = `grip-${joint}`;
    grip.userData = { grip: joint, glow: material, at: new THREE.Vector3(radius, 0, 0) };
    const shown = new THREE.Mesh(new THREE.TorusGeometry(radius, 0.0055, 8, 40), material);
    shown.renderOrder = 6;
    // A fatter, invisible tube makes the thin ring easy to catch.
    const catch_area = new THREE.Mesh(new THREE.TorusGeometry(radius, 0.011, 6, 24), new THREE.MeshBasicMaterial({ visible: false }));
    grip.add(shown, catch_area);
    return grip;
}

/** The tilt grip: a short stalk behind the shade's pivot ending in a knob, like a handle on the back of the shade. */
function knob(material: THREE.Material): THREE.Group {
    const grip = new THREE.Group();
    grip.name = 'grip-tilt';
    grip.userData = { grip: 'tilt', glow: material, at: new THREE.Vector3(-0.058, 0, 0) };
    const stalk = new THREE.Mesh(new THREE.CylinderGeometry(0.0022, 0.0022, 0.05, 6).rotateZ(Math.PI / 2), material);
    stalk.position.x = -0.03;
    const ball = new THREE.Mesh(new THREE.SphereGeometry(0.014, 14, 10), material);
    ball.position.x = -0.058;
    const catch_area = new THREE.Mesh(new THREE.SphereGeometry(0.02, 8, 6), new THREE.MeshBasicMaterial({ visible: false }));
    catch_area.position.x = -0.058;
    for (const part of [stalk, ball]) part.renderOrder = 6;
    grip.add(stalk, ball, catch_area);
    return grip;
}

/** Puts the four grips on a lamp: a ring on the desk around the base, a ring at each arm joint, a knob on the shade. */
export function add_grips(rig: LampRig): void {
    const material = (): THREE.MeshBasicMaterial => new THREE.MeshBasicMaterial({ color: GLOW, transparent: true, opacity: DIM, depthTest: false, toneMapped: false });
    const base = ring('yaw', rig.model.base_r + 0.022, material());
    base.rotation.x = -Math.PI / 2;
    base.position.y = 0.004;
    rig.root.add(base);
    const shoulder = ring('shoulder', 0.04, material());
    rig.lower.add(shoulder);
    const elbow = ring('elbow', 0.04, material());
    rig.upper.add(elbow);
    const tilt = knob(material());
    rig.head.add(tilt);
    rig.grips = [base, shoulder, elbow, tilt];
}

/** Lights the grip under the pointer (or being dragged) and dims the rest. */
export function glow_grip(rig: LampRig, joint: JointName | null): void {
    for (const grip of rig.grips) {
        const is_hot = (grip.userData as { grip: JointName }).grip === joint;
        const material = (grip.userData as { glow: THREE.MeshBasicMaterial }).glow;
        material.opacity = is_hot ? 1 : DIM;
        grip.scale.setScalar(is_hot ? 1.18 : 1);
    }
}

/** The grips show only on the lamp that is selected. */
export function show_grips(group: THREE.Object3D, is_shown: boolean): void {
    const rig = (group.userData as { lamp?: LampRig }).lamp;
    for (const grip of rig?.grips ?? []) grip.visible = is_shown;
}
