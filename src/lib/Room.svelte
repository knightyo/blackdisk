<script>
  import { invoke } from "@tauri-apps/api/core";
  import AddButton from "./AddButton.svelte";
  import Icon from "./Icon.svelte";
  import { day, folderOf, percent, size } from "./format.js";
  import { BIN, OS } from "./os.js";
  import { grab, keep, store } from "./store.svelte.js";

  const GB = 1024 ** 3;
  const MONTHS = 6;

  let data = $state.raw(store.lists.room ?? null);
  let apps = $state.raw([]);
  let ticket = 0;
  /** What was put in the basket for the amount before */
  let mine = [];

  const room = $derived(store.room);
  const have = $derived(room.got + room.bin + store.total);
  const short = $derived(Math.max(0, room.goal - have));
  const step = $derived(store.comparing);
  const drive = $derived(store.drives.filter((d) => store.source.path.toLowerCase().startsWith(d.root.toLowerCase())).sort((a, b) => b.root.length - a.root.length)[0]);
  const groups = $derived(
    data
      ? [
          { name: "Caches and build files", why: "Programs make these again when they need them", items: data.easy },
          { name: "Duplicates", why: "One of each stays", items: data.copies, copies: true },
          { name: `Not changed for ${MONTHS} months`, why: "Only you know if these can go", items: data.old, dates: true },
        ].filter((g) => g.items.length || (g.copies && !data.searched))
      : [],
  );

  async function load() {
    const my = ++ticket;
    const [found, programs] = await Promise.all([invoke("suggestions", { months: MONTHS }), OS === "windows" ? invoke("installed") : []]);
    if (my !== ticket) return;
    data = store.lists.room = found;
    apps = programs.filter((p) => p.size > 0).slice(0, 10);
    store.room = { ...store.room, bin: found.bin };
  }
  $effect(() => {
    store.version;
    store.copies;
    load();
  });

  /** Puts as little as possible in the basket to get there */
  function fill(items) {
    let need = short;
    const rest = items.filter((i) => !store.binned(i.path));
    const add = [];
    while (need > 0 && rest.length) {
      // They come largest first: the smallest that is enough, or else the largest
      const enough = rest.findLastIndex((i) => i.size >= need);
      const [it] = rest.splice(Math.max(enough, 0), 1);
      add.push(it);
      need -= it.size;
    }
    store.add(add);
    mine.push(...add.map((i) => i.path));
  }

  async function pick(gb) {
    const goal = Math.round(gb * GB);
    if (!(goal > 0) || store.busy) return;
    for (const path of mine) store.drop(path);
    mine = [];
    store.room = { ...store.room, goal };
    if (!data) await load();
    fill(data?.easy ?? []);
    if (!short) return;
    if (!data.searched) {
      await store.findCopies();
      await load();
      // Something else was asked in the meantime
      if (store.room.goal !== goal || store.view !== "room") return;
    }
    fill(data.copies);
  }
  const typed = (e) => {
    e.preventDefault();
    pick(+e.currentTarget.elements.gb.value);
  };
</script>

