<template>
  <main class="workshop" data-testid="workshop-page" tabindex="-1">
    <canvas ref="canvas" class="workshop__canvas" aria-label="The workshop" data-testid="workshop-canvas" />

    <nav v-show="is_hud_shown" class="workshop__hud" aria-label="Workshop navigation">
      <Button size="small" text :disabled="level === 'overview'" aria-label="Back" data-testid="workshop-back" @click="go_up"><IconArrowBackUp :size="16" /> Back</Button>
      <Button size="small" text :disabled="bench_index === 0" aria-label="Previous bench" data-testid="workshop-prev" @click="go_to(bench_index - 1)"><IconChevronLeft :size="16" /></Button>
      <Button size="small" text aria-label="Whole row" title="Whole row: see every bench (M with nothing selected)" :aria-pressed="level === 'row'" data-testid="workshop-row" @click="show(bench_index, 'row')"><IconMap :size="16" /></Button>
      <Button size="small" text aria-label="Reset view" title="Reset view" data-testid="workshop-reset-view" @click="reset_view"><IconFocus2 :size="16" /></Button>
      <span class="workshop__focus" data-testid="workshop-focus" title="Drag sideways to move this bench along the row" @pointerdown="start_bench_drag" @pointerup="end_bench_drag">{{ focus_label }}{{ is_grid_on ? ' (grid 50 mm)' : '' }}</span>
      <BenchName :slot_id="store.workshop?.slots[bench_index]?.slot_id ?? null" />
      <Button size="small" text :disabled="bench_index >= bench_count - 1" aria-label="Next bench" data-testid="workshop-next" @click="go_to(bench_index + 1)"><IconChevronRight :size="16" /></Button>
      <template v-if="level === 'drawers'">
        <Button v-for="n in drawer_count" :key="n" size="small" :text="open_drawer_index !== n - 1" :label="`Drawer ${n}`" :aria-pressed="open_drawer_index === n - 1" :data-testid="`workshop-drawer-${n}`" @click="pull_drawer(n - 1)" />
      <Button size="small" text aria-label="Tidy the open drawer" title="Tidy the open drawer: pack what is in it row by row" data-testid="workshop-tidy-drawer" @click="tidy_drawer"><IconLayoutGrid :size="16" /></Button>
      </template>
      <Button v-if="sealed_parcels.length > 0" size="small" :aria-label="`Open parcels (${sealed_parcels.length})`" :title="`Open parcels (${sealed_parcels.length})`" data-testid="workshop-parcels" @click="parcel_id = sealed_parcels[0]?.item_id ?? null"><IconPackage :size="16" /> {{ sealed_parcels.length }}</Button>
      <Button v-if="has_loose_things" size="small" text aria-label="Put away" title="Put away: hang or file the loose things on this bench" data-testid="workshop-put-away" @click="put_away"><IconArchive :size="16" /></Button>
      <Button v-if="powered_count > 0" size="small" severity="danger" label="Stop all machines" title="Halts every switched-on machine (Ctrl+X); a software halt" data-testid="workshop-stop-all" @click="halt_all" />
      <Button size="small" text aria-label="Add a bench on the left" data-testid="workshop-add-left" @click="add_bench('left')"><IconPlus :size="16" /> Bench left</Button>
      <Button size="small" text :disabled="bench_index === 0" aria-label="Move this bench to the left" data-testid="workshop-bench-left" title="Move this bench to the left" @click="move_bench('left')"><IconArrowBarToLeft :size="16" /></Button>
      <Button size="small" text :disabled="bench_index >= bench_count - 1" aria-label="Move this bench to the right" data-testid="workshop-bench-right" title="Move this bench to the right" @click="move_bench('right')"><IconArrowBarToRight :size="16" /></Button>
      <Button size="small" text aria-label="Add a bench on the right" data-testid="workshop-add-right" @click="add_bench('right')"><IconPlus :size="16" /> Bench right</Button>
      <Button size="small" text aria-label="Undo" data-testid="workshop-undo" @click="store.undo()"><IconArrowBackUp :size="16" /> Undo</Button>
      <Button size="small" text aria-label="Redo" data-testid="workshop-redo" @click="store.redo()"><IconArrowForwardUp :size="16" /> Redo</Button>
      <Button v-if="sealed_parcels.length > 1" size="small" text :label="`Open all parcels (${sealed_parcels.length})`" data-testid="open-all-parcels" @click="open_all" />
      <Button size="small" text aria-label="Trash" :aria-expanded="is_trash_open" data-testid="workshop-trash-toggle" @click="is_trash_open = !is_trash_open"><IconTrash :size="16" /> Trash<span v-if="trashed.length > 0"> ({{ trashed.length }})</span></Button>
      <Button size="small" text aria-label="Keyboard shortcuts" title="Keyboard shortcuts" :aria-expanded="is_help_open" data-testid="workshop-help-toggle" @click="is_help_open = !is_help_open"><IconKeyboard :size="16" /></Button>
      <Button size="small" text aria-label="Settings" title="Settings" :aria-expanded="is_settings_open" data-testid="workshop-settings-toggle" @click="is_settings_open = !is_settings_open"><IconSettings :size="16" /></Button>
    </nav>

    <p v-if="moving !== null" class="workshop__problem" role="status" data-testid="workshop-moving">Moving: arrows (Shift for fine steps), Enter to keep, Esc to put back.</p>
    <p v-if="halt_note !== null" class="workshop__problem" role="status" data-testid="workshop-halt-note" @click="halt_note = null">{{ halt_note }}</p>
    <p v-if="store.problem !== null" class="workshop__problem" role="alert" data-testid="workshop-problem">{{ store.problem.message }}</p>

    <aside v-if="selected !== null" class="workshop__item" data-testid="workshop-item-panel">
      <strong>{{ selected.name }}</strong>
      <small>{{ selected.catalogue_id }}</small>
      <label class="workshop__link">Name <input :value="selected.name" maxlength="80" data-testid="item-rename" @change="rename_selected(($event.target as HTMLInputElement).value)"></label>
      <template v-if="is_machine(selected)">
        <Button size="small" :label="selected.state.powered ? 'Switch off' : 'Switch on'" data-testid="item-power" :disabled="is_switching" @click="toggle_power(selected)" />
        <router-link v-if="selected_session !== null" :to="{ name: 'simulation', params: { session_id: selected_session } }" data-testid="item-machine-view">Open the machine view</router-link>
      </template>
      <Button v-if="is_computer(selected)" size="small" label="Use this computer" data-testid="item-use" @click="use_computer(selected)" />
      <WebcamView v-if="selected.catalogue_id === 'webcam_stand'" :key="selected.item_id" :device="selected" />
      <StopDevice v-if="selected.catalogue_id === 'estop_box' || selected.catalogue_id === 'foot_pedal_hold' || is_power_strip(selected)" :key="selected.item_id" :device="selected" />
      <CardDevice v-if="/_(usb_stick|sd_card)$/.test(selected.catalogue_id)" :key="selected.item_id" />
      <p v-if="selected.catalogue_id === 'coolant_gear_flood_coolant_tank_and_pump'">Coolant: {{ selected.state.remaining ?? 0 }} % <Button size="small" label="Fill with concentrate" data-testid="fill-coolant" @click="store.send([{ fill_coolant: { item_id: selected.item_id } }])" /></p>
      <StandPanel v-if="selected_stand !== null" :stand="selected_stand.stand" :disabled="selected.state.powered" @edit="edit => store.send([{ edit_stand: { slot_id: selected_stand!.slot_id, ...edit } }])" />
      <label v-if="fits_machine(selected) && host_choices.length > 0" class="workshop__link">Put on a machine
        <select aria-label="Put on a machine" data-testid="put-on-machine" :value="''" @change="put_on_machine(selected, ($event.target as HTMLSelectElement).value)">
          <option value="">Choose…</option>
          <option v-for="machine in host_choices" :key="machine.item_id" :value="machine.item_id">{{ machine.name }}</option>
        </select>
      </label>
      <p v-if="selected.state.warning" class="workshop__warning" role="status" data-testid="item-warning">{{ selected.state.warning }}</p>
      <p v-if="selected.kind === 'consumable' && selected.state.remaining !== null" data-testid="item-remaining">{{ remaining_label(store.catalogue.find(entry => entry.id === selected?.catalogue_id), selected.state.remaining) }}</p>
      <MachineWorkPanel v-if="is_machine(selected)" :is_printer="store.is_printer(selected)" @remove_print="remove_print(selected)" :is_plotter="store.is_plotter(selected)" @save_drawing="save_drawing(selected)" @save_shape="save_shape(selected)" :contents="work_contents(selected)" :needs_hold="/mill|router|spindle/.test(selected.catalogue_id)" :note="work_note" :can_check="selected.state.powered" :height="height_reading?.item_id === selected.item_id ? height_reading.text : null" @check_height="check_height(selected)" @measure="measure(selected)" @temperature="read_temperature(selected)" :has_thermometer="store.is_printer(selected) && store.items.some(item => item.location !== 'trash' && item.catalogue_id.includes('thermometer'))" :has_calipers="store.items.some(item => item.location !== 'trash' && item.catalogue_id.includes('caliper'))" @hold="set_hold" @tighten="(item_id, tight) => store.send([{ set_tight: { item_id, tight } }])" @take_off="take_off" @place="adjust_stock" />
      <Button v-if="is_pendant(selected)" size="small" label="Use the pendant" data-testid="item-use-pendant" @click="open_pendant(selected)" />
      <label v-if="is_pendant(selected) || is_computer(selected)" class="workshop__link">Controls
        <select :value="link_choice" aria-label="Machine this device controls" data-testid="item-link" @change="choose_link(($event.target as HTMLSelectElement).value)">
          <option value="nearest">The nearest machine</option>
          <option v-for="machine in machine_choices" :key="machine.item_id" :value="machine.item_id">{{ machine.name }}</option>
        </select>
      </label>
      <Button size="small" severity="secondary" label="Put in the trash" data-testid="item-delete" @click="delete_selected" />
      <Button size="small" text label="Close" @click="selected_id = null" />
    </aside>

    <ItemMenu v-if="menu !== null && menu_item !== null" :name="menu_item.name" :x="menu.x" :y="menu.y" :abilities="abilities_of(menu_item, store.catalogue)" @act="action => item_do(menu!.item_id, action, menu!)" @close="menu = null" />
    <GroupBar :count="group.size" @put_away="group_command(item_id => ({ put_away: { item_id } }))" @remove="group_command(item_id => ({ delete_item: { item_id } }))" @clear="group = new Set()" />
    <HudStrip v-show="is_hud_shown" :bench_index="bench_index" @go="index => go_to(index)" @locate="locate" @inventory="is_inventory_open = !is_inventory_open" @photo="save_photo" />
    <ItemRing v-if="ring !== null && ring_item !== null && !is_computer_open && parcel_id === null" :name="ring_item.name" :state="ring_item.state.powered ? '(on)' : ''" :x="ring.x" :y="ring.y" :can_move="abilities_of(ring_item, store.catalogue).can_move" :can_turn="abilities_of(ring_item, store.catalogue).can_turn" @act="action => item_do(ring!.item_id, action, ring!)" @pointerenter="item_ring.keep" @pointerleave="item_ring.release" />
    <TrashPanel v-if="is_trash_open" :items="trashed" @restore="item_id => store.send([{ restore_item: { item_id } }])" @close="is_trash_open = false" />
    <SettingsPanel v-if="is_settings_open && store.settings !== null" :settings="store.settings" @change="(key, value) => store.change_setting(key, value)" @close="is_settings_open = false" />
    <KeyHelpPanel v-if="is_help_open" />
    <aside v-if="is_inventory_open && store.workshop !== null" class="workshop__inventory" aria-label="Inventory" data-testid="workshop-inventory">
      <InventoryApp :items="store.items" :workshop="store.workshop" @locate="id => { is_inventory_open = false; locate(id); }" />
    </aside>
    <FirstSteps v-if="store.settings !== null" :steps="steps" :hidden="store.settings.steps_hidden" @hide="store.change_setting('steps_hidden', true)" />

    <ComputerScreen v-if="is_computer_open" :has_control="store.has_ordered_machine" @close="is_computer_open = false">
      <template #browser><ShopPanel :entries="store.catalogue" :basket="store.basket" :wishlist="store.wishlist" @order="order" @add="id => store.add_to_basket(id)" @set_quantity="(id, quantity) => store.set_basket_quantity(id, quantity)" @checkout="checkout" @wish="id => store.toggle_wish(id)" :orders="store.workshop?.orders ?? []" :owned_machines="owned_machine_ids" :benches="delivery_benches" :designs="store.designs" @load_designs="store.load_designs" @order_design="order_design" /></template>
      <template #control><ControlApp :board="control_board" /></template>
      <template #camera><CameraApp :items="store.items" /></template>
      <template #inventory><InventoryApp :items="store.items" :workshop="store.workshop" @locate="locate" /></template>
    </ComputerScreen>
    <PendantPanel v-if="pendant_item !== null" :name="pendant_item.name" :item_id="pendant_item.item_id" :machine_name="pendant_machine?.name ?? null" :board="pendant_board" @close="pendant_id = null" />
    <UnboxOverlay v-if="parcel_id !== null" :catalogue_id="parcel_catalogue_id" @opened="open_parcel" @close="parcel_id = null" />
  </main>
