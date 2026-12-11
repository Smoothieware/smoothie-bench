// Ours
import { is_array_of, is_record } from './guards';

/** One pen stroke of `GET .../layers/plotter`; points are in the part frame, mm. */
export interface PlotterStroke {
    pen_id: number;
    color: [number, number, number];
    width_mm: number;
    points: [number, number, number][];
}

/** Answer of `GET .../layers/plotter`. */
export interface PlotterSheet {
    strokes: PlotterStroke[];
}

function is_triple(value: unknown): value is [number, number, number] {
    return Array.isArray(value) && value.length === 3 && value.every(item => typeof item === 'number' && Number.isFinite(item));
}

function is_stroke(value: unknown): value is PlotterStroke {
    return is_record(value) && typeof value.pen_id === 'number' && typeof value.width_mm === 'number'
        && is_triple(value.color) && is_array_of(value.points, is_triple);
}

/** Checks a sheet of strokes. */
export function is_plotter_sheet(value: unknown): value is PlotterSheet {
    return is_record(value) && is_array_of(value.strokes, is_stroke);
}
