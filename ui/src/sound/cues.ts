// Ours
import { noise, repeat, tone } from './voices';
import type { Voice } from './voices';

/** Kinds of sound with their own volume. The first four are continuous sounds of working machines. */
export const SOUND_GROUPS = {
    motors: 'Motors',
    tools: 'Spindles and tools',
    fans: 'Fans',
    impacts: 'Hitting the frame',
    handling: 'Handling things',
    interface: 'Buttons and screens',
    machines: 'Switches and relays',
    shop: 'Shop and parcels',
    warnings: 'Warnings and results',
} as const;
export type SoundGroup = keyof typeof SOUND_GROUPS;

/** What one cue is: the volume group it belongs to, the name shown in the sound list and its voices. */
export interface CueSpec {
    group: SoundGroup;
    label: string;
    voices: readonly Voice[];
}

const spec = (group: SoundGroup, label: string, ...voices: Voice[]): CueSpec => ({ group, label, voices });

/** A knock of something put down: a low body and a short slap of noise. */
const thud = (hz: number, gain: number, at = 0): Voice[] => [tone(at, 0.12, hz, gain, 'sine', hz * 0.55), noise(at, 0.05, hz * 5, gain * 0.7, { filter: 'lowpass' })];
/** A small hard click. */
const tick = (at: number, hz: number, gain: number): Voice => noise(at, 0.018, hz, gain, { q: 6 });
/** A struck piece of metal: inharmonic partials. */
const clank = (at: number, hz: number, gain: number): Voice[] => [tone(at, 0.22, hz, gain, 'sine'), tone(at, 0.16, hz * 2.76, gain * 0.5), tone(at, 0.09, hz * 5.4, gain * 0.3), tick(at, hz * 3, gain)];
/** A soft two-or-more note chime. */
const chime = (notes: readonly number[], gain: number, step = 0.1, at = 0): Voice[] => notes.map((hz, index) => tone(at + index * step, 0.22, hz, gain));