</template>

<script setup lang="ts">
// External
import { IconArchive, IconLayoutGrid, IconArrowBarToLeft, IconArrowBarToRight, IconArrowBackUp, IconArrowForwardUp, IconChevronLeft, IconChevronRight, IconFocus2, IconMap, IconKeyboard, IconPackage, IconPlus, IconSettings, IconTrash } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, onBeforeUnmount, onMounted, ref, watch, nextTick } from 'vue';

// Ours
import type { WorkshopCommand, BoardView, Item, Location } from '@shared-types/generated';
import CameraApp from '../components/workshop/CameraApp.vue';
import ComputerScreen from '../components/workshop/ComputerScreen.vue';
import ControlApp from '../components/workshop/ControlApp.vue';
import FirstSteps from '../components/workshop/FirstSteps.vue';
import ItemMenu from '../components/workshop/ItemMenu.vue';
import ItemRing from '../components/workshop/ItemRing.vue';
import KeyHelpPanel from '../components/workshop/KeyHelpPanel.vue';
import TrashPanel from '../components/workshop/TrashPanel.vue';
import SettingsPanel from '../components/workshop/SettingsPanel.vue';
import InventoryApp from '../components/workshop/InventoryApp.vue';
import ShopPanel from '../components/workshop/ShopPanel.vue';
import MachineWorkPanel from '../components/workshop/MachineWorkPanel.vue';
import StandPanel from '../components/workshop/StandPanel.vue';
import StopDevice from '../components/workshop/StopDevice.vue';
import CardDevice from '../components/workshop/CardDevice.vue';
import WebcamView from '../components/workshop/WebcamView.vue';
import { is_power_strip } from '../workshop/stop_all';
import BenchName from '../components/workshop/BenchName.vue';
import { remaining_label } from '../workshop/remaining_label';
import { skip_unboxing } from '../workshop/unboxing_preference';
import GroupBar from '../components/workshop/GroupBar.vue';
import HudStrip from '../components/workshop/HudStrip.vue';
import PendantPanel from '../components/workshop/PendantPanel.vue';
import UnboxOverlay from '../components/workshop/UnboxOverlay.vue';
import { cables, machines, resolve_link } from '../workshop/links';
import { belongs_to_control, cycle, room_action } from '../workshop/keyboard';
import { use_machine_fitting } from '../workshop/use_machine_fitting';
import { focus_for } from '../workshop/inventory';
import { first_steps } from '../workshop/first_steps';
import { SoundPlayer, browser_audio } from '../workshop/sound';
import { daylight_mode } from '../workshop/daylight_preference';
import { use_services } from '../services';
import { use_bench_drag } from '../workshop/use_bench_drag';
import { use_keyboard_move } from '../workshop/use_keyboard_move';
import { apply_interface_scale } from '../workshop/interface_scale';
import { abilities_of, command_of, yaw_of } from '../workshop/item_actions';
import type { ItemAction } from '../workshop/item_actions';
import { use_item_ring } from '../workshop/use_item_ring';
import { follow_moves } from '../workshop/group_move';
import { powered_boards, stop_all } from '../workshop/stop_all';
import { use_workshop_store } from '../stores/workshop';
import { level_above } from '../three/workshop/camera_levels';
import { WorkshopScene } from '../three/workshop/WorkshopScene';
import type { FocusLevel } from '../workshop/tuning';

