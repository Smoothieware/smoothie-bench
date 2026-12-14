<template>
  <main class="workshop" data-testid="workshop-page" tabindex="-1">
    <canvas ref="canvas" class="workshop__canvas" aria-label="The workshop" data-testid="workshop-canvas" />

    <WorkshopToolbar v-show="is_hud_shown && view_machine === null && parcel_id === null" :level="level" :bench_index="bench_index" :bench_count="bench_count" :focus_label="`${focus_label}${is_grid_on ? ' (grid 50 mm)' : ''}`" :slot_id="focused_slot?.slot_id ?? null" :drawer_count="drawer_count" :open_drawer_index="open_drawer_index" :parcel_count="sealed_parcels.length" :has_loose_things="has_loose_things" :trash_count="trashed.length" :is_trash_open="is_trash_open" :is_help_open="is_help_open" :is_settings_open="is_settings_open"
      @back="go_up" @go="go_to" @row="show(bench_index, 'row')" @reset_view="reset_view" @drag_start="start_bench_drag" @drag_end="end_bench_drag" @drawer="pull_drawer" @tidy="tidy_drawer" @parcel="start_unbox(sealed_parcels[0]?.item_id)" @put_away="put_away" @add="add_bench" @move="move_bench" @open_all="open_all" @toggle="toggle_panel" />
    <Button v-if="view_machine !== null || parcel_id !== null" class="workshop__leave" size="small" :aria-label="`Leave ${view_machine?.name ?? 'the parcel'}`" title="Leave (Esc)" data-testid="machine-view-leave" @click="leave_view"><IconArrowBackUp :size="16" /> Leave</Button>
    <p v-if="view_machine !== null && work_note !== null" class="workshop__note" role="status" data-testid="machine-view-note">{{ work_note }}</p>
    <p v-if="parcel_id !== null" class="workshop__hidden" role="status" data-testid="unbox">{{ unbox_prompt }} Escape leaves it sealed.</p>

    <p v-if="moving !== null" class="workshop__problem" role="status" data-testid="workshop-moving">Moving: arrows (Shift for fine steps), Enter to keep, Esc to put back.</p>
    <p v-if="halt_note !== null" class="workshop__problem" role="status" data-testid="workshop-halt-note" @click="halt_note = null">{{ halt_note }}</p>
    <p v-if="store.problem !== null" class="workshop__problem" role="alert" data-testid="workshop-problem">{{ store.problem.message }}</p>

    <aside v-if="selected !== null && selected.item_id === card_id && view_machine === null && parcel_id === null" class="workshop__item" data-testid="workshop-item-panel">
      <strong>{{ selected.name }}</strong>
      <small>{{ selected.catalogue_id }}</small>
      <label class="workshop__link">Name <input :value="selected.name" maxlength="80" data-testid="item-rename" @change="rename_selected(($event.target as HTMLInputElement).value)"></label>
      <template v-if="is_machine(selected)">
        <Button size="small" :label="selected.state.powered ? 'Switch off' : 'Switch on'" data-testid="item-power" :disabled="is_switching" @click="toggle_power(selected)" />
        <Button size="small" label="Open the machine view" data-testid="item-machine-view" @click="enter_machine(selected.item_id)" />
        <router-link v-if="selected_session !== null" :to="{ name: 'simulation', params: { session_id: selected_session } }" data-testid="item-simulation">Show in the Simulation tab</router-link>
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
      <MachineWorkPanel v-if="is_machine(selected)" :is_printer="store.is_printer(selected)" :is_plotter="store.is_plotter(selected)" @save_drawing="save_drawing(selected)" @save_shape="save_shape(selected)" :contents="work_contents(selected)" :needs_hold="/mill|router|spindle/.test(selected.catalogue_id)" :note="work_note" :can_check="selected.state.powered" :height="height_reading?.item_id === selected.item_id ? height_reading.text : null" @take_off="take_off" @place="adjust_stock" />
      <Button v-if="is_pendant(selected)" size="small" label="Use the pendant" data-testid="item-use-pendant" @click="open_pendant(selected)" />
      <label v-if="is_pendant(selected) || is_computer(selected)" class="workshop__link">Controls
        <select :value="link_choice" aria-label="Machine this device controls" data-testid="item-link" @change="choose_link(($event.target as HTMLSelectElement).value)">
          <option value="nearest">The nearest machine</option>
          <option v-for="machine in machine_choices" :key="machine.item_id" :value="machine.item_id">{{ machine.name }}</option>
        </select>
      </label>
      <Button size="small" text label="Close" @click="selected_id = null" />
    </aside>

    <ItemMenu v-if="menu !== null && menu_item !== null" :name="menu_item.name" :x="menu.x" :y="menu.y" :abilities="abilities_of(menu_item, store.catalogue)" @act="action => item_do(menu!.item_id, action, menu!)" @close="menu = null" />
    <GroupBar v-if="view_machine === null && parcel_id === null" :count="group.size" @put_away="group_command(item_id => ({ put_away: { item_id } }))" @remove="group_command(item_id => ({ delete_item: { item_id } }))" @clear="group = new Set()" />
    <HudStrip v-show="is_hud_shown && view_machine === null && parcel_id === null" :bench_index="bench_index" @go="index => go_to(index)" @locate="locate" @inventory="is_inventory_open = !is_inventory_open" @photo="save_photo" />
    <ItemRing v-if="ring !== null && ring_item !== null && !is_computer_open && parcel_id === null && view_machine === null" :name="ring_item.name" :state="ring_item.state.powered ? '(on)' : ''" :x="ring.x" :y="ring.y" :can_move="abilities_of(ring_item, store.catalogue).can_move" :can_turn="abilities_of(ring_item, store.catalogue).can_turn" @act="action => item_do(ring!.item_id, action, ring!)" @pointerenter="item_ring.keep" @pointerleave="item_ring.release" />
    <TrashPanel v-if="is_trash_open" :items="trashed" @restore="item_id => store.send([{ restore_item: { item_id } }])" @close="is_trash_open = false" />
    <SettingsPanel v-if="is_settings_open && store.settings !== null" :settings="store.settings" @change="(key, value) => store.change_setting(key, value)" @close="is_settings_open = false" />
    <PlateWorkbench v-if="plate_slot !== null" :key="plate_slot" :name="plate_name" :initial="plate_look_of(plate_slot)" :saved="plate_styles" @commit="hang_plate" @close="plate_slot = null" />
    <KeyHelpPanel v-if="is_help_open" />
    <aside v-if="is_inventory_open && store.workshop !== null" class="workshop__inventory" aria-label="Inventory" data-testid="workshop-inventory">
      <InventoryApp :items="store.items" :workshop="store.workshop" @locate="id => { is_inventory_open = false; locate(id); }" />
    </aside>
    <FirstSteps v-if="is_note_open && view_machine === null && parcel_id === null" :steps="steps" :hidden="false" @hide="is_note_open = false" />
    <RoomOverlay :hint="hint" :toasts="toasts" :tag="tag" @name="save_tag" />

    <ComputerScreen v-if="is_computer_open" :has_control="store.has_ordered_machine" @close="is_computer_open = false">
      <template #browser><ShopPanel :entries="store.catalogue" :basket="store.basket" @order="order" @add="id => store.add_to_basket(id)" @set_quantity="(id, quantity) => store.set_basket_quantity(id, quantity)" @checkout="checkout" :orders="store.workshop?.orders ?? []" :benches="delivery_benches" :designs="store.designs" @load_designs="store.load_designs" @order_design="order_design" /></template>
      <template #control><ControlApp :board="control_board" /></template>
      <template #camera><CameraApp :items="store.items" /></template>
      <template #inventory><InventoryApp :items="store.items" :workshop="store.workshop" @locate="locate" /></template>
    </ComputerScreen>
    <ControlScreenDock />
    <PendantPanel v-if="pendant_item !== null" :name="pendant_item.name" :item_id="pendant_item.item_id" :machine_name="pendant_machine?.name ?? null" :board="pendant_board" @close="pendant_id = null" />
  </main>
