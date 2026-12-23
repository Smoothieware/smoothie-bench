import { Group } from 'three';
import { expect, it } from 'vitest';
import { PlacementDisplay } from '../three/workshop/placement_display';

it('aligns the tray and clears released packages on reset', () => {
    const root = new Group();
    const display = new PlacementDisplay(root, []);
    expect(root.getObjectByName('pickup:0')?.position.toArray()).toEqual([-56, 40, -45]);
    const empty = { feeders: [], holding: [], placed: [], placed_total: 0 };
    expect(display.update({ ...empty, placed_total: 1, placed: [{ feeder_id: 'tray', position_mm: [15, 20, -45] }] })).toBe(true);
    const group = root.children.find(child => child.children.length);
    expect(group?.children[0]?.position.toArray()).toEqual([15, 20, -46.5]);
    expect(display.update(empty)).toBe(true);
    expect(group?.children.length).toBe(0);
    expect(display.update(empty)).toBe(false);
    display.dispose();
});
