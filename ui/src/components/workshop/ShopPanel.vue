<template>
  <section class="shop" data-testid="shop">
    <BrowserBar :address="address" @go="go" @reload="reload_count += 1" />
    <header class="shop__head">
      <IconShoppingCart :size="18" aria-hidden="true" /> <strong>robosprout</strong>
      <span class="shop__tag">a pretend shop: free, instant, no outside network</span>
      <Button size="small" text class="shop__basket-button" :aria-label="`Basket, ${basket_count} items`" data-testid="shop-basket-toggle" @click="show_basket = !show_basket">
        <IconShoppingCart :size="16" /> Basket ({{ basket_count }})
      </Button>
      <Button size="small" text data-testid="shop-orders" :aria-pressed="view === 'orders'" @click="view = view === 'orders' ? 'browse' : 'orders'"><IconPackage :size="16" /> Orders ({{ orders.length }})</Button>
      <Button size="small" text data-testid="shop-wishlist" :aria-pressed="view === 'wishlist'" @click="view = view === 'wishlist' ? 'browse' : 'wishlist'"><IconHeart :size="16" /> Wishlist ({{ wishlist.length }})</Button>
      <Button size="small" text data-testid="shop-designs" :aria-pressed="view === 'designs'" @click="show_designs"><IconTool :size="16" /> Your designs</Button>
      <Button size="small" text aria-label="Design a machine with the wizard" data-testid="shop-wizard" :aria-pressed="view === 'wizard'" @click="view = view === 'wizard' ? 'browse' : 'wizard'"><IconWand :size="16" /> Design a machine</Button>
    </header>

    <p v-if="offline_address !== null" role="status" data-testid="browser-offline">This workshop has no internet: there is no page at "{{ offline_address }}". Press Home to return to the shop.</p>

    <iframe v-else-if="view === 'wizard'" :key="reload_count" class="shop__wizard" title="Machine wizard" :src="embed_url('/configuration')" data-testid="shop-wizard-frame" />

    <section v-else-if="view === 'help'" class="shop__orders" aria-label="Help" data-testid="shop-help">
      <h3>How the workshop shop works</h3>
      <ol>
        <li>Add things to the basket and order them. Everything is free and arrives at once.</li>
        <li>Open the parcel on the bench to unpack what you ordered.</li>
        <li>Machines need power and a cable to the computer before the control program can use them.</li>
        <li>"Design a machine" builds your own; it then waits under "Your designs".</li>
      </ol>
    </section>

    <section v-else-if="view === 'designs'" class="shop__orders" aria-label="Your designs" data-testid="shop-designs-list">
      <p v-if="designs.length === 0">No design is waiting. Make one with "Design a machine"; it then shows up here.</p>
      <ul v-else class="shop__list">
        <li v-for="design in designs" :key="design.id" class="shop__item">
          <div><strong>{{ design.name }}</strong><small>{{ design.kinematics }}, {{ design.axis_count }} axes. Free, delivered in a parcel.</small></div>
          <Button size="small" label="Have it delivered" :data-testid="`design-order-${design.id}`" @click="emit('order_design', design.id)" />
        </li>
      </ul>
    </section>

    <section v-else-if="view === 'orders'" class="shop__orders" aria-label="Orders" data-testid="shop-orders-list">
      <p v-if="orders.length === 0">Nothing ordered yet.</p>
      <ul v-else class="shop__list">
        <li v-for="order in [...orders].reverse()" :key="order.order_id" class="shop__item">
          <div><strong>Order {{ order.order_id }}</strong><small>{{ order.lines.map(line => `${line.quantity} x ${name_of(line.catalogue_id)}`).join(', ') }}</small></div>
          <Button size="small" severity="secondary" label="Order again" :data-testid="`reorder-${order.order_id}`" @click="reorder(order.lines)" />
        </li>
      </ul>
    </section>

    <section v-else-if="view === 'wishlist'" class="shop__orders" aria-label="Wishlist" data-testid="shop-wishlist-list">
      <p v-if="wishlist.length === 0">Nothing saved. Use the heart on a product.</p>
      <ul v-else class="shop__list">
        <li v-for="id in wishlist" :key="id" class="shop__item">
          <strong>{{ name_of(id) }}</strong>
          <span class="shop__actions">
            <Button size="small" severity="secondary" label="Add to basket" @click="emit('add', id)" />
            <Button size="small" text label="Remove" @click="emit('wish', id)" />
          </span>
        </li>
      </ul>
    </section>

    <section v-else-if="product !== null" class="shop__product" :aria-label="product.name" data-testid="shop-product">
      <Button size="small" text label="Back to the list" data-testid="shop-product-back" @click="product_id = null" />
      <h3>{{ product.name }} <span class="shop__badge" :class="`shop__badge--${product.support}`">{{ support_label(product.support) }}</span></h3>
      <p>{{ product.blurb }}</p>
      <ProductPreview :entry="product" />
      <dl class="shop__facts">
        <dt>Size</dt><dd>{{ product.size_mm[0] }} x {{ product.size_mm[1] }} x {{ product.size_mm[2] }} mm</dd>
        <dt>Mass</dt><dd>{{ (product.mass_g / 1000).toFixed(2) }} kg</dd>
        <dt>Category</dt><dd>{{ product.category }} / {{ product.subcategory }}</dd>
        <dt>Goes</dt><dd>{{ places_of(product) }}</dd>
        <template v-if="product.compat.length > 0"><dt>Works with</dt><dd>{{ product.compat.join(', ') }}</dd></template>
      </dl>
      <p v-if="product.warning" class="shop__warning">{{ product.warning }}</p>
      <p v-if="owned_fit !== null" data-testid="shop-product-fit">{{ owned_fit }}</p>
      <div class="shop__actions">
        <Button size="small" severity="secondary" label="Add to basket" data-testid="shop-product-add" @click="emit('add', product.id)" />
        <Button size="small" :label="product.is_machine ? 'Order machine' : 'Order'" data-testid="shop-product-order" @click="emit('order', product.id)" />
      </div>
      <template v-if="related_items.length > 0">
        <h4>Related</h4>
        <ul class="shop__list"><li v-for="other in related_items" :key="other.id" class="shop__item"><a href="#" @click.prevent="product_id = other.id">{{ other.name }}</a></li></ul>
      </template>
    </section>

    <template v-else>

    <div class="shop__filters">
      <InputText v-model="text" class="shop__search" placeholder="Search the shop (end mill, vise, PLA...)" aria-label="Search the shop" data-testid="shop-search" />
      <div class="shop__row">
        <label>Sort <select v-model="sort" data-testid="shop-sort"><option value="relevance">Best match</option><option value="name">Name</option><option value="size">Size</option><option value="mass">Mass</option></select></label>
        <label v-if="machines.length > 0">Fits my machine
          <select v-model="fits_machine" data-testid="shop-fits"><option value="">Anything</option><option v-for="machine in machines" :key="machine.id" :value="machine.id">{{ machine.name }}</option></select>
        </label>
      </div>
      <label class="shop__check"><input v-model="only_working" type="checkbox" data-testid="shop-only-working" /> Only items that work in the simulation</label>
      <div class="shop__chips" role="group" aria-label="Categories">
        <button type="button" class="shop__chip" :class="{ 'shop__chip--on': category === null }" :aria-pressed="category === null" @click="category = null">All</button>
        <button v-for="entry in categories" :key="entry.category" type="button" class="shop__chip" :class="{ 'shop__chip--on': category === entry.category }" :aria-pressed="category === entry.category" :data-testid="`shop-category-${entry.category}`" @click="category = entry.category">{{ entry.category }} ({{ entry.count }})</button>
      </div>
      <div v-if="category !== null" class="shop__chips" role="group" aria-label="Subcategories">
        <button v-for="entry in subcategories" :key="entry.subcategory" type="button" class="shop__chip" :class="{ 'shop__chip--on': subcategory === entry.subcategory }" :aria-pressed="subcategory === entry.subcategory" @click="subcategory = subcategory === entry.subcategory ? null : entry.subcategory">{{ entry.subcategory }} ({{ entry.count }})</button>
      </div>
    </div>

    <aside v-if="show_basket" class="shop__basket" aria-label="Basket" data-testid="shop-basket">
      <p v-if="basket.length === 0">The basket is empty.</p>
      <ul v-else class="shop__list">
        <li v-for="line in basket" :key="line.catalogue_id" class="shop__item">
          <strong>{{ name_of(line.catalogue_id) }}</strong>
          <small v-if="machine_line(line.catalogue_id) !== null" :data-testid="`basket-footprint-${line.catalogue_id}`">{{ machine_line(line.catalogue_id) }}</small>
          <span class="shop__qty">
            <Button size="small" text :aria-label="`One fewer ${name_of(line.catalogue_id)}`" @click="emit('set_quantity', line.catalogue_id, line.quantity - 1)">-</Button>
            <span :data-testid="`basket-qty-${line.catalogue_id}`">{{ line.quantity }}</span>
            <Button size="small" text :aria-label="`One more ${name_of(line.catalogue_id)}`" @click="emit('set_quantity', line.catalogue_id, line.quantity + 1)">+</Button>
          </span>
          <span class="shop__actions">
            <Button size="small" text label="Save for later" :data-testid="`basket-save-${line.catalogue_id}`" @click="move_to_wishlist(line.catalogue_id)" />
            <Button size="small" text label="Remove" :data-testid="`basket-remove-${line.catalogue_id}`" @click="emit('set_quantity', line.catalogue_id, 0)" />
          </span>
        </li>
      </ul>
      <label v-if="benches.length > 1">Deliver to <select v-model="destination" data-testid="shop-destination"><option value="">The first bench</option><option v-for="bench in benches" :key="bench.slot_id" :value="bench.slot_id">{{ bench.label }}</option></select></label>
      <Button size="small" label="Order everything in the basket" :disabled="basket.length === 0" data-testid="shop-checkout" @click="emit('checkout', destination === '' ? null : destination)" />
    </aside>

    <p class="shop__count" aria-live="polite" data-testid="shop-count">{{ results.length }} items</p>
    <ul class="shop__list">
      <li v-for="entry in shown" :key="entry.id" class="shop__item" :data-testid="`shop-item-${entry.id}`">
        <div>
          <a href="#" class="shop__name" :data-testid="`product-${entry.id}`" @click.prevent="product_id = entry.id"><strong>{{ entry.name }}</strong></a>
          <span class="shop__badge" :class="`shop__badge--${entry.support}`" :title="entry.warning ?? ''">{{ support_label(entry.support) }}</span>
          <small>{{ entry.size_mm[0] }} x {{ entry.size_mm[1] }} x {{ entry.size_mm[2] }} mm, {{ (entry.mass_g / 1000).toFixed(2) }} kg</small>
          <small v-if="entry.blurb">{{ entry.blurb }}</small>
          <small v-if="entry.warning" class="shop__warning">{{ entry.warning }}</small>
        </div>
        <div class="shop__actions">
          <Button size="small" text :aria-label="`${wishlist.includes(entry.id) ? 'Remove' : 'Save'} ${entry.name} ${wishlist.includes(entry.id) ? 'from' : 'to'} the wishlist`" :aria-pressed="wishlist.includes(entry.id)" @click="emit('wish', entry.id)"><IconHeart :size="16" :fill="wishlist.includes(entry.id) ? 'currentColor' : 'none'" /></Button>
          <Button size="small" severity="secondary" label="Add to basket" :data-testid="`basket-add-${entry.id}`" @click="emit('add', entry.id)" />
          <Button size="small" :label="entry.is_machine ? 'Order machine' : 'Order'" :data-testid="`order-${entry.id}`" @click="emit('order', entry.id)" />
        </div>
      </li>
    </ul>
    <Button v-if="results.length > shown.length" size="small" text :label="`Show more (${results.length - shown.length} left)`" data-testid="shop-more" @click="limit += PAGE" />
    </template>
  </section>
