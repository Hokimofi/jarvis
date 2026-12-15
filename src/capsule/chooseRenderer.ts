/** Escolhe o renderizador da esfera: WebGL normalmente; SVG estático com redução de movimento ou sem WebGL. */
export function chooseRenderer(w: { matchMedia(q: string): { matches: boolean } }, webglOk: boolean): "webgl" | "svg" {
  if (!webglOk) return "svg";
  if (w.matchMedia("(prefers-reduced-motion: reduce)").matches) return "svg";
  return "webgl";
}

export function webglAvailable(): boolean {
  try {
    const c = document.createElement("canvas");
    const gl = (c.getContext("webgl2") ?? c.getContext("webgl")) as WebGLRenderingContext | null;
    // Libera o contexto de teste na hora para não acumular contextos vivos.
    gl?.getExtension("WEBGL_lose_context")?.loseContext();
    return !!gl;
  } catch {
    return false;
  }
}
