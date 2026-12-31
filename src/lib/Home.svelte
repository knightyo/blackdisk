<script>
  import Icon from "./Icon.svelte";
  import { size } from "./format.js";
  import { FASTER } from "./os.js";
  import { store } from "./store.svelte.js";

  const ticks = Array.from({ length: 101 }, (_, i) => i);
</script>

<div class="home scroll">
  <div class="in">
    <h2>Pick a drive to see what fills it</h2>
    {#each store.drives as d (d.root)}
      {@const used = Math.round((1 - d.free / d.total) * 100)}
      <div class="card drive glass">
        <div class="top">
          <div>
            <p class="name"><Icon name="drive" />{d.name}</p>
            <p class="free num">{size(d.free)} <span>free of {size(d.total)}</span></p>
          </div>
          <button class="btn main" onclick={() => store.scan({ path: d.root, label: d.name, used: d.total - d.free })}>Scan</button>
        </div>
        <!-- One mark for every percent of the drive -->
        <div class="scale" role="img" aria-label="{used}% full">
          {#each ticks as i}<i class:long={i % 10 === 0} class:full={i < used} class:at={i === used}></i>{/each}
        </div>
        <div class="ends meta"><span>0</span><span>50</span><span>100%</span></div>
      </div>
    {/each}
    <div class="card folder glass">
      <div>
        <p class="name"><Icon name="folder" />Just one folder</p>
        <p class="why">When you already know where to look</p>
      </div>
      <button class="btn" onclick={() => store.pickFolder()}>Choose</button>
    </div>
    {#if store.options}
      <div class="card options glass">
        {#each [["menu", "pointer", "Open folders from Explorer", "Right-click a folder or drive. On Windows 11 it's under Show more options"], ["warning", "bell", "Warn me when a drive is almost full", "Checks every 10 minutes in the background, also when Blackdisk is closed"]] as [name, icon, title, why]}
          <div>
            <div>
              <p class="name"><Icon name={icon} />{title}</p>
              <p class="why">{why}</p>
            </div>
            <button class="switch" role="switch" aria-checked={store.options[name]} aria-label={title} onclick={() => store.setOption(name === "warning", !store.options[name])}><i></i></button>
          </div>
        {/each}
      </div>
    {/if}
    {#if !store.admin}
      <button class="admin" onclick={() => store.asAdmin()}><Icon name="shield" />{FASTER}</button>
    {/if}
  </div>
</div>

<style>
  .home {
    height: 100%;
    display: flex;
    /* Same free space on both sides, although the menu takes some on the left */
    padding: 0 56px 0 0;
  }
  .in {
    width: 100%;
    max-width: 880px;
    margin: auto;
    padding: 16px 16px 40px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  h2 {
    font-size: 32px;
    line-height: 40px;
    margin: 0 0 20px 24px;
  }
  .card {
    padding: 24px;
    border-radius: 20px;
  }
  .top,
  .folder {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
  }
  .name {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--second);
  }
  .options {
    display: grid;
    gap: 20px;
  }
  .options > div {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
  }
  .switch {
    flex: none;
    width: 44px;
    height: 24px;
    padding: 4px;
    border-radius: 12px;
    background-color: var(--fill-h);
    box-shadow: inset 0 0 0 1px var(--hair);
  }
  .switch i {
    display: block;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--muted);
    transition: transform 0.14s var(--ease);
  }
  .switch[aria-checked="true"] {
    background-color: var(--fg);
  }
  .switch[aria-checked="true"] i {
    transform: translateX(20px);
    background: #141415;
  }
  .options .name,
  .folder .name {
    color: var(--fg);
  }
  .free {
    margin-top: 8px;
    font-size: 32px;
    line-height: 40px;
    font-weight: 500;
  }
  .free span {
    font-size: 16px;
    font-weight: 400;
    color: var(--second);
  }
  .admin {
    display: flex;
    align-items: center;
    align-self: flex-start;
    gap: 8px;
    height: 32px;
    margin: 4px 0 0 16px;
    padding: 0 8px;
    border-radius: 8px;
    color: var(--muted);
  }
  .admin:hover {
    background-color: var(--fill);
    color: var(--fg);
  }
  .why {
    padding-left: 26px;
    color: var(--muted);
  }
  .scale {
    display: flex;
    justify-content: space-between;
    align-items: flex-end;
    height: 32px;
    margin-top: 24px;
  }
  .scale i {
    width: 2px;
    height: 16px;
    background: rgb(255 255 255 / 0.16);
  }
  .scale .long {
    height: 24px;
  }
  .scale .full {
    background: #c6c6ca;
  }
  .scale .at {
    height: 32px;
    background: var(--accent);
  }
  .ends {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    margin-top: 8px;
  }
  .ends :nth-child(2) {
    text-align: center;
  }
  .ends :last-child {
    text-align: right;
  }
</style>