{#snippet amounts()}
  <div class="amounts">
    {#each [5, 10, 25, 50, 100] as gb}
      <button class="btn" aria-pressed={room.goal === gb * GB} disabled={store.busy} onclick={() => pick(gb)}>{gb} GB</button>
    {/each}
    <form novalidate onsubmit={typed}>
      <label class="find"><input name="gb" type="number" min="1" max="99999" step="any" placeholder="Other" aria-label="Another amount in GB" />GB</label>
    </form>
  </div>
{/snippet}

<div class="panel wide glass">
  {#if !room.goal}
    <div class="empty">
      <Icon name="room" />
      <h2>How much space do you need?</h2>
      <p>Blackdisk looks for what can go: caches first, then duplicates. You check the list before anything is deleted.</p>
      {@render amounts()}
      {#if drive}<p class="free num">{size(drive.free)} free on {drive.name} now</p>{/if}
    </div>
  {:else}
    <div class="tools">
      <h2>Free up space</h2>
      {@render amounts()}
    </div>
    <div class="goal">
      <p class="num"><b>{size(have)}</b> of {size(room.goal)}</p>
      <p class="say">
        {#if step}
          Looking for duplicates{step.todo ? `, ${percent(step.read / step.todo)}` : ""}
        {:else if short}
          {size(short)} to go. Pick more from the list below
        {:else if store.basket.length}
          That's enough. Check what is marked, then press Delete
        {:else if room.bin}
          Empty the {BIN} to get the space
        {:else}
          Done, this space is free now
        {/if}
      </p>
      {#if step}<button class="btn small" onclick={() => invoke("cancel_copies")}>Stop</button>{/if}
      <div class="bar"><i style:width="{Math.min(100, (have / room.goal) * 100)}%"></i></div>
    </div>
    <div class="scroll list" {@attach keep("room")}>
      {#if room.bin}
        <section>
          <h3>Already in the {BIN}<span class="why">Counts once it's empty</span><span class="meta">{size(room.bin)}</span><button class="btn small" disabled={store.busy} onclick={() => store.askEmpty()}>Empty</button></h3>
        </section>
      {/if}
      {#each groups as g (g.name)}
        <section>
          <h3>{g.name}<span class="why">{g.why}</span>{#if g.items.length}<span class="meta">{size(g.items.reduce((s, i) => s + i.size, 0))}</span>{:else if !step}<button class="btn small" disabled={store.busy} onclick={() => store.findCopies()}>Look for them</button>{/if}</h3>
          {#each g.items as it (it.id)}
            {@const marked = store.binned(it.path)}
            <div class="tr" class:marked role="group" {@attach grab(() => it)} ondblclick={(e) => !e.target.closest("button") && store.reveal(it.id)}>
              <div class="who">
                <span class="ico"><Icon name={marked ? "check" : it.dir ? "folder" : "file"} /></span>
                <span class="cut">{it.name}<span class="path">{folderOf(it.path)}</span></span>
              </div>
              <span class="r meta">{g.dates ? day(it.changed) : ""}</span>
              <span class="r num">{size(it.size)}</span>
              <AddButton item={it} />
            </div>
          {/each}
        </section>
      {/each}
      {#if apps.length}
        <section>
          <h3>Largest games and apps<span class="why">Uninstalling can't be undone</span></h3>
          {#each apps as it (it.key)}
            <div class="tr app">
              <div class="who">
                <span class="ico"><Icon name="app" /></span>
                <span class="cut">{it.name}<span class="path">{it.by || it.path}</span></span>
              </div>
              <span class="r num">{it.about ? "about " : ""}{size(it.size)}</span>
              <button class="btn small" disabled={store.busy} aria-label="Uninstall {it.name}" onclick={() => store.askUninstall(it)}>Uninstall</button>
            </div>
          {/each}
        </section>
      {/if}
    </div>
  {/if}
</div>

<style>
  .amounts {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
  }
  .empty .amounts {
    margin-top: 16px;
  }
  .amounts .btn {
    margin: 0;
    color: var(--fg);
    padding: 0 12px;
  }
  .amounts .btn[aria-pressed="true"] {
    background-color: var(--fill-h);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .amounts .find {
    width: 104px;
  }
  input {
    width: 0;
    appearance: textfield;
  }
  input::-webkit-inner-spin-button {
    display: none;
  }
  .empty .free {
    margin-top: 16px;
    color: var(--muted);
  }
  .goal {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    min-height: 32px;
    padding: 0 20px 16px;
  }
  .goal b {
    font-size: 20px;
    font-weight: 500;
  }
  .goal .num {
    color: var(--second);
  }
  .goal b {
    color: var(--fg);
  }
  .say {
    flex: 1;
    color: var(--second);
  }
  .bar {
    width: 100%;
  }
  .bar i {
    background: var(--accent);
  }
  .list {
    flex: 1;
    padding: 0 8px 8px;
  }
  section {
    margin-bottom: 16px;
  }
  h3 {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 32px;
    margin: 0;
    padding: 0 12px;
    font-size: 14px;
    font-weight: 500;
    white-space: nowrap;
  }
  .why {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted);
    font-size: 12px;
    font-weight: 400;
  }
  .tr {
    grid-template-columns: minmax(0, 1fr) 96px 80px 32px;
    height: 48px;
    contain-intrinsic-height: 48px;
  }
  .tr.app {
    grid-template-columns: minmax(0, 1fr) 128px 96px;
  }
  .ico {
    color: var(--muted);
  }
  .marked .ico {
    color: var(--accent);
  }
  .small {
    height: 32px;
    padding: 0 12px;
    border-radius: 8px;
  }
</style>
