// External
import { Box3, Mesh, MeshStandardMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';

// Ours
import { default_form, stock_box, validate_form } from '../format/stock_form';
import { MachineView } from '../three/MachineView';
import type { ViewDefinition } from '../three/MachineView';

const identity = { translation: [0, 0, 0] as [number, number, number], rotation_euler_deg: [0, 0, 0] as [number, number, number] };
const definition: ViewDefinition = {
    machine_id: 'm',
    tree: { links: [{ link_id: 'base', visual: [], attachments: [] }], joints: [] } as unknown as ViewDefinition['tree'],
    workholding: [{ workholding_id: 'vise', kind: 'vise', attached_to: 'base', footprint: { box: { size: [40, 20, 10] } }, mount_offset: identity }] as unknown as ViewDefinition['workholding'] & object,
};

describe('preview ghosts', () => {
    it.each([true, false])('keeps the pocket on its carriage across full travel with markers=%s', markers => {
        const view = new MachineView({
            machine_id: 'mill',
            tree: {
                root: 'base',
                links: [
                    { link_id: 'base', origin: identity, visual: [], attachments: [] },
                    { link_id: 'table', parent_joint: 'slide', origin: identity, visual: [], attachments: [] },
                ],
                joints: [{ joint_id: 'slide', parent_link: 'base', kind: 'prismatic', axis_in_parent: [0, 1, 0] }],
            } as unknown as ViewDefinition['tree'],
            peripherals: [{ type: 'tool_changer', peripheral_id: 'rack', attached_to: 'table',
                slots: [{ slot_id: 't1', position_mm: [40, 285, -92], occupied: false }] }] as unknown as NonNullable<ViewDefinition['peripherals']>,
        }, markers);
        const slot = view.root.getObjectByName('slot:rack:t1')!;
        expect(slot.parent).toBe(view.link_group('table'));
        for (const y of [0, 285, 300, 0]) {
            view.update([y]);
            expect(slot.getWorldPosition(new Vector3()).toArray()).toEqual([40, y - 285, -92]);
        }
        view.dispose();
    });

    it('should draw fixtures and the edited stock see-through, and replace the stock', () => {
        const view = new MachineView(definition);
        const fixture = view.root.getObjectByName('fixture:vise') as Mesh;
        expect((fixture.material as MeshStandardMaterial).transparent).toBe(true);
        view.set_ghost_stock({ origin_mm: [10, 0, 0], size_mm: [20, 30, 40] });
        view.set_ghost_stock({ origin_mm: [10, 0, 0], size_mm: [2, 4, 6] });
        const stock = view.part_frame.children.filter(child => child.name === 'ghost_stock');
        expect(stock).toHaveLength(1);
        view.root.updateMatrixWorld(true);
        const box = new Box3().setFromObject(stock[0] as Mesh);
        expect(box.min.toArray()).toEqual([10, 0, 0]);
        expect(box.getSize(new Vector3()).toArray()).toEqual([2, 4, 6]);
        view.set_ghost_stock(null);
        expect(view.part_frame.children.some(child => child.name === 'ghost_stock')).toBe(false);
        view.dispose();
    });

    it('should mark tool slots and feeders at their machine positions', () => {
        const view = new MachineView({
            ...definition,
            peripherals: [
                { type: 'tool_changer', peripheral_id: 'atc', slots: [{ slot_id: 's1', position_mm: [5, 6, 7], occupied: true }] },
                { type: 'feeder', peripheral_id: 'tape', pick_position_mm: [1, 2, 3], part_count: 0 },
            ] as unknown as ViewDefinition['peripherals'] & object,
        });
        const at = (name: string): number[] => new Vector3().setFromMatrixPosition((view.root.getObjectByName(name) as Mesh).matrix).toArray();
        expect(at('slot:atc:s1')).toEqual([5, 6, 7]);
        expect(at('feeder:tape')).toEqual([1, 2, 3]);
        view.dispose();
    });

    it('should size the box of turned and round stock, and none for uploaded files', () => {
        const create = validate_form({ ...default_form(), kind: 'tube', axis: 'x', rotation_deg: [0, 0, 90] }).create;
        if (create === null) throw new Error('the tube must be valid');
        stock_box(create)?.size_mm.forEach(value => expect(value).toBeCloseTo(50, 6));
        expect(stock_box({ ...create, shape: { kind: 'from_sbwp', file: '', size_mm: [1, 1, 1] } })).toBeNull();
    });
});
