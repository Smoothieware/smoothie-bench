// Ours
import type { DesignRequest, DesignWiring } from '@shared-types/generated';
import type { Services } from '../services';

/** Quotes one CSV field when it holds a separator, a quote or a line break. */
function field(value: string): string {
    return /[",\n]/.test(value) ? `"${value.replaceAll('"', '""')}"` : value;
}

/** Joins rows into CSV text. */
function csv(rows: string[][]): string {
    return rows.map(row => row.map(field).join(',')).join('\n') + '\n';
}

/** One line per device signal and the board pin it uses. */
export function wiring_csv(wiring: DesignWiring): string {
    const rows = Object.entries(wiring.pin_assignments).sort(([a], [b]) => a.localeCompare(b));
    return csv([['signal', 'pin'], ...rows.map(([signal, pin]) => [signal, pin ?? ''])]);
}

/** The catalogue parts the design chose: frame, tools, axis drives, guides, motors and accessories. */
export function parts_csv(request: DesignRequest, name: (catalogue_id: string) => string): string {
    const design = request.design;
    const row = (group: string, item: string, id: string, quantity = 1): string[] => [group, item, id, name(id), String(quantity)];
    const rows: string[][] = [['group', 'item', 'catalogue_id', 'name', 'quantity']];
    if (design.architecture !== null) rows.push(row('frame', 'architecture', design.architecture.catalogue_id));
    for (const tool of design.tools) rows.push(row('tool', tool.tool_instance_id, tool.catalogue_id));
    for (const axis of design.axes) {
        rows.push(row('axis', `${axis.axis_group} drive`, axis.drive.catalogue_id));
        rows.push(row('axis', `${axis.axis_group} guide`, axis.guide.catalogue_id));
        rows.push(row('axis', `${axis.axis_group} motor`, axis.motor.catalogue_id, axis.motor_count));
    }
    for (const item of design.accessories) rows.push(row('accessory', item.instance_id, item.catalogue_id));
    return csv(rows);
}

/** Saves text as a file through the browser. */
export function download_text(filename: string, text: string): void {
    const url = URL.createObjectURL(new Blob([text], { type: 'text/csv' }));
    const link = document.createElement('a');
    link.href = url;
    link.download = filename;
    link.click();
    URL.revokeObjectURL(url);
}

/** Copies the new machine into the user's templates; answers the message to show when that is refused. */
export async function save_template(services: Services, machine_id: string, name: string | undefined): Promise<string | null> {
    const saved = await services.transfer.save_as_template({ machine_id, template_id: `user_${machine_id}`, name: name ?? machine_id, tags: ['wizard'] });
    return saved.is_ok ? null : `Machine saved, but not the template: ${saved.error.message}`;
}