/** `/workshop`: the virtual workshop (plan 20). Presentation only; every change is a server-validated command. */
const store = use_workshop_store();
const canvas = ref<HTMLCanvasElement | null>(null);
const level = ref<FocusLevel>('overview');
const bench_index = ref(0);
const selected_id = ref<string | null>(null);
const parcel_id = ref<string | null>(null);
const parcel_catalogue_id = computed(() => store.items.find(item => item.item_id === parcel_id.value)?.catalogue_id ?? 'parcel_small');
const is_computer_open = ref(false);
const is_settings_open = ref(false);
const is_inventory_open = ref(false);
const is_help_open = ref(false);
const sound = new SoundPlayer(browser_audio);
const services = use_services();
const control_board = ref<BoardView | null>(null);
const halt_note = ref<string | null>(null);
const LOST_VIEW = 'The 3D view was lost by the graphics driver; it comes back by itself. Reload the page if it does not.';
const powered_count = computed(() => store.items.filter(item => item.state.powered && is_machine(item)).length);
async function halt_all(): Promise<void> {
    const boards = await services.boards.list();
    halt_note.value = boards.is_ok ? await stop_all(services.board_control, powered_boards(store.items, boards.value.items)) : boards.error.message;
}
function rename_selected(name: string): void {
    if (selected.value !== null && name.trim() !== '') void store.send([{ rename_item: { item_id: selected.value.item_id, name: name.trim() } }]);
}
/** The computer last sat down at; its link decides which machine the control app drives. */
const computer_id = ref<string | null>(null);
const is_trash_open = ref(false);
/** The table under the selected machine, when it stands on its own table. */
const selected_stand = computed(() => {
    const item = selected.value;
    if (item === null || item.location === 'trash' || !('surface' in item.location)) return null;
    const slot = store.workshop?.slots.find(candidate => candidate.slot_id === (item.location as { surface: { slot: string } }).surface.slot);
    return slot !== undefined && typeof slot.kind !== 'string' && 'machine_stand' in slot.kind ? { slot_id: slot.slot_id, stand: slot.kind.machine_stand.stand } : null;
});
const menu = ref<{ item_id: string; x: number; y: number } | null>(null);
const menu_item = computed(() => (menu.value === null ? null : store.workshop?.items[menu.value.item_id] ?? null));
const trashed = computed(() => store.items.filter(item => item.location === 'trash' && item.kind !== 'parcel'));
async function item_do(id: string, action: ItemAction, at: { x: number; y: number }): Promise<void> {
    const item = store.workshop?.items[id];
    menu.value = null;
    // Turning is often repeated, so its controls stay under the pointer.
    if (action !== 'rotate' && action !== 'left') item_ring.drop();
    if (item === undefined) return;
    if (command_of(action, item) !== null) {
        // Built when its turn comes: a second quick turn starts from the confirmed angle.
        await store.send_with(() => { const now = store.workshop?.items[id]; const command = now === undefined ? null : command_of(action, now); return command === null ? null : [command]; });
        return;
    }
    if (action === 'open') { click_item(id); return; }
    selected_id.value = id;
    if (action === 'move') { (document.activeElement as HTMLElement | null)?.blur(); keyboard_move.begin(id); }
    else if (action === 'more') menu.value = { item_id: id, ...at };
    else if (action === 'trash') await delete_selected();
    else if (action === 'rename') { await nextTick(); document.querySelector<HTMLInputElement>('[data-testid=item-rename]')?.select(); }
}
const item_ring = use_item_ring(id => {
    const box = canvas.value?.getBoundingClientRect();
    const at = scene?.screen_position(id);
    return box === undefined || at === undefined || at === null ? null : { x: box.left + at.x, y: box.top + at.y };
});
const { ring } = item_ring;
const ring_item = computed(() => (ring.value === null || menu.value !== null || moving.value !== null ? null : store.workshop?.items[ring.value.item_id] ?? null));
const pendant_id = ref<string | null>(null);
const pendant_machine = ref<Item | null>(null);
const pendant_board = ref<BoardView | null>(null);
const pendant_item = computed(() => (pendant_id.value === null ? null : store.workshop?.items[pendant_id.value] ?? null));
/** The machines a pendant can be pinned to. */
const machine_choices = computed(() => (store.workshop === null ? [] : machines(store.workshop)));
const link_choice = computed(() => {
    const link = store.workshop?.links.find(candidate => candidate.device === selected_id.value);
    return link?.mode === 'pinned' && link.target !== null ? link.target : 'nearest';
});
async function choose_link(value: string): Promise<void> {
    if (selected_id.value === null) return;
    const device = selected_id.value;
    await store.send([{ link_device: { device, target: value === 'nearest' ? null : value, mode: value === 'nearest' ? 'nearest' : 'pinned' } }]);
    await refresh_control_board();
}
let scene: WorkshopScene | null = null;
let daylight_timer = 0;
let resize: ResizeObserver | null = null;

