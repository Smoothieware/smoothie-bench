<template>
  <section class="shop" data-testid="shop">
    <header class="shop__head">
      <span class="shop__logo"><IconShoppingCart :size="20" aria-hidden="true" /> <strong>robosprout</strong></span>
      <nav class="shop__tabs" aria-label="Shop sections">
        <Button size="small" text :aria-pressed="view === 'browse'" data-testid="shop-home" @click="open('browse')">Shop</Button>
        <Button size="small" text :aria-pressed="view === 'orders'" data-testid="shop-orders" @click="open('orders')"><IconPackage :size="16" /> Orders ({{ orders.length }})</Button>
        <Button size="small" text :aria-pressed="view === 'designs'" data-testid="shop-designs" @click="open('designs')"><IconTool :size="16" /> Your designs</Button>
        <Button size="small" text aria-label="Design a machine with the wizard" :aria-pressed="view === 'wizard'" data-testid="shop-wizard" @click="open('wizard')"><IconWand :size="16" /> Design a machine</Button>
      </nav>
      <Button size="small" class="shop__basket-button" :aria-label="`Basket, ${basket_count} items`" data-testid="shop-basket-toggle" @click="show_basket = !show_basket">
        <IconShoppingCart :size="16" /> Basket ({{ basket_count }})
      </Button>
    </header>

    <aside v-if="show_basket" class="shop__basket" aria-label="Basket" data-testid="shop-basket">
      <p v-if="basket.length === 0">The basket is empty.</p>
      <ul v-else class="shop__list">
        <li v-for="line in basket" :key="line.catalogue_id" class="shop__item">
          <img class="shop__thumb shop__thumb--small" :src="thumb_url(line.catalogue_id)" alt="" @error="hide_broken" />
          <div><strong>{{ name_of(line.catalogue_id) }}</strong>
            <small v-if="machine_line(line.catalogue_id) !== null" :data-testid="`basket-footprint-${line.catalogue_id}`">{{ machine_line(line.catalogue_id) }}</small></div>
          <span class="shop__qty">
            <Button size="small" text :aria-label="`One fewer ${name_of(line.catalogue_id)}`" @click="emit('set_quantity', line.catalogue_id, line.quantity - 1)">-</Button>
            <span :data-testid="`basket-qty-${line.catalogue_id}`">{{ line.quantity }}</span>
            <Button size="small" text :aria-label="`One more ${name_of(line.catalogue_id)}`" @click="emit('set_quantity', line.catalogue_id, line.quantity + 1)">+</Button>
            <Button size="small" text label="Remove" :data-testid="`basket-remove-${line.catalogue_id}`" @click="emit('set_quantity', line.catalogue_id, 0)" />
          </span>
        </li>
      </ul>
      <label v-if="benches.length > 1">Deliver to <select v-model="destination" data-testid="shop-destination"><option value="">The first bench</option><option v-for="bench in benches" :key="bench.slot_id" :value="bench.slot_id">{{ bench.label }}</option></select></label>
      <Button size="small" label="Order everything in the basket" :disabled="basket.length === 0" data-testid="shop-checkout" @click="emit('checkout', destination === '' ? null : destination)" />
    </aside>

    <iframe v-if="view === 'wizard'" class="shop__wizard" title="Machine wizard" :src="embed_url('/configuration')" data-testid="shop-wizard-frame" />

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

    <section v-else-if="product !== null" class="shop__product" :aria-label="product.name" data-testid="shop-product">
      <Button size="small" text label="Back to the list" data-testid="shop-product-back" @click="product_id = null" />
      <div class="shop__product-top">
        <img class="shop__photo" :src="thumb_url(product.id)" :alt="product.name" @error="hide_broken" />
        <div class="shop__buybox">
          <h3>{{ product.name }}</h3>
          <MachineClassBadge v-if="product.machine !== null" :machine_class="product.machine.class" />
          <p>{{ product.blurb }}</p>
          <dl class="shop__facts">
            <dt>Size</dt><dd>{{ product.size_mm[0] }} x {{ product.size_mm[1] }} x {{ product.size_mm[2] }} mm</dd>
            <dt>Mass</dt><dd>{{ (product.mass_g / 1000).toFixed(2) }} kg</dd>
            <dt>Goes</dt><dd>{{ places_of(product) }}</dd>
            <template v-if="product.compat.length > 0"><dt>Works with</dt><dd>{{ product.compat.join(', ') }}</dd></template>
          </dl>
          <p v-if="product.warning" class="shop__warning">{{ product.warning }}</p>
          <p class="shop__price">Free</p>
          <div class="shop__actions">
            <Button size="small" severity="secondary" label="Add to basket" data-testid="shop-product-add" @click="emit('add', product.id)" />
            <Button size="small" :label="product.is_machine ? 'Order machine' : 'Order'" data-testid="shop-product-order" @click="emit('order', product.id)" />
          </div>
        </div>
      </div>
    </section>

    <template v-else>
      <InputText v-model="text" class="shop__search" placeholder="Search the shop (end mill, vise, PLA...)" aria-label="Search the shop" data-testid="shop-search" />
      <div class="shop__chips" role="group" aria-label="Categories">
        <button type="button" class="shop__chip" :class="{ 'shop__chip--on': category === null }" :aria-pressed="category === null" @click="category = null">All</button>
        <button v-for="entry in categories" :key="entry.category" type="button" class="shop__chip" :class="{ 'shop__chip--on': category === entry.category }" :aria-pressed="category === entry.category" :data-testid="`shop-category-${entry.category}`" @click="category = entry.category">{{ entry.category }} ({{ entry.count }})</button>
      </div>
      <p class="shop__count" aria-live="polite" data-testid="shop-count">{{ results.length }} items</p>
      <ul class="shop__grid">
        <li v-for="entry in shown" :key="entry.id" class="shop__card" :data-testid="`shop-item-${entry.id}`">
          <a href="#" class="shop__photo-link" tabindex="-1" aria-hidden="true" @click.prevent="product_id = entry.id">
            <img class="shop__thumb" :src="thumb_url(entry.id)" :alt="entry.name" loading="lazy" width="480" height="330" @error="hide_broken" />
          </a>
          <div class="shop__card-body">
            <a href="#" class="shop__name" :data-testid="`product-${entry.id}`" @click.prevent="product_id = entry.id"><strong>{{ entry.name }}</strong></a>
            <MachineClassBadge v-if="entry.machine !== null" :machine_class="entry.machine.class" />
            <small>{{ entry.size_mm[0] }} x {{ entry.size_mm[1] }} x {{ entry.size_mm[2] }} mm</small>
            <small v-if="entry.warning" class="shop__warning">{{ entry.warning }}</small>
          </div>
          <div class="shop__card-foot">
            <span class="shop__price">Free</span>
            <span class="shop__actions">
              <Button size="small" severity="secondary" label="Add to basket" :data-testid="`basket-add-${entry.id}`" @click="emit('add', entry.id)" />
              <Button size="small" :label="entry.is_machine ? 'Order machine' : 'Order'" :data-testid="`order-${entry.id}`" @click="emit('order', entry.id)" />
            </span>
          </div>
        </li>
      </ul>
      <Button v-if="results.length > shown.length" size="small" text :label="`Show more (${results.length - shown.length} left)`" data-testid="shop-more" @click="limit += PAGE" />
    </template>
  </section>
