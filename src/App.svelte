<script>
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { animate } from "motion";
  import { untrack } from "svelte";
  import Apps from "./lib/Apps.svelte";
  import Compare from "./lib/Compare.svelte";
  import Copies from "./lib/Copies.svelte";
  import Disc from "./lib/Disc.svelte";
  import Growth from "./lib/Growth.svelte";
  import Files from "./lib/Files.svelte";
  import Home from "./lib/Home.svelte";
  import Icon from "./lib/Icon.svelte";
  import Room from "./lib/Room.svelte";
  import Tree from "./lib/Tree.svelte";
  import Types from "./lib/Types.svelte";
  import { folderOf, last, number, size } from "./lib/format.js";
  import { BIN, FASTER, OS, REVEAL } from "./lib/os.js";
  import { EASE } from "./lib/rings.js";
  import { store } from "./lib/store.svelte.js";

  const win = getCurrentWindow();
  const NAV = [
    ["disc", "disc", "Rings"],
    ["room", "room", "Free up space"],
    ["growth", "trend", "What grew"],
    ["tree", "tree", "Folder tree"],
    ["files", "files", "Biggest files"],
    ["types", "types", "File types"],
    ["copies", "copy", "Duplicates"],
    ...(OS === "windows" ? [["apps", "app", "Games and apps"]] : []),
  ];
  const at = $derived(NAV.findIndex((n) => n[0] === (store.view === "compare" ? "growth" : store.view)));

  store.start();

  $effect(() => void document.documentElement.classList.toggle("calm", !store.motion));

  let bubble = $state();
  let placed = false;
  $effect(() => {
    if (!bubble || at < 0) return void (placed = false);
    animate(bubble, { y: at * 44 }, { duration: placed && untrack(() => store.motion) ? 0.2 : 0, ease: EASE });
    placed = true;
  });

  /** Elements fade and rise in, unless animations are off. */
  function pop(node) {
    if (untrack(() => store.motion)) animate(node, { opacity: [0, 1], y: [8, 0] }, { duration: 0.2, ease: EASE });
  }
  function block(node) {
    pop(node);
    node.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
  function modal(node) {
    node.showModal();
    pop(node);
  }

  function key(e) {
    // Keys that would open something of the browser underneath
    if (["F3", "F5", "F7"].includes(e.key) || ((OS === "mac" ? e.metaKey : e.ctrlKey) && "rpfgsoju".includes(e.key.toLowerCase()))) return e.preventDefault();
    if (e.key === "Escape") store.menu = null;
    if (e.key === "Backspace" && ["disc", "compare"].includes(store.view) && !store.confirming && !e.target.matches?.("input")) store.up();
  }
  const shut = () => (store.menu = null);
  const menuX = $derived(store.menu ? Math.min(store.menu.x, innerWidth - 220) : 0);
  const menuY = $derived(store.menu ? Math.min(store.menu.y, innerHeight - 150) : 0);
</script>

<svelte:window onkeydown={key} onwheel={shut} onresize={shut} onblur={shut} oncontextmenu={(e) => e.preventDefault()} onpointerdown={(e) => !e.target.closest?.(".menu") && (store.menu = null)} />

<div class="light"></div>

<div class="app">
  <header class:mac={OS === "mac"} data-tauri-drag-region>
    <h1 class="sr">Blackdisk</h1>
    <button class="ib" aria-label="Drives" onclick={() => store.go("home")} disabled={!!store.scanning}><Icon name="drive" /></button>
    <div class="crumbs" data-tauri-drag-region>
      {#if store.cur}
        {#each store.view === "disc" ? store.cur.trail : store.cur.trail.slice(0, 1) as [id, name], i (id)}
          <i>/</i>
          <button onclick={() => store.open(id)}><span class="cut">{i ? name : store.source.label}</span></button>
        {/each}
      {/if}
    </div>
    {#if store.update}
      <button class="btn rescan" disabled={store.busy || !!store.scanning} onclick={() => store.install()}><Icon name="download" />Update to {store.update}</button>
    {/if}
    {#if store.source && store.cur}
      <button class="btn rescan" disabled={store.busy} onclick={() => store.scan(store.source)}><Icon name="refresh" />Rescan</button>
    {/if}
    <!-- A Mac puts its own buttons on the left -->
    {#if OS !== "mac"}
    <div class="win">
      <button aria-label="Minimize" onclick={() => win.minimize()}><svg viewBox="0 0 14 14"><path d="M2.500 7h9" /></svg></button>
      <button aria-label="Maximize" onclick={() => win.toggleMaximize()}><svg viewBox="0 0 14 14"><rect x="2.500" y="2.500" width="9" height="9" rx="2.500" /></svg></button>
      <button class="close" aria-label="Close" onclick={() => win.close()}><svg viewBox="0 0 14 14"><path d="M3 3l8 8m0-8l-8 8" /></svg></button>
    </div>
    {/if}
  </header>

  <div class="side">
    <nav class="glass" aria-label="Views">
      {#if at >= 0}<span class="bubble" bind:this={bubble}></span>{/if}
      {#each NAV as [view, icon, label]}
        <button aria-current={NAV[at]?.[0] === view} aria-label={label} disabled={!store.cur} onclick={() => ((store.kind = null), store.go(view))}>
          <Icon name={icon} /><span class="tip">{label}</span>
        </button>
      {/each}
    </nav>
    <button class="extra" class:on={store.motion} aria-pressed={store.motion} aria-label="Animations" onclick={() => store.setMotion(!store.motion)}>
      <Icon name={store.motion ? "pause" : "play"} /><span class="tip">Animations {store.motion ? "on" : "off"}</span>
    </button>
    {#if !store.admin}
      <button class="extra" aria-label={FASTER} onclick={() => store.asAdmin()}>
        <Icon name="shield" /><span class="tip">{FASTER}</span>
      </button>
    {/if}
  </div>

  <main>
    {#if store.view === "home"}<Home />{:else if store.view === "disc"}<Disc />{:else if store.view === "room"}<Room />{:else if store.view === "growth"}<Growth />{:else if store.view === "compare"}<Compare />{:else if store.view === "copies"}<Copies />{:else if store.view === "apps"}<Apps />{:else if store.view === "tree"}<Tree />{:else if store.view === "files"}<Files />{:else}<Types />{/if}
  </main>

  <footer>
    <div id="tray" class="glass" class:over={store.drag?.over}>
      <div class="track" aria-label="To delete" onwheel={(e) => (e.currentTarget.scrollLeft += e.deltaY)}>
        {#each store.basket as b (b.id)}
          <div class="block" style:flex-grow={1 + (9 * b.size) / (store.total || 1)} {@attach block}>
            <div><span class="cut">{b.name}</span><span class="from cut">{size(b.size)}, {last(folderOf(b.path))}</span></div>
            <button class="ib" aria-label="Take {b.name} out" disabled={store.busy} onclick={() => store.drop(b.path)}><Icon name="x" /></button>
          </div>
        {:else}
          <p><Icon name="trash" />Drag things here to delete them</p>
        {/each}
      </div>
      {#if store.basket.length}
        <button class="btn main" disabled={store.busy} onclick={() => (store.confirming = "delete")}><Icon name="trash" />Delete {size(store.total)}</button>
      {:else if store.bin.items}
        <button class="btn" disabled={store.busy} onclick={() => store.askEmpty()}>Empty {BIN}<span class="meta">{size(store.bin.bytes)}</span></button>
      {:else if store.bin.closed}
        <button class="btn" onclick={() => store.openBin()}>Open {BIN}</button>
      {/if}
    </div>
  </footer>
</div>

{#if store.drag}
  <div class="ghost glass" style:transform="translate({Math.min(store.drag.x + 12, innerWidth - 260)}px, {store.drag.y - 20}px)">{store.drag.item.name} <b>{size(store.drag.item.size)}</b></div>
{/if}

{#if store.menu}
  {@const it = store.menu.item}
  <div class="menu glass float" style:left="{menuX}px" style:top="{menuY}px">
    <button onclick={() => (store.reveal(it.id), (store.menu = null))}>{REVEAL}</button>
    {#if it.dir}<button onclick={() => (store.open(it.id), (store.menu = null))}>Open in rings</button>{/if}
    {#if !it.locked}<button onclick={() => (store.toggle(it), (store.menu = null))}>{store.binned(it.path) ? "Take out of basket" : "Add to basket"}</button>{/if}
  </div>
{/if}

{#if store.toast}
  <div class="toast glass float" role="status" {@attach pop}>
    <p>{store.toast.text}</p>
    {#if store.toast.action}
      <button
        class="btn"
        onclick={() => {
          const { run } = store.toast.action;
          store.toast = null;
          run();
        }}>{store.toast.action.label}</button
      >
    {/if}
  </div>
{/if}

{#if store.confirming === "empty"}
  <dialog class="glass float" {@attach modal} onclose={() => (store.confirming = null)}>
    <h2>Empty the {BIN}?</h2>
    <p>{store.bin.items === 1 ? "1 item" : `${number(store.bin.items)} items`} from all drives will be deleted for good. This frees {size(store.bin.bytes)} and can't be undone.</p>
    <div class="answers">
      <button class="btn" onclick={() => (store.confirming = null)}>Keep</button>
      <button class="btn del" onclick={() => store.emptyBin()}>Empty</button>
    </div>
  </dialog>
{:else if store.confirming === "uninstall"}
  <dialog class="glass float" {@attach modal} onclose={() => (store.confirming = null)}>
    <h2>Uninstall {store.leaving.name}?</h2>
    <p>This starts its own uninstaller. Some ask a few questions first, others begin right away, and Blackdisk can't undo it. Folders it leaves behind, also with settings or saves, go to the {BIN} by themselves.</p>
    <div class="answers">
      <button class="btn" onclick={() => (store.confirming = null)}>Keep</button>
      <button class="btn del" onclick={() => store.uninstall()}>Uninstall</button>
    </div>
  </dialog>
{:else if store.confirming}
  <dialog class="glass float" {@attach modal} onclose={() => (store.confirming = null)}>
    <h2>Delete {store.basket.length > 1 ? `${store.basket.length} items` : store.basket[0]?.name}?</h2>
    <p>{size(store.total)} will move to the {BIN}. You can undo it right after, and the space comes back once you empty it.{#if store.everyCopy} <b>Every copy of {store.everyCopy} is in here.</b>{/if}</p>
    <ul class="scroll">
      {#each store.basket as b (b.id)}<li title={b.path}><span class="cut">{b.name}</span><span class="num">{size(b.size)}</span></li>{/each}
    </ul>
    <div class="answers">
      <button class="btn" onclick={() => (store.confirming = null)}>Keep</button>
      <button class="btn del" onclick={() => store.recycle()}>Delete</button>
    </div>
  </dialog>
{/if}

<style>
  /* Soft silver light, so the glass has something to bend */
  .light {
    position: fixed;
    inset: 0;
    background:
      radial-gradient(50% 70% at 100% 0%, rgb(255 255 255 / 0.17), transparent),
      radial-gradient(40% 60% at 0% 100%, rgb(255 255 255 / 0.12), transparent),
      radial-gradient(40% 40% at 20% 0%, rgb(255 255 255 / 0.07), transparent),
      radial-gradient(40% 40% at 76% 104%, rgb(255 255 255 / 0.1), transparent);
  }
  .app {
    position: relative;
    display: grid;
    grid-template: 56px minmax(0, 1fr) auto / 88px minmax(0, 1fr);
    height: 100%;
  }
  .sr {
    position: absolute;
    clip-path: inset(50%);
  }
  header {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 12px 0 28px;
  }
  header.mac {
    padding-left: 88px;
  }
  .crumbs {
    flex: 1;
    display: flex;
    align-items: center;
    overflow: hidden;
  }
  .crumbs button {
    height: 32px;
    max-width: 192px;
    padding: 0 8px;
    border-radius: 8px;
    display: flex;
    align-items: center;
    color: var(--muted);
  }
  .crumbs button:hover {
    background-color: var(--fill);
    color: var(--fg);
  }
  .crumbs button:last-child {
    /* The open folder stays readable, the ones before it give way */
    flex-shrink: 0;
    max-width: min(320px, 100%);
    color: var(--fg);
  }
  .crumbs i {
    color: rgb(237 237 237 / 0.3);
    font-style: normal;
  }
  .rescan {
    height: 32px;
    padding: 0 12px;
    border-radius: 8px;
  }
  .win {
    display: flex;
    margin-left: 8px;
  }
  .win button {
    display: grid;
    place-items: center;
    width: 40px;
    height: 32px;
    border-radius: 8px;
    color: var(--muted);
  }
  .win button:hover {
    background-color: var(--fill-h);
    color: var(--fg);
  }
  .win .close:hover {
    background-color: #c93a3f;
    color: #fff;
  }
  .win svg {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
  }

  .side {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    z-index: 5;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px;
    border-radius: 20px;
    margin-bottom: auto;
  }
  nav button,
  .extra {
    position: relative;
    width: 40px;
    height: 40px;
    border-radius: 12px;
    display: grid;
    place-items: center;
    color: var(--muted);
  }
  nav button:not(:disabled):hover,
  nav button[aria-current="true"],
  .extra.on {
    color: var(--fg);
  }
  nav button:disabled {
    opacity: 0.45;
  }
  .bubble {
    position: absolute;
    left: 8px;
    top: 8px;
    width: 40px;
    height: 40px;
    border-radius: 12px;
    background: rgb(255 255 255 / 0.13);
    box-shadow: inset 0 0 0 1px var(--hair), inset 0 1px 0 rgb(255 255 255 / 0.22);
  }
  .tip {
    position: absolute;
    left: 52px;
    padding: 4px 8px;
    border-radius: 8px;
    background: #2a2a2d;
    color: var(--fg);
    font-size: 12px;
    white-space: nowrap;
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.16s var(--ease);
  }
  /* The open screen says its own name, and the label would cover its first row */
  nav button:not([aria-current="true"]):hover > .tip,
  .extra:hover > .tip,
  button:focus-visible > .tip {
    opacity: 1;
  }

  main {
    padding-right: 16px;
  }

  footer {
    grid-column: 1 / -1;
    padding: 12px 16px 16px;
  }
  #tray {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 64px;
    padding: 0 12px 0 8px;
    border-radius: 20px;
  }
  #tray.over {
    background: rgb(255 255 255 / 0.12);
    box-shadow: inset 0 0 0 2px var(--fg);
  }
  .track {
    flex: 1;
    display: flex;
    gap: 4px;
    height: 48px;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .track p {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 12px;
    color: var(--muted);
  }
  .block {
    flex: 1 0 132px;
    max-width: 420px;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 8px 0 12px;
    border-radius: 12px;
    background: rgb(255 255 255 / 0.11);
    box-shadow: inset 0 0 0 1px var(--hair), inset 0 1px 0 rgb(255 255 255 / 0.18);
  }
  .block div {
    flex: 1;
  }
  .block span {
    display: block;
  }
  .block .from {
    font-size: 12px;
    line-height: 16px;
    color: var(--second);
  }

  .ghost {
    position: fixed;
    left: 0;
    top: 0;
    z-index: 50;
    max-width: 248px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
    padding: 8px 12px;
    border-radius: 12px;
    background: rgb(34 34 37 / 0.94);
  }
  .menu {
    position: fixed;
    z-index: 45;
    width: 200px;
    padding: 4px;
    border-radius: 12px;
    --blur: 18px;
  }
  .menu button {
    display: block;
    width: 100%;
    height: 36px;
    padding: 0 12px;
    border-radius: 8px;
    text-align: left;
  }
  .menu button:hover {
    background-color: var(--fill-h);
  }
  .toast {
    position: fixed;
    left: 0;
    right: 0;
    bottom: 104px;
    z-index: 40;
    width: fit-content;
    max-width: calc(100vw - 40px);
    min-height: 56px;
    margin: 0 auto;
    padding: 8px 8px 8px 20px;
    border-radius: 20px;
    display: flex;
    align-items: center;
    gap: 12px;
    --blur: 18px;
  }
  .toast p {
    padding-right: 12px;
  }
  dialog {
    position: fixed;
    width: min(440px, calc(100vw - 32px));
    padding: 24px;
    border: 0;
    border-radius: 20px;
    color: var(--fg);
    --blur: 26px;
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.5);
  }
  dialog h2 {
    font-size: 20px;
    line-height: 28px;
    overflow-wrap: anywhere;
  }
  dialog p {
    margin: 8px 0 16px;
    color: var(--second);
  }
  dialog p:has(+ .answers) {
    margin-bottom: 24px;
  }
  dialog ul {
    max-height: 220px;
    margin-bottom: 24px;
    padding: 8px 16px;
    border-radius: 12px;
    background: rgb(0 0 0 / 0.3);
  }
  dialog li {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 0;
  }
  dialog li .num {
    color: var(--second);
  }
  .answers {
    display: flex;
    gap: 8px;
  }
  .answers .btn {
    flex: 1;
  }
</style>