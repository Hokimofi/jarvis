<script lang="ts">
  import { onMount } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { invoke } from "@tauri-apps/api/core";
  import { EV, type SphereState, type Settings, type StatePayload, type CursorPayload, type LevelPayload, type MicStatusPayload, type CapsuleSnapshot, type TranscriptPayload, appendTranscript } from "../lib/ipc";
  import { Smoother } from "../lib/motion";
  import { chooseRenderer, webglAvailable } from "./chooseRenderer";
  import { SphereRenderer } from "./sphere";
  import StaticSphere from "./StaticSphere.svelte";

  let phase = $state<SphereState>("oculto");
  let settings = $state<Settings | null>(null);
  let micReason = $state<string | null>(null);
  let transcript = $state<TranscriptPayload | null>(null);
  let mode = $state<"webgl" | "svg">("svg");
  let canvas = $state<HTMLCanvasElement>();
  let orb = $state<HTMLDivElement>();
  let sphere: SphereRenderer | null = null;
  const micSmooth = new Smoother(0.45, 0.08);
  const outSmooth = new Smoother(0.45, 0.08);
  let lastLevelAt = performance.now();

  const LABEL: Record<SphereState, string> = { oculto: "", mascote: "", ouvindo: "Ouvindo", pensando: "Pensando", falando: "Falando" };
  const isPrivate = $derived(!!settings?.privateMode && phase === "mascote");
  const label = $derived(isPrivate ? "Modo privado" : micReason && phase === "ouvindo" ? micReason : LABEL[phase]);

  function buildSphere() {
    if (!canvas || !settings) return;
    sphere?.dispose();
    try {
      sphere = new SphereRenderer(canvas, { economy: settings.economyMode });
    } catch {
      sphere = null;
      mode = "svg";
      return;
    }
    sphere.onContextLost = () => { sphere = null; mode = "svg"; };
    sphere.setState(phase);
    if (phase !== "oculto") sphere.start();
  }

  function level(target: Smoother, v: number) {
    const now = performance.now();
    const out = target.push(v, now - lastLevelAt);
    lastLevelAt = now;
    sphere?.setLevel(out);
  }

  onMount(() => {
    const un: Promise<UnlistenFn>[] = [];
    mode = chooseRenderer(window, webglAvailable());
    // O estado e o motivo do microfone podem ter sido emitidos antes desta página existir.
    Promise.all([invoke<Settings>("get_settings"), invoke<CapsuleSnapshot>("capsule_state")]).then(([s, snap]) => {
      settings = s;
      phase = snap.state;
      micReason = snap.micReason;
      if (mode === "webgl") queueMicrotask(buildSphere);
    });

    un.push(listen<StatePayload>(EV.state, (e) => {
      if (phase === "mascote" || phase === "oculto") transcript = null; // nova conversa começa limpa
      phase = e.payload.state;

      sphere?.setState(phase);
      if (phase === "oculto") sphere?.stop(); else sphere?.start();
    }));
    un.push(listen<CursorPayload>(EV.cursor, (e) => {
      if (!orb) return;
      const r = orb.getBoundingClientRect();
      sphere?.setEyes(e.payload.x - (r.left + r.width / 2), e.payload.y - (r.top + r.height / 2));
    }));
    un.push(listen<LevelPayload>(EV.micLevel, (e) => level(micSmooth, e.payload.level)));
    un.push(listen<LevelPayload>(EV.outLevel, (e) => level(outSmooth, e.payload.level)));
    un.push(listen<TranscriptPayload>(EV.transcript, (e) => { transcript = appendTranscript(transcript, e.payload); }));
    un.push(listen<MicStatusPayload>(EV.micStatus, (e) => { micReason = e.payload.ok ? null : (e.payload.reason ?? null); }));
    un.push(listen<Settings>(EV.settings, (e) => {
      const rebuild = settings?.economyMode !== e.payload.economyMode;
      settings = e.payload;
      if (rebuild && mode === "webgl") buildSphere();
    }));

    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") invoke("capsule_dismiss"); };
    const onVis = () => { if (document.hidden) sphere?.stop(); else if (phase !== "oculto") sphere?.start(); };
    const onResize = () => sphere?.resize();
    window.addEventListener("keydown", onKey);
    document.addEventListener("visibilitychange", onVis);
    window.addEventListener("resize", onResize);
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)");
    const onReduce = () => {
      const next = chooseRenderer(window, webglAvailable());
      if (next !== mode) { mode = next; if (next === "svg") { sphere?.dispose(); sphere = null; } else queueMicrotask(buildSphere); }
    };
    reduce.addEventListener("change", onReduce);

    return () => {
      un.forEach((p) => p.then((f) => f()));
      window.removeEventListener("keydown", onKey);
      document.removeEventListener("visibilitychange", onVis);
      window.removeEventListener("resize", onResize);
      reduce.removeEventListener("change", onReduce);
      sphere?.dispose();
    };
  });
