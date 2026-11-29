import { createMemo, createResource, For, Show } from "solid-js";
import { createVirtualizer } from "@tanstack/solid-virtual";
import { commands } from "../bindings";

const LINE_H = 18; // 12px * 1.5, fijo: requisito de la lista virtual
type DLine = { i: number; kind: "hunk" | "ctx" | "add" | "del" | "note"; old?: number; new?: number; text: string };

/** Convierte el diff unificado en filas numeradas; conserva el índice original `i` para parches parciales. */
export function diffLines(text: string): DLine[] {
  const out: DLine[] = [];
  const raw = text.split("\n");
  let o = 0, n = 0, inHunk = false;
  raw.forEach((l, i) => {
    const h = /^@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(l);
    if (h) { inHunk = true; o = +h[1]; n = +h[2]; out.push({ i, kind: "hunk", text: l }); }
    else if (!inHunk || (l === "" && i === raw.length - 1)) return;
    else if (l.startsWith("+")) out.push({ i, kind: "add", new: n++, text: l.slice(1) });
    else if (l.startsWith("-")) out.push({ i, kind: "del", old: o++, text: l.slice(1) });
    else if (l.startsWith("\\")) out.push({ i, kind: "note", text: l });
    else out.push({ i, kind: "ctx", old: o++, new: n++, text: l.slice(1) });
  });
  return out;
}

/** Calcula conteo de líneas añadidas y eliminadas a partir de un diff unificado. */
export function diffStats(text: string): { add: number; del: number } {
  let add = 0, del = 0, inHunk = false;
  for (const l of text.split("\n")) {
    if (l.startsWith("@@")) inHunk = true;
    else if (!inHunk) continue;
    else if (l.startsWith("+")) add++;
    else if (l.startsWith("-")) del++;
  }
  return { add, del };
}

/** Prioriza estadísticas exactas del backend y recurre al conteo sobre el texto del diff si faltan. */
export function resolveDiffStats(item: { additions?: number; deletions?: number } | undefined, rawDiff: string | undefined): { add: number; del: number } {
  if (item && typeof item.additions === "number" && typeof item.deletions === "number") {
    return { add: item.additions, del: item.deletions };
  }
  return rawDiff ? diffStats(rawDiff) : { add: 0, del: 0 };
}

/** Agrupa índices de líneas +/- por bloque `@@` para selección por hunk. */
export const hunkLines = (text: string): Map<number, number[]> => {
  const m = new Map<number, number[]>();
  let h = -1;
  text.split("\n").forEach((l, i) => {
    if (l.startsWith("@@")) { h = i; m.set(h, []); }
    else if (h >= 0 && (l.startsWith("+") || l.startsWith("-"))) m.get(h)!.push(i);
  });
  return m;
};

/** Índices de líneas +/- dentro de hunks elegibles línea a línea. */
export const selectable = (text: string): number[] => {
  const out: number[] = [];
  let inHunk = false;
  text.split("\n").forEach((l, i) => {
    if (l.startsWith("@@")) inHunk = true;
    else if (inHunk && (l.startsWith("+") || l.startsWith("-"))) out.push(i);
  });
  return out;
};

export const IMG = /\.(png|jpe?g|gif|webp|svg)$/i;
export const isBinary = (t: string) => /^Binary files .* differ$/m.test(t);

