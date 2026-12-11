/** What the editor of each device kind shows: one table per kind (and per variant), rendered by `DeviceField`. */

/** One setting of a device, at `path` inside the device's entry. */
export interface DeviceField {
    label: string;
    path: string;
    input: 'number' | 'optional_number' | 'text' | 'pin' | 'optional_pin' | 'flag' | 'enum' | 'link' | 'device' | 'material' | 'vector' | 'mount';
    /** Which peripherals a `device` field offers. */
    of?: 'heater' | 'spindle';
    unit?: string;
    /** Choices of an `enum`. */
    options?: Record<string, { label: string }>;
    /** What a `pin` must be able to do. */
    need?: 'any' | 'pwm' | 'adc';
}

/** A choice that changes which fields exist: the member's shape depends on it. */
export interface DeviceVariant {
    label: string;
    member: string;
    choices: Record<string, { label: string; create: () => unknown; fields: DeviceField[] }>;
}

/** A number field. */
function number(label: string, path: string, unit = ''): DeviceField {
    return { label, path, input: 'number', ...(unit ? { unit } : {}) };
}

/** A pin field. */
function pin(label: string, path: string, need: 'any' | 'pwm' | 'adc' = 'any', is_optional = false): DeviceField {
    return { label, path, need, input: is_optional ? 'optional_pin' : 'pin' };
}

const NAME: DeviceField = { label: 'Name', path: 'name', input: 'text' };
const MOUNT: DeviceField = { label: 'Tool mount', path: 'tool_mount', input: 'mount' };
const LINK: DeviceField = { label: 'Drawn on part', path: 'attached_to', input: 'link' };

/** Words for a list of stored values. */
function choices(values: Record<string, string>): Record<string, { label: string }> {
    return Object.fromEntries(Object.entries(values).map(([value, label]) => [value, { label }]));
}

