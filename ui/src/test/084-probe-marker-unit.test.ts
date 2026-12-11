// External
import { describe, expect, it } from 'vitest';

// Ours
import { MachineView } from '../three/MachineView';
import type { ViewDefinition } from '../three/MachineView';

const definition = {
    machine_id: 'm',
    tree: {
        root: 'frame', joints: [],
        links: [{
            link_id: 'frame', parent_joint: null, origin: { translation: [0, 0, 0], rotation_euler_deg: [0, 0, 0] }, visual: [], collision: [],
            attachments: [{ tool_mount: { mount_id: 'spindle', offset: { translation: [0, 0, -40], rotation_euler_deg: [0, 0, 0] }, tool_axis: [0, 0, -1] } }],
        }],
    },
    probes: [{ probe_id: 'touch', attached_to: 'spindle' }, { probe_id: 'loose', attached_to: 'nowhere' }],
} as unknown as ViewDefinition;

describe('probe tip markers', () => {
    it('marks a mounted probe at the tip of its mount and skips an unmounted one', () => {
        const view = new MachineView(definition);
        const marker = view.root.getObjectByName('probe_tip:touch');
        expect(marker?.matrix.elements[14]).toBe(-40);
        expect(view.root.getObjectByName('probe_tip:loose')).toBeUndefined();
        view.dispose();
    });
});
