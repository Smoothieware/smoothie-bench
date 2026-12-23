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
        const lit = (state: 'off' | 'ready' | 'warning') => build_stack_light(state).children
            .filter(child => child instanceof THREE.Mesh && (child.material as THREE.MeshStandardMaterial).emissive.getHex() !== 0).length;
        expect(lit('off')).toBe(0);
        expect(lit('ready')).toBe(1);
        expect(lit('warning')).toBe(1);
    });
});

import { apply_phase, lamp_plan, phase_symbol, pulse_level, TowerLights } from '../three/workshop/stack_light_phase';
import type { MachinePhase } from '../workshop/machine_reading';

describe('stack light phases', () => {
    const intensity = (tower: THREE.Group, name: string) => ((tower.getObjectByName(name) as THREE.Mesh).material as THREE.MeshStandardMaterial).emissiveIntensity;
    it('lights one lamp per phase following the priority table', () => {
        const expected: Record<MachinePhase, string | null> = {
            off: null, fault: 'red', starting: 'amber', no_data: 'amber', waiting: 'amber', paused: 'amber', caution: 'amber', running: 'green', ready: 'green',
        };
        for (const [phase, lamp] of Object.entries(expected)) expect(lamp_plan(phase as MachinePhase).lamp).toBe(lamp);
        expect(lamp_plan('fault').pulses).toBe(false);
        expect(lamp_plan('no_data').strength).toBeLessThan(lamp_plan('paused').strength);
    });
    it('updates the lens materials in place, pulses only while starting and is steady in reduced motion', () => {
        const tower = build_stack_light('off');
        const green = tower.getObjectByName('lens:3fbf5f') as THREE.Mesh;
        const material = green.material;
        expect(apply_phase(tower, 'ready', { time_s: 0, is_reduced_motion: false })).toBe(false);
        expect(green.material).toBe(material);
        expect(intensity(tower, 'lens:3fbf5f')).toBeGreaterThan(0);
        expect(apply_phase(tower, 'starting', { time_s: 0.1, is_reduced_motion: false })).toBe(true);
        expect(intensity(tower, 'lens:3fbf5f')).toBe(0);
        expect(apply_phase(tower, 'starting', { time_s: 0.1, is_reduced_motion: true })).toBe(false);
        expect(pulse_level(0.3, true)).toBe(1);
        apply_phase(tower, 'off', { time_s: 0, is_reduced_motion: false });
        expect(['lens:e24b3b', 'lens:f0b429', 'lens:3fbf5f'].map(name => intensity(tower, name))).toEqual([0, 0, 0]);
    });
    it('gives every phase its own printed symbol', () => {
        const phases: MachinePhase[] = ['off', 'fault', 'starting', 'no_data', 'waiting', 'caution', 'running', 'ready'];
        expect(new Set(phases.map(phase_symbol)).size).toBe(phases.length);
    });
});

describe('running tower stripe', () => {
    it('moves only on a running machine and disappears in reduced motion', () => {
        let reduced = false;
        const tower = build_stack_light('off');
        const lights = new TowerLights(() => tower, () => reduced);
        const stripe = tower.getObjectByName('running_stripe')!;
        lights.set('mill', 'running');
        expect(lights.step(0)).toBe(true);
        const start = stripe.position.y;
        lights.step(600);
        expect(stripe.position.y).toBeGreaterThan(start);
        reduced = true;
        expect(lights.step(601)).toBe(false);
        expect(stripe.visible).toBe(false);
        lights.set('mill', 'ready');
        expect(lights.step(602)).toBe(false);
    });
});
