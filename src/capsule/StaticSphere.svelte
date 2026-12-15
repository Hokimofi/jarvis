<script lang="ts">
  import type { SphereState } from "../lib/ipc";
  let { phase }: { phase: SphereState } = $props();
  const active = $derived(phase !== "mascote" && phase !== "oculto");
</script>

<svg viewBox="0 0 100 100" aria-hidden="true">
  <defs>
    <radialGradient id="g" cx="40%" cy="36%" r="64%">
      <stop offset="0" stop-color="#242424" />
      <stop offset="0.75" stop-color="#141414" />
      <stop offset="1" stop-color="#080808" />
    </radialGradient>
  </defs>
  <circle cx="50" cy="50" r="44" fill="url(#g)" stroke="#EEEEEE" stroke-opacity={active ? 0.9 : 0.25} stroke-width="2" />
  <path d="M28 38 C 36 24, 52 20, 64 23" fill="none" stroke="#FFFFFF" stroke-width="3" stroke-linecap="round" opacity={active ? 0.85 : 0} />
  <g opacity={active ? 0 : 1}>
    <ellipse cx="38" cy="45" rx="5" ry="6.5" fill="#FFFFFF" />
    <ellipse cx="62" cy="45" rx="5" ry="6.5" fill="#FFFFFF" />
  </g>
</svg>

<style>
  svg { width: 100%; height: 100%; display: block; }
  path, g, circle { transition: opacity 300ms ease, stroke-opacity 300ms ease; }
</style>
