<script>
  import { invoke } from "@tauri-apps/api/core";
  import { untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import Stage from "./Stage.svelte";
  import { number, signed, size, when } from "./format.js";
  import { TONES, css } from "./rings.js";
  import { store } from "./store.svelte.js";

  let stage = $state();
  let hover = $state.raw(null);
  /** Scans to choose from, newest first */
  let times = $state.raw(null);
  const diff = $derived(store.diff);
  const cur = $derived(diff?.cur);
  const title = $derived(cur && (cur.trail.length > 1 ? cur.root.name : store.source.label));
  const biggest = $derived(Math.max(1, ...(cur?.list ?? []).map((it) => Math.abs(it.now - it.was))));
  /** The row that holds whatever is hovered on the rings */
  const lit = $derived.by(() => {
    let n = hover?.node;
    while (n?.parent?.parent) n = n.parent;
    return n?.id;
  });

  $effect(() => {
    store.version;
    untrack(async () => {
      times = await invoke("compare_times");
      if (times.length < 2 || store.diff) return;
      // The one from a few minutes ago says little
      const before = times.find((t) => times[0] - t >= 12 * 3600) ?? times[times.length - 1];
      store.compare(before, times[0]);
    });
  });

  /** Whatever is chosen, the earlier scan stays on the left */
  function choose(from, to) {
    if (from !== to) store.compare(Math.min(from, to), Math.max(from, to));
  }
  const change = (it) => (!it.was ? `new, ${size(it.now)}` : !it.now ? `gone, was ${size(it.was)}` : `${size(it.was)} → ${size(it.now)}`);
  const pointRow = (it) => stage.point(cur.map.has(it.id) ? { node: cur.map.get(it.id) } : null);
</script>

{#snippet middle()}
  {@const it = hover?.node ?? cur?.root}
  {#if hover?.rest}
    <span class="big num">{size(hover.rest.rest[1])}</span>
    <span class="name">small items</span>
    <span class="small cut">in {hover.rest.name || store.source.label}</span>
  {:else if it}
    {#if !hover && cur.trail.length > 1}<Icon name="up" />{/if}
    <span class="big num">{signed(it.now - it.was)}</span>
    <span class="name cut">{hover?.node ? it.name || store.source.label : title}</span>
    <span class="small num">{change(it)}</span>
  {/if}
{/snippet}

{#if times && times.length < 2}
  <div class="panel wide glass empty">
    <Icon name="compare" />
    <h2>Two scans are needed for this</h2>
    <p>This scan is remembered. After the next one you can compare them here. Scans from before version 0.1.5 can't be drawn.</p>
    <button class="btn" onclick={() => store.go("growth")}>Back to what grew</button>
  </div>
{:else}
  <section class="split">
    <Stage bind:this={stage} bind:hover {cur} label={title} {middle} open={(id) => store.openDiff(id)} up={() => store.up()} fresh={() => diff?.fresh} />
    <aside class="panel glass">
      <div class="head">
        <h2 class="cut">What changed in {title ?? "…"}</h2>
        {#if diff}
          <div class="pair">
            {#each [["From", diff.from], ["To", diff.to]] as [label, chosen], i}
              <label class="pick">
                <select aria-label={label} value={chosen} onchange={(e) => (i ? choose(diff.from, +e.currentTarget.value) : choose(+e.currentTarget.value, diff.to))}>
                  {#each times ?? [] as t (t)}<option value={t} disabled={t === (i ? diff.from : diff.to)}>{when(t, true)}</option>{/each}
                </select>
                <Icon name="caret" />
              </label>
            {/each}
          </div>
          <p class="legend">
            <span><i style:background={css(TONES.more)}></i>Bigger</span>
            <span><i style:background={css(TONES.less)}></i>Smaller or gone</span>
            <span><i style:background={css(TONES.same)}></i>The same</span>
          </p>
        {/if}
      </div>
      <ul class="list scroll">
        {#each cur?.list ?? [] as it (it.id)}
          {@const by = it.now - it.was}
          <li class:on={lit === it.id} onpointerenter={() => pointRow(it)} onpointerleave={() => stage.point(null)}>
            <button class="open" class:flat={!it.dir} tabindex={it.dir ? 0 : -1} onclick={(e) => it.dir && e.detail < 2 && store.openDiff(it.id)}>
              <span class="ico"><Icon name={it.dir ? "folder" : "file"} /></span>
              <span class="cut">{it.name}<span class="path num">{change(it)}</span></span>
              <span class="num">{signed(by)}</span>
              <span class="bar"><i style:width="{(Math.abs(by) / biggest) * 100}%" style:background={css(by > 0 ? TONES.more : TONES.less)}></i></span>
            </button>
          </li>
        {:else}
          {#if cur}<li class="none">Nothing here changed by 1 MB or more</li>{/if}
        {/each}
        {#if cur?.same && cur.list.length}<li class="none">{number(cur.same)} more stayed the same</li>{/if}
      </ul>
      <div class="foot"><button class="btn" onclick={() => store.go("growth")}>Back to what grew</button></div>
    </aside>
  </section>
{/if}

<style>
  .pair {
    display: grid;
    /* Next to each other only where a whole date fits */
    grid-template-columns: repeat(auto-fit, minmax(148px, 1fr));
    gap: 8px;
    margin-top: 12px;
  }
  .pair select {
    width: 100%;
    padding: 0 28px 0 12px;
  }
  .legend {
    display: flex;
    gap: 16px;
    margin-top: 12px;
    font-size: 12px;
    line-height: 16px;
  }
  .legend span {
    display: flex;
    align-items: center;
    gap: 8px;
    white-space: nowrap;
  }
  .legend i {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }
  li:not(.none) {
    height: 60px;
  }
  .foot {
    padding: 8px 8px 8px;
    display: grid;
  }
</style>