export const DEVICE_FIELDS = {
    spindle: [
        NAME, pin('Enable pin', 'enable_pin', 'any', true), pin('Direction pin', 'direction_pin', 'any', true),
        number('Minimum speed', 'min_rpm', 'rpm'), number('Maximum speed', 'max_rpm', 'rpm'),
        number('Spin-up and spin-down time constant', 'spin_up_time_constant_ms', 'ms'),
        { label: 'Power', path: 'power_watts', input: 'optional_number', unit: 'W' }, MOUNT, LINK,
    ],
    laser: [
        NAME, pin('Enable pin', 'enable_pin', 'any', true), number('Maximum power', 'max_power_w', 'W'),
        number('Spot diameter', 'spot_diameter_mm', 'mm'), number('Wavelength', 'wavelength_nm', 'nm'),
        { label: 'Focus distance', path: 'focus_distance_mm', input: 'optional_number', unit: 'mm' },
        pin('Safety interlock pin', 'safety_interlock', 'any', true),
        { label: 'Pieces cut free', path: 'fall_policy', input: 'enum', options: choices({ keep: 'Stay in place', remove: 'Fall away' }) }, MOUNT, LINK,
    ],
    extruder: [
        NAME, number('Filament diameter', 'filament_diameter_mm', 'mm'), number('Nozzle diameter', 'nozzle_diameter_mm', 'mm'),
        { label: 'Heater', path: 'hotend', input: 'device', of: 'heater' }, number('No extrusion below', 'min_extrusion_temp_c', '°C'),
        number('Spool length', 'spool/length_mm', 'mm'), { label: 'Spool material', path: 'spool/material', input: 'material' },
        number('Filament density', 'spool/density_g_cm3', 'g/cm³'),
        number('Retraction counted from', 'retraction_detection_mm', 'mm'), LINK,
    ],
    heater: [
        NAME,
        { label: 'Kind', path: 'kind', input: 'enum', options: choices({ hotend: 'Hot end', bed: 'Bed', chamber: 'Chamber', other: 'Other' }) },
        { label: 'Name in config.ini [temperature control]', path: 'config_name', input: 'text' },
        { label: 'Letter in M105', path: 'designator', input: 'text' },
        pin('Heater pin', 'heater_pin', 'pwm'), pin('Sensor pin', 'sensor_channel', 'adc'), number('Maximum temperature', 'max_temp_c', '°C'),
        { label: 'Heater on when the pin is high', path: 'thermal/active_level', input: 'flag' },
        number('Ambient temperature', 'thermal/ambient_c', '°C'), number('Initial temperature', 'thermal/initial_c', '°C'),
        number('Time constant', 'thermal/time_constant_seconds', 's'), number('Rise at full power', 'thermal/full_power_rise_c', '°C'),
        number('Thermistor reference resistance', 'thermal/reference_ohms', 'Ω'), number('Reference temperature', 'thermal/reference_c', '°C'),
        number('Beta', 'thermal/beta_kelvin', 'K'), number('Parallel resistor', 'thermal/parallel_ohms', 'Ω'),
        number('Pull-up resistor', 'thermal/pullup_ohms', 'Ω'),
        { label: 'Sensor lag', path: 'thermal/sensor_lag_seconds', input: 'optional_number', unit: 's' },
        { label: 'Heater fault', path: 'thermal/heater_fault', input: 'enum', options: choices({ normal: 'None', disconnected: 'Disconnected', stuck_on: 'Stuck on' }) },
        { label: 'Sensor fault', path: 'thermal/sensor_fault', input: 'enum', options: choices({ normal: 'None', disconnected: 'Disconnected', shorted: 'Shorted', frozen: 'Frozen' }) },
        LINK,
    ],
    fan: [NAME, pin('PWM pin', 'pwm_pin', 'pwm'), number('Maximum speed', 'max_rpm', 'rpm'), LINK],
    tool_changer: [
        NAME,
        { label: 'Kind', path: 'kind', input: 'enum', options: choices({ manual_pause: 'Manual (the machine pauses)', rack_linear: 'Linear rack', drawer: 'Drawer', carousel: 'Carousel', turret: 'Turret' }) },
        { label: 'Spindle it serves', path: 'spindle', input: 'device', of: 'spindle' },
        { label: 'A change is detected from', path: 'sequence_hint', input: 'enum', options: choices({ tool_change_record: 'The firmware tool change', drawbar_cycle: 'The drawbar cycle' }) },
        pin('Drawbar pin', 'drawbar_pin', 'any', true), pin('Tool-present input pin', 'tool_present_input', 'any', true), LINK,
    ],
    gripper: [
        NAME, pin('Vacuum pin', 'vacuum_pin', 'any', true), pin('Valve pin', 'valve_pin', 'any', true),
        number('Nozzle diameter', 'nozzle_diameter_mm', 'mm'), number('Heaviest part', 'max_part_mass_g', 'g'),
        number('Placement tolerance', 'place_tolerance_mm', 'mm'), number('Highest drop', 'max_drop_mm', 'mm'), number('Rotation tolerance', 'place_yaw_tolerance_deg', '°'), MOUNT, LINK,
    ],
    feeder: [
        NAME, { label: 'Kind', path: 'kind', input: 'enum', options: choices({ tape: 'Tape', tray: 'Tray' }) },
        { label: 'Pick position', path: 'pick_position_mm', input: 'vector', unit: 'mm' }, number('Parts loaded', 'part_count'),
        pin('Advance pin', 'advance_pin', 'any', true), number('Advance time', 'advance_s', 's'), LINK,
    ],
    relay: [
        NAME, pin('Output pin', 'output_pin'),
        { label: 'Switches', path: 'purpose', input: 'enum', options: choices({ coolant: 'Coolant', vacuum_pump: 'Vacuum pump', dust_collector: 'Dust collector', lights: 'Lights', pen_solenoid: 'Pen solenoid', other: 'Something else' }) },
        LINK,
    ],
    servo: [
        NAME, pin('PWM pin', 'pwm_pin', 'pwm'),
        { label: 'Moves', path: 'purpose', input: 'enum', options: choices({ pen_lift: 'Pen lift', probe_deploy: 'Probe deploy', other: 'Something else' }) },
        LINK,
    ],
    camera: [
        NAME, { label: 'Enabled', path: 'enabled', input: 'flag' },
        number('Image width', 'image/width', 'pixels, 16 to 4096'), number('Image height', 'image/height', 'pixels, 16 to 4096'),
        number('Colour MSAA samples', 'image/msaa'), number('Supersampling scale', 'image/supersample'),
        { label: 'Colour space', path: 'image/color_space', input: 'enum', options: choices({ srgb: 'sRGB', linear: 'Linear' }) },
    ],
    fixture: [
        { label: 'Kind', path: 'kind', input: 'enum', options: choices({ table: 'Table', vise: 'Vise', fixture: 'Fixture', chuck: 'Chuck', tilt_table: 'Tilting table', vacuum_bed: 'Vacuum bed', pallet: 'Pallet' }) },
        { label: 'Carried by part', path: 'attached_to', input: 'link' },
        { label: 'Conductive', path: 'conductive', input: 'flag' },
        { label: 'Position on that part', path: 'mount_offset/translation', input: 'vector', unit: 'mm' },
        { label: 'Rotation', path: 'mount_offset/rotation_euler_deg', input: 'vector', unit: '°' },
    ],
    probe: [
        { label: 'Held by (tool mount or part)', path: 'attached_to', input: 'text' },
        number('Trigger travel', 'trigger_travel_mm', 'mm'), pin('Deploy pin', 'deploy_pin', 'any', true),
        number('Repeatability, synthetic noise (σ)', 'repeatability_mm', 'mm'), number('Overtravel', 'overtravel_mm', 'mm'),
        number('Debounce', 'debounce_us', 'µs'),
    ],
} satisfies Record<string, DeviceField[]>;

