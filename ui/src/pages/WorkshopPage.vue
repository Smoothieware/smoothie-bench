<template>
  <main ref="root" class="workshop" data-testid="workshop-page" tabindex="-1">
    <canvas ref="canvas" class="workshop__canvas" aria-label="The workshop" data-testid="workshop-canvas" />
    <PanelAccess v-for="machine in panel_targets" :key="machine.item_id" :id="machine.item_id" :dial="scene?.dials ?? null" :lit="work_light(machine.item_id)" @light="toggle_work_light(machine.item_id, machine.state.powered)" @stop="halt_all(machine.item_id)" />
    <WorkshopToolbar :history="store.workshop?.history" :busy="store.busy" @undo="store.undo()" @redo="store.redo()"
      v-show="is_hud_shown && view_machine === null && parcel_id === null" :level="level" :bench_index="bench_index" :bench_count="bench_count" :focus_label="`${focus_label}${is_grid_on ? ' (grid 50 mm)' : ''}`" :slot_id="focused_slot?.slot_id ?? null" :drawer_count="drawer_count" :open_drawer_index="open_drawer_index" :parcel_count="sealed_parcels.length" :has_loose_things="has_loose_things" :trash_count="trashed.length" :is_trash_open="is_trash_open" :is_help_open="is_help_open" :is_settings_open="is_settings_open"
      @back="go_up" @go="go_to" @row="show(bench_index, 'row')" @reset_view="reset_view" @drag_start="start_bench_drag" @drag_end="end_bench_drag" @drawer="pull_drawer" @tidy="tidy_drawer" @parcel="start_unbox(sealed_parcels[0]?.item_id)" @put_away="put_away" @add="add_bench" @move="move_bench" @open_all="open_all" @toggle="toggle_panel" />
    <Button v-if="parcel_id !== null" class="workshop__leave" size="small" :aria-label="`Leave ${view_machine?.name ?? 'the parcel'}`" title="Leave (Esc)" data-testid="machine-view-leave" @click="leave_view"><IconArrowBackUp :size="16" /> Leave</Button>
    <MachineRail v-if="view_machine" :sound="store.settings?.sound" :backdrop="backdrop" @exit="leave_view" @background="set_backdrop" @mute="store.settings && store.change_setting('sound', !store.settings.sound)" @settings="toggle_panel('settings')" :name="view_machine.name" :covered="control_screen.dock_px" :previous="neighbours.previous" :next="neighbours.next"
      :problem="follow_problem" :following="following" :detail="detail_label" :auto="auto_camera" @visit="enter_machine" @action="name => scene?.rail.camera_action(name)" />
    <p v-if="view_machine !== null && (work_note !== null || live_note?.id === view_machine.item_id)" class="workshop__note" role="status" data-testid="machine-view-note">{{ live_note?.id === view_machine.item_id ? live_note?.text : work_note }}</p>
    <p v-if="parcel_id !== null" class="workshop__hidden" role="status" data-testid="unbox">{{ unbox_prompt }} Escape leaves it sealed.</p>
    <p v-if="moving !== null" class="workshop__problem" role="status" data-testid="workshop-moving">Moving: arrows (Shift for fine steps), Enter to keep, Esc to put back.</p>
    <p class="workshop__sr" aria-live="polite" role="status" data-testid="workshop-live">{{ feedback.live_text.value }}</p>
    <button v-if="is_rebuild_offered" type="button" class="workshop__problem" data-testid="workshop-rebuild-view" @click="rebuild_view">Rebuild view</button>
    <p v-if="halt_note !== null" class="workshop__problem" role="status" data-testid="workshop-halt-note" @click="halt_note = null">{{ halt_note }}</p>
    <p v-if="store.problem !== null" class="workshop__problem" role="alert" data-testid="workshop-problem">{{ store.problem.message }}</p>

    <aside v-if="selected_table && !view_machine && !parcel_id" class="workshop__item" data-testid="table-selection">
      <strong>{{ selected_table.label }}</strong>
      <button type="button" @click="delete_selected">Delete table</button>
    </aside>
    <aside v-if="selected !== null && selected.item_id === card_id && view_machine === null && parcel_id === null" class="workshop__item" data-testid="workshop-item-panel">
      <strong>{{ selected.name }}</strong>
      <small>{{ selected.catalogue_id }}</small>
      <label class="workshop__link">Name <input :value="name_shown" maxlength="80" data-testid="item-rename" @input="name_draft = { item_id: selected.item_id, text: ($event.target as HTMLInputElement).value }" @change="rename_selected(($event.target as HTMLInputElement).value)"></label>
      <template v-if="is_machine(selected)">
        <Button size="small" :label="selected.state.powered ? 'Switch off' : 'Switch on'" data-testid="item-power" :disabled="is_switching" @click="toggle_power(selected)" />
        <Button size="small" text label="Work light" :aria-pressed="work_light(selected.item_id)" data-testid="item-work-light" @click="toggle_work_light(selected.item_id, selected.state.powered)" />
        <Button size="small" label="Open the machine view" data-testid="item-machine-view" @click="enter_machine(selected.item_id)" />
        <router-link v-if="selected_session !== null" :to="{ name: 'simulation', params: { session_id: selected_session } }" data-testid="item-simulation">Show in the Simulation tab</router-link>
      </template>
      <Button v-if="is_computer(selected)" size="small" label="Use this computer" data-testid="item-use" @click="laptop.use(selected)" />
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
      <DeviceTarget v-if="is_pendant(selected) || is_computer(selected)" :key="selected.item_id" :device="selected.item_id" test_id="item-link" />
      <Button size="small" text label="Close" @click="selected_id = null" />
    </aside>

    <ItemMenu v-if="menu !== null && menu_item !== null" :name="menu_item.name" :x="menu.x" :y="menu.y" :abilities="abilities_of(menu_item, store.catalogue)" @act="action => item_do(menu!.item_id, action, menu!)" @close="menu = null" />
    <GroupBar v-if="view_machine === null && parcel_id === null" :count="group.size" @put_away="group_command(item_id => ({ put_away: { item_id } }))" @remove="group_command(item_id => ({ delete_item: { item_id } }))" @clear="group = new Set()" />
    <HudStrip v-show="is_hud_shown && view_machine === null && parcel_id === null" :bench_index="bench_index" @go="index => go_to(index)" @locate="locate" @inventory="is_inventory_open = !is_inventory_open" @photo="save_photo" />
    <ItemRing v-if="ring !== null && ring_item !== null && !is_computer_open && parcel_id === null && view_machine === null" :name="ring_item.name" :state="ring_item.state.powered ? '(on)' : ''" :x="ring.x" :y="ring.y" :bottom="ring.bottom" :can_move="abilities_of(ring_item, store.catalogue).can_move" :can_turn="abilities_of(ring_item, store.catalogue).can_turn" @act="action => item_do(ring!.item_id, action, ring!)" @pointerenter="item_ring.keep" @pointerleave="item_ring.release" />
    <TrashPanel v-if="is_trash_open" :items="trashed" @restore="item_id => store.send([{ restore_item: { item_id } }])" @close="is_trash_open = false" />
    <SettingsPanel v-if="is_settings_open && store.settings !== null" :settings="store.settings" @change="(key, value) => store.change_setting(key, value)" @close="is_settings_open = false" />
    <PlateWorkbench v-if="plate_id !== null" :key="plate_id" :name="plate_name" :initial="plate_look" :saved="plate_styles" @commit="hang_plate" @close="plate_id = null" />
    <KeyHelpPanel v-if="is_help_open" />
    <aside v-if="is_inventory_open && store.workshop !== null" class="workshop__inventory" aria-label="Inventory" data-testid="workshop-inventory">
      <InventoryApp :items="store.items" :workshop="store.workshop" @locate="id => { is_inventory_open = false; locate(id); }" />
    </aside>
    <FirstSteps v-if="is_note_open && view_machine === null && parcel_id === null" :steps="steps" :hidden="false" @hide="is_note_open = false" />
    <RoomOverlay :style="view_machine ? { '--toast-top': '10rem' } : {}" :hint="hint" :toasts="view_machine ? toasts.filter(t => !t.detail) : toasts" :tag="tag" @name="save_tag" />

    <ComputerScreen v-if="is_computer_open" ref="computer_screen" :key="computer?.item_id" :laptop_id="computer?.item_id" :device_name="computer?.name" :has_control="store.has_ordered_machine" :is_dropping="laptop.is_dragging.value" :drop_label="laptop.drop_target.value?.label" :notice="laptop.notice.value" @dismiss="laptop.notice.value = null" @file_drag="laptop.begin_drag" @close="is_computer_open = false" @shut="laptop.shut">
      <template #browser><ShopPanel :entries="store.catalogue" :basket="store.basket" @order="order" @add="id => store.add_to_basket(id)" @set_quantity="(id, quantity) => store.set_basket_quantity(id, quantity)" @checkout="checkout" :orders="store.workshop?.orders ?? []" :benches="delivery_benches" :designs="store.designs" @load_designs="store.load_designs" @order_design="order_design" /></template>
      <template #control><ControlApp :key="control_key" :device="computer?.item_id" :board="control_board" :target="computer_target" :link_mode="computer_mode" @refresh="refresh_boards" /></template>
      <template #monitor="{ open_app }"><MachineMonitor :device="computer?.item_id" @open_app="open_app" @visit="id => { is_computer_open = false; enter_machine(id); }" /></template>
      <template #camera><CameraApp :items="store.items" /></template>
      <template #inventory><InventoryApp :items="store.items" :workshop="store.workshop" @locate="locate" /></template>
    </ComputerScreen>
    <ControlScreenDock :anchor="() => view_machine ? scene?.display_anchor(view_machine.item_id) : null" :directory="directory" :focused_item="view_machine?.item_id ?? (selected && is_machine(selected) ? selected.item_id : undefined)" :shortcuts="!is_computer_open && !pendant_item" :owns_escape="false" />
    <PendantPanel ref="pendant_panel" @shift_tray="(dx, dz) => scene?.tray.nudge(dx, dz)" v-if="pendant_item !== null" :key="pendant_key" :is_clear="view_machine !== null" :name="pendant_item.name" :item_id="pendant_item.item_id" :machine_name="pendant_machine?.name ?? null" :board="pendant_board" @close="pendant_id = null" />
  </main>
