<script>
  import { untrack } from "svelte";
  import AddButton from "./AddButton.svelte";
  import Icon from "./Icon.svelte";
  import { files, number, percent, size } from "./format.js";
  import { DIM, Rings, css } from "./rings.js";
  import { OS } from "./os.js";
  import { grab, store } from "./store.svelte.js";

  let rings;
  let hover = $state.raw(null);
  let hub = $state(200);
  let side = $state(0);
  let list = $state();
  /** Where the mouse is on the rings */
  let mouse = null;
  /** The way to the folder the list shows */
  let shown = null;

  const cur = $derived(store.cur);
  const scanning = $derived(store.scanning);
  const biggest = $derived(cur?.list[0]?.size || 1);
  const easy = $derived(cur ? cur.easy.filter((e) => !e.locked && !store.binned(e.path)) : []);
  const easySize = $derived(easy.reduce((s, e) => s + e.size, 0));
  const title = $derived(cur ? (cur.trail.length > 1 ? cur.root.name : store.source.label) : "");
  /** The row that holds whatever is hovered on the rings */
  const lit = $derived.by(() => {
    let n = hover?.node;
    while (n?.parent?.parent) n = n.parent;
    return n?.id;
  });

  const shade = (it) => cur.map.get(it.id)?.color ?? DIM;

  function chart(canvas) {
    rings = new Rings(canvas);
    rings.binned = (path) => store.binned(path);
    // Another slice may have come to rest under the mouse
    rings.settled = () => mouse && !store.drag && point(rings.hit(...mouse));
    const stage = canvas.parentElement;
    const watch = new ResizeObserver(() => {
      side = Math.max(176, Math.min(stage.clientWidth, stage.clientHeight));
      rings.resize(side);
      hub = 2 * rings.hub;
    });
    watch.observe(stage);
    Promise.all(["500 14px 'Geist Variable'", "11px 'Geist Mono Variable'"].map((f) => document.fonts.load(f))).then(() => rings?.redraw());
    return () => {
      watch.disconnect();
      rings.destroy();
      rings = null;
    };
  }

  $effect(() => {
    if (!cur || !rings) return;
    hover = null;
    rings.canvas.style.cursor = "";
    rings.show(cur, untrack(() => store.motion), store.fresh);
    store.fresh = false;
  });
  $effect(() => {
    if (!cur || !list) return;
    const way = cur.trail.map((t) => t[0]);
    const id = way[way.length - 1];
    // Going back up returns to the same place, a new folder starts at the top
    if (id !== shown?.[shown.length - 1]) list.scrollTop = !shown || shown.includes(id) ? (store.places.get(id) ?? 0) : 0;
    shown = way;
  });
  $effect(() => {
    store.basket;
    rings?.redraw();
  });

  function point(hit) {
    if (hit?.node === hover?.node && hit?.rest === hover?.rest) return;
    hover = hit;
    rings.setHover(hit, store.motion);
    rings.canvas.style.cursor = hit?.node?.dir || hit?.rest ? "pointer" : "";
  }
  const pointRow = (it) => point(cur.map.has(it.id) ? { node: cur.map.get(it.id) } : null);

  function click(e) {
    // The second click of a double-click would open one more folder
    if (store.dragged || e.detail > 1) return;
    const hit = rings.hit(e.offsetX, e.offsetY);
    if (hit?.node?.dir) store.open(hit.node.id);
    else if (hit?.rest && hit.rest !== cur.root) store.open(hit.rest.id);
  }

  /** Marks around the circle, one per percent, up to `n` */
  const marks = (n) => `${"0.06 0.94 ".repeat(n)}0 ${100 - n || 0.001}`;
  const share = $derived(scanning && store.source.used ? Math.min(0.995, scanning.bytes / store.source.used) : 0);
</script>