const steps = computed(() => first_steps(store.workshop));
const bench_count = computed(() => store.workshop?.slots.length ?? 0);
const is_grid_on = ref(false);
const focus_label = computed(() => (level.value === 'row' ? `Whole row, ${store.workshop?.slots.length ?? 0} benches` : `${store.workshop?.slots[bench_index.value]?.label ?? 'Workshop'}: ${level.value}`));
/** Items selected together with Shift+click or a box. */
const group = ref<ReadonlySet<string>>(new Set());
const selected = computed<Item | null>(() => (selected_id.value === null || group.value.size > 1 ? null : store.workshop?.items[selected_id.value] ?? null));
const selected_session = computed(() => (selected.value !== null && is_machine(selected.value) ? control_board_session(selected.value) : null));
const control_session = ref<Record<string, string | null>>({});

function control_board_session(item: Item): string | null { return control_session.value[item.item_id] ?? null; }
function is_machine(item: Item): boolean { return typeof item.kind !== 'string' && 'machine' in item.kind; }
function is_computer(item: Item): boolean { return item.kind === 'computer'; }
const { work_note, height_reading, check_height, measure, read_temperature, save_shape, fits_machine, host_choices, work_contents, put_on_machine, take_off, release_tool, save_drawing, remove_print, adjust_stock, set_hold } = use_machine_fitting(store, () => sound.play('drop'));
function is_parcel(item: Item): boolean { return item.kind === 'parcel'; }
function is_pendant(item: Item): boolean { return item.kind === 'pendant'; }