</template>

<script setup lang="ts">
// External
import { IconHeart, IconPackage, IconShoppingCart, IconTool, IconWand } from '@tabler/icons-vue';
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import { computed, ref, watch } from 'vue';

// Ours
import type { MachineSummary, Order, OrderLine, ShopEntry } from '@shared-types/generated';
import BrowserBar from './BrowserBar.vue';
import ProductPreview from './ProductPreview.vue';
import { address_of, parse_address } from '../../workshop/shop_address';
import type { ShopView } from '../../workshop/shop_address';
import { embed_url } from '../../workshop/computer_apps';
import { provided_keys, related, search_shop, shop_categories, shop_subcategories, support_label } from '../../workshop/shop_search';
import type { ShopSort } from '../../workshop/shop_search';

const PAGE = 40;
const reload_count = ref(0);

/** Inputs. */
interface Props {
    /** What the shop sells. */
    entries: readonly ShopEntry[];
    /** The shared basket. */
    basket?: readonly OrderLine[];
    /** Saved wishlist ids. */
    wishlist?: readonly string[];
    /** Past orders, oldest first. */
    orders?: readonly Order[];
    /** The benches an order can be delivered to. */
    benches?: readonly { slot_id: string; label: string }[];
    /** Catalogue ids of the machines the player owns (for the Fits my machine filter). */
    owned_machines?: readonly string[];
    /** Wizard designs that are not in the workshop yet. */
    designs?: readonly MachineSummary[];
}
const props = withDefaults(defineProps<Props>(), { basket: () => [], wishlist: () => [], orders: () => [], owned_machines: () => [], benches: () => [], designs: () => [] });
const emit = defineEmits<{
    order: [catalogue_id: string];
    add: [catalogue_id: string];
    set_quantity: [catalogue_id: string, quantity: number];
    checkout: [slot_id: string | null];
    wish: [catalogue_id: string];
    load_designs: [];
    order_design: [machine_id: string];
}>();
function show_designs(): void {
    view.value = view.value === 'designs' ? 'browse' : 'designs';
    if (view.value === 'designs') emit('load_designs');
}

