<script>
  import { invoke } from "@tauri-apps/api/core";
  import Icon from "./Icon.svelte";
  import { files, size } from "./format.js";
  import { kinds } from "./icons.js";
  import { store } from "./store.svelte.js";

  let list = $state.raw(store.lists.types ?? []);
  $effect(() => {
    store.version;
    if (!store.lists.types) invoke("kinds").then((l) => (list = store.lists.types = l));
  });
  function show(kind) {
    store.kind = kind;
    store.query = "";
    store.go("files");
  }
</script>

<div class="panel wide glass">
  <div class="tools"><h2>File types</h2></div>
  <div class="scroll list">
    {#each list as k (k.kind)}
      <button onclick={() => show(k.kind)}>
        <span class="ico"><Icon name={kinds[k.kind].icon} /></span>
        <span class="cut">{kinds[k.kind].name}</span>
        <span class="bar"><i style:width="{(k.size / list[0].size) * 100}%"></i></span>
        <span class="r num">{size(k.size)}</span>
        <span class="r meta">{files(k.files)}</span>
      </button>
    {/each}
  </div>
</div>

<style>
  .list {
    flex: 1;
    padding: 0 8px 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  button {
    display: grid;
    grid-template-columns: 18px 152px minmax(0, 1fr) 80px 120px;
    column-gap: 16px;
    align-items: center;
    flex: none;
    height: 48px;
    padding: 0 12px;
    border-radius: 12px;
    text-align: left;
  }
  button:hover {
    background-color: var(--fill);
  }
  .ico {
    color: var(--second);
  }
  .bar {
    height: 8px;
    border-radius: 4px;
    background: var(--track);
  }
  .bar i {
    display: block;
    height: 100%;
    min-width: 4px;
    border-radius: 4px;
    background: #a2a2a7;
  }
  /* The biggest type is the one that matters */
  button:first-child i {
    background: var(--accent);
  }
  .r {
    text-align: right;
  }
</style>