watch(selected_id, id => { scene?.set_selected(id); });
watch(() => store.settings?.sound ?? true, enabled => { sound.enabled = enabled; }, { immediate: true });
watch(() => store.settings?.reduced_motion ?? false, forced => { scene?.set_reduced_motion(forced || window.matchMedia('(prefers-reduced-motion: reduce)').matches); });
watch(() => store.settings?.high_contrast ?? false, value => { scene?.set_high_contrast(value); });
watch(daylight_mode, mode => { scene?.set_daylight(mode); });
watch(() => store.settings?.interface_scale_percent ?? 100, apply_interface_scale);
watch(() => store.problem, problem => { if (problem !== null) sound.play('refuse'); });
watch(is_computer_open, open => { if (open) sound.play('open'); });

function sync_scene(): void { if (scene !== null && store.workshop !== null) scene.sync(store.workshop, store.catalogue, cables(store.workshop, is_wired)); }
function show(next_bench: number, next_level: FocusLevel): void {
    item_ring.drop();
    bench_index.value = next_bench; level.value = next_level; scene?.focus_on(next_bench, next_level);
    open_drawer_index.value = scene?.drawer_open(focused_slot.value?.slot_id ?? '') ?? 0;
}
const open_drawer_index = ref(0);
const focused_slot = computed(() => store.workshop?.slots[bench_index.value]);
const drawer_count = computed(() => {
    const kind = focused_slot.value?.kind;
    return kind !== undefined && 'workbench' in kind ? kind.workbench.drawers.length : 0;
});
function pull_drawer(drawer: number): void {
    const slot = focused_slot.value;
    if (slot === undefined) return;
    scene?.open_drawer(slot.slot_id, drawer);
    open_drawer_index.value = drawer;
}
async function move_bench(side: 'left' | 'right'): Promise<void> {
    const slot = focused_slot.value;
    if (slot === undefined) return;
    const target = bench_index.value + (side === 'left' ? -1 : 1);
    const accepted = await store.send([{ move_slot: { slot_id: slot.slot_id, side } }]);
    if (accepted.is_ok) show(target, level.value);
}
const { start_bench_drag, end_bench_drag } = use_bench_drag(() => bench_index.value, () => bench_count.value, places => void move_bench_by(places));
async function move_bench_by(places: number): Promise<void> {
    const slot = focused_slot.value;
    if (slot === undefined) return;
    const target = bench_index.value + places;
    const side = places < 0 ? 'left' : 'right';
    const accepted = await store.send(Array.from({ length: Math.abs(places) }, () => ({ move_slot: { slot_id: slot.slot_id, side } })));
    if (accepted.is_ok) show(target, level.value);
}
function go_to(index: number): void { show(Math.max(0, Math.min(index, bench_count.value - 1)), level.value); }
function reset_view(): void { scene?.reset_view(); }
const is_hud_shown = ref(true);
function save_photo(): void {
    if (scene === null) return;
    const link = document.createElement('a');
    link.href = scene.photo();
    link.download = 'workshop.png';
    link.click();
}
function go_up(): void { const above = level_above(level.value); if (above !== null) show(bench_index.value, above); }
async function add_bench(side: 'left' | 'right'): Promise<void> {
    await store.add_bench(side);
    if (side === 'left') show(0, level.value);
}