</template>

<script setup lang="ts">
// External
import { IconArrowBackUp } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, onBeforeUnmount, onMounted, ref, watch, nextTick } from 'vue';

// Ours
import type { WorkshopCommand, Item, Location } from '@shared-types/generated';
import CameraApp from '../components/workshop/CameraApp.vue';
import ComputerScreen from '../components/workshop/ComputerScreen.vue';
import DeviceTarget from '../components/workshop/DeviceTarget.vue';
import MachineMonitor from '../components/workshop/MachineMonitor.vue';
import ControlApp from '../components/workshop/ControlApp.vue';
import FirstSteps from '../components/workshop/FirstSteps.vue';
import ItemMenu from '../components/workshop/ItemMenu.vue';
import ItemRing from '../components/workshop/ItemRing.vue';
import RoomOverlay from '../components/workshop/RoomOverlay.vue';
import KeyHelpPanel from '../components/workshop/KeyHelpPanel.vue';
import TrashPanel from '../components/workshop/TrashPanel.vue';
import PlateWorkbench from '../components/workshop/PlateWorkbench.vue';
import SettingsPanel from '../components/workshop/SettingsPanel.vue';
import { type PlateLook, DEFAULT_LOOK, PLATE_ID, load_styles, look_of_item, same_look, save_styles, with_saved_look } from '../workshop/plate_style';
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
import PanelAccess from '../components/workshop/PanelAccess.vue';
import PendantPanel from '../components/workshop/PendantPanel.vue';
import { use_machine_rail } from '../workshop/use_machine_rail';
import { is_room_complete, use_room_still } from '../workshop/room_still';
import MachineRail from '../components/workshop/MachineRail.vue';
import ControlScreenDock from '../components/workshop/ControlScreenDock.vue';
import { use_control_screen_store } from '../stores/control_screen';
import { control_screen_of_tag, panel_button_of_tag } from '../workshop/control_screen';
import { cables, mounted_on, powered_target, resolve_link, walkable_ids } from '../workshop/links';
import { use_laptop } from '../workshop/use_laptop';
import { use_device_board } from '../workshop/use_device_board';
import { cycle } from '../workshop/keyboard';
import { normalize_failure, use_action_feedback } from '../workshop/action_feedback';
import { use_room_keys } from '../workshop/use_room_keys';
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
import type { PlacementProposal } from '../workshop/group_move';
import { use_emergency_stop } from '../workshop/use_emergency_stop';
import { use_feed_dial } from '../workshop/use_feed_dial';
import { use_power_switch } from '../workshop/use_power_switch';
import { use_workshop_store } from '../stores/workshop';
import { level_above } from '../three/workshop/camera_levels';
import { camera_sample, item_under, screen_of } from '../three/workshop/test_points';
import { use_group_selection } from '../workshop/use_group_selection';
import { use_workshop_view_memory } from '../workshop/use_workshop_view_memory';
import { use_ui_preferences_store } from '../stores/ui_preferences';
import { WorkshopScene } from '../three/workshop/WorkshopScene';
import { room_breakdown } from '../three/workshop/room_breakdown';
import type { FocusLevel } from '../workshop/tuning';
import type { ItemPart } from '../three/workshop/part_role';