</template>

<script setup lang="ts">
// External
import { IconArrowBackUp } from '@tabler/icons-vue';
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
import RoomOverlay from '../components/workshop/RoomOverlay.vue';
import KeyHelpPanel from '../components/workshop/KeyHelpPanel.vue';
import TrashPanel from '../components/workshop/TrashPanel.vue';
import PlateWorkbench from '../components/workshop/PlateWorkbench.vue';
import SettingsPanel from '../components/workshop/SettingsPanel.vue';
import { DEFAULT_LOOK, load_looks, load_styles, same_look, save_looks, save_styles, with_saved_look } from '../workshop/plate_style';
import type { PlateLook } from '../workshop/plate_style';
import InventoryApp from '../components/workshop/InventoryApp.vue';
import ShopPanel from '../components/workshop/ShopPanel.vue';
import MachineWorkPanel from '../components/workshop/MachineWorkPanel.vue';
import StandPanel from '../components/workshop/StandPanel.vue';
import StopDevice from '../components/workshop/StopDevice.vue';
import CardDevice from '../components/workshop/CardDevice.vue';
import WebcamView from '../components/workshop/WebcamView.vue';
import { is_power_strip } from '../workshop/stop_all';
import WorkshopToolbar from '../components/workshop/WorkshopToolbar.vue';
import { remaining_label } from '../workshop/remaining_label';
import { skip_unboxing } from '../workshop/unboxing_preference';
import GroupBar from '../components/workshop/GroupBar.vue';
import HudStrip from '../components/workshop/HudStrip.vue';
import PendantPanel from '../components/workshop/PendantPanel.vue';
import ControlScreenDock from '../components/workshop/ControlScreenDock.vue';
import { use_control_screen_store } from '../stores/control_screen';
import { control_screen_of_tag, panel_button_of_tag } from '../workshop/control_screen';
import { cables, machines, mounted_on, resolve_link } from '../workshop/links';
import { belongs_to_control, cycle, room_action } from '../workshop/keyboard';
import { use_machine_fitting } from '../workshop/use_machine_fitting';
import { focus_for } from '../workshop/inventory';
import { use_room_play } from '../workshop/use_room_play';
import { use_bench_drawers } from '../workshop/use_bench_drawers';
import { instrument_reading } from '../workshop/instrument_reading';
import { bench_sound as sound, set_workshop_enabled } from '../sound';
import { daylight_mode } from '../workshop/daylight_preference';
import { use_services } from '../services';
import { use_close_views } from '../workshop/use_close_views';
import { use_bench_drag } from '../workshop/use_bench_drag';
import { use_keyboard_move } from '../workshop/use_keyboard_move';
import { rest_on } from '../workshop/landing';
import { bench_frames } from '../three/workshop/workshop_layout';
import { apply_interface_scale } from '../workshop/interface_scale';
import { abilities_of, command_of, yaw_of } from '../workshop/item_actions';
import type { ItemAction } from '../workshop/item_actions';
import { use_item_ring } from '../workshop/use_item_ring';
import { follow_moves } from '../workshop/group_move';
import { powered_boards, stop_all } from '../workshop/stop_all';
import { use_workshop_store } from '../stores/workshop';
import { level_above } from '../three/workshop/camera_levels';
import { plate_screen } from '../three/workshop/plate_pick';
import { item_under, screen_of } from '../three/workshop/test_points';
import { WorkshopScene } from '../three/workshop/WorkshopScene';
import type { FocusLevel } from '../workshop/tuning';
import type { ItemPart } from '../three/workshop/part_role';

