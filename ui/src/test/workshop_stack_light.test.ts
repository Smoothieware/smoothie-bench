import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { build_stack_light, stack_light_state } from '../three/workshop/stack_light';

const item = (powered: boolean, warning: string | null) => ({ state: { powered, warning } });

describe('stack light', () => {
    it('is dark when off, green when on and amber with a warning', () => {
        expect(stack_light_state(item(false, 'WKS_NO_PEN'))).toBe('off');
        expect(stack_light_state(item(true, null))).toBe('ready');
        expect(stack_light_state(item(true, 'WKS_NO_PEN: x'))).toBe('warning');
    });
    it('lights exactly one lamp of the tower, and none when off', () => {
        const lit = (state: 'off' | 'ready' | 'warning') => build_stack_light(state, 0.4, 0.5).children
            .filter(child => child instanceof THREE.Mesh && (child.material as THREE.MeshStandardMaterial).emissive.getHex() !== 0).length;
        expect(lit('off')).toBe(0);
        expect(lit('ready')).toBe(1);
        expect(lit('warning')).toBe(1);
    });
});