/** Closes the laptop and shows an item: its bench, the right camera level, selected. */
function locate(item_id: string): void {
    const item = store.workshop?.items[item_id];
    if (item === undefined) return;
    const target = focus_for(item.location, store.workshop);
    is_computer_open.value = false;
    selected_id.value = item_id;
    if (target !== null) show(target.bench_index, target.level);
}
async function checkout(slot_id: string | null): Promise<void> {
    const done = await store.checkout(slot_id);
    if (!done.is_ok) return;
    sound.play('order');
    is_computer_open.value = false;
    if (store.settings?.quick_add === true) await open_all();
    show(Math.max(0, (store.workshop?.slots ?? []).findIndex(slot => slot.slot_id === slot_id)), 'overview');
}
/** Sealed parcels that are on a bench or the floor. */
const sealed_parcels = computed(() => store.items.filter(item => item.kind === 'parcel' && item.location !== 'trash'));
/** Whether the bench in view has something on top that a pegboard or drawer would take. */
const has_loose_things = computed(() => store.items.some(item => ['tool', 'consumable', 'stock', 'workholding', 'pendant', 'finished_part'].includes(item.kind as string)
    && typeof item.location !== 'string' && 'surface' in item.location && item.location.surface.slot === focused_slot.value?.slot_id));
async function tidy_drawer(): Promise<void> {
    const slot_id = focused_slot.value?.slot_id;
    if (slot_id === undefined) return;
    const accepted = await store.send([{ arrange_drawer: { slot_id, drawer: open_drawer_index.value } }]);
    if (accepted.is_ok) sound.play('drop');
}
async function put_away(): Promise<void> {
    const slot_id = focused_slot.value?.slot_id;
    if (slot_id === undefined) return;
    const accepted = await store.send([{ sort_into_storage: { slot_id } }]);
    if (accepted.is_ok) sound.play('drop');
}
/** Opens every sealed parcel one after the other (each is its own command, so undo and errors stay per parcel). */
async function open_all(): Promise<void> {
    await store.unpack_all(sealed_parcels.value.map(parcel => parcel.item_id));
}
watch(() => sealed_parcels.value.length, (count, before) => { if (skip_unboxing.value && count > before) void open_all(); });
/** Catalogue ids of the machines in the workshop (for the shop's Fits my machine filter). */
const delivery_benches = computed(() => (store.workshop?.slots ?? []).filter(slot => 'workbench' in slot.kind).map(slot => ({ slot_id: slot.slot_id, label: slot.label })));
const owned_machine_ids = computed(() => store.items.filter(item => item.location !== 'trash' && store.catalogue.some(entry => entry.id === item.catalogue_id && entry.is_machine)).map(item => item.catalogue_id));
async function order(catalogue_id: string): Promise<void> {
    is_computer_open.value = false;
    sound.play('order');
    await store.order(catalogue_id, 1);
    if (store.settings?.quick_add === true) await open_all();
    show(0, 'overview');
}
async function order_design(machine_id: string): Promise<void> {
    if (!await store.order_design(machine_id)) return;
    is_computer_open.value = false;
    sound.play('order');
    if (store.settings?.quick_add === true) await open_all();
    show(0, 'overview');
}
function open_parcel(): void {
    const id = parcel_id.value;
    parcel_id.value = null;
    if (id !== null) void store.unpack(id);
}
/** A second click while a machine is still switching would repeat the first one and be refused. */
const is_switching = ref(false);
async function toggle_power(item: Item): Promise<void> {
    if (is_switching.value) return;
    is_switching.value = true;
    try { await switch_power(item); } finally { is_switching.value = false; }
}
async function switch_power(item: Item): Promise<void> {
    work_note.value = null;
    sound.play(item.state.powered ? 'power_off' : 'power_on');
    const board = await store.set_power(item.item_id, !item.state.powered);
    control_session.value = { ...control_session.value, [item.item_id]: board?.session_id ?? null };
    await refresh_control_board();
    if (store.contents_notes.length > 0) work_note.value = store.contents_notes.join(' ');
}
async function delete_selected(): Promise<void> {
    if (selected_id.value !== null) await store.delete_item(selected_id.value);
    selected_id.value = null;
}

/** The board of a machine when it is switched on, else null. */
async function board_of(machine: Item | null): Promise<BoardView | null> {
    if (machine === null || !machine.state.powered || typeof machine.kind === 'string' || !('machine' in machine.kind)) return null;
    const board_id = machine.kind.machine.board_ids[0];
    if (board_id === undefined) return null;
    const board = await store.find_board(board_id);
    if (board?.session_id !== undefined) control_session.value = { ...control_session.value, [machine.item_id]: board.session_id };
    return board;
}

/** The control app talks to the machine the laptop is linked to: the pinned one, else the nearest along the row. */
async function refresh_control_board(): Promise<void> {
    await store.settled();
    const present = store.items.filter(item => is_computer(item) && item.location !== 'trash');
    const computer = present.find(item => item.item_id === computer_id.value) ?? present[0];
    const machine = computer === undefined || store.workshop === null ? null : resolve_link(store.workshop, computer);
    control_board.value = await board_of(machine);
}

/** Opens the pendant: it controls the machine it is linked to, when that is switched on. */
async function open_pendant(item: Item): Promise<void> {
    // A link chosen a moment ago must be in force before the wheel can move anything.
    await store.settled();
    pendant_id.value = item.item_id;
    await follow_pendant_link();
}

const pendant_target = computed(() => (pendant_item.value === null || store.workshop === null ? null : resolve_link(store.workshop, pendant_item.value)));