const text = ref('');
const category = ref<string | null>(null);
const only_working = ref(false);
const show_basket = ref(false);
const limit = ref(PAGE);
const view = ref<ShopView>('browse');
const product_id = ref<string | null>(null);
const subcategory = ref<string | null>(null);
const offline_address = ref<string | null>(null);
const address = computed(() => offline_address.value ?? address_of({ view: view.value, product_id: product_id.value, category: category.value }));
function go(typed: string): void {
    const place = parse_address(typed);
    offline_address.value = place === null ? typed.trim() : null;
    if (place === null) return;
    view.value = place.view;
    product_id.value = place.product_id;
    category.value = place.category;
    if (place.view === 'designs') emit('load_designs');
}
const sort = ref<ShopSort>('relevance');
const fits_machine = ref('');
const destination = ref('');
watch([text, category, only_working, subcategory, sort, fits_machine], () => { limit.value = PAGE; });
watch(category, () => { subcategory.value = null; });

const categories = computed(() => shop_categories(props.entries));
const subcategories = computed(() => shop_subcategories(props.entries, category.value));
const machines = computed(() => props.owned_machines.map(id => props.entries.find(entry => entry.id === id)).filter((entry): entry is ShopEntry => entry !== undefined).filter((entry, index, all) => all.findIndex(other => other.id === entry.id) === index));
const fits = computed(() => {
    const machine = machines.value.find(entry => entry.id === fits_machine.value);
    return machine === undefined ? null : provided_keys(machine.tags);
});
const results = computed(() => search_shop(props.entries, { text: text.value, category: category.value, only_working: only_working.value, subcategory: subcategory.value, sort: sort.value, fits: fits.value }));
const product = computed(() => props.entries.find(entry => entry.id === product_id.value) ?? null);
const related_items = computed(() => (product.value === null ? [] : related(props.entries, product.value)));
/** One sentence about whether the product works with a machine the player owns. */
const owned_fit = computed(() => {
    const item = product.value;
    if (item === null || machines.value.length === 0 || item.is_machine) return null;
    const matching = machines.value.filter(machine => search_shop([item], { text: '', category: null, only_working: false, fits: provided_keys(machine.tags) }).length > 0);
    return matching.length > 0 ? `Works with: ${matching.map(machine => machine.name).join(', ')}.` : 'None of your machines uses this.';
});
/** For a machine in the basket: its footprint and where it will stand. */
function machine_line(id: string): string | null {
    const entry = props.entries.find(candidate => candidate.id === id);
    if (entry === undefined || entry.machine === null) return null;
    const place = entry.machine.class === 'standalone' ? 'stands on its own table' : 'sits on a bench';
    return `${entry.size_mm[0]} x ${entry.size_mm[1]} mm footprint, ${place}`;
}
function places_of(entry: ShopEntry): string {
    const names = ([['surface', 'a bench'], ['wall', 'the pegboard'], ['drawer', 'a drawer'], ['floor', 'the floor'], ['machine', 'on a machine']] as const).filter(([key]) => entry.allowed[key]).map(([, label]) => label);
    return names.length > 0 ? names.join(', ') : 'nowhere';
}
function reorder(lines: readonly OrderLine[]): void {
    for (const line of lines) emit('set_quantity', line.catalogue_id, (props.basket.find(candidate => candidate.catalogue_id === line.catalogue_id)?.quantity ?? 0) + line.quantity);
    show_basket.value = true;
    view.value = 'browse';
}
function move_to_wishlist(id: string): void {
    emit('set_quantity', id, 0);
    if (!props.wishlist.includes(id)) emit('wish', id);
}
const shown = computed(() => results.value.slice(0, limit.value));
const basket_count = computed(() => props.basket.reduce((sum, line) => sum + line.quantity, 0));
function name_of(id: string): string { return props.entries.find(entry => entry.id === id)?.name ?? id; }
</script>

