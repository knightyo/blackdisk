<script>
  // The rings with the glass in the middle. Used for a drive and for two scans next to each other.
  import { untrack } from "svelte";
  import { Rings } from "./rings.js";
  import { grab, store } from "./store.svelte.js";

  /** `cur` is a prepared view, `open` and `up` go through it, `middle` fills the glass */
  let { cur, open, up, label, middle, behind, hidden = false, binned = () => false, holds = () => null, fresh = () => false, hover = $bindable(null) } = $props();
  let rings;
  let hub = $state(200);
  let side = $state(0);
  /** Where the mouse is on the rings */
  let mouse = null;

  function chart(canvas) {
    rings = new Rings(canvas);
    rings.binned = (path) => binned(path);
    // Another slice may have come to rest under the mouse
    rings.settled = () => mouse && !store.drag && point(rings.hit(...mouse));
    const stage = canvas.parentElement;
    const watch = new ResizeObserver(() => {
      side = Math.max(176, Math.min(stage.clientWidth, stage.clientHeight));
      rings.resize(side);
      hub = 2 * rings.hub;
    });
    watch.observe(stage);
    Promise.all(["500 14px 'Geist Variable'", "11px 'Geist Mono Variable'"].map((f) => document.fonts.load(f))).then(() => rings?.redraw());
    return () => {
      watch.disconnect();
      rings.destroy();
      rings = null;
    };
  }

  $effect(() => {
    if (!cur || !rings) return;
    hover = null;
    rings.canvas.style.cursor = "";
    rings.show(cur, untrack(() => store.motion), untrack(fresh));
  });
  $effect(() => {
    store.basket;
    rings?.redraw();
  });

  export function point(hit) {
    if (!rings || (hit?.node === hover?.node && hit?.rest === hover?.rest)) return;
    hover = hit;
    rings.setHover(hit, store.motion);
    rings.canvas.style.cursor = hit?.node?.dir || hit?.rest ? "pointer" : "";
  }

  function click(e) {
    // The second click of a double-click would open one more folder
    if (store.dragged || e.detail > 1) return;
    const hit = rings.hit(e.offsetX, e.offsetY);
    if (hit?.node?.dir) open(hit.node.id);
    else if (hit?.rest && hit.rest !== cur.root) open(hit.rest.id);
  }
</script>

<div class="stage">
  {@render behind?.()}
  <canvas
    {@attach chart}
    {@attach grab(() => holds(hover?.node))}
    {hidden}
    style:width="{side}px"
    style:height="{side}px"
    onpointermove={(e) => {
      mouse = [e.offsetX, e.offsetY];
      if (!store.drag) point(rings.hit(...mouse));
    }}
    onpointerleave={() => {
      mouse = null;
      if (!store.drag) point(null);
    }}
    onclick={click}
  ></canvas>
  <button class="hub glass" style:width="{hub}px" style:height="{hub}px" style:padding="0 {Math.round(hub * 0.09)}px" disabled={hidden || !cur || cur.trail.length < 2} aria-label={cur?.trail.length > 1 ? "Go up one folder" : label} onclick={up}>
    {@render middle()}
  </button>
</div>

<style>
  .stage {
    position: relative;
    display: grid;
    place-items: center;
  }
  canvas {
    position: absolute;
    inset: 0;
    margin: auto;
  }
  .hub {
    border-radius: 50%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    /* Dark in the middle for the text, clear at the edge, where the rings are drawn bent */
    background: radial-gradient(closest-side, rgb(10 10 11 / 0.92) 72%, rgb(12 12 13 / 0.45) 86%, rgb(152 152 156 / 0.12));
  }
  .hub > :global(*) {
    max-width: 100%;
  }
  .hub :global(.big) {
    font-weight: 500;
    font-size: clamp(28px, 4.6vmin, 44px);
    line-height: 1.2;
  }
  .hub :global(.name) {
    font-size: 14px;
    color: var(--second);
  }
  .hub :global(.small) {
    font-size: 12px;
    line-height: 20px;
    color: var(--muted);
  }
</style>