/** Points the open pendant at the machine it is linked to now; it has no board while that is being looked up. */
async function follow_pendant_link(): Promise<void> {
    const machine = pendant_target.value;
    pendant_machine.value = machine;
    pendant_board.value = null;
    const board = await board_of(machine);
    if (pendant_target.value?.item_id === machine?.item_id) pendant_board.value = board;
}
watch(() => `${pendant_target.value?.item_id ?? ''}:${pendant_target.value?.state.powered ?? false}`, () => {
    if (pendant_id.value !== null) void follow_pendant_link();
});

function use_computer(item: Item): void {
    computer_id.value = item.item_id;
    is_computer_open.value = true;
    void refresh_control_board();
}

function is_wired(item: Item): boolean {
    return store.catalogue.find(entry => entry.id === item.catalogue_id)?.compat.includes('link:wired') ?? false;
}

/** A refused drop snaps the item back to where it was and the banner above the room says why. */
function choose(item_id: string, is_added: boolean): void {
    if (!is_added) { group.value = new Set(); click_item(item_id); return; }
    const next = new Set(group.value.size === 0 && selected_id.value !== null ? [selected_id.value] : group.value);
    if (next.has(item_id)) next.delete(item_id); else next.add(item_id);
    group.value = next;
    selected_id.value = item_id;
}
watch(group, ids => { scene?.set_group(ids); });
async function group_command(build: (item_id: string) => WorkshopCommand): Promise<void> {
    const ids = [...group.value];
    group.value = new Set();
    selected_id.value = null;
    await store.send(ids.map(build));
}
async function drop(item_id: string, to: Location): Promise<void> {
    if (!await release_tool(item_id)) { sync_scene(); return; }
    const followers = store.workshop === null ? [] : follow_moves(store.workshop.items, item_id, to, group.value);
    const moved = await store.send([{ move_item: { item_id, to } }, ...followers]);
    if (moved.is_ok) sound.play('drop'); else sync_scene();
}
function click_item(item_id: string): void {
    const item = store.workshop?.items[item_id];
    if (item === undefined) return;
    selected_id.value = item_id;
    sound.play('pick');
    if (is_computer(item)) use_computer(item);
    else if (is_pendant(item)) void open_pendant(item);
    else if (is_parcel(item)) { if (store.settings?.skip_unboxing === true) void store.unpack(item_id); else parcel_id.value = item_id; }
    else if (is_machine(item) && item.state.powered) void refresh_control_board();
}

/** Items in reading order: bench by bench, then by name, so N and P walk the room predictably. */
function walkable_ids(): string[] {
    const slots = store.workshop?.slots ?? [];
    const bench_of = (item: Item): number => {
        const location = item.location;
        const slot = location === 'trash' ? null : 'surface' in location ? location.surface.slot : 'wall' in location ? location.wall.slot : 'drawer' in location ? location.drawer.slot : null;
        return slot === null ? 999 : slots.findIndex(candidate => candidate.slot_id === slot);
    };
    return store.visible_items.filter(item => bench_of(item) >= 0 && bench_of(item) < 999)
        .sort((a, b) => bench_of(a) - bench_of(b) || a.name.localeCompare(b.name)).map(item => item.item_id);
}
function select_walk(step: 1 | -1): void {
    const id = cycle(walkable_ids(), selected_id.value, step);
    if (id === null) return;
    selected_id.value = id;
    const item = store.workshop?.items[id];
    const target = item === undefined ? null : focus_for(item.location, store.workshop);
    if (target !== null) show(target.bench_index, target.level);
}
const keyboard_move = use_keyboard_move({
    shift: (item_id, is_up) => store.send([{ shift_area: { item_id, is_up } }]), where: id => store.workshop?.items[id]?.location ?? null, move: (id, to) => store.move_item(id, to) });
const moving = keyboard_move.moving;
async function open_menu_by_key(id: string): Promise<void> {
    const box = canvas.value?.getBoundingClientRect();
    const at = scene?.screen_position(id);
    menu.value = { item_id: id, x: (box?.left ?? 0) + (at?.x ?? 200), y: (box?.top ?? 0) + (at?.y ?? 200) };
    await nextTick();
    document.querySelector<HTMLButtonElement>('[data-testid=menu-open]')?.focus();
}
function turn_selected(item_id: string, degrees: number): void {
    void store.send_with(() => [{ rotate_item: { item_id, yaw_deg: yaw_of(store.workshop?.items[item_id]) + degrees } }]);
}
function on_key(event: KeyboardEvent): void {
    if (event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement) return;
    if (keyboard_move.handle(event)) return;
    if (event.key !== 'Escape' && belongs_to_control(event.key, event.target)) return;
    if (event.key === 'Escape') {
        if (menu.value !== null) menu.value = null;
        else if (is_trash_open.value) is_trash_open.value = false;
        else if (is_inventory_open.value) is_inventory_open.value = false;
        else if (is_help_open.value) is_help_open.value = false;
        else if (is_settings_open.value) is_settings_open.value = false;
        else if (pendant_id.value !== null) pendant_id.value = null;
        else if (parcel_id.value !== null) parcel_id.value = null;
        else if (is_computer_open.value) is_computer_open.value = false;
        else if (group.value.size > 0) group.value = new Set();
        else if (selected_id.value !== null) selected_id.value = null;
        else go_up();
        return;
    }
    if (is_computer_open.value || parcel_id.value !== null || pendant_id.value !== null) return;
    const action = room_action(event);
    if (action === null) return;
    event.preventDefault();
    switch (action.kind) {
        case 'menu': if (selected_id.value !== null) void open_menu_by_key(selected_id.value); break;
        case 'move': if (selected_id.value !== null) keyboard_move.begin(selected_id.value); else show(bench_index.value, 'row'); break;
        case 'next_item': select_walk(1); break;
        case 'previous_item': select_walk(-1); break;
        case 'activate': if (selected_id.value !== null) click_item(selected_id.value); break;
        case 'delete': if (selected_id.value !== null) void delete_selected(); break;
        case 'rotate': if (selected_id.value !== null) turn_selected(selected_id.value, action.degrees); break;
        case 'undo': void store.undo(); break;
        case 'redo': void store.redo(); break;
        case 'settings': is_settings_open.value = !is_settings_open.value; break;
        case 'help': is_help_open.value = !is_help_open.value; break;
        case 'bench': go_to(bench_index.value + action.step); break;
        case 'level': show(bench_index.value, action.level); break;
        case 'back': go_up(); break;
        case 'hud': is_hud_shown.value = !is_hud_shown.value; break;
        case 'grid': is_grid_on.value = scene?.toggle_grid() ?? false; break;
        case 'inventory': is_inventory_open.value = !is_inventory_open.value; break;
    }
}
watch(() => [store.workshop, store.catalogue], sync_scene);
// A removed bench must not stay in view.
watch(bench_count, count => { if (count > 0 && bench_index.value >= count) show(count - 1, level.value); });

