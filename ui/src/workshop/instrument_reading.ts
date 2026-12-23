// Ours
import type { Item } from '@shared-types/generated';
import { is_inspect_instrument } from '../three/workshop/tool_rail';
import type { Instrument } from '../three/workshop/tool_rail';
import type { use_machine_fitting } from './use_machine_fitting';

type Fitting = ReturnType<typeof use_machine_fitting>;

/** An instrument used on a machine: the same reading the card's buttons give, as one sentence. */
export async function instrument_reading(
    fitting: Pick<Fitting, 'check_height' | 'measure' | 'read_temperature' | 'remove_print' | 'height_reading'>,
    tool: Instrument, machine: Item,
): Promise<string | null> {
    // A refusal is already the note under the room; only a value read needs saying out loud.
    if (tool === 'spatula') { await fitting.remove_print(machine); return null; }
    if (tool === 'brush' || is_inspect_instrument(tool)) return null;
    await { height: fitting.check_height, calipers: fitting.measure, thermometer: fitting.read_temperature }[tool](machine);
    return fitting.height_reading.value?.item_id === machine.item_id ? fitting.height_reading.value.text : null;
}
