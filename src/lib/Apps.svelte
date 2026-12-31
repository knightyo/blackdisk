<script>
  import { invoke } from "@tauri-apps/api/core";
  import Icon from "./Icon.svelte";
  import { number, size } from "./format.js";
  import { keep, store } from "./store.svelte.js";

  let rows = $state.raw(store.lists.apps ?? null);
  let query = $state("");
  let ticket = 0;
  const shown = $derived(rows?.filter((a) => `${a.name} ${a.by}`.toLowerCase().includes(query.trim().toLowerCase())));

  async function load() {
    const mine = ++ticket;
    const [list, gone] = await invoke("installed");
    if (mine !== ticket) return;
    rows = store.lists.apps = list;
    // An uninstaller has finished: its folder is gone from the drive too
    if (gone && !store.busy) store.reload([]);
  }
  $effect(() => {
    store.version;
    load();
  });
</script>

<!-- Coming back from an uninstaller -->
<svelte:window onfocus={load} />

<div class="panel wide glass">
  <div class="tools">
    <h2>Games and apps</h2>
    <label class="find"><Icon name="search" /><input type="search" placeholder="Name or maker" aria-label="Search games and apps" spellcheck="false" bind:value={query} /></label>
  </div>
  <div class="scroll list" {@attach keep("apps")}>
    {#each shown ?? [] as it (it.key)}
      <div class="tr">
        <button class="who" class:flat={it.id === null} tabindex={it.id === null ? -1 : 0} onclick={(e) => it.id !== null && e.detail < 2 && store.open(it.id)}>
          <span class="ico"><Icon name="app" /></span>
          <span class="cut">{it.name}<span class="path">{it.by || it.path}</span></span>
        </button>
        <span class="r num" class:none={it.size === null}>{it.size === null ? "Size unknown" : `${it.about ? "about " : ""}${size(it.size)}`}</span>
        <button class="btn small" disabled={store.busy} aria-label="Uninstall {it.name}" onclick={() => store.askUninstall(it)}>Uninstall</button>
      </div>
    {:else}
      {#if rows}<p class="none">Nothing with that name</p>{/if}
    {/each}
    {#if rows?.length && !query}<p class="none">{number(rows.length)} programs. Apps from the Microsoft Store are in the Windows settings.</p>{/if}
  </div>
</div>

<style>
  .list {
    flex: 1;
    padding: 0 8px 8px;
  }
  .tr {
    grid-template-columns: minmax(0, 1fr) 128px 96px;
    height: 48px;
    contain-intrinsic-height: 48px;
  }
  .ico {
    color: var(--muted);
  }
  .flat {
    cursor: default;
  }
  span.none {
    padding: 0;
    text-align: right;
  }
  .small {
    height: 32px;
    padding: 0 12px;
    border-radius: 8px;
  }
</style>