onMounted(async () => {
    window.addEventListener('keydown', on_key);
    await store.load();
    store.follow();
    if (canvas.value === null) return;
    scene = new WorkshopScene(canvas.value, {
        on_item_click: choose, on_box_select: ids => { group.value = new Set(ids); selected_id.value = ids[0] ?? null; }, on_item_drop: (id, to) => { item_ring.drop(); void drop(id, to); },
        can_mount: id => { const item = store.workshop?.items[id]; return item !== undefined && fits_machine(item); }, on_item_mount: (id, machine_id) => { item_ring.drop(); sync_scene(); const item = store.workshop?.items[id]; if (item !== undefined) void put_on_machine(item, machine_id); }, on_cancel: sync_scene,
        on_focus_request: (index, next_level) => show(index, next_level),
        on_item_context: (id, x, y) => { selected_id.value = id; menu.value = { item_id: id, x, y }; },
        on_item_hover: item_ring.hover, on_item_double: locate,
    });
    // The 3D library rebuilds its own state on restore; the player only needs to know why the room went blank.
    canvas.value.addEventListener('webglcontextlost', () => { halt_note.value = LOST_VIEW; });
    canvas.value.addEventListener('webglcontextrestored', () => { if (halt_note.value === LOST_VIEW) halt_note.value = null; });
    scene.set_high_contrast(store.settings?.high_contrast ?? false);
    scene.set_daylight(daylight_mode.value);
    daylight_timer = window.setInterval(() => { scene?.set_daylight(daylight_mode.value); }, 60_000);
    apply_interface_scale(store.settings?.interface_scale_percent ?? 100);
    scene.set_reduced_motion((store.settings?.reduced_motion ?? false) || window.matchMedia('(prefers-reduced-motion: reduce)').matches);
    if (import.meta.env.DEV) (window as unknown as { __workshop?: unknown }).__workshop = { open_computer: (id?: string) => { const item = id === undefined ? undefined : store.workshop?.items[id]; if (item !== undefined) use_computer(item); else is_computer_open.value = true; }, select: (id: string) => { selected_id.value = id; }, screen_position: (id: string) => scene?.screen_position(id) ?? null };
    resize = new ResizeObserver(() => scene?.resize());
    resize.observe(canvas.value);
    sync_scene();
    show(0, 'overview');
    await refresh_control_board();
});
onBeforeUnmount(() => {
    window.clearInterval(daylight_timer);
    window.removeEventListener('keydown', on_key);
    apply_interface_scale(100);
    store.unfollow();
    resize?.disconnect();
    scene?.dispose();
    scene = null;
});
</script>

<style scoped>
.workshop__focus { cursor: ew-resize; touch-action: none; user-select: none; }
.workshop__inventory { position: absolute; left: 50%; top: 4rem; transform: translateX(-50%); width: min(34rem, 90%); max-height: calc(100% - 5rem); overflow: auto; background: rgba(34, 37, 44, 0.97); padding: 0.75rem; border-radius: 8px; z-index: 6; }
.workshop__warning { margin: 0; color: #f0b429; font-size: 0.85rem; }
.workshop { position: relative; height: calc(100vh - 3.5rem); min-height: 28rem; overflow: hidden; outline: none; }
.workshop__canvas { width: 100%; height: 100%; display: block; }
.workshop__hud { position: absolute; top: 0.5rem; left: 0.5rem; right: 0.5rem; display: flex; align-items: center; gap: 0.25rem; flex-wrap: wrap; background: rgba(24, 26, 31, 0.78); padding: 0.25rem 0.5rem; border-radius: 8px; }
.workshop__problem { position: absolute; left: 50%; bottom: 1rem; transform: translateX(-50%); margin: 0; background: #5a2b2b; padding: 0.5rem 1rem; border-radius: 8px; }
.workshop__item { position: absolute; right: 0.75rem; top: 3.5rem; width: 15rem; display: grid; gap: 0.4rem; background: rgba(34, 37, 44, 0.92); padding: 0.75rem; border-radius: 8px; max-height: calc(100% - 7rem); overflow: auto; align-content: start; }
.workshop__item small { opacity: 0.6; }
</style>
