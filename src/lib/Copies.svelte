<script>
  import { invoke } from "@tauri-apps/api/core";
  import AddButton from "./AddButton.svelte";
  import Icon from "./Icon.svelte";
  import { day, folderOf, number, percent, size } from "./format.js";
  import { grab, keep, store } from "./store.svelte.js";

  let loaded = $state(!!store.copies);
  let ticket = 0;
  const found = $derived(store.copies);
  const step = $derived(store.comparing);

  $effect(() => {
    store.version;
    const mine = ++ticket;
    invoke("copies").then((c) => {
      if (mine !== ticket) return;
      store.copies = c;
      loaded = true;
    });
  });

  /** The only one of its group that isn't in the basket has to stay */
  const lastOne = (group, it) => !store.binned(it.path) && group.every((c) => c === it || store.binned(c.path));
  function keepOnly(group, it) {
    store.drop(it.path);
    store.add(group.filter((c) => c !== it));
  }
  const extras = () => store.add(found.groups.flatMap((g) => (g.some((c) => store.binned(c.path)) ? [] : g.slice(1))));
</script>

<div class="panel wide glass">
  {#if step}
    <div class="empty">
      <Icon name="copy" />
      <h2>{step.todo ? "Comparing files that look the same" : "Looking for files of the same size"}</h2>
      <div class="bar"><i style:width="{step.todo ? (step.read / step.todo) * 100 : 0}%"></i></div>
      <p class="num">{step.todo ? `${percent(step.read / step.todo)} of ${size(step.todo)}, ${size(step.found)} in copies so far` : "This takes a moment"}</p>
      <button class="btn" onclick={() => invoke("cancel_copies")}>Stop</button>
    </div>
  {:else if found}
    <div class="tools">
      <h2>Duplicates</h2>
      {#if found.count}
        <p class="num"><b>{size(found.spare)}</b> in {number(found.count)} {found.count === 1 ? "group" : "groups"}</p>
        <button class="btn" onclick={extras}>Keep one of each</button>
      {/if}
      <button class="btn" disabled={store.busy} onclick={() => store.findCopies()}><Icon name="refresh" />Look again</button>
    </div>
    <div class="scroll list" {@attach keep("copies")}>
      {#each found.groups as group (group[0].id)}
        <section>
          <h3><span class="cut">{group[0].name}</span><span class="meta">{group.length} × {size(group[0].size)}</span></h3>
          {#each group as it (it.id)}
            {@const stays = lastOne(group, it)}
            <div class="tr" class:binned={store.binned(it.path)} role="group" {@attach grab(() => (stays ? null : it))} ondblclick={(e) => !e.target.closest("button") && store.reveal(it.id)}>
              <div class="who">
                <span class="ico"><Icon name="file" /></span>
                <span class="cut">{it.name}<span class="path">{folderOf(it.path)}</span></span>
              </div>
              <span class="r meta">{day(it.changed)}</span>
              {#if stays}
                <span class="stays">Stays</span><span class="ib" title="The last copy stays"><Icon name="check" /></span>
              {:else}
                <button class="only" onclick={() => keepOnly(group, it)}>Keep this one</button><AddButton item={it} />
              {/if}
            </div>
          {/each}
        </section>
      {:else}
        <p class="none">Every file of yours is there only once</p>
      {/each}
      {#if found.count > found.groups.length}<p class="none">and {number(found.count - found.groups.length)} smaller groups</p>{/if}
    </div>
  {:else if loaded}
    <div class="empty">
      <Icon name="copy" />
      <h2>Find files you have twice</h2>
      <p>Compares your own files of 1 MB and up, byte for byte. Programs and games are left alone, because they need their copies. What it reads stays on your PC.</p>
      <button class="btn main" onclick={() => store.findCopies()}>Look for duplicates</button>
    </div>
  {/if}
</div>

<style>
  .tools p {
    color: var(--second);
    padding-right: 8px;
  }
  .tools b {
    color: var(--fg);
  }
  .bar {
    width: min(360px, 100%);
    margin: 8px 0;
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
    content-visibility: auto;
    contain-intrinsic-height: auto 136px;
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
  }
  .tr {
    grid-template-columns: minmax(0, 1fr) 96px 112px 32px;
    height: 48px;
    contain-intrinsic-height: 48px;
  }
  .ico {
    color: var(--muted);
  }
  .only {
    height: 32px;
    border-radius: 8px;
    color: var(--second);
    white-space: nowrap;
  }
  .only:hover {
    background-color: var(--fill-h);
    color: var(--fg);
  }
  .stays {
    text-align: center;
    color: var(--muted);
  }
</style>
