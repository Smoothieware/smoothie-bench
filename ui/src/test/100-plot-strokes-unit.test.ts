// External
import { Line, PointsMaterial, type Points } from 'three';
import { describe, expect, test } from 'vitest';

// Ours
import { is_plotter_sheet } from '../services/plotter_guards';
import { DosePoints } from '../three/DosePoints';
import { PlotterStrokes } from '../three/PlotterStrokes';

const sheet = { strokes: [{ pen_id: 0, color: [255, 0, 0], width_mm: 0.5, points: [[0, 0, 1], [5, 0, 1]] }] };

describe('pen strokes', () => {
    test('the guard accepts the server shape and refuses a broken point', () => {
        expect(is_plotter_sheet(sheet)).toBe(true);
        expect(is_plotter_sheet({ strokes: [{ ...sheet.strokes[0], points: [[0, 0]] }] })).toBe(false);
    });

    test('lines are replaced, not accumulated', () => {
        const drawn = new PlotterStrokes();
        expect(is_plotter_sheet(sheet)).toBe(true);
        if (!is_plotter_sheet(sheet)) return;
        drawn.set(sheet.strokes);
        drawn.set(sheet.strokes);
        expect(drawn.root.children).toHaveLength(1);
        expect(drawn.root.children[0]).toBeInstanceOf(Line);
        drawn.set([]);
        expect(drawn.root.children).toHaveLength(0);
    });
});

describe('laser dose', () => {
    test('only dosed samples become points, and a new map replaces the old one', () => {
        const map = {
            width: 2, height: 1, level: 0, epoch: 0, version: 1, pitch_mm: 0.5, origin_x_mm: 1, origin_y_mm: 2,
            top: new Float32Array([0, 3]), bottom: new Float32Array(2), material: new Uint8Array(2),
        };
        const drawn = new DosePoints();
        drawn.set(map, 4);
        drawn.set(map, 4);
        expect(drawn.root.children).toHaveLength(1);
        const points = drawn.root.children[0] as Points;
        expect(Array.from(points.geometry.getAttribute('position').array)).toEqual([1.5, 2, 4]);
        const room = new DosePoints(true);
        room.set(map, 4, true);
        const ink = room.root.children[0] as Points;
        expect(ink.material).toBeInstanceOf(PointsMaterial);
        expect((ink.material as PointsMaterial).sizeAttenuation).toBe(false);
        room.dispose();
        drawn.set(null, 4);
        expect(drawn.root.children).toHaveLength(0);
    });
});