/** `/workshop`: the virtual workshop (plan 20). Presentation only; every change is a server-validated command. */
const store = use_workshop_store();
const control_screen = use_control_screen_store();
watch(() => control_screen.dock_px, px => scene?.set_view_shift(px));
function on_panel_tag(item_id: string, tag: string): boolean {
    if (tag === 'button:work_light' || tag === 'button:light') { toggle_work_light(item_id, store.workshop?.items[item_id]?.state.powered === true); return true; }
    const screen = control_screen_of_tag(tag);
    if (screen !== null) { sound.play('click'); selected_id.value = item_id; control_screen.open(screen, item_id); return true; }
    const button = panel_button_of_tag(tag); if (button === 'power') flip_power(item_id); else if (button !== null) control_screen.press_button(button, item_id);
    return button !== null;
}
const canvas = ref<HTMLCanvasElement | null>(null);
const level = ref<FocusLevel>('overview');
const view_preferences = use_ui_preferences_store();
watch(() => view_preferences.value.is_auto_camera, wanted => scene?.navigation.set_auto(wanted));
const bench_index = ref(0);
const selected_id = ref<string | null>(null);
const table_id = ref<string | null>(null);
const selected_table = computed(() => store.workshop?.slots.find(slot => slot.slot_id === table_id.value && 'machine_stand' in slot.kind));
const is_settings_open = ref(false);
const backdrop = ref(0);
/** Keep the choice while changing machines. */
function set_backdrop(mode: number): void { backdrop.value = mode; scene?.backdrop(mode); }
const is_inventory_open = ref(false);
const is_help_open = ref(false);
const services = use_services();

