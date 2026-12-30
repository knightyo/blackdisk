<script>
  import { invoke } from "@tauri-apps/api/core";
  import AddButton from "./AddButton.svelte";
  import Icon from "./Icon.svelte";
  import { extension, folderOf, size } from "./format.js";
  import { kinds } from "./icons.js";
  import { grab, keep, store } from "./store.svelte.js";

  let list = $state.raw(null);
  let box;
  let ticket = 0;
  // Back on this screen: show what was there
  const key = () => `${store.kind} ${store.query}`;
  let shown = store.lists.files?.key === key() ? store.lists.files.key : null;
  if (shown !== null) list = store.lists.files.list;

  $effect(() => {
    store.version;
    const args = { query: store.query, kind: store.kind };
    const now = key();
    const mine = ++ticket;
    const wait = setTimeout(async () => {
      if (store.lists.files?.key === now) return;
      const found = await invoke("largest_files", args);
      if (mine !== ticket) return;
      list = found;
      store.lists.files = { key: now, list };
      // Other results start at the top
      if (shown !== now && box) box.scrollTop = 0;
      shown = now;
    }, args.query ? 120 : 0);
    return () => clearTimeout(wait);
  });
</script>

<div class="panel wide glass">
  <div class="tools">
    <h2>Biggest files</h2>
    {#if store.kind !== null}
      <button class="btn" aria-label="Show all types" onclick={() => (store.kind = null)}>{kinds[store.kind].name}<Icon name="x" /></button>
    {/if}
    <label class="find"><Icon name="search" /><input type="search" placeholder="Name or extension" aria-label="Search files" spellcheck="false" bind:value={store.query} /></label>
  </div>
  <div class="scroll list" bind:this={box} {@attach keep("files")}>
    {#each list ?? [] as it (it.id)}
      <div class="tr" class:binned={store.binned(it.path)} role="group" {@attach grab(() => it)} ondblclick={(e) => !e.target.closest("button") && store.reveal(it.id)}>
        <div class="who">
          <span class="ico"><Icon name="file" /></span>
          <span class="cut">{it.name}<span class="path">{folderOf(it.path)}</span></span>
        </div>
        <span class="r meta cut">{extension(it.name) ? `.${extension(it.name)}` : ""}</span>
        <span class="r num">{size(it.size)}</span>
        <AddButton item={it} />
      </div>
    {:else}
      {#if list}<p class="none">No file matches, try an extension like mp4</p>{/if}
    {/each}
  </div>
</div>

<style>
  .list {
    flex: 1;
    padding: 0 8px 8px;
  }
  .tr {
    grid-template-columns: minmax(0, 1fr) 80px 80px 32px;
    height: 48px;
    contain-intrinsic-height: 48px;
  }
  .ico {
    color: var(--muted);
  }
  .path {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted);
    font-size: 12px;
    line-height: 16px;
  }
  .find {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 280px;
    height: 40px;
    padding: 0 12px;
    border-radius: 12px;
    background: rgb(0 0 0 / 0.3);
    box-shadow: inset 0 0 0 1px var(--hair);
    color: var(--muted);
  }
  .find:focus-within {
    box-shadow: inset 0 0 0 2px var(--fg);
  }
  .find input {
    flex: 1;
    border: 0;
    outline: 0;
    background: none;
    color: var(--fg);
  }
</style>