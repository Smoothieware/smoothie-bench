// External
import { ref } from 'vue';
import type { Ref } from 'vue';

// Ours
import type { Item, MachineSummary, WorkshopCommand } from '@shared-types/generated';
import type { Services } from '../services';
import type { ServiceError } from '../services/result';
import { design_family, waiting_designs } from './designs';

/** "Your designs" in the shop: what is waiting, and sending one to a bench. */
export function use_design_delivery(
    services: Services,
    items: Readonly<Ref<readonly Item[]>>,
    problem: Ref<ServiceError | null>,
    describe: (error: ServiceError) => ServiceError,
    send: (commands: WorkshopCommand[]) => Promise<{ is_ok: boolean; changed: string[] }>,
) {
    const designs = ref<MachineSummary[]>([]);
    function refuse(message: string): false {
        problem.value = describe({ code: 'workshop.no_process', message, is_retryable: false });
        return false;
    }
    /** Reads the machines designed in the wizard that are not in the workshop yet. */
    async function load_designs(): Promise<void> {
        const listed = await services.definitions.list();
        if (!listed.is_ok) { problem.value = describe(listed.error); return; }
        designs.value = waiting_designs(listed.value.items, items.value);
    }
    /** Sends a wizard design to a bench in a parcel. */
    async function order_design(machine_id: string): Promise<string[] | false> {
        const design = designs.value.find(candidate => candidate.id === machine_id);
        if (design === undefined) return false;
        const size = await services.definitions.footprint(machine_id);
        if (!size.is_ok) { problem.value = describe(size.error); return false; }
        const family = design_family(design.family_tags);
        if (family === null) return refuse(`${design.name} declares no milling, printing, laser, plotting or pick and place process, so the workshop cannot tell what it is.`);
        const sent = await send([{ order_design: { machine_id, name: design.name, family, footprint_mm: size.value.size_mm, slot_id: null } }]);
        await load_designs();
        return sent.is_ok && sent.changed;
    }
    return { designs, load_designs, order_design };
}