<section>
  <div class="stage">
    {#if scanning}
      <svg class="scan" viewBox="0 0 200 200" aria-hidden="true">
        {#each [46.5, 66, 80, 90, 97] as r, i}
          <circle cx="100" cy="100" {r} class="rail" stroke-width={[21, 15, 10, 7, 5][i]} />
          <circle
            cx="100"
            cy="100"
            {r}
            class="fill"
            class:still={!share}
            pathLength="100"
            stroke-width={[21, 15, 10, 7, 5][i]}
            stroke={["#ff7a2f", "#c6c6ca", "#95959b", "#6a6a70", "#4a4a4f"][i]}
            style:stroke-dasharray="{share ? share * 100 : 12 + i * 4} 100"
          />
        {/each}
        <circle cx="100" cy="100" r="103.500" class="marks" pathLength="100" stroke-width="1.500" stroke-dasharray={marks(100)} />
        {#if share > 0.01}<circle cx="100" cy="100" r="103.500" class="marks lit" pathLength="100" stroke-width="1.500" stroke-dasharray={marks(Math.floor(share * 100))} />{/if}
      </svg>
    {/if}
    <canvas
      {@attach chart}
      {@attach grab(() => (hover?.node?.id !== cur?.root.id ? hover?.node : null))}
      hidden={!!scanning}
      style:width="{side}px"
      style:height="{side}px"
      onpointermove={(e) => {
        mouse = [e.offsetX, e.offsetY];
        if (!store.drag) point(rings.hit(...mouse));
      }}
      onpointerleave={() => {
        mouse = null;
        if (!store.drag) point(null);
      }}
      onclick={click}
    ></canvas>
    <button
      class="hub glass"
      style:width="{hub}px"
      style:height="{hub}px"
      style:padding="0 {Math.round(hub * 0.09)}px"
      disabled={!!scanning || !cur || cur.trail.length < 2}
      aria-label={cur?.trail.length > 1 ? "Go up one folder" : title}
      onclick={() => store.up()}
    >
      {#if scanning}
        <span class="big num">{size(scanning.bytes)}</span>
        <span class="small num">{files(scanning.files)}</span>
        {#if share}<span class="small num">{percent(share)}</span>{/if}
      {:else if hover?.rest}
        <span class="big num">{size(hover.rest.rest[1])}</span>
        <span class="name">{number(hover.rest.rest[0])} small items</span>
        <span class="small cut">in {hover.rest.name}</span>
      {:else if hover?.node}
        <span class="big num">{size(hover.node.size)}</span>
        <span class="name cut">{hover.node.name}</span>
        <span class="small cut">{percent(hover.node.size / cur.root.size)} of this {cur.capacity && cur.trail.length < 2 ? "drive" : "folder"}</span>
      {:else if cur}
        {#if cur.trail.length > 1}<Icon name="up" />{/if}
        <span class="big num">{size(cur.root.size)}</span>
        <span class="name cut">{title}</span>
        <span class="small">{cur.capacity && cur.trail.length < 2 ? `on a ${size(cur.capacity)} drive` : files(cur.root.files)}</span>
      {/if}
    </button>
  </div>

  <aside class="panel glass">
    {#if scanning}
      <div class="head">
        <h2 class="cut">Scanning {store.source.label}</h2>
        <p>Only names and sizes are read. Nothing leaves your PC.</p>
      </div>
      <div class="wait"><button class="btn" onclick={() => store.cancel()}>Cancel</button></div>
    {:else if cur}
      <div class="head">
        <h2 class="cut">{title}</h2>
        <p>{files(cur.root.files)}, {size(cur.root.size)}</p>
      </div>
      <ul class="list scroll" bind:this={list} onscroll={(e) => cur && store.places.set(cur.root.id, e.currentTarget.scrollTop)}>
        {#each cur.list as it (it.id)}
          <li class:on={lit === it.id} class:binned={store.binned(it.path)} {@attach grab(() => it)} onpointerenter={() => pointRow(it)} onpointerleave={() => point(null)}>
            <button class="open" class:flat={!it.dir} tabindex={it.dir ? 0 : -1} onclick={(e) => it.dir && !store.dragged && e.detail < 2 && store.open(it.id)}>
              <span class="ico"><Icon name={it.dir ? "folder" : "file"} /></span>
              <span class="cut">{it.name}</span>
              <span class="num">{size(it.size)}</span>
              <span class="bar"><i style:width="{(it.size / biggest) * 100}%" style:background={css(shade(it))}></i></span>
            </button>
            <AddButton item={it} />
          </li>
        {:else}
          <li class="none">This folder is empty</li>
        {/each}
        {#if cur.more}<li class="none">and {number(cur.more)} smaller items</li>{/if}
      </ul>
      {#if easy.length}
        <div class="easy">
          <div>
            <b class="num">{size(easySize)} easy to free</b>
            <span>Caches and build files, made again when needed</span>
          </div>
          <button class="btn" onclick={() => store.add(easy)}>Add</button>
        </div>
      {/if}
      {#if cur.unreadable && (!store.admin || OS === "mac")}
        <button class="hint" onclick={() => store.asAdmin()}>
          <Icon name="shield" />{number(cur.unreadable)} locked {cur.unreadable === 1 ? "folder" : "folders"} not counted, {OS === "mac" ? "allow full disk access" : "restart as admin"}
        </button>
      {/if}
    {/if}
  </aside>
</section>

<style>
  section {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 352px;
    gap: 16px;
    height: 100%;
  }
  .stage {
    position: relative;
    display: grid;
    place-items: center;
  }
  canvas {
    position: absolute;
    inset: 0;
    margin: auto;
  }
  .scan {
    position: absolute;
    inset: 28px;
    width: calc(100% - 56px);
    height: calc(100% - 56px);
    overflow: visible;
    transform: rotate(-90deg);
  }
  .scan circle {
    fill: none;
  }
  .rail {
    stroke: rgb(255 255 255 / 0.035);
  }
  .fill {
    transition: stroke-dasharray 0.25s linear;
  }
  .still {
    opacity: 0.6;
  }
  .marks {
    stroke: rgb(237 237 237 / 0.3);
  }
  .marks.lit {
    stroke: var(--fg);
  }
  .hub {
    border-radius: 50%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    /* Dark in the middle for the text, clear at the edge, where the rings are drawn bent */
    background: radial-gradient(closest-side, rgb(10 10 11 / 0.92) 72%, rgb(12 12 13 / 0.45) 86%, rgb(152 152 156 / 0.12));
  }
  .hub > :global(*) {
    max-width: 100%;
  }
  .big {
    font-weight: 500;
    font-size: clamp(28px, 4.6vmin, 44px);
    line-height: 1.2;
  }
  .name {
    font-size: 14px;
    color: var(--second);
  }
  .small {
    font-size: 12px;
    line-height: 20px;
    color: var(--muted);
  }
  .head {
    padding: 20px 20px 12px;
  }
  .head p {
    color: var(--muted);
  }
  .wait {
    padding: 8px 20px;
  }
  .list {
    flex: 1;
    padding: 0 8px 8px;
  }
  li:not(.none) {
    display: flex;
    align-items: center;
    height: 48px;
    padding-right: 4px;
    border-radius: 12px;
  }
  li.on,
  li:not(.none):hover {
    background: var(--fill);
  }
  .open {
    flex: 1;
    display: grid;
    grid-template-columns: 18px minmax(0, 1fr) auto;
    column-gap: 12px;
    align-items: center;
    height: 100%;
    padding: 0 8px 0 12px;
    align-content: center;
    row-gap: 4px;
    text-align: left;
  }
  .flat {
    cursor: default;
  }
  .ico {
    grid-row: 1 / 3;
    color: var(--second);
  }
  .bar {
    grid-column: 2 / 4;
    height: 4px;
    border-radius: 4px;
    background: var(--track);
    overflow: hidden;
  }
  .bar i {
    display: block;
    height: 100%;
    /* Even the smallest shows its color */
    min-width: 8px;
    border-radius: 4px;
  }
  .easy {
    margin: 0 8px 8px;
    padding: 12px;
    border-radius: 12px;
    background: var(--fill);
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .easy div {
    flex: 1;
  }
  .easy b,
  .easy span {
    display: block;
  }
  .easy span {
    color: var(--muted);
    font-size: 12px;
    line-height: 16px;
  }
  .hint {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 4px 12px 16px;
    font-size: 12px;
    line-height: 16px;
    color: var(--muted);
  }
  .hint:hover {
    color: var(--fg);
  }
  @media (max-width: 1000px) {
    section {
      grid-template-columns: minmax(0, 1fr) 304px;
    }
  }
</style>