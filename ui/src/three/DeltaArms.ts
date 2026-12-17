// External
import { Color, CylinderGeometry, Group, Mesh, MeshStandardMaterial, SphereGeometry, Vector3 } from 'three';

// Ours
import type { MachineDefinition } from '@shared-types/generated';
import { delta_rods, rod_count, TOWER_ANGLES_DEG } from './delta_arms';

const ROD_RADIUS_MM = 2.5;
const JOINT_RADIUS_MM = 4.5;
const SCARA_RADIUS_MM = 11;
/** The cylinders are built along +Y; shared so the per-frame update allocates nothing for it. */
const ROD_AXIS = new Vector3(0, 1, 0);

/** Rods and ball joints of a delta machine or the links of a SCARA, moved by the joint values driven by the solver's x, y and z. */
export class DeltaArms {
    /** The arm meshes, in the machine frame. */
    public readonly group: Group = new Group();
    private readonly definition: Pick<MachineDefinition, 'kinematics' | 'tree'>;
    private readonly rod: CylinderGeometry;
    private readonly ball: SphereGeometry;
    private readonly material = new MeshStandardMaterial({ color: new Color(0.35, 0.37, 0.4), metalness: 0.5, roughness: 0.4 });
    private readonly members: { rod: Mesh; from: Mesh; to: Mesh }[] = [];
    private readonly effector_joints: number[];

    private readonly lift: Vector3;
    private readonly hinge_offsets: Vector3[][];
    private readonly upper_arms_in_tree: boolean;
    /** Scratch for the rod direction, reused by every update. */
    private readonly along = new Vector3();

    /** Builds the meshes (none for a machine without parallel arms). */
    public constructor(definition: Pick<MachineDefinition, 'kinematics' | 'tree'> & { design?: MachineDefinition['design'] }) {
        this.definition = definition;
        this.group.name = 'delta_arms';
        this.upper_arms_in_tree = definition.kinematics.type === 'rotary_delta'
            && definition.tree.joints.some(joint => 'rotary_delta_arm' in joint.value_source);
        this.effector_joints = ['x', 'y', 'z'].map(output => definition.tree.joints.findIndex(
            joint => 'solver_output' in joint.value_source && joint.value_source.solver_output.joint === output,
        ));
        // Linear delta rods are drawn at the height of the effector's body, not through the tool tip: a rigid
        // shift of both ends keeps their lengths. Rotary shoulders are fixed, so those rods are not shifted.
        const effector = definition.tree.joints[this.effector_joints[2] ?? -1];
        const body = definition.tree.links.find(link => link.parent_joint === effector?.joint_id)?.visual?.[0];
        const height = definition.kinematics.type === 'delta' ? (body?.offset?.translation[2] ?? 0) : 0;
        this.lift = new Vector3(0, 0, height);
        const triangle = body && 'triangle_prism' in body.shape ? body.shape.triangle_prism : null;
        const params = definition.design?.heads[0]?.delta_linkage;
        // A built-in model states its rod pair on the effector plate as `hinge_spacing:<mm>`.
        const tagged = Number(/^hinge_spacing:(.+)$/.exec(definition.tree.links.find(link => link.parent_joint === effector?.joint_id)?.visual?.[0]?.material_name ?? '')?.[1]);
        const stated = typeof params?.hinge_spacing_mm === 'number' ? params.hinge_spacing_mm : tagged;
        const spacing = triangle && stated > 0 && stated < triangle.side ? stated : 0;
        const diameter = triangle && typeof params?.rod_diameter_mm === 'number' ? params.rod_diameter_mm : 0;
        const is_scara = definition.kinematics.type === 'scara';
        const radius = diameter > 0 ? diameter / 2 : is_scara ? SCARA_RADIUS_MM : ROD_RADIUS_MM;
        this.rod = new CylinderGeometry(radius, radius, 1, 10);
        this.ball = new SphereGeometry(is_scara ? SCARA_RADIUS_MM * 1.4 : JOINT_RADIUS_MM, 12, 8);
        const inradius = triangle ? triangle.side / (2 * Math.sqrt(3)) : 0;
        this.hinge_offsets = definition.kinematics.type === 'delta' ? TOWER_ANGLES_DEG.map(degrees => {
            const angle = degrees * Math.PI / 180;
            const radial = new Vector3(Math.cos(angle), Math.sin(angle), 0);
            const tangent = new Vector3(-radial.y, radial.x, 0);
            return (spacing > 0 ? [-spacing / 2, spacing / 2] : [0])
                .map(distance => radial.clone().multiplyScalar(inradius).addScaledVector(tangent, distance));
        }) : [];
        const count = this.upper_arms_in_tree ? 3
            : rod_count(definition.kinematics) * (definition.kinematics.type === 'delta' && spacing > 0 ? 2 : 1);
        for (let i = 0; i < count; i += 1) {
            const member = {
                rod: new Mesh(this.rod, this.material),
                from: new Mesh(this.ball, this.material),
                to: new Mesh(this.ball, this.material),
            };
            member.rod.name = `rod:${i}`;
            this.members.push(member);
            this.group.add(member.rod, member.from, member.to);
        }
    }

    /** Places every rod for `joint_values` (definition joint order). */
    public update(joint_values: readonly number[]): void {
        if (this.members.length === 0) {
            return;
        }
        const [x, y, z] = this.effector_joints.map(index => joint_values[index] ?? 0) as [number, number, number];
        const all_rods = delta_rods(this.definition.kinematics, new Vector3(x, y, z));
        const solver_rods = this.upper_arms_in_tree ? all_rods.filter((_, index) => index % 2 === 1) : all_rods;
        const rods = this.hinge_offsets.length === 0 ? solver_rods : solver_rods.flatMap((rod, tower) =>
            (this.hinge_offsets[tower] ?? []).map(offset => ({ from: rod.from.clone().add(offset), to: rod.to.clone().add(offset) })));
        this.members.forEach((member, i) => {
            const rod = rods[i];
            member.rod.visible = member.from.visible = member.to.visible = rod !== undefined;
            if (rod === undefined) {
                return;
            }
            rod.from.add(this.lift);
            rod.to.add(this.lift);
            const along = this.along.copy(rod.to).sub(rod.from);
            const length = along.length();
            member.rod.position.copy(rod.from).addScaledVector(along, 0.5);
            // The cylinder is built along +Y with unit length.
            member.rod.quaternion.setFromUnitVectors(ROD_AXIS, along.normalize());
            member.rod.scale.set(1, length, 1);
            member.from.position.copy(rod.from);
            member.to.position.copy(rod.to);
        });
    }

    /** Frees the geometries and the material. */
    public dispose(): void {
        this.rod.dispose();
        this.ball.dispose();
        this.material.dispose();
        this.group.clear();
    }
}