</template>

<script setup lang="ts">
// External
import { IconPackage, IconShoppingCart, IconTool, IconWand } from '@tabler/icons-vue';
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import { computed, ref, watch } from 'vue';

// Ours
import type { MachineSummary, Order, OrderLine, ShopEntry } from '@shared-types/generated';
import MachineClassBadge from './MachineClassBadge.vue';
import { embed_url } from '../../workshop/computer_apps';
import { search_shop, shop_categories } from '../../workshop/shop_search';

const PAGE = 40;
type ShopView = 'browse' | 'orders' | 'designs' | 'wizard';
/** The pre-rendered studio picture of a product (public/shop-thumbs, made by tools/shop_thumbs). */
function thumb_url(id: string): string { return `${import.meta.env.BASE_URL}shop-thumbs/${id}.webp`; }
/** A product without a picture keeps its layout and shows a plain tile instead of a broken image. */
function hide_broken(event: Event): void { (event.target as HTMLImageElement).classList.add('shop__thumb--missing'); }

/** Inputs. */
interface Props {
    /** What the shop sells. */
    entries: readonly ShopEntry[];
    /** The shared basket. */
    basket?: readonly OrderLine[];
    /** Past orders, oldest first. */
    orders?: readonly Order[];
    /** The benches an order can be delivered to. */
    benches?: readonly { slot_id: string; label: string }[];
    /** Wizard designs that are not in the workshop yet. */
    designs?: readonly MachineSummary[];
}
const props = withDefaults(defineProps<Props>(), { basket: () => [], orders: () => [], benches: () => [], designs: () => [] });
const emit = defineEmits<{
    order: [catalogue_id: string];
    add: [catalogue_id: string];
    set_quantity: [catalogue_id: string, quantity: number];
    checkout: [slot_id: string | null];
    load_designs: [];
    order_design: [machine_id: string];
}>();

