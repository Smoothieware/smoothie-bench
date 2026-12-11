import { Line, Mesh } from 'three';
import { describe, expect, it } from 'vitest';
import type { ProbeResult } from '@shared-types/generated';
import { material_colour, NO_MATERIAL_COLOUR, ProbeMarks } from '../three/ProbeMarks';

function row(index: number, extra: Partial<ProbeResult>): ProbeResult {
    return { index, is_contact: true, position_mm: [index, 0, 0], normal: null, material: null, ...extra } as ProbeResult;
}

describe('probe marks', () => {
    it('should colour contacts by material, draw their normals and skip releases', () => {
        const marks = new ProbeMarks();
        marks.sync([row(1, { material: 'brass', normal: [0, 0, 1] }), row(2, { sensor_position_mm: [2, 0, 3] }), row(3, { is_contact: false })]);
        expect(marks.group.children.filter(child => child instanceof Mesh)).toHaveLength(2);
        expect(marks.group.children.filter(child => child instanceof Line)).toHaveLength(2);
        expect(material_colour(null)).toBe(NO_MATERIAL_COLOUR);
        expect(material_colour('brass')).not.toBe(NO_MATERIAL_COLOUR);
        marks.sync([row(4, { source: 'endstop' }), row(5, { source: 'probe' })]);
        expect(marks.group.children.filter(child => child instanceof Mesh)).toHaveLength(1);
        marks.dispose();
        expect(marks.group.children).toHaveLength(0);
    });
});
