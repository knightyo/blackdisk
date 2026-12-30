<script>
  import { invoke } from "@tauri-apps/api/core";
  import AddButton from "./AddButton.svelte";
  import Icon from "./Icon.svelte";
  import { folderOf, size, when } from "./format.js";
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
      <p class="num"><b>{net < 0 ? "−" : "+"}{size(Math.abs(net))}</b> in total since</p>
      <label class="pick">
        <select aria-label="Compare with the scan from" value={found.since} onchange={(e) => (since = +e.currentTarget.value)}>
          {#each found.times as t (t)}<option value={t}>{when(t)}</option>{/each}
        </select>
        <Icon name="caret" />
      </label>
    {/if}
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
  .pick {
    position: relative;
    display: flex;
    align-items: center;
    color: var(--muted);
  }
  .pick :global(svg) {
    position: absolute;
    right: 12px;
    transform: rotate(90deg);
    pointer-events: none;
  }
  select {
    appearance: none;
    height: 40px;
    padding: 0 40px 0 16px;
    border: 0;
    border-radius: 12px;
    background-color: var(--fill);
    box-shadow: inset 0 0 0 1px var(--hair), inset 0 1px 0 rgb(255 255 255 / 0.1);
    color: var(--fg);
    font: inherit;
    font-weight: 500;
    cursor: pointer;
  }
  select:hover {
    background-color: var(--fill-h);
  }
  option {
    background: #1c1c1e;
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
  .path {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted);
    font-size: 12px;
    line-height: 16px;
  }
  .by {
    font-weight: 500;
  }
  /* What grew most is the one that matters */
  .tr:first-child .by {
    color: var(--accent);
  }
</style>