const halt_note = ref<string | null>(null);
const feedback = use_action_feedback();
const is_rebuild_offered = ref(false);
// A notice is already in the player's words; a failure the store reports is put in them, once per three seconds.
watch(() => store.announcement, note => { if (note !== null) feedback.live_text.value = note.text; });
watch(() => store.problem, problem => { if (problem) feedback.report(normalize_failure(typeof problem === 'string' ? problem : JSON.stringify(problem)), 'store'); });
let rebuild_timer = 0;
/** Last resort when the graphics driver never returns the view: build the whole page again. */
function rebuild_view(): void { window.location.reload(); }
const LOST_VIEW = 'The 3D view was lost by the graphics driver; it comes back by itself. Reload the page if it does not.';
const { powered_count, halt_all } = use_emergency_stop({ store, services, halt_note, is_machine, play_alarm: () => sound.play('emergency'), before_stop: only => { feed.cancel(only); scene?.dials.invalidate_for_stop(only); pendant_panel.value?.cancel_drag(); } });
/** What the player has typed in the name field and not yet confirmed; it survives any re-render of the page. */
const name_draft = ref<{ item_id: string; text: string } | null>(null);
const name_shown = computed(() => (name_draft.value !== null && name_draft.value.item_id === selected.value?.item_id ? name_draft.value.text : selected.value?.name ?? ''));
function rename_selected(name: string): void {
    name_draft.value = null;
    if (selected.value !== null && name.trim() !== '') void store.send([{ rename_item: { item_id: selected.value.item_id, name: name.trim() } }]);
}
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
    if (!['rotate', 'left', 'rotate_eighth', 'left_eighth', 'reset_turn'].includes(action)) item_ring.drop();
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
    const at = scene?.screen_box(id);
    return box === undefined || at === undefined || at === null ? null : { x: box.left + at.x, y: box.top + at.top, bottom: box.top + at.bottom };
});
const { ring } = item_ring;
const ring_item = computed(() => (ring.value === null || menu.value !== null || moving.value !== null ? null : store.workshop?.items[ring.value.item_id] ?? null));
const pendant_panel = ref<InstanceType<typeof PendantPanel> | null>(null);
const pendant_id = ref<string | null>(null);
const pendant_machine = computed(() => pendant_item.value === null || store.workshop === null ? null : resolve_link(store.workshop, pendant_item.value));

const pendant_item = computed(() => (pendant_id.value === null ? null : store.workshop?.items[pendant_id.value] ?? null));
let scene: WorkshopScene | null = null, daylight_timer = 0, resize: ResizeObserver | null = null;
const card_id = ref<string | null>(null); // a card is read on request: a click selects, a second one opens it
const { live_note, directory, refresh_boards, tag, write_tag, save_tag, hint, is_note_open, toasts, steps, use_prop, show_state, handle_tool, instruments, announce, absent } = use_room_play(store, () => scene, { read: (tool, machine) => instrument_reading({ check_height, measure, read_temperature, remove_print, height_reading }, tool, machine), services, open_bin: () => { is_trash_open.value = !is_trash_open.value; }, halt: () => { if (powered_count.value > 0) void halt_all(); else sound.play('refuse'); } });
const bench_count = computed(() => store.workshop?.slots.length ?? 0);
const is_grid_on = ref(false);
const focus_label = computed(() => (level.value === 'row' ? `Whole row, ${store.workshop?.slots.length ?? 0} benches` : `${store.workshop?.slots[bench_index.value]?.label ?? 'Workshop'}: ${level.value}`));
const group = ref<ReadonlySet<string>>(new Set());
const selected = computed<Item | null>(() => (selected_id.value === null || group.value.size > 1 ? null : store.workshop?.items[selected_id.value] ?? null));
const selected_session = computed(() => selected.value ? directory.value.get(powered_target(selected.value)?.board_id ?? '')?.session_id ?? null : null);
function is_machine(item: Item): boolean { return typeof item.kind !== 'string' && 'machine' in item.kind; }
function is_computer(item: Item): boolean { return item.kind === 'computer'; }
const { work_note, height_reading, check_height, measure, read_temperature, save_shape, fits_machine, host_choices, work_contents, put_on_machine, take_off, release_tool, save_drawing, remove_print, adjust_stock, move_on_bed } = use_machine_fitting(store);
function is_parcel(item: Item): boolean { return item.kind === 'parcel'; }
function is_pendant(item: Item): boolean { return item.kind === 'pendant'; }
watch(selected_table, table => { if (!table) table_id.value = null; });
watch(selected_id, id => { if (id !== null) table_id.value = null; scene?.set_selected(id); });
watch(() => store.settings?.sound, enabled => { if (enabled !== undefined) set_workshop_enabled(enabled); }, { immediate: true });
watch(() => store.settings?.reduced_motion ?? false, forced => { scene?.set_reduced_motion(forced || window.matchMedia('(prefers-reduced-motion: reduce)').matches); });
watch(() => store.settings?.high_contrast ?? false, value => { scene?.set_high_contrast(value); });
watch(daylight_mode, mode => { scene?.set_daylight(mode); });
watch(() => store.settings?.interface_scale_percent ?? 100, apply_interface_scale);
watch(() => store.problem, problem => { if (problem !== null) sound.play('refuse'); });