/** `/workshop`: the virtual workshop (plan 20). Presentation only; every change is a server-validated command. */
const store = use_workshop_store();
const control_screen = use_control_screen_store();
watch(() => control_screen.dock_px, px => scene?.set_view_shift(px));
/** A click on a machine's front panel: its control screen opens beside the room; its power button works the machine. */
function on_panel_tag(item_id: string, tag: string): boolean {
    const screen = control_screen_of_tag(tag);
    if (screen !== null) { sound.play('click'); selected_id.value = item_id; control_screen.open(screen, item_id); return true; }
    const button = panel_button_of_tag(tag);
    if (button === 'power') flip_power(item_id); else if (button !== null) control_screen.press_button(button, item_id);
    return button !== null;
}
const canvas = ref<HTMLCanvasElement | null>(null);
const level = ref<FocusLevel>('overview');
const bench_index = ref(0);
const selected_id = ref<string | null>(null);
const is_computer_open = ref(false);
const is_settings_open = ref(false);
const is_inventory_open = ref(false);
const is_help_open = ref(false);
const services = use_services();
const control_board = ref<BoardView | null>(null);
const halt_note = ref<string | null>(null);
const LOST_VIEW = 'The 3D view was lost by the graphics driver; it comes back by itself. Reload the page if it does not.';
const powered_count = computed(() => store.items.filter(item => item.state.powered && is_machine(item)).length);
async function halt_all(only?: unknown): Promise<void> {
    sound.play('emergency');
    const boards = await services.boards.list();
    halt_note.value = boards.is_ok ? await stop_all(services.board_control, powered_boards(typeof only === 'string' ? store.items.filter(item => item.item_id === only) : store.items, boards.value.items)) : boards.error.message;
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
    if (action === 'info') card_id.value = id;
    if (action === 'move') { (document.activeElement as HTMLElement | null)?.blur(); keyboard_move.begin(id); }
    else if (action === 'more') menu.value = { item_id: id, ...at };
    else if (action === 'trash') await delete_selected();
    else if (action === 'rename') write_tag(id, at);
}
const item_ring = use_item_ring(id => {
    const box = canvas.value?.getBoundingClientRect();
    const at = scene?.screen_position(id, true);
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
    const device = selected_id.value, is_nearest = value === 'nearest';
    await store.send([{ link_device: { device, target: is_nearest ? null : value, mode: is_nearest ? 'nearest' : 'pinned' } }]);
    await refresh_control_board();
}
let scene: WorkshopScene | null = null, daylight_timer = 0, resize: ResizeObserver | null = null;
const card_id = ref<string | null>(null); // a card is read on request: a click selects, a second one opens it
const { tag, write_tag, save_tag, hint, is_note_open, toasts, steps, use_prop, show_state, handle_tool, instruments, announce, absent } = use_room_play(store, () => scene, { read: (tool, machine) => instrument_reading({ check_height, measure, read_temperature, remove_print, height_reading }, tool, machine), services, open_bin: () => { is_trash_open.value = !is_trash_open.value; }, halt: () => { if (powered_count.value > 0) void halt_all(); else sound.play('refuse'); } });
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
const { work_note, height_reading, check_height, measure, read_temperature, save_shape, fits_machine, host_choices, work_contents, put_on_machine, take_off, release_tool, save_drawing, remove_print, adjust_stock, move_on_bed } = use_machine_fitting(store);
function is_parcel(item: Item): boolean { return item.kind === 'parcel'; }
function is_pendant(item: Item): boolean { return item.kind === 'pendant'; }
watch(selected_id, id => { scene?.set_selected(id); });
watch(() => store.settings?.sound, enabled => { if (enabled !== undefined) set_workshop_enabled(enabled); }, { immediate: true });
watch(() => store.settings?.reduced_motion ?? false, forced => { scene?.set_reduced_motion(forced || window.matchMedia('(prefers-reduced-motion: reduce)').matches); });
watch(() => store.settings?.high_contrast ?? false, value => { scene?.set_high_contrast(value); });
watch(daylight_mode, mode => { scene?.set_daylight(mode); });
watch(() => store.settings?.interface_scale_percent ?? 100, apply_interface_scale);
watch(() => store.problem, problem => { if (problem !== null) sound.play('refuse'); });

const close_views = use_close_views(store, () => scene, { selected_id, put_on_machine: (item, id, place) => put_on_machine(item, id, place), take_off: id => take_off(id), move_on_bed: (id, place) => move_on_bed(id, place), adjust_stock: (id, step) => adjust_stock(id, step), use_tool: handle_tool, say: words => announce({ id: 'tool', title: words, detail: '' }), halt: id => void halt_all(id) });
const { view_machine, parcel_id, unbox_prompt, enter_machine, start_unbox, leave_view, open_laptop, view_key } = close_views;
function toggle_panel(panel: 'trash' | 'help' | 'settings'): void {
    const flag = panel === 'trash' ? is_trash_open : panel === 'help' ? is_help_open : is_settings_open;
    flag.value = !flag.value;
}
/** Name plates: the bench whose workbench is open, each bench's look, and the styles on the pile. */
const plate_slot = ref<string | null>(null);
const plate_looks = ref<Record<string, PlateLook>>(load_looks());
const plate_styles = ref(load_styles());
const plate_name = computed(() => store.workshop?.slots.find(slot => slot.slot_id === plate_slot.value)?.label ?? '');
const plate_look_of = (slot_id: string): PlateLook => plate_looks.value[slot_id] ?? DEFAULT_LOOK;
/** Keeps the written name and look; a look nobody has on the pile yet joins it for the other benches. */
function hang_plate(name: string, look: PlateLook): void {
    const slot_id = plate_slot.value;
    plate_slot.value = null;
    if (slot_id === null) return;
    if (!same_look(look, plate_look_of(slot_id))) { plate_looks.value = { ...plate_looks.value, [slot_id]: look }; save_looks(plate_looks.value); }
    const grown = with_saved_look(plate_styles.value, look);
    if (grown.length !== plate_styles.value.length) { plate_styles.value = grown; save_styles(grown); }
    if (name !== plate_name.value) void store.send([{ rename_slot: { slot_id, label: name } }]).then(sync_scene);
    sync_scene();
    sound.play('rename');
}
function sync_scene(): void { if (scene !== null && store.workshop !== null) { scene.plate_looks = new Map(Object.entries(plate_looks.value)); scene.sync(store.workshop, store.catalogue, cables(store.workshop, is_wired)); } }
function show(next_bench: number, next_level: FocusLevel): void {
    item_ring.drop();
    if (view_machine.value !== null || parcel_id.value !== null) leave_view();
    bench_index.value = next_bench; level.value = next_level; scene?.focus_on(next_bench, next_level);
    refresh_drawers();
}
const focused_slot = computed(() => store.workshop?.slots[bench_index.value]);
const { open_drawer_index, drawer_count, refresh: refresh_drawers, pull_drawer, drawer_moved, shut_open_drawer, tidy_drawer } = use_bench_drawers(store, () => scene, focused_slot);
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
    sound.play('photo');
    const link = document.createElement('a');
    link.href = scene.photo();
    link.download = 'workshop.png';
    link.click();
}
function go_up(): void {
    // Leaving the drawers first pushes the drawer in (Escape steps back one thing at a time).
    if (level.value === 'drawers' && shut_open_drawer()) return;
    const above = level_above(level.value); if (above !== null) show(bench_index.value, above); }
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
    selected_id.value = card_id.value = item_id;
    if (target !== null) show(target.bench_index, target.level);
}
async function checkout(slot_id: string | null): Promise<void> {
    const done = await store.checkout(slot_id);
    if (!done.is_ok) return;
    is_computer_open.value = false;
    if (store.settings?.quick_add === true) await open_all();
    show(Math.max(0, (store.workshop?.slots ?? []).findIndex(slot => slot.slot_id === slot_id)), 'overview');
}
/** Sealed parcels that are on a bench or the floor. */
const sealed_parcels = computed(() => store.items.filter(item => item.kind === 'parcel' && item.location !== 'trash'));
/** Whether the bench in view has something on top that a pegboard or drawer would take. */
const has_loose_things = computed(() => store.items.some(item => ['tool', 'consumable', 'stock', 'workholding', 'pendant', 'finished_part'].includes(item.kind as string)
    && typeof item.location !== 'string' && 'surface' in item.location && item.location.surface.slot === focused_slot.value?.slot_id));
