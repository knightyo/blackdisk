<script>
  import { invoke } from "@tauri-apps/api/core";
  import AddButton from "./AddButton.svelte";
  import Icon from "./Icon.svelte";
  import { day, extension, folderOf, number, size } from "./format.js";
  import { kinds } from "./icons.js";
  import { grab, keep, store } from "./store.svelte.js";

  let list = $state.raw(null);
  let box;
  let ticket = 0;
  // Back on this screen: show what was there
  const key = () => `${store.kind} ${store.query} ${store.months}`;
  /** All old files together: `{ files, size }` */
  let sum = $state.raw(store.lists.files?.sum ?? null);
  let shown = store.lists.files?.key === key() ? store.lists.files.key : null;
  if (shown !== null) list = store.lists.files.list;

  $effect(() => {
    store.version;
    const args = { query: store.query, kind: store.kind };
    const months = store.months;
    const now = key();
    const mine = ++ticket;
    const wait = setTimeout(async () => {
      if (store.lists.files?.key === now) return;
      const old = months ? await invoke("old_files", { ...args, months }) : null;
      const found = old?.rows ?? (await invoke("largest_files", args));
      if (mine !== ticket) return;
      list = found;
      sum = old;
      store.lists.files = { key: now, list, sum };
      // Other results start at the top
      if (shown !== now && box) box.scrollTop = 0;
      shown = now;
    }, args.query ? 120 : 0);
    return () => clearTimeout(wait);
  });
</script>

<div class="panel wide glass">
  <div class="tools">
    <h2>{store.months ? "Old files" : "Biggest files"}</h2>
    {#if store.months && sum?.files}<p class="num"><b>{size(sum.size)}</b> in {number(sum.files)} {sum.files === 1 ? "file" : "files"}</p>{/if}
    {#if store.kind !== null}
      <button class="btn" aria-label="Show all types" onclick={() => (store.kind = null)}>{kinds[store.kind].name}<Icon name="x" /></button>
    {/if}
    <label class="pick">
      <select aria-label="Age" bind:value={store.months}>
        <option value={0}>Any age</option>
        <option value={6}>Untouched for 6 months</option>
        <option value={12}>Untouched for 1 year</option>
        <option value={24}>Untouched for 2 years</option>
        <option value={36}>Untouched for 3 years</option>
      </select>
      <Icon name="caret" />
    </label>
    <label class="find"><Icon name="search" /><input type="search" placeholder="Name or extension" aria-label="Search files" spellcheck="false" bind:value={store.query} /></label>
  </div>
  <div class="scroll list" bind:this={box} {@attach keep("files")}>
    {#each list ?? [] as it (it.id)}
      <div class="tr" class:binned={store.binned(it.path)} role="group" {@attach grab(() => it)} ondblclick={(e) => !e.target.closest("button") && store.reveal(it.id)}>
        <div class="who">
          <span class="ico"><Icon name="file" /></span>
          <span class="cut">{it.name}<span class="path">{folderOf(it.path)}</span></span>
        </div>
        <span class="r meta cut">{it.changed ? day(it.changed) : extension(it.name) ? `.${extension(it.name)}` : ""}</span>
        <span class="r num">{size(it.size)}</span>
        <AddButton item={it} />
      </div>
    {:else}
      {#if list}<p class="none">{store.months ? "None of your own files of 10 MB and up is that old" : "No file matches, try an extension like mp4"}</p>{/if}
    {/each}
  </div>
</div>

<style>
  .tools p {
    color: var(--second);
    padding-right: 8px;
  }
  .tools b {
    color: var(--fg);
  }
  .list {
    flex: 1;
    padding: 0 8px 8px;
  }
  .tr {
    grid-template-columns: minmax(0, 1fr) 96px 80px 32px;
    height: 48px;
    contain-intrinsic-height: 48px;
  }
  .ico {
    color: var(--muted);
  }
</style>