const { auto_camera, following, detail_label, follow_problem, prepare_machine } = use_machine_rail({ bench_index, work_note, pendant_id });
use_room_still({ canvas, scene: () => scene, is_complete: () => is_room_complete(scene, store.workshop, store.items) }); // The last room picture until the live room is complete.
const close_views = use_close_views(store, () => scene, { prepare: prepare_machine, selected_id, use_pendant: item => void open_pendant(item), put_on_machine: (item, id, place) => put_on_machine(item, id, place), take_off: id => take_off(id), move_on_bed: (id, place) => move_on_bed(id, place), adjust_stock: (id, step) => adjust_stock(id, step), use_tool: handle_tool, say: words => announce({ id: 'tool', title: words, detail: '' }), halt: id => void halt_all(id) });
const { neighbours, view_machine, parcel_id, unbox_prompt, enter_machine, start_unbox, leave_view, open_laptop } = close_views;
const feed = use_feed_dial({ store, services, dials: () => scene?.dials ?? null, focus: () => view_machine.value?.item_id ?? selected_id.value ?? undefined, board: id => directory.value.get(powered_target(store.workshop?.items[id] ?? null)?.board_id ?? '') });
const panel_targets = computed(() => view_machine.value ? [view_machine.value] : selected.value && is_machine(selected.value) ? [selected.value] : []);
function toggle_panel(panel: 'trash' | 'help' | 'settings'): void {
    const flag = panel === 'trash' ? is_trash_open : panel === 'help' ? is_help_open : is_settings_open;
    flag.value = !flag.value;
}
/** Name plates are shop items: the plate whose workbench is open, and the styles on the pile (kept in the browser). */
const plate_id = ref<string | null>(null);
const plate_item = computed(() => plate_id.value === null ? undefined : store.workshop?.items[plate_id.value]);
const plate_styles = ref(load_styles());
const plate_name = computed(() => plate_item.value?.name ?? '');
const plate_look = computed(() => (plate_item.value === undefined ? null : look_of_item(plate_item.value)) ?? DEFAULT_LOOK);
/** Keeps the written name and look on the plate; a look nobody has on the pile yet joins it for the other plates. */
function hang_plate(name: string, look: PlateLook): void {
    const item_id = plate_id.value;
    plate_id.value = null;
    if (item_id === null) return;
    const before = store.workshop?.items[item_id];
    const grown = with_saved_look(plate_styles.value, look);
    if (grown.length !== plate_styles.value.length) { plate_styles.value = grown; save_styles(grown); }
    const commands: WorkshopCommand[] = [];
    if (before !== undefined && name !== before.name) commands.push({ rename_item: { item_id, name } });
    if (before === undefined || !same_look(look, look_of_item(before) ?? DEFAULT_LOOK)) commands.push({ set_plate_look: { item_id, panel: look.panel_id, stencil: look.stencil_id, pen: look.pen_id } });
    if (commands.length > 0) void store.send(commands);
    sound.play('rename');
}
function sync_scene(): void { if (scene !== null && store.workshop !== null) scene.sync(store.workshop, store.catalogue, cables(store.workshop, is_wired)); }
/** Where a bench's name plate is on the canvas, for tests. */
function plate_position(slot_id: string): { x: number; y: number } | null {
    const plate = Object.values(store.workshop?.items ?? {}).find(item => item?.catalogue_id === PLATE_ID && typeof item.location !== 'string' && 'wall' in item.location && item.location.wall.slot === slot_id);
    return plate === undefined ? null : scene?.screen_position(plate.item_id) ?? null;
}
function show(next_bench: number, next_level: FocusLevel, save = true): void {
    table_id.value = null;
    item_ring.drop();
    if (view_machine.value !== null || parcel_id.value !== null) leave_view();
    bench_index.value = next_bench; level.value = next_level; scene?.focus_on(next_bench, next_level);
    refresh_drawers();
    if (save) save_room_view();
}
const { save_room_view, restore_room_view } = use_workshop_view_memory({
    workshop: () => store.workshop, scene: () => scene, current_focus: () => ({ bench: bench_index.value, level: level.value }),
    show: (bench, focus) => show(bench, focus, false), preferences: view_preferences,
});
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
/** Follow only this order, including floor deliveries. Leave the seal intact until the player acts. */
async function receive_order(changed: string[]): Promise<void> {
    is_computer_open.value = false;
    await nextTick();
    const parcel = sealed_parcels.value.find(item => changed.includes(item.item_id));
    if (!parcel) return;
    const target = focus_for(parcel.location, store.workshop);
    show(target?.bench_index ?? bench_index.value, 'overview');
    group.value = new Set();
    if (skip_unboxing.value) return; // The arrival watcher already owns unpacking.
    if (store.settings?.quick_add === true) await store.unpack(parcel.item_id);
    else start_unbox(parcel.item_id, 'delivery');
}
async function checkout(slot_id: string | null): Promise<void> {
    const done = await store.checkout(slot_id);
    if (done.is_ok) await receive_order(done.changed);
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
    const done = await store.order(catalogue_id, 1);
    if (done.is_ok) await receive_order(done.changed);
}
async function order_design(machine_id: string): Promise<void> {
    const changed = await store.order_design(machine_id);
    if (changed) await receive_order(changed);
}
const { is_switching, toggle_power, flip_power } = use_power_switch({ store, refresh_boards, work_note, sync_scene, play_click: () => sound.play('click'), set_pending: (id, on) => scene?.set_power_pending(id, on) });
const work_light_changes = ref(0);
function work_light(id: string): boolean { void work_light_changes.value; return scene?.work_lights.get(id) === true; }
function toggle_work_light(id: string, powered: boolean): void { scene?.work_lights.set(id, !work_light(id)); work_light_changes.value++; if (powered) sound.play('work_light_relay'); }
async function delete_selected(): Promise<void> {
    if (selected_table.value) {
        await store.send([{ remove_slot: { slot_id: selected_table.value.slot_id } }]);
        return;
    }
    if (selected_id.value !== null) await store.delete_item(selected_id.value);
    selected_id.value = null;
}
const computer_screen = ref<InstanceType<typeof ComputerScreen> | null>(null);
const laptop = use_laptop({
    directory: () => directory.value, refresh_boards, screen: () => computer_screen.value,
    fold: id => { if (scene?.is_lid_open(id)) scene.set_lid(id, false); },
});
const { is_open: is_computer_open, computer, target: computer_target, mode: computer_mode, key: control_key, board: control_board } = laptop;
const { key: pendant_key, board: pendant_board } = use_device_board({
    device: () => pendant_id.value, target: () => pendant_machine.value, directory: () => directory.value,
});
/** Let the device watcher resolve the link after queued edits have settled. */
async function open_pendant(item: Item): Promise<void> {
    await store.settled();
    const host = view_machine.value;
    if (host && (!store.workshop || resolve_link(store.workshop, item)?.item_id !== host.item_id)) {
        work_note.value = `${item.name} controls a different machine.`;
        return;
    }
    pendant_id.value = item.item_id;
}