async function put_away(): Promise<void> {
    const slot_id = focused_slot.value?.slot_id;
    if (slot_id === undefined) return;
    await store.send([{ sort_into_storage: { slot_id } }]);
}
/** Opens every sealed parcel one after the other (each is its own command, so undo and errors stay per parcel). */
async function open_all(): Promise<void> {
    await store.unpack_all(sealed_parcels.value.map(parcel => parcel.item_id));
}
watch(() => sealed_parcels.value.length, (count, before) => { if (skip_unboxing.value && count > before) void open_all(); });
/** Catalogue ids of the machines in the workshop (for the shop's Fits my machine filter). */
const delivery_benches = computed(() => (store.workshop?.slots ?? []).filter(slot => 'workbench' in slot.kind).map(slot => ({ slot_id: slot.slot_id, label: slot.label })));
async function order(catalogue_id: string): Promise<void> {
    is_computer_open.value = false;
    await store.order(catalogue_id, 1);
    if (store.settings?.quick_add === true) await open_all();
    show(0, 'overview');
}
async function order_design(machine_id: string): Promise<void> {
    if (!await store.order_design(machine_id)) return;
    is_computer_open.value = false;
    if (store.settings?.quick_add === true) await open_all();
    show(0, 'overview');
}
/** A second click while a machine is still switching would repeat the first one and be refused. */
const is_switching = ref(false);
async function toggle_power(item: Item): Promise<void> {
    if (is_switching.value) return;
    is_switching.value = true;
    try { await switch_power(item); } finally { is_switching.value = false; }
}
function flip_power(item_id: string): void {
    const item = store.workshop?.items[item_id];
    if (item !== undefined) { sound.play('click'); void toggle_power(item).then(sync_scene); }
}
async function switch_power(item: Item): Promise<void> {
    work_note.value = null;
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
function choose(item_id: string, is_added: boolean, part: ItemPart): void {
    if (view_machine.value !== null) { selected_id.value = item_id; return; }
    if (!is_added) { group.value = new Set(); click_item(item_id, part); return; }
    const next = new Set(group.value.size === 0 && selected_id.value !== null ? [selected_id.value] : group.value);
    if (!next.delete(item_id)) next.add(item_id);
    [group.value, selected_id.value] = [next, item_id];
}
watch(group, ids => scene?.set_group(ids));
async function group_command(build: (item_id: string) => WorkshopCommand): Promise<void> {
    const ids = [...group.value];
    [group.value, selected_id.value] = [new Set(), null];
    await store.send(ids.map(build));
}
async function drop(item_id: string, to: Location): Promise<void> {
    if (!await release_tool(item_id)) { sync_scene(); return; }
    const followers = store.workshop === null ? [] : follow_moves(store.workshop.items, item_id, to, group.value);
    if (!(await store.send([{ move_item: { item_id, to } }, ...followers])).is_ok) sync_scene();
}
/** A frame selects, a core goes in (spec 07 section 7.32). Keys and menus act on the core. */
function click_item(item_id: string, part: ItemPart = 'core'): void {
    const item = store.workshop?.items[item_id];
    if (item === undefined) return;
    card_id.value = selected_id.value === item_id ? item_id : null;
    selected_id.value = item_id;
    sound.play('pick');
    const host = mounted_on(item);
    if (is_computer(item)) { if (open_laptop(item, part)) use_computer(item); }
    else if (is_pendant(item)) void open_pendant(item);
    else if (is_parcel(item)) start_unbox(item_id);
    else if (is_machine(item)) { if (part === 'core') enter_machine(item_id); else if (item.state.powered) void refresh_control_board(); }
    else if (host !== null) enter_machine(host); // a thing lying on a machine is part of its work area, whatever the zoom
}
/** Reading order: bench by bench, then by name, so N and P walk the room predictably. */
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
    selected_id.value = card_id.value = id; // the card is how the keys read what is selected
    const item = store.workshop?.items[id];
    const target = item === undefined ? null : focus_for(item.location, store.workshop);
    if (target !== null) show(target.bench_index, target.level);
}
/** A place nudged to by the keys lies on whatever is under it there. */
function resting(item_id: string, to: Location): Location {
    return rest_on({ frames: bench_frames(store.workshop?.slots ?? []), items: store.workshop?.items ?? {}, entry_of: id => store.catalogue.find(entry => entry.id === id) }, item_id, to);
}
const keyboard_move = use_keyboard_move({
    shift: (item_id, is_up) => store.send([{ shift_area: { item_id, is_up } }]), where: id => store.workshop?.items[id]?.location ?? null, move: (id, to) => store.move_item(id, resting(id, to)) });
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
    // Halting comes before every other use of the keys.
    if (room_action(event)?.kind === 'halt') { event.preventDefault(); if (powered_count.value > 0) void halt_all(); return; }
    if (keyboard_move.handle(event) || view_key(event)) return;
    if (event.key !== 'Escape' && belongs_to_control(event.key, event.target)) return;
    if (event.key === 'Escape') {
        if (menu.value !== null) menu.value = null;
        else if (is_trash_open.value) is_trash_open.value = false;
        else if (is_inventory_open.value) is_inventory_open.value = false;
        else if (is_help_open.value) is_help_open.value = false;
        else if (is_settings_open.value) is_settings_open.value = false;
        else if (pendant_id.value !== null) pendant_id.value = null;
        else if (is_computer_open.value) is_computer_open.value = false;
        else if (parcel_id.value !== null || view_machine.value !== null) leave_view();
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
        case 'rename': if (selected_id.value !== null) write_tag(selected_id.value, scene?.screen_position(selected_id.value) ?? null); break;
        case 'note': use_prop('note'); break; case 'help': is_help_open.value = !is_help_open.value; break;
        case 'bench': go_to(bench_index.value + action.step); break;
        case 'level': show(bench_index.value, action.level); break;
        case 'back': go_up(); break;
        case 'hud': is_hud_shown.value = !is_hud_shown.value; break;
        case 'grid': is_grid_on.value = scene?.toggle_grid() ?? false; break;
        case 'inventory': is_inventory_open.value = !is_inventory_open.value; break;
    }
}
watch(() => [store.workshop, store.catalogue], sync_scene);
watch(is_computer_open, open => sound.play(open ? 'laptop_open' : 'laptop_close'));
watch([is_settings_open, is_inventory_open, is_help_open, is_trash_open], (now, before) => sound.play(now.filter(Boolean).length > before.filter(Boolean).length ? 'panel_open' : 'panel_close'));
watch(menu, (now, before) => { if (now !== null && before === null) sound.play('menu'); });
watch(pendant_id, id => sound.play(id === null ? 'panel_close' : 'panel_open'));
watch(is_grid_on, () => sound.play('toggle'));
watch(group, (ids, before) => { if (ids.size > before.size) sound.play('select'); });
watch(bench_index, () => sound.play('step_view'));
watch(level, () => sound.play('view'));
// A removed bench must not stay in view.
watch(bench_count, count => { if (count > 0 && bench_index.value >= count) show(count - 1, level.value); });

