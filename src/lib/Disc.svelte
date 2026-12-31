<script>
  import AddButton from "./AddButton.svelte";
  import Icon from "./Icon.svelte";
  import Stage from "./Stage.svelte";
  import { files, number, percent, size } from "./format.js";
  import { DIM, css } from "./rings.js";
  import { OS, UNLOCK } from "./os.js";
  import { grab, store } from "./store.svelte.js";

  let stage = $state();
  let hover = $state.raw(null);
  let list = $state();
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

  $effect(() => {
    if (!cur || !list) return;
    const way = cur.trail.map((t) => t[0]);
    const id = way[way.length - 1];
    // Going back up returns to the same place, a new folder starts at the top
    if (id !== shown?.[shown.length - 1]) list.scrollTop = !shown || shown.includes(id) ? (store.places.get(id) ?? 0) : 0;
    shown = way;
  });
  const pointRow = (it) => stage.point(cur.map.has(it.id) ? { node: cur.map.get(it.id) } : null);

  /** Marks around the circle, one per percent, up to `n` */
  const marks = (n) => `${"0.06 0.94 ".repeat(n)}0 ${100 - n || 0.001}`;
  const share = $derived(scanning && store.source.used ? Math.min(0.995, scanning.bytes / store.source.used) : 0);
</script>

{#snippet behind()}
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
{/snippet}
{#snippet middle()}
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
{/snippet}

<section class="split">
  <Stage
    bind:this={stage}
    bind:hover
    {cur}
    {behind}
    {middle}
    label={title}
    hidden={!!scanning}
    binned={(path) => store.binned(path)}
    holds={(n) => (n?.id !== cur?.root.id ? n : null)}
    open={(id) => store.open(id)}
    up={() => store.up()}
    fresh={() => {
      const { fresh } = store;
      store.fresh = false;
      return fresh;
    }}
  />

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
          <li class:on={lit === it.id} class:binned={store.binned(it.path)} {@attach grab(() => it)} onpointerenter={() => pointRow(it)} onpointerleave={() => stage.point(null)}>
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
          <Icon name="shield" />{number(cur.unreadable)} locked {cur.unreadable === 1 ? "folder" : "folders"} not counted, {UNLOCK}
        </button>
      {/if}
    {/if}
  </aside>
</section>

<style>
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
  .wait {
    padding: 8px 20px;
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
</style>