export const DEVICE_VARIANTS: Partial<Record<keyof typeof DEVICE_FIELDS, DeviceVariant[]>> = {
    spindle: [{
        label: 'Speed control', member: 'speed_source', choices: {
            pwm: {
                label: 'PWM duty', create: () => ({ pwm: { pin: '', rpm_at_full_duty: 24000, min_duty: 0, curve: 'linear' } }),
                fields: [pin('Speed PWM pin', 'speed_source/pwm/pin', 'pwm'), number('Speed at full duty', 'speed_source/pwm/rpm_at_full_duty', 'rpm'), number('Smallest duty that turns', 'speed_source/pwm/min_duty')],
            },
            named_value: {
                label: 'Firmware value', create: () => ({ named_value: { key: 'spindle' } }),
                fields: [{ label: 'Value name', path: 'speed_source/named_value/key', input: 'text' }],
            },
            fixed: { label: 'Fixed speed', create: () => ({ fixed: { rpm: 24000 } }), fields: [number('Speed', 'speed_source/fixed/rpm', 'rpm')] },
        },
    }],
    laser: [{
        label: 'Power control', member: 'power_source', choices: {
            pwm: {
                label: 'PWM duty', create: () => ({ pwm: { pin: '', frequency_hz_hint: null } }),
                fields: [pin('Power PWM pin', 'power_source/pwm/pin', 'pwm'), { label: 'PWM frequency', path: 'power_source/pwm/frequency_hz_hint', input: 'optional_number', unit: 'Hz' }],
            },
            named_value: {
                label: 'Firmware value', create: () => ({ named_value: { key: 'laser' } }),
                fields: [{ label: 'Value name', path: 'power_source/named_value/key', input: 'text' }],
            },
        },
    }],
    fixture: [{
        label: 'Shape', member: 'footprint', choices: {
            box: { label: 'Box', create: () => ({ box: { size: [100, 100, 20] } }), fields: [{ label: 'Size', path: 'footprint/box/size', input: 'vector', unit: 'mm' }] },
            cylinder: { label: 'Cylinder', create: () => ({ cylinder: { radius: 20, height: 20 } }), fields: [number('Radius', 'footprint/cylinder/radius', 'mm'), number('Height', 'footprint/cylinder/height', 'mm')] },
            sphere: { label: 'Sphere', create: () => ({ sphere: { radius: 10 } }), fields: [number('Radius', 'footprint/sphere/radius', 'mm')] },
            capsule: { label: 'Capsule', create: () => ({ capsule: { radius: 10, height: 20 } }), fields: [number('Radius', 'footprint/capsule/radius', 'mm'), number('Height', 'footprint/capsule/height', 'mm')] },
            mesh_file: { label: 'Mesh file', create: () => ({ mesh_file: { path: '', scale: 1 } }), fields: [{ label: 'File path', path: 'footprint/mesh_file/path', input: 'text' }, number('Scale', 'footprint/mesh_file/scale')] },
        },
    }],
    probe: [
        {
            label: 'Sensing', member: 'kind', choices: {
                mechanical: { label: 'Mechanical', create: () => 'mechanical', fields: [] },
                conductive: { label: 'Conductive', create: () => 'conductive', fields: [] },
                tool_setter: { label: 'Tool setter', create: () => 'tool_setter', fields: [{ label: 'Tool length gauge offset', path: 'tool_length_gauge_offset_mm', input: 'optional_number', unit: 'mm' }] },
                optical: { label: 'Optical', create: () => ({ optical: { threshold_mm: 1 } }), fields: [number('Triggers within', 'kind/optical/threshold_mm', 'mm')] },
                inductive: { label: 'Inductive', create: () => ({ inductive: { threshold_mm: 2 } }), fields: [number('Triggers within', 'kind/inductive/threshold_mm', 'mm')] },
            },
        },
        {
            label: 'Tip shape', member: 'tip', choices: {
                sphere: { label: 'Ball', create: () => ({ sphere: { radius: 1 } }), fields: [number('Ball radius', 'tip/sphere/radius', 'mm')] },
                cylinder: { label: 'Cylinder', create: () => ({ cylinder: { radius: 1, height: 10 } }), fields: [number('Radius', 'tip/cylinder/radius', 'mm'), number('Height', 'tip/cylinder/height', 'mm')] },
                point: { label: 'Point', create: () => 'point', fields: [] },
            },
        },
    ],
};

/** Which choice a stored variant member is. */
export function choice_of(value: unknown): string {
    if (typeof value === 'string') return value;
    return typeof value === 'object' && value !== null ? Object.keys(value)[0] ?? '' : '';
}
