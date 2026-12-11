/** A small program a player can copy to the board and run. */
export interface SampleProgram {
    /** File name on the card. */
    name: string;
    /** Button text. */
    label: string;
    /** The program. Relative moves only, so it starts wherever the head is. */
    text: string;
    /** The machines it is offered on; none means every machine, and then it switches nothing on. */
    needs?: 'laser' | 'cutter' | 'pen' | 'printer' | 'picker';
}

/** Dry-run shapes (plan 24.20). They only move X and Y, so they suit every machine kind. */
export const SAMPLE_PROGRAMS: SampleProgram[] = [
    {
        name: 'sample-square-20mm.gcode', label: 'Square 20 mm',
        text: '; Moves a 20 mm square from here. No tool is switched on.\nG21\nG91\nG1 X20 F600\nG1 Y20\nG1 X-20\nG1 Y-20\nG90\n',
    },
    {
        name: 'sample-circle-20mm.gcode', label: 'Circle 20 mm',
        text: '; Moves a 20 mm circle from here. No tool is switched on.\nG21\nG17\nG91\nG2 X0 Y0 I10 J0 F600\nG90\n',
    },
    {
        name: 'sample-engrave-20mm.gcode', label: 'Engrave 20 mm square', needs: 'laser',
        text: '; Marks a 20 mm square at low power. Start in focus above the sheet.\nG21\nG91\nG1 X20 S0.15 F3000\nG1 Y20 S0.15\nG1 X-20 S0.15\nG1 Y-20 S0.15\nG90\n',
    },
    {
        name: 'sample-draw-house.gcode', label: 'Draw a 20 mm house', needs: 'pen',
        text: '; Start with the pen just touching the paper. Ends 10 mm above it.\nG21\nG91\nG1 X20 F3000\nG1 Y20\nG1 X-20\nG1 Y-20\nG1 Z10 F600\nG0 Y20 F3000\nG1 Z-10 F600\nG1 X10 Y10 F3000\nG1 X10 Y-10\nG1 Z10 F600\nG90\n',
    },
    {
        name: 'sample-print-line.gcode', label: 'Print a 20 mm line', needs: 'printer',
        text: '; Homes, heats the hot end to 200 C, lays one 20 mm line 0.3 mm above the plate and lifts. Needs a spool and a nozzle fitted.\nG21\nG28\nM109 S200\nG90\nM82\nG92 E0\nG0 X-10 Y-30 F6000\nG0 Z0.3 F600\nG1 X10 Y-30 E1.5 F1200\nG0 Z10 F600\nM104 S0\n',
    },
    {
        name: 'sample-pick-and-place.gcode', label: 'Pick here, place 20 mm along X', needs: 'picker',
        text: '; Park the nozzle 10 mm above a part. Lowers, switches the vacuum on, lifts, moves 20 mm along X, lowers, releases and lifts. Needs the air compressor on.\nG21\nG91\nG1 Z-10 F3000\nM400\nM10\nG4 P200\nG1 Z10 F3000\nG0 X20 F6000\nG1 Z-10 F3000\nM400\nM11\nG4 P200\nG1 Z10 F3000\nG90\nM400\n',
    },
    {
        name: 'sample-groove-20mm.gcode', label: 'Mill 20 mm square, 0.5 deep', needs: 'cutter',
        text: '; Start with the cutter just touching the top of the stock. Ends 5 mm above it.\nG21\nG91\nM3 S50\nG4 S3\nG1 Z-0.5 F100\nG1 X20 F300\nG1 Y20\nG1 X-20\nG1 Y-20\nG1 Z5.5 F600\nM5\nG90\n',
    },
    {
        name: 'sample-pocket-12mm.gcode', label: 'Pocket 12 mm square, 0.5 deep', needs: 'cutter',
        text: '; Start with the cutter just touching the top of the stock. Ends 5 mm above it.\nG21\nG91\nM3 S50\nG4 S3\nG1 Z-0.5 F100\nG1 X12 F300\nG1 Y2\nG1 X-12\nG1 Y2\nG1 X12\nG1 Y2\nG1 X-12\nG1 Y2\nG1 X12\nG1 Y2\nG1 X-12\nG1 Y2\nG1 X12\nG1 Z5.5 F600\nM5\nG90\n',
    },
    {
        name: 'sample-drill-grid.gcode', label: 'Drill 3 x 3 holes, 2 deep', needs: 'cutter',
        text: '; Start with the drill or end mill just touching the top of the stock. Holes are 8 mm apart.\nG21\nG91\nM3 S50\nG4 S3\nG1 Z1 F600\n'
            + [0, 1, 2].map(row => [0, 1, 2].map(column =>
                `G1 Z-3 F100\nG1 Z3 F600\n${column < 2 ? `G0 X${row % 2 === 0 ? 8 : -8} F1500\n` : ''}`).join('') + (row < 2 ? 'G0 Y8 F1500\n' : '')).join('')
            + 'G1 Z4 F600\nM5\nG90\n',
    },
];

/** The examples that suit a machine, by its catalogue id. */
export function samples_for(catalogue_id: string): SampleProgram[] {
    const kind = /laser/.test(catalogue_id) ? 'laser' : /mill|router|spindle/.test(catalogue_id) ? 'cutter' : /plotter/.test(catalogue_id) ? 'pen' : /printer|hybrid/.test(catalogue_id) ? 'printer' : /pick_place|pnp/.test(catalogue_id) ? 'picker' : null;
    return SAMPLE_PROGRAMS.filter(sample => sample.needs === undefined || sample.needs === kind);
}