<style scoped>
.shop { display: flex; flex-direction: column; gap: 0.75rem; }
.shop__head { display: flex; align-items: center; gap: 0.5rem; flex-wrap: wrap; }
.shop__basket-button { margin-left: auto; }
.shop__tag { opacity: 0.6; font-size: 0.8rem; }
.shop__filters { display: grid; gap: 0.4rem; }
.shop__search { width: 100%; }
.shop__check { font-size: 0.85rem; opacity: 0.85; }
.shop__chips { display: flex; flex-wrap: wrap; gap: 0.3rem; }
.shop__chip { border: 1px solid #3a3f4a; background: #22252c; color: inherit; border-radius: 999px; padding: 0.15rem 0.6rem; font-size: 0.8rem; cursor: pointer; }
.shop__chip--on { background: #2f6b5a; border-color: #3f9a82; }
.shop__chip:focus-visible { outline: 2px solid #8fd3c0; outline-offset: 2px; }
.shop__basket { border: 1px solid #3f9a82; border-radius: 6px; padding: 0.5rem 0.75rem; display: grid; gap: 0.5rem; }
.shop__qty { display: inline-flex; align-items: center; gap: 0.25rem; }
.shop__count { margin: 0; opacity: 0.6; font-size: 0.8rem; }
.shop__list { list-style: none; margin: 0; padding: 0; display: grid; gap: 0.5rem; }
.shop__item { display: flex; justify-content: space-between; align-items: center; gap: 1rem; padding: 0.5rem 0.75rem; border: 1px solid #3a3f4a; border-radius: 6px; background: #22252c; }
.shop__item small { display: block; opacity: 0.65; }
.shop__actions { display: flex; gap: 0.25rem; align-items: center; flex-shrink: 0; }
.shop__badge { margin-left: 0.5rem; font-size: 0.7rem; padding: 0.05rem 0.4rem; border-radius: 4px; background: #343a46; }
.shop__badge--simulated { background: #1f5a44; }
.shop__badge--visual_only, .shop__badge--planned { background: #5a4a1f; }
.shop__warning { color: #e6c27a; opacity: 1 !important; }
.shop__row { display: flex; gap: 1rem; flex-wrap: wrap; font-size: 0.85rem; }
.shop__wizard { width: 100%; min-height: 24rem; border: 0; border-radius: 6px; background: #14161a; }
.shop__facts { display: grid; grid-template-columns: max-content 1fr; gap: 0.2rem 1rem; margin: 0; }
.shop__facts dt { opacity: 0.65; }
.shop__facts dd { margin: 0; }
.shop__name { color: inherit; text-decoration: none; }
.shop__name:hover, .shop__name:focus-visible { text-decoration: underline; }
.shop__product { display: grid; gap: 0.5rem; }
</style>
