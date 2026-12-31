<script>
  import { invoke } from "@tauri-apps/api/core";
  import AddButton from "./AddButton.svelte";
  import Icon from "./Icon.svelte";
  import { folderOf, signed, size, when } from "./format.js";
  import { REVEAL } from "./os.js";
  import { grab, keep, store } from "./store.svelte.js";

  let since = $state(store.lists.growth?.since ?? null);
  let found = $state.raw(store.lists.growth ?? null);
  let ticket = 0;

  $effect(() => {
    store.version;
    const mine = ++ticket;
    invoke("growth", { since }).then((g) => mine === ticket && (found = store.lists.growth = g));
  });

  const net = $derived(found ? found.now - found.before : 0);
  const where = (it) => (it.spread ? `Many smaller things in ${it.path}` : folderOf(it.path));
</script>

<div class="panel wide glass">
  <div class="tools">
    <h2>What grew</h2>
    {#if found?.since}
      <p class="num"><b>{signed(net)}</b> in total since</p>
      <label class="pick">
        <select aria-label="Compare with the scan from" value={found.since} onchange={(e) => (since = +e.currentTarget.value)}>
          {#each found.times as t (t)}<option value={t}>{when(t)}</option>{/each}
        </select>
        <Icon name="caret" />
      </label>
    {/if}
    {#if found}<button class="btn" onclick={() => store.go("compare")}><Icon name="compare" />Compare two scans</button>{/if}
  </div>
  <div class="scroll list" {@attach keep("growth")}>
    {#each found?.rows ?? [] as it (`${it.id} ${it.spread}`)}
      <div class="tr" class:binned={store.binned(it.path)} {@attach grab(() => it)}>
        <button class="who" aria-label="{it.dir ? 'Open' : `${REVEAL}:`} {it.name}" onclick={(e) => !store.dragged && e.detail < 2 && (it.dir ? store.open(it.id) : store.reveal(it.id))}>
          <span class="ico"><Icon name={it.id ? (it.dir ? "folder" : "file") : "drive"} /></span>
          <span class="cut">{it.id ? it.name : store.source.label}<span class="path">{where(it)}</span></span>
        </button>
        <span class="r meta">{size(it.size)} now</span>
        <span class="r num by">+{size(it.by)}</span>
        {#if it.id}<AddButton item={it} />{:else}<span></span>{/if}
      </div>
    {:else}
      {#if found?.since}
        <p class="none">Nothing grew by more than 10 MB</p>
      {:else if found}
        <p class="none">This scan is now remembered. After the next one you see here what grew.</p>
      {/if}
    {/each}
  </div>
</div>

<style>
  .tools p {
    color: var(--second);
  }
  .tools b {
    color: var(--fg);
  }
  .list {
    flex: 1;
    padding: 0 8px 8px;
  }
  .tr {
    grid-template-columns: minmax(0, 1fr) 112px 88px 32px;
    height: 48px;
    contain-intrinsic-height: 48px;
  }
  .ico {
    color: var(--muted);
  }
  .by {
    font-weight: 500;
  }
  /* What grew most is the one that matters */
  .tr:first-child .by {
    color: var(--accent);
  }
</style>