/** Visor virtualizado de diff unificado con soporte opcional de selección por línea y bloque. */
export function DiffView(props: { text: string; checked?: (i: number) => boolean | undefined; onToggle?: (i: number) => void; hunk?: (i: number) => "all" | "some" | "none" | undefined; onHunk?: (i: number) => void }) {
  let box!: HTMLDivElement;
  const lines = createMemo(() => diffLines(props.text));
  const width = createMemo(() => lines().reduce((m, l) => Math.max(m, l.text.length), 0));
  const v = createVirtualizer({
    get count() { return lines().length; },
    getScrollElement: () => box,
    estimateSize: () => LINE_H,
    overscan: 30,
  });
  const gutter = () => (props.checked ? 28 : 0) + 88 + 20;
  return (
    <div class="diff" ref={box}>
      <div class="diff-canvas" style={{ height: `${v.getTotalSize()}px`, width: `calc(${width()}ch + ${gutter() + 24}px)` }}>
        <For each={v.getVirtualItems()}>
          {(r) => {
            const l = () => lines()[r.index];
            return (
              <div class={`dl ${l().kind} dl-abs`} style={{ transform: `translateY(${r.start}px)` }}>
                <Show when={l().kind !== "hunk"} fallback={<>
                  <Show when={props.hunk?.(l().i)} keyed>
                    {(st) => <span class="gut hunkgut"><input type="checkbox" title="Marcar o desmarcar todo este bloque" checked={st === "all"} ref={(el) => (el.indeterminate = st === "some")} onChange={() => props.onHunk!(l().i)} /></span>}
                  </Show>
                  <span class="htext">{l().text}</span>
                </>}>
                  <Show when={props.checked}>
                    <span class="gut">
                      <Show when={props.checked!(l().i) !== undefined}>
                        <input type="checkbox" checked={props.checked!(l().i)} onChange={() => props.onToggle!(l().i)} />
                      </Show>
                    </span>
                  </Show>
                  <span class="num">{l().old ?? ""}</span><span class="num">{l().new ?? ""}</span>
                  <span class="sign">{l().kind === "add" ? "+" : l().kind === "del" ? "−" : ""}</span>
                  <span class="code">{l().text || " "}</span>
                </Show>
              </div>
            );
          }}
        </For>
      </div>
    </div>
  );
}

type Row = { kind: "hunk" | "ctx" | "chg"; l?: string; r?: string };

function splitRows(text: string): Row[] {
  const rows: Row[] = [];
  let dels: string[] = [], adds: string[] = [], inHunk = false;
  const flush = () => {
    for (let i = 0; i < Math.max(dels.length, adds.length); i++) rows.push({ kind: "chg", l: dels[i], r: adds[i] });
    dels = []; adds = [];
  };
  for (const l of text.split("\n")) {
    if (l.startsWith("@@")) { flush(); inHunk = true; rows.push({ kind: "hunk", l }); }
    else if (!inHunk) continue;
    else if (l.startsWith("-")) dels.push(l.slice(1));
    else if (l.startsWith("+")) adds.push(l.slice(1));
    else if (l.startsWith("\\")) continue;
    else { flush(); if (l !== "") rows.push({ kind: "ctx", l: l.slice(1), r: l.slice(1) }); }
  }
  flush();
  return rows;
}

/** Visor de diff dividido lado a lado. */
export function SplitView(props: { text: string }) {
  let box!: HTMLDivElement;
  const rows = createMemo(() => splitRows(props.text));
  const v = createVirtualizer({
    get count() { return rows().length; },
    getScrollElement: () => box,
    estimateSize: () => LINE_H,
    overscan: 30,
  });
  return (
    <div class="diff" ref={box}>
      <div class="diff-canvas" style={{ height: `${v.getTotalSize()}px` }}>
        <For each={v.getVirtualItems()}>
          {(it) => {
            const r = () => rows()[it.index];
            return (
              <div class="srow" style={{ transform: `translateY(${it.start}px)` }}>
                <Show when={r().kind !== "hunk"} fallback={<div class="dl hunk wide">{r().l}</div>}>
                  <div class="dl half" classList={{ del: r().l !== undefined && r().kind === "chg", empty: r().l === undefined }}>{r().l ?? " "}</div>
                  <div class="dl half" classList={{ add: r().r !== undefined && r().kind === "chg", empty: r().r === undefined }}>{r().r ?? " "}</div>
                </Show>
              </div>
            );
          }}
        </For>
      </div>
    </div>
  );
}

/** Comparador visual antes/ahora para archivos de imagen modificados. */
export function ImageView(props: { repo: string; file: string }) {
  const [v] = createResource(() => [props.repo, props.file] as const, ([r, f]) => commands.imageVersions(r, f));
  return (
    <div class="imgs">
      <Show when={v.error}><p class="err">{String(v.error)}</p></Show>
      <Show when={v()} keyed>
        {(x) => (
          <>
            <figure><figcaption>Antes</figcaption><Show when={x[0]} fallback={<p class="muted">No existía</p>}><img src={x[0]!} /></Show></figure>
            <figure><figcaption>Ahora</figcaption><Show when={x[1]} fallback={<p class="muted">Eliminada</p>}><img src={x[1]!} /></Show></figure>
          </>
        )}
      </Show>
    </div>
  );
}