onMounted(async () => {
    window.addEventListener('keydown', on_key);
    await store.load();
    store.follow();
    if (canvas.value === null) return;
    scene = new WorkshopScene(canvas.value, {
        on_item_click: choose, on_box_select: ids => { group.value = new Set(ids); selected_id.value = ids[0] ?? null; }, on_item_drop: (id, to) => { item_ring.drop(); void drop(id, to); }, on_item_pickup: () => { item_ring.drop(); sound.play('pick'); },
        can_mount: id => { const item = store.workshop?.items[id]; return item !== undefined && fits_machine(item); }, on_item_mount: (id, machine_id, place) => { item_ring.drop(); void close_views.mount(id, machine_id, place).then(sync_scene); }, on_tray_drop: id => { void take_off(id).then(sync_scene); }, on_unboxed: close_views.unboxed, on_part_sound: name => { sound.play(name); }, on_cancel: () => { sound.play('drop'); sync_scene(); }, on_item_blocked: (_id, reason) => { halt_note.value = reason; sound.play('refuse'); },
        on_focus_request: (index, next_level) => show(index, next_level), on_drawer_change: drawer_moved,
        on_prop: use_prop, on_power: flip_power, on_panel_tag, on_estop: id => void halt_all(id), on_tool: handle_tool, instruments, absent_tools: absent, on_bin_drop: id => { selected_id.value = null; void store.delete_item(id).then(sync_scene); sound.play('trash'); }, on_hint: next => { hint.value = next; },
        on_item_context: (id, x, y) => { selected_id.value = id; menu.value = { item_id: id, x, y }; },
        on_item_hover: item_ring.hover, on_item_double: id => { if (view_machine.value === null && parcel_id.value === null) locate(id); }, on_leave_request: leave_view, on_plate_double: id => { plate_slot.value = id; },
    });
    // The 3D library rebuilds its own state on restore; the player only needs to know why the room went blank.
    canvas.value.addEventListener('webglcontextlost', () => { halt_note.value = LOST_VIEW; });
    canvas.value.addEventListener('webglcontextrestored', () => { if (halt_note.value === LOST_VIEW) halt_note.value = null; });
    scene.set_high_contrast(store.settings?.high_contrast ?? false);
    scene.set_daylight(daylight_mode.value);
    daylight_timer = window.setInterval(() => { scene?.set_daylight(daylight_mode.value); }, 60_000);
    apply_interface_scale(store.settings?.interface_scale_percent ?? 100);
    scene.set_reduced_motion((store.settings?.reduced_motion ?? false) || window.matchMedia('(prefers-reduced-motion: reduce)').matches);
    if (import.meta.env.DEV) (window as unknown as { __workshop?: unknown }).__workshop = { open_control_screen: (id: string) => { control_screen.open(control_screen_of_tag('screen:control:5.0')!, id); }, open_computer: (id?: string) => { const item = id === undefined ? undefined : store.workshop?.items[id]; if (item !== undefined) use_computer(item); else is_computer_open.value = true; }, select: (id: string) => { selected_id.value = card_id.value = id; }, screen_position: (id: string) => scene?.screen_position(id) ?? null, plate_position: (slot_id: string) => scene === null ? null : plate_screen(scene.room, scene.eye.camera, scene.canvas, slot_id), lamp_head: (id: string, joint?: 'yaw' | 'shoulder' | 'elbow' | 'tilt') => scene?.lamp_head_position(id, joint) ?? null, hit_names: (x: number, y: number) => scene?.hit_chain(x, y) ?? null, node_pose: (name: string, id: string) => { let found: { position: { toArray(): number[] }; rotation: { toArray(): unknown[] } } | null = null; scene?.room.traverse(n => { if (found === null && n.name === name) { let o: typeof n | null = n; while (o !== null && o.name !== `item:${id}`) o = o.parent; if (o !== null) found = n; } }); return found === null ? null : { position: (found as { position: { toArray(): number[] } }).position.toArray(), rotation: (found as { rotation: { toArray(): unknown[] } }).rotation.toArray().slice(0, 3) }; }, where: (name: string, id?: string) => scene === null ? null : screen_of(scene.room, scene.eye.camera, scene.canvas, name, id), under: (x: number, y: number) => scene === null ? null : item_under(scene.room, scene.eye.camera, scene.canvas, x, y) };
    resize = new ResizeObserver(() => scene?.resize());
    resize.observe(canvas.value);
    sync_scene();
    show_state();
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
.workshop__note { position: absolute; left: 50%; bottom: 1rem; transform: translateX(-50%); margin: 0; background: rgba(34, 37, 44, 0.92); padding: 0.5rem 1rem; border-radius: 8px; }
.workshop__leave { position: absolute; top: 0.5rem; left: 0.5rem; }
.workshop__hidden { position: absolute; width: 1px; height: 1px; margin: 0; overflow: hidden; clip-path: inset(50%); }
.workshop__inventory { position: absolute; left: 50%; top: 4rem; transform: translateX(-50%); width: min(34rem, 90%); max-height: calc(100% - 5rem); overflow: auto; background: rgba(34, 37, 44, 0.97); padding: 0.75rem; border-radius: 8px; z-index: 6; }
.workshop__warning { margin: 0; color: #f0b429; font-size: 0.85rem; }
.workshop { position: relative; height: 100dvh; min-height: 28rem; overflow: hidden; outline: none; padding: 0; }
.workshop :deep(.workshop__hud) { top: 3.25rem; opacity: 0; transition: opacity 0.18s; }
.workshop :deep(.workshop__hud:hover), .workshop :deep(.workshop__hud:focus-within) { opacity: 1; }
.workshop:has(canvas:active) :deep(.workshop__hud) { pointer-events: none; }
.workshop__canvas { width: 100%; height: 100%; display: block; }
.workshop__problem { position: absolute; left: 50%; bottom: 1rem; transform: translateX(-50%); margin: 0; background: #5a2b2b; padding: 0.5rem 1rem; border-radius: 8px; }
.workshop__item { position: absolute; right: 0.75rem; bottom: 3rem; width: 15rem; display: grid; gap: 0.4rem; background: linear-gradient(180deg, rgba(52, 44, 33, 0.96), rgba(31, 27, 22, 0.96)); border: 2px solid #c79a52; box-shadow: 0 6px 0 rgba(0, 0, 0, 0.35), 0 10px 30px rgba(0, 0, 0, 0.4); padding: 0.75rem; border-radius: 14px; max-height: calc(100% - 6rem); overflow: auto; align-content: start; animation: card-in 0.3s cubic-bezier(0.2, 1.5, 0.4, 1); }
@keyframes card-in { from { transform: translateY(1.5rem) scale(0.92); opacity: 0; } }
.workshop__item small { opacity: 0.6; }
</style>
