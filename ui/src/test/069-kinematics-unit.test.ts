// External
import { describe, expect, it } from 'vitest';

// Ours
import type { MachineDefinition } from '@shared-types/generated';
import { add_head, devices_on, remove_head } from '../components/configuration/kinematics/heads';
import { make_arrangement, read_arrangement } from '../components/configuration/kinematics/five_axis';
import { KINEMATICS_PRESETS, PARAMETER_FIELDS, preset_of } from '../components/configuration/kinematics/kinematics_registry';
import { apply_patches, read_pointer } from '../stores/definition_patch';
import type { DefinitionPatch } from '../stores/definition_patch';
import { switch_kinematics } from '../stores/kinematics_switch';

/** SYNTHETIC machine: only the members these edits touch. */
function machine(): MachineDefinition {
    const axis = (axis_id: string, min: number, max: number): object => ({ axis_id, kind: 'linear', min, max });
    const joint = (joint_id: string, name: string): object => ({ joint_id, value_source: { axis: { axis: name } } });
    return {
        kinematics: { type: 'cartesian' },
        axes: [axis('x', 0, 300), axis('y', 0, 300), axis('z', 0, 200)],
        actuators: [
            ...['x', 'y', 'z'].map((name, actuator) => ({ actuator, role: { motion: { axis: name } } })),
            { actuator: 3, role: { extruder: { extruder_id: 'e' } } },
        ],
        power_on: { actuator_positions: [[0, 150], [3, 0]] },
        tree: { links: [{ link_id: 'effector' }], joints: [joint('joint_x', 'x'), joint('joint_y', 'y'), joint('joint_z', 'z')] },
        tools: [],
        peripherals: [{ type: 'spindle', peripheral_id: 'spindle', tool_mount: 'old', attached_to: 'effector' }],
    } as unknown as MachineDefinition;
}

/** The machine after some edits. */
function after(definition: MachineDefinition, patches: DefinitionPatch[]): MachineDefinition {
    const result = apply_patches({ document: definition, patches });
    if (!result.is_ok) throw new Error(result.error);
    return result.document;
}

/** The preset with an id. */
function preset(id: string): ReturnType<(typeof KINEMATICS_PRESETS)[number]['default_kinematics']> {
    const found = KINEMATICS_PRESETS.find(item => item.preset_id === id);
    if (!found) throw new Error(id);
    return found.default_kinematics();
}

describe('kinematics presets', () => {
    it('should cover every kinematics type and recognise its own defaults', () => {
        for (const item of KINEMATICS_PRESETS) expect(preset_of(item.default_kinematics())).toBe(item.preset_id);
        const types = new Set(KINEMATICS_PRESETS.map(item => item.default_kinematics().type));
        expect([...types].sort()).toEqual(Object.keys(PARAMETER_FIELDS).sort());
    });

    it('should point every parameter at a member of the defaults', () => {
        for (const item of KINEMATICS_PRESETS) {
            const kinematics = item.default_kinematics();
            for (const field of PARAMETER_FIELDS[kinematics.type]) {
                const path = `/${field.member}${field.index === undefined ? '' : `/${field.index}`}`;
                expect(read_pointer(kinematics, path).is_found, `${item.preset_id} ${path}`).toBe(true);
            }
        }
    });

    it('should use the config keys the generator writes', () => {
        expect(PARAMETER_FIELDS.delta.find(field => field.member === 'tower_radius')?.config).toEqual(['linear delta', 'arm_radius']);
        expect(PARAMETER_FIELDS.delta[2]?.config).toEqual(['linear delta', 'delta_tower1_offset']);
    });
});

describe('switching kinematics', () => {
    it('should couple X and Y for CoreXY, keep Z direct and leave the extruder alone', () => {
        const next = after(machine(), switch_kinematics(machine(), preset('corexy')));
        expect(next.actuators.map(item => item.role)).toEqual([
            { coupled: { solver_input: 0 } }, { coupled: { solver_input: 1 } }, { motion: { axis: 'z' } },
            { extruder: { extruder_id: 'e' } },
        ]);
        expect(next.tree.joints.map(item => item.value_source)).toEqual(['x', 'y', 'z'].map(joint => ({ solver_output: { joint } })));
    });

    it('should couple X and Z for CoreXZ and drive Y directly', () => {
        const next = after(machine(), switch_kinematics(machine(), preset('corexz')));
        expect(next.actuators.slice(0, 3).map(item => item.role))
            .toEqual([{ coupled: { solver_input: 0 } }, { coupled: { solver_input: 1 } }, { motion: { axis: 'y' } }]);
    });

    it('should stand delta carriages above the effector and restore the machine on the way back', () => {
        const delta = after(machine(), switch_kinematics(machine(), preset('delta')));
        const height = 100 + Math.sqrt(250 ** 2 - 124 ** 2);
        expect(delta.power_on.actuator_positions).toEqual([[0, height], [3, 0], [1, height], [2, height]]);
        const back = after(delta, switch_kinematics(delta, { type: 'cartesian' }));
        expect([back.actuators, back.tree.joints, back.peripherals]).toEqual([machine().actuators, machine().tree.joints, machine().peripherals]);
    });
});

describe('heads and layouts', () => {
    it('should add a head with its device and remove it with its attachment', () => {
        const added = after(machine(), add_head(machine(), 'effector', 'spindle'));
        expect(devices_on(added, 'head_1')).toEqual(['spindle']);
        expect(added.tree.links[0]?.attachments).toHaveLength(1);
        const removed = after(added, remove_head(added, 0));
        expect([removed.tools, removed.tree.links[0]?.attachments]).toEqual([[], []]);
    });

    it('should round-trip every five-axis layout', () => {
        for (const kind of ['table_table', 'head_head', 'head_table'] as const) {
            expect(read_arrangement(make_arrangement(kind, ['a', 'c']))).toEqual({ kind, axes: ['a', 'c'] });
        }
    });
});
