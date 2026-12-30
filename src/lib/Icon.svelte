<script>
  import { icons } from "./icons.js";
  let { name } = $props();
</script>

<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">{@html icons[name]}</svg>

<style>
  svg {
    display: block;
    flex: none;
    fill: none;
    stroke: currentColor;
    /* 1.5px on screen */
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>