/** Every sound the bench can make. All are synthesized, so the product ships no audio files. */
export const CUES = {
    // Handling
    meow: spec('handling', 'The cat answers', tone(0, 0.18, 620, 0.09, 'sawtooth', 920), tone(0.16, 0.28, 900, 0.08, 'triangle', 480)),
    sip: spec('handling', 'A sip of coffee', noise(0, 0.22, 900, 0.09, { to_hz: 2200, q: 4, attack: 0.1 }), tone(0.24, 0.06, 240, 0.08, 'sine', 160)),
    pick: spec('handling', 'Pick something up', noise(0, 0.06, 1800, 0.08, { to_hz: 3200 }), tone(0, 0.07, 480, 0.08, 'triangle', 720)),
    drop: spec('handling', 'Put something down', ...thud(190, 0.18)),
    drop_metal: spec('handling', 'Put down metal stock or a tool', ...clank(0, 620, 0.1), ...thud(140, 0.1)),
    drop_floor: spec('handling', 'Put something on the floor', ...thud(110, 0.2), ...thud(95, 0.07, 0.11)),
    hang: spec('handling', 'Hang on the pegboard', tick(0, 2600, 0.14), ...clank(0.06, 900, 0.07)),
    drawer_open: spec('handling', 'Open a drawer', noise(0, 0.28, 500, 0.12, { to_hz: 1300, q: 2, attack: 0.05 }), ...thud(150, 0.09, 0.27)),
    drawer_drop: spec('handling', 'Put into a drawer', noise(0, 0.14, 900, 0.07, { q: 2 }), ...thud(220, 0.13, 0.08)),
    chip_brush: spec('handling', 'Sweep milling chips', noise(0, 0.16, 1600, 0.035, { q: 0.8 })),
    key_contact: spec('interface', 'Panel key', tick(0, 2100, 0.07)),
    door_latch: spec('handling', 'Door latch', tick(0, 1500, 0.06), ...thud(180, 0.07, 0.065)),
    work_light_relay: spec('handling', 'Machine work light relay', tick(0, 2000, 0.052), tick(0.022, 1630, 0.037)),
    metal_contact: spec('handling', 'Metal on a bench', noise(0, 0.012, 2600, 0.095, { q: 4 }), tone(0, 0.09, 1250, 0.055, 'sine')),
    wood_contact: spec('handling', 'Wood on a bench', tone(0, 0.06, 190, 0.15, 'sine', 130), noise(0, 0.025, 430, 0.036, { filter: 'lowpass' })),
    parcel_contact: spec('handling', 'Parcel on a bench', noise(0, 0.11, 700, 0.08, { filter: 'lowpass' })),
    rotate: spec('handling', 'Turn an item', ...repeat(3, 0.035, index => [tick(0, 1900 + index * 150, 0.09)])),
    nudge: spec('handling', 'Slide or nudge', noise(0, 0.14, 700, 0.08, { q: 1.5, attack: 0.04 })),
    rename: spec('handling', 'Rename (pencil)', ...repeat(4, 0.07, index => [noise(0, 0.05, 3800 + (index % 2) * 900, 0.06, { q: 2, attack: 0.02 })])),
    trash: spec('handling', 'Throw away', ...repeat(5, 0.035, index => [noise(0, 0.045, 2200 - index * 250, 0.12, { q: 1 })]), ...thud(120, 0.14, 0.2)),
    restore: spec('handling', 'Take back from the trash', noise(0, 0.18, 600, 0.08, { to_hz: 2400, attack: 0.08 }), tone(0.14, 0.14, 560, 0.08, 'triangle', 840)),
    bench_move: spec('handling', 'Move a bench', noise(0, 0.4, 220, 0.18, { filter: 'lowpass', attack: 0.08 }), tone(0, 0.4, 62, 0.08, 'sawtooth', 55), ...thud(90, 0.14, 0.38)),
    bench_add: spec('handling', 'Add a bench', ...thud(130, 0.18), ...thud(100, 0.18, 0.14)),
    mount: spec('handling', 'Fit onto a machine', tick(0, 1400, 0.14), ...clank(0.08, 480, 0.09)),
    take_off: spec('handling', 'Take off a machine', ...clank(0, 700, 0.06), noise(0.06, 0.12, 1600, 0.07, { to_hz: 2800 })),
    tighten: spec('handling', 'Tighten', ...repeat(5, 0.07, index => [tick(0, 1300 + index * 220, 0.12)]), tone(0.36, 0.05, 240, 0.1, 'square')),
    loosen: spec('handling', 'Loosen', ...repeat(4, 0.08, index => [tick(0, 2000 - index * 260, 0.11)])),
    clamp: spec('handling', 'Clamp or tape the stock', tick(0, 900, 0.18), ...thud(240, 0.12, 0.03), tick(0.14, 2400, 0.1)),
    pour: spec('handling', 'Fill the coolant', noise(0, 0.4, 600, 0.13, { to_hz: 1500, q: 3, attack: 0.1 }), ...repeat(4, 0.09, index => [tone(0.02, 0.07, 320 + index * 70, 0.06, 'sine', 620 + index * 70)])),
    battery: spec('handling', 'Fit a battery', tick(0, 1100, 0.16), tick(0.09, 1600, 0.18), tone(0.16, 0.12, 1050, 0.06)),
    card_in: spec('handling', 'Insert a card or stick', noise(0, 0.08, 3000, 0.07, { q: 3 }), tick(0.08, 1700, 0.18)),
    cable: spec('handling', 'Link a cable', tick(0, 2100, 0.14), tick(0.05, 1200, 0.16), tone(0.12, 0.08, 780, 0.05)),
    pin: spec('handling', 'Pin its home', tick(0, 3000, 0.14), tone(0.02, 0.12, 1320, 0.06)),
    duplicate: spec('handling', 'Duplicate', tone(0, 0.08, 520, 0.09, 'triangle'), tone(0.09, 0.1, 520, 0.09, 'triangle')),
    undo: spec('handling', 'Undo', noise(0, 0.16, 2600, 0.07, { to_hz: 700, attack: 0.1 }), tone(0.05, 0.14, 620, 0.08, 'triangle', 390)),
    redo: spec('handling', 'Redo', noise(0, 0.16, 700, 0.07, { to_hz: 2600, attack: 0.1 }), tone(0.05, 0.14, 390, 0.08, 'triangle', 620)),

    // Interface
    click: spec('interface', 'Button', tick(0, 2400, 0.09)),
    toggle: spec('interface', 'Change a setting', tick(0, 1800, 0.1), tick(0.045, 2600, 0.07)),
    panel_open: spec('interface', 'Open a panel', noise(0, 0.1, 900, 0.05, { to_hz: 2200, attack: 0.04 }), tone(0.03, 0.08, 660, 0.05)),
    panel_close: spec('interface', 'Close a panel', noise(0, 0.1, 2200, 0.05, { to_hz: 900, attack: 0.04 }), tone(0.03, 0.08, 440, 0.05)),
    menu: spec('interface', 'Open an item menu', tone(0, 0.05, 880, 0.06, 'triangle'), tone(0.04, 0.06, 1170, 0.05, 'triangle')),
    view: spec('interface', 'Change the view', noise(0, 0.28, 300, 0.07, { to_hz: 1100, attack: 0.14 })),
    step_view: spec('interface', 'Walk to another bench', ...thud(100, 0.05), ...thud(120, 0.05, 0.14)),
    select: spec('interface', 'Add to a selection', tone(0, 0.05, 990, 0.07, 'triangle')),
    key: spec('interface', 'Keypad key', tick(0, 3200, 0.08), tone(0, 0.025, 700, 0.04, 'square')),
    wheel: spec('interface', 'Handwheel detent', tick(0, 1500, 0.13)),
    laptop_open: spec('interface', 'Open the laptop', tick(0, 1000, 0.12), noise(0.02, 0.14, 700, 0.06, { to_hz: 1600, attack: 0.07 }), ...chime([523, 659, 784, 1047], 0.07, 0.09, 0.18)),
    laptop_close: spec('interface', 'Close the laptop', noise(0, 0.12, 1500, 0.05, { to_hz: 600, attack: 0.06 }), ...thud(260, 0.1, 0.12), tick(0.13, 1900, 0.12)),
    window_open: spec('interface', 'Open a program', tone(0, 0.07, 620, 0.07), tone(0.05, 0.1, 930, 0.07)),
    window_close: spec('interface', 'Close a program', tone(0, 0.07, 930, 0.07), tone(0.05, 0.1, 620, 0.07)),
    photo: spec('interface', 'Camera shutter', tick(0, 2800, 0.2), noise(0.025, 0.07, 1200, 0.1), tick(0.11, 2000, 0.18)),

    // Switches and machine actions
    power_on: spec('machines', 'Switch on', tick(0, 800, 0.2), ...thud(160, 0.1, 0.02), noise(0.08, 0.4, 200, 0.07, { to_hz: 1200, attack: 0.3 }), tone(0.08, 0.4, 70, 0.07, 'sawtooth', 220)),
    power_off: spec('machines', 'Switch off', tick(0, 700, 0.2), noise(0.03, 0.4, 1200, 0.07, { to_hz: 180 }), tone(0.03, 0.4, 220, 0.07, 'sawtooth', 48)),
    light_on: spec('machines', 'Light on', tick(0, 2200, 0.18), tick(0.05, 1500, 0.1), tone(0.08, 0.3, 100, 0.025, 'sawtooth'), tone(0.09, 0.2, 2400, 0.02)),
    light_off: spec('machines', 'Light off', tick(0, 1500, 0.18), tick(0.04, 900, 0.09)),
    emergency: spec('machines', 'Emergency stop', ...thud(90, 0.2), tick(0, 600, 0.2), ...repeat(3, 0.16, () => [tone(0.1, 0.1, 880, 0.08, 'square')])),
    pause: spec('machines', 'Pause (feed hold)', tick(0, 800, 0.16), tone(0.02, 0.2, 420, 0.08, 'triangle', 260)),
    resume: spec('machines', 'Resume', tick(0, 1200, 0.12), tone(0.02, 0.2, 260, 0.08, 'triangle', 420)),
    home: spec('machines', 'All axes homed', ...chime([660, 880, 1320], 0.08, 0.08)),
    jog: spec('machines', 'Jog', tone(0, 0.09, 190, 0.06, 'sawtooth', 260), tick(0, 1400, 0.07)),
    endstop: spec('machines', 'Endstop or switch hit', tick(0, 1700, 0.17), tick(0.03, 2500, 0.09)),
    probe: spec('machines', 'Probe contact', tick(0, 3000, 0.1), tone(0.01, 0.12, 1760, 0.09)),
    relay: spec('machines', 'Relay', tick(0, 1100, 0.19), tick(0.022, 700, 0.1)),
    air: spec('machines', 'Pneumatic valve', noise(0, 0.3, 4200, 0.09, { to_hz: 1800, q: 0.7, attack: 0.02 })),
    tool_change: spec('machines', 'Tool change', noise(0, 0.22, 4000, 0.09, { to_hz: 2000, q: 0.7 }), ...clank(0.22, 520, 0.09), noise(0.36, 0.2, 2600, 0.07, { attack: 0.03 })),
    servo: spec('machines', 'Servo', tone(0, 0.18, 520, 0.05, 'sawtooth', 780), noise(0, 0.18, 2600, 0.04, { q: 5, attack: 0.03 })),
    feeder: spec('machines', 'Part feeder', tick(0, 1000, 0.16), tick(0.07, 1500, 0.13)),
    temperature: spec('machines', 'Temperature reached', ...chime([988, 1319], 0.08, 0.12)),
    crash: spec('machines', 'Dropped or crashed', noise(0, 0.35, 1800, 0.2, { to_hz: 200, filter: 'lowpass' }), ...clank(0.02, 310, 0.12), ...clank(0.11, 440, 0.08)),

    // Shop and parcels
    basket: spec('shop', 'Add to the basket', tone(0, 0.06, 740, 0.08), tone(0.05, 0.09, 1110, 0.08)),
    unbasket: spec('shop', 'Remove from the basket', tone(0, 0.06, 740, 0.07), tone(0.05, 0.09, 490, 0.07)),
    wish: spec('shop', 'Wishlist', ...chime([1568, 2093, 2637], 0.04, 0.055)),
    order: spec('shop', 'Order placed', tick(0, 1600, 0.16), noise(0.03, 0.1, 5200, 0.07, { q: 4 }), ...chime([1318, 1760], 0.1, 0.09, 0.08), ...chime([784, 622], 0.1, 0.2, 0.55)),
    tape: spec('shop', 'Cut the tape', ...repeat(7, 0.035, index => [noise(0, 0.05, 2400 + (index % 3) * 600, 0.09, { q: 2 })])),
    flap: spec('shop', 'Lift a carton flap', noise(0, 0.16, 900, 0.1, { to_hz: 2200, q: 0.9, attack: 0.03 }), noise(0.05, 0.05, 300, 0.07, { filter: 'lowpass' })),
    strap: spec('shop', 'Cut a strap', tick(0, 3200, 0.16), noise(0.01, 0.08, 1800, 0.12, { to_hz: 600, q: 1.5 }), tone(0.01, 0.12, 180, 0.05, 'triangle', 90)),
    tear: spec('shop', 'Pull a tear strip', ...repeat(5, 0.04, index => [noise(0, 0.05, 1600 + (index % 2) * 900, 0.08, { q: 1.2 })])),
    pop: spec('shop', 'Pull off a cap', tone(0, 0.08, 420, 0.1, 'sine', 180), noise(0, 0.04, 2400, 0.08, { q: 2 })),
    screw: spec('shop', 'Remove a screw', ...repeat(4, 0.055, index => [tick(0, 2400 - index * 200, 0.1), tone(0, 0.03, 300 + index * 40, 0.05, 'sawtooth')])),
    unpack: spec('shop', 'Open a parcel', noise(0, 0.22, 800, 0.14, { to_hz: 2000, q: 0.8, attack: 0.05 }), noise(0.18, 0.18, 1500, 0.11, { q: 0.8 }), ...chime([659, 880, 1175], 0.07, 0.08, 0.34)),

    // Refusals, warnings and results
    refuse: spec('warnings', 'Refused', tone(0, 0.12, 200, 0.08, 'square'), tone(0.13, 0.16, 150, 0.08, 'square')),
    warning: spec('warnings', 'Warning', tone(0, 0.11, 740, 0.09, 'triangle'), tone(0.16, 0.11, 740, 0.09, 'triangle')),
    error: spec('warnings', 'Error', ...repeat(3, 0.15, () => [tone(0, 0.1, 520, 0.07, 'square'), tone(0, 0.1, 370, 0.07, 'square')])),
    success: spec('warnings', 'Finished', ...chime([523, 659, 784], 0.09, 0.11), ...chime([1047], 0.11, 0, 0.36)),
    connected: spec('warnings', 'Bench reconnected', ...chime([587, 880], 0.07, 0.09)),
    disconnected: spec('warnings', 'Bench connection lost', ...chime([587, 392], 0.09, 0.13)),
} satisfies Record<string, CueSpec>;

export type Cue = keyof typeof CUES;
