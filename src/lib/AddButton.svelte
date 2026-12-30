<script>
  import Icon from "./Icon.svelte";
  import { store } from "./store.svelte.js";
  let { item } = $props();
  const binned = $derived(store.binned(item.path));
</script>

{#if item.locked}
  <span class="ib" title="Needed by Windows, protected"><Icon name="lock" /></span>
{:else}
  <button class="ib" data-nodrag aria-label="{binned ? 'Take out of' : 'Add to'} the basket: {item.name}" onclick={() => store.toggle(item)}>
    <Icon name={binned ? "x" : "plus"} />
  </button>
{/if}