function is_wired(item: Item): boolean {
    return store.catalogue.find(entry => entry.id === item.catalogue_id)?.compat.includes('link:wired') ?? false;
}

const { choose, group_command } = use_group_selection({
    store, scene: () => scene, view_machine: () => view_machine.value, group, selected_id, click_item, open_pendant,
});
let refusal_timer = 0;
function placement_note(reason: string): void {
    window.clearTimeout(refusal_timer);
    halt_note.value = reason;
    refusal_timer = window.setTimeout(() => { if (halt_note.value === reason) halt_note.value = null; }, 2500);
}
async function drop(item_id: string, proposal: PlacementProposal): Promise<void> {
    const origin = scene, generation = scene_serial;
    if (!await release_tool(item_id)) { sync_scene(); return; }
    const result = await store.place(proposal, contact => {
        if (generation !== scene_serial || origin !== scene || !origin || document.hidden) return;
        if (origin.synced_workshop !== store.workshop) sync_scene();
        origin.accepted(contact);
    });
    if (!result.is_ok) sync_scene();
}
/** A frame selects, a core goes in (spec 07 section 7.32). Keys and menus act on the core. */
function click_item(item_id: string, part: ItemPart = 'core'): void {
    const item = store.workshop?.items[item_id];
    if (item === undefined) return;
    card_id.value = selected_id.value === item_id ? item_id : null;
    selected_id.value = item_id;
    sound.play('pick');
    const host = mounted_on(item);
    if (is_computer(item)) { if (open_laptop(item, part)) laptop.use(item); }
    else if (is_pendant(item)) void open_pendant(item);
    else if (is_parcel(item)) start_unbox(item_id);
    else if (is_machine(item)) { if (part === 'core') enter_machine(item_id); else if (item.state.powered) void refresh_boards(); }
    else if (host !== null) enter_machine(host); // a thing lying on a machine is part of its work area, whatever the zoom
}
function select_walk(step: 1 | -1): void {
    const id = cycle(walkable_ids(store.workshop, store.visible_items), selected_id.value, step);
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
const root = ref<HTMLElement | null>(null);
let scene_serial = 0;
const { on_key } = use_room_keys({
    root, scene: () => scene, scene_serial: () => scene_serial, keyboard_move, close_views, control_screen, store,
    flags: { table_id, menu, is_trash_open, is_inventory_open, is_help_open, is_settings_open, plate_id, is_computer_open, pendant_id, group, selected_id, level, is_hud_shown, is_grid_on },
    actions: { halt_all, powered_count: () => powered_count.value, open_menu_by_key, select_walk, click_item, delete_selected, turn_selected, write_tag, use_prop, go_to, go_up, show, bench_index: () => bench_index.value, leave_view },
});
watch(() => [store.workshop, store.catalogue], sync_scene);
watch(is_computer_open, open => sound.play(open ? 'laptop_open' : 'laptop_close'));
watch([is_settings_open, is_inventory_open, is_help_open, is_trash_open], (now, before) => sound.play(now.filter(Boolean).length > before.filter(Boolean).length ? 'panel_open' : 'panel_close'));
watch(menu, (now, before) => { if (now !== null && before === null) sound.play('menu'); });
// A nearest link can move when power changes. Never operate a different machine behind the close view.
watch([() => view_machine.value?.item_id, () => pendant_machine.value?.item_id], ([host, target], [previous]) => {
    if (previous !== host || (host && host !== target)) pendant_id.value = null;
});
watch(pendant_id, id => sound.play(id === null ? 'panel_close' : 'panel_open'));
watch(is_grid_on, () => sound.play('toggle'));
watch(group, (ids, before) => { if (ids.size > before.size) sound.play('select'); });
watch(bench_index, () => sound.play('step_view'));
watch(level, () => sound.play('view'));
// A removed bench must not stay in view.
watch(bench_count, count => { if (count > 0 && bench_index.value >= count) show(count - 1, level.value); });

onMounted(async () => {
    window.addEventListener('keydown', on_key);
    // The renderer, lights and reflections are built while the workshop data is on its way, not after it arrived.
    const loaded = store.load();
    if (canvas.value === null) { await loaded; store.follow(); return; }
    scene_serial++;
    scene = new WorkshopScene(canvas.value, {
        rail_state: (reason, active, label, auto) => { follow_problem.value = reason; following.value = active; detail_label.value = label; auto_camera.value = auto; },
        on_auto_camera: wanted => view_preferences.update({ is_auto_camera: wanted }),
        views: view_preferences, navigation_note: text => { work_note.value = text; },
        is_pending: store.is_pending, on_item_click: choose, on_box_select: ids => { group.value = new Set(ids); selected_id.value = ids[0] ?? null; }, on_item_drop: (id, to) => { item_ring.drop(); void drop(id, to); }, on_item_pickup: () => { item_ring.drop(); sound.play('pick'); }, on_item_turn: (id, heading_deg) => { void store.send([{ rotate_item: { item_id: id, yaw_deg: heading_deg } }]).then(sync_scene); },
        can_mount: id => { const item = store.workshop?.items[id]; return item !== undefined && fits_machine(item); }, on_item_mount: (id, machine_id, place) => { item_ring.drop(); void close_views.mount(id, machine_id, place).then(sync_scene); }, on_tray_drop: id => { void take_off(id).then(sync_scene); }, on_unboxed: close_views.unboxed, on_part_sound: name => { sound.play(name); }, on_cancel: () => { sound.play('drop'); sync_scene(); }, on_item_blocked: (_id, reason) => { placement_note(reason); feedback.report('placement_rejected', _id); sound.play('refuse'); },
        on_table_select: index => {
            show(index, 'overview');
            group.value = new Set();
            selected_id.value = null;
            table_id.value = store.workshop?.slots[index]?.slot_id ?? null;
        },
        on_focus_request: (index, next_level) => show(index, next_level), on_drawer_change: (slot, drawer) => { drawer_moved(slot, drawer); save_room_view(); },
        on_prop: use_prop, on_power: flip_power, on_panel_tag, dial: feed.bridge, on_estop: id => void halt_all(id), on_tool: handle_tool, instruments, absent_tools: absent, on_bin_drop: id => { selected_id.value = null; void store.delete_item(id).then(sync_scene); sound.play('trash'); }, on_hint: next => { hint.value = next; },
        on_item_context: (id, x, y) => { selected_id.value = id; menu.value = { item_id: id, x, y }; },
        on_pendant_lift: () => { pendant_panel.value?.cancel_drag(); pendant_id.value = null; }, on_view_lost: () => { control_screen.close(); pendant_id.value = null; leave_view(); },
        on_item_hover: item_ring.hover, on_item_double: id => { if (store.workshop?.items[id]?.catalogue_id === PLATE_ID) plate_id.value = id; else if (view_machine.value === null && parcel_id.value === null) locate(id); }, on_leave_request: () => { if (pendant_id.value) pendant_id.value = null; else leave_view(); },
    }); scene.work_lights.on_preference = () => { work_light_changes.value++; };
    // The 3D library rebuilds its own state on restore; the player only needs to know why the room went blank.
    const view_lost = (event: Event): void => {
        event.preventDefault(); // without this the browser never offers the context back
        scene?.release_input();
        feedback.report('graphics_lost');
        halt_note.value = LOST_VIEW;
        window.clearTimeout(rebuild_timer);
        rebuild_timer = window.setTimeout(() => { is_rebuild_offered.value = true; }, 4000);
    };
    const view_restored = (): void => {
        window.clearTimeout(rebuild_timer);
        is_rebuild_offered.value = false;
        if (halt_note.value === LOST_VIEW) halt_note.value = null;
        feedback.clear('graphics_lost');
        sync_scene();
        scene?.wake();
    };
    canvas.value.addEventListener('webglcontextlost', view_lost);
    canvas.value.addEventListener('webglcontextrestored', view_restored);
    onBeforeUnmount(() => { window.clearTimeout(rebuild_timer); canvas.value?.removeEventListener('webglcontextlost', view_lost); canvas.value?.removeEventListener('webglcontextrestored', view_restored); });
    await loaded;
    store.follow();
    // Left the page while the data was loading: the scene is already disposed.
    if (scene === null) return;
    scene.set_high_contrast(store.settings?.high_contrast ?? false);
    scene.set_view_shift(control_screen.dock_px);
    scene.navigation.set_auto(view_preferences.value.is_auto_camera);
    scene.set_daylight(daylight_mode.value);
    daylight_timer = window.setInterval(() => { scene?.set_daylight(daylight_mode.value); }, 60_000);
    apply_interface_scale(store.settings?.interface_scale_percent ?? 100);
    scene.set_reduced_motion((store.settings?.reduced_motion ?? false) || window.matchMedia('(prefers-reduced-motion: reduce)').matches);
    if (import.meta.env.DEV) (window as unknown as { __workshop?: unknown }).__workshop = { photo: () => scene?.photo() ?? null, breakdown: () => scene && room_breakdown(scene.room), dial_state: (id: string) => scene?.dials.state(id), placement: () => scene?.placement_sample(), camera: () => scene && camera_sample(scene), open_control_screen: (id: string) => { control_screen.open(control_screen_of_tag('screen:control:5.0')!, id); }, open_computer: (id?: string) => { const item = id === undefined ? undefined : store.workshop?.items[id]; if (item !== undefined) laptop.use(item); else is_computer_open.value = true; }, select: (id: string) => { selected_id.value = card_id.value = id; }, drawer_open: () => open_drawer_index.value, screen_position: (id: string) => scene?.screen_position(id) ?? null, counters: () => ({ ...scene?.gate_counters, canvases: document.querySelectorAll('canvas').length, dom_nodes: document.getElementsByTagName('*').length }), plate_position, lamp_head: (id: string, joint?: 'yaw' | 'shoulder' | 'elbow' | 'tilt') => scene?.lamp_head_position(id, joint) ?? null, hit_names: (x: number, y: number) => scene?.hit_chain(x, y) ?? null, node_pose: (name: string, id: string) => { let found: { position: { toArray(): number[] }; rotation: { toArray(): unknown[] } } | null = null; scene?.room.traverse(n => { if (found === null && n.name === name) { let o: typeof n | null = n; while (o !== null && o.name !== `item:${id}`) o = o.parent; if (o !== null) found = n; } }); return found === null ? null : { position: (found as { position: { toArray(): number[] } }).position.toArray(), rotation: (found as { rotation: { toArray(): unknown[] } }).rotation.toArray().slice(0, 3) }; }, where: (name: string, id?: string) => scene === null ? null : screen_of(scene.room, scene.eye.camera, scene.canvas, name, id), under: (x: number, y: number) => scene === null ? null : item_under(scene.room, scene.eye.camera, scene.canvas, x, y), inspection: () => scene?.parts.live_tiles?.inspection_sample() ?? null, held_tool: () => scene?.rail.held ?? null, unbox_exit: () => scene?.exit.is_busy ?? false };
    resize = new ResizeObserver(() => scene?.resize());
    resize.observe(canvas.value);
    // The data watcher has usually built the room from this very answer already; a second build would only cost time.
    if (scene.synced_workshop !== store.workshop) sync_scene();
    show_state();
    show(0, 'overview', false);
    await restore_room_view();
    if (scene !== null) await refresh_boards();
});
onBeforeUnmount(() => {
    window.clearTimeout(refusal_timer);
    window.clearInterval(daylight_timer);
    window.removeEventListener('keydown', on_key);
    apply_interface_scale(100);
    store.unfollow();
    resize?.disconnect();
    scene?.dispose();
    feed.cancel(null); scene = null;
});
</script>
<style scoped src="./workshop.css"></style>