const text = ref('');
const category = ref<string | null>(null);
const show_basket = ref(false);
const limit = ref(PAGE);
const view = ref<ShopView>('browse');
const product_id = ref<string | null>(null);
const destination = ref('');
watch([text, category], () => { limit.value = PAGE; });

/** Switches section; clicking the open one (or Shop) returns to the product list. */
function open(next: ShopView): void {
    view.value = view.value === next ? 'browse' : next;
    product_id.value = null;
    if (view.value === 'designs') emit('load_designs');
}

const categories = computed(() => shop_categories(props.entries));
const results = computed(() => search_shop(props.entries, { text: text.value, category: category.value, only_working: false, subcategory: null, sort: 'relevance', fits: null }));
const product = computed(() => props.entries.find(entry => entry.id === product_id.value) ?? null);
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
.shop__product { display: grid; gap: 0.75rem; }
.shop__logo { display: inline-flex; align-items: center; gap: 0.35rem; font-size: 1.1rem; color: #8fd3c0; }
.shop__head { padding-bottom: 0.5rem; border-bottom: 2px solid #2f6b5a; }
.shop__unused_banner { border-radius: 8px; padding: 1rem 1.25rem; background: linear-gradient(120deg, #1f4a3e, #2b3f5c); }
.shop__unused_banner h2 { margin: 0 0 0.2rem; font-size: 1.25rem; }
.shop__unused_banner p { margin: 0; opacity: 0.8; }
.shop__grid { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(15rem, 1fr)); gap: 0.75rem; }
.shop__card { display: flex; flex-direction: column; border: 1px solid #3a3f4a; border-radius: 8px; background: #22252c; overflow: hidden; transition: border-color 0.12s, transform 0.12s; }
.shop__card:hover, .shop__card:focus-within { border-color: #3f9a82; transform: translateY(-2px); }
.shop__photo-link { display: block; background: #c9ced6; aspect-ratio: 480 / 330; }
.shop__thumb { display: block; width: 100%; height: 100%; object-fit: cover; }
.shop__thumb--small { width: 4rem; height: auto; border-radius: 4px; flex-shrink: 0; }
.shop__thumb--missing { visibility: hidden; }
.shop__card-body { display: grid; gap: 0.2rem; padding: 0.6rem 0.75rem; flex: 1; align-content: start; }
.shop__card-body small { opacity: 0.65; }
.shop__blurb { display: -webkit-box; -webkit-line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
.shop__card-foot { display: flex; align-items: center; justify-content: space-between; gap: 0.5rem; padding: 0.5rem 0.75rem; border-top: 1px solid #3a3f4a; flex-wrap: wrap; }
.shop__price { font-weight: 700; color: #8fd3c0; margin: 0; }
.shop__price small { font-weight: 400; opacity: 0.7; margin-left: 0.4rem; }
.shop__crumbs { display: flex; align-items: center; gap: 0.5rem; font-size: 0.85rem; opacity: 0.9; }
.shop__product-top { display: grid; grid-template-columns: minmax(16rem, 1fr) minmax(14rem, 1fr); gap: 1rem; align-items: start; }
.shop__gallery { display: grid; gap: 0.5rem; }
.shop__photo { width: 100%; border-radius: 6px; background: #c9ced6; }
.shop__buybox { display: grid; gap: 0.5rem; align-content: start; border: 1px solid #3a3f4a; border-radius: 8px; padding: 0.75rem 1rem; background: #22252c; }
.shop__buybox h3 { margin: 0; }
</style>
