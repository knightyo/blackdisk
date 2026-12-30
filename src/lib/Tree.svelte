<script>
  import { invoke } from "@tauri-apps/api/core";
  import { tick, untrack } from "svelte";
  import AddButton from "./AddButton.svelte";
  import Icon from "./Icon.svelte";
  import { number, percent, size } from "./format.js";
  import { grab, keep, store } from "./store.svelte.js";

  let root = $state.raw(store.lists.tree?.root ?? null);
  /** Open folders and what is in them: `[items, how many more]` */
  let open = $state.raw(store.lists.tree?.open ?? new Map());
  let ticket = 0;
  let box;

  const rows = $derived.by(() => {
    const out = [];
    const walk = (item, level, whole) => {
      out.push({ item, level, share: whole ? item.size / whole : 1 });
      const [kids, more] = open.get(item.id) ?? [[], 0];
      for (const k of kids) walk(k, level + 1, item.size);
      if (more) out.push({ item: { id: `more ${item.id}` }, level: level + 1, more });
    };
    if (root) walk(root, 0, 0);
    return out;
  });

  const load = async (ids) => new Map(await Promise.all(ids.map(async (id) => [id, await invoke("children", { id })])));

  /** Also remembered for when this screen comes back */
  function set(next) {
    open = next;
    store.lists.tree = { root, open };
    store.opened = [...open.keys()];
  }

  $effect(() => {
    store.version;
    if (!store.lists.tree) untrack(refresh);
  });
  async function refresh() {
    const mine = ++ticket;
    const [{ slice, path }, next] = await Promise.all([invoke("view", { id: 0 }), load(store.opened)]);
    if (mine !== ticket) return;
    root = { ...slice, path, name: store.source.label, locked: true };
    set(next);
    await tick();
    // The rows are back, so is the place in them
    if (box) box.scrollTop = store.places.get("tree") ?? 0;
  }
  async function toggle(e, item) {
    // The second click of a double-click would undo the first
    if (!item.dir || store.dragged || e.detail > 1) return;
    if (open.has(item.id)) {
      const next = new Map(open);
      next.delete(item.id);
      return set(next);
    }
    const kids = await invoke("children", { id: item.id });
    set(new Map(open).set(item.id, kids));
  }
  async function collapse() {
    set(await load([0]));
    box.scrollTop = 0;
  }
</script>

<div class="panel wide glass">
  <div class="tools">
    <h2>Folder tree</h2>
    <button class="btn" onclick={collapse}>Collapse all</button>
  </div>
  <div class="scroll list" bind:this={box} {@attach keep("tree")}>
    <div class="tr th"><span>Name</span><span>Share of folder</span><span class="r">Size</span><span class="r">Files</span><span></span></div>
    {#each rows as { item, level, share, more } (item.id)}
      {#if more}
      <p class="tr rest" style:padding-left="{Math.min(level, 24) * 20 + 38}px">and {number(more)} smaller items</p>
      {:else}
      <div class="tr" class:binned={store.binned(item.path)} {@attach grab(() => item)}>
        <button class="who" aria-expanded={item.dir ? open.has(item.id) : undefined} tabindex={item.dir ? 0 : -1} style:padding-left="{Math.min(level, 24) * 20}px" onclick={(e) => toggle(e, item)}>
          <span class="car" class:o={open.has(item.id)}>{#if item.dir}<Icon name="caret" />{/if}</span>
          <span class="ico" class:f={!item.dir}><Icon name={level ? (item.dir ? "folder" : "file") : "drive"} /></span>
          <span class="cut">{item.name}</span>
        </button>
        <div class="pct"><span class="bar"><i style:width="{share * 100}%"></i></span><span class="r meta">{percent(share)}</span></div>
        <span class="r num">{size(item.size)}</span>
        <span class="r meta">{number(item.files)}</span>
        {#if level}<AddButton {item} />{:else}<span></span>{/if}
      </div>
      {/if}
    {/each}
  </div>
</div>

<style>
  .list {
    flex: 1;
    padding: 0 8px 8px;
  }
  .rest {
    display: flex;
    background: none;
    color: var(--muted);
  }
  .car {
    width: 18px;
    flex: none;
    color: var(--muted);
    transition: transform 0.14s var(--ease);
  }
  .car.o {
    transform: rotate(90deg);
  }
  .ico {
    color: var(--second);
  }
  .ico.f {
    color: var(--muted);
  }
  .pct {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .bar {
    flex: 1;
    height: 4px;
    border-radius: 4px;
    background: var(--track);
    overflow: hidden;
  }
  .bar i {
    display: block;
    height: 100%;
    border-radius: 4px;
    background: #c6c6ca;
  }
  .pct .meta {
    width: 44px;
  }
</style>