</script>

<div
  class="pill"
  class:shown={phase !== "oculto"}
  class:compact={!label}
  class:left={settings?.corner === "topLeft" || settings?.corner === "bottomLeft"}
  class:center={settings?.corner === "topCenter"}
  style:background={`rgba(8,8,8,${settings?.opacity ?? 0.96})`}
  role="button"
  tabindex="-1"
  aria-label="JARVIS — clique para encerrar"
  onclick={() => invoke("capsule_dismiss")}
  onkeydown={(e) => { if (e.key === "Escape") invoke("capsule_dismiss"); }}
>
  <div class="orb" bind:this={orb}>
    {#if mode === "webgl"}
      <canvas bind:this={canvas}></canvas>
    {:else}
      <StaticSphere phase={phase} />
    {/if}
  </div>
  <span class="label" aria-live="polite">
    {label}
    {#if isPrivate}<small>Toque o atalho de novo para sair</small>{/if}
    {#if transcript && phase !== "mascote" && phase !== "oculto"}<small class="tr">{transcript.role === "voce" ? "Você: " : ""}{transcript.text}</small>{/if}
  </span>
</div>

<style>
  :global(html, body, #app) { width: 100%; height: 100%; margin: 0; background: transparent; }
  .pill {
    box-sizing: border-box;
    width: 100%;
    height: 100%;
    border-radius: 9999px;
    border: 1px solid #242424;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 5px 14px 5px 5px;
    color: #eeeeee;
    font: 500 12px/1.2 "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif;
    letter-spacing: 0.01em;
    opacity: 0;
    transform: scale(0.96);
    transition: opacity 180ms ease, transform 180ms cubic-bezier(0.2, 0.8, 0.2, 1);
    user-select: none;
    -webkit-user-select: none;
    cursor: default;
  }
  .pill.shown { opacity: 1; transform: scale(1); }
  /* Sem texto, a cápsula encolhe até a esfera, junto à borda da tela; expande quando há estado. */
  .pill { transition: opacity 180ms ease, transform 180ms cubic-bezier(0.2, 0.8, 0.2, 1), width 260ms cubic-bezier(0.2, 0.8, 0.2, 1), padding 260ms ease; margin-left: auto; }
  .pill.left { margin-left: 0; }
  .pill.center { margin: 0 auto; }
  .pill.compact { width: 100vh; padding: 5px; }
  .pill.compact .label { opacity: 0; }
  .orb { height: 100%; aspect-ratio: 1; flex: none; }
  canvas { width: 100%; height: 100%; display: block; }
  .label { transition: opacity 200ms ease; opacity: 0.8; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .label small.tr { -webkit-line-clamp: 2; line-clamp: 2; display: -webkit-box; -webkit-box-orient: vertical; overflow: hidden; }
  .label small { font-size: 10px; font-weight: 400; opacity: 0.7; white-space: normal; line-height: 1.2; }
  @media (prefers-reduced-motion: reduce) {
    .pill, .label { transition: none; transform: none; }
  }
</style>
