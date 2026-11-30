import { type JSX, Show } from "solid-js";

const splitPath = (p: string) => {
  const i = p.lastIndexOf("/");
  return [p.slice(0, i + 1), p.slice(i + 1)] as const;
};

const KIND_INFO: Record<string, { code: "A" | "M" | "D" | "R"; label: string; cls: string }> = {
  Added: { code: "A", label: "Añadido", cls: "st-Added" },
  Modified: { code: "M", label: "Modificado", cls: "st-Modified" },
  TypeChange: { code: "M", label: "Tipo modificado", cls: "st-Modified" },
  Removed: { code: "D", label: "Eliminado", cls: "st-Removed" },
  Rename: { code: "R", label: "Renombrado", cls: "st-Renamed" },
  Renamed: { code: "R", label: "Renombrado", cls: "st-Renamed" },
};

/** Insignia compacta A/M/D/R para representar el estado de un archivo cambiado. */
export function KindBadge(props: { kind: string }) {
  const info = () => KIND_INFO[props.kind] ?? KIND_INFO.Modified;
  return (
    <span class={`kind-badge ${info().cls}`} title={info().label}>
      {info().code}
    </span>
  );
}

/** Píldoras semánticas +N / −M para adiciones y eliminaciones. */
export function StatPills(props: { add?: number; del?: number; showZero?: boolean }) {
  const a = () => props.add ?? 0;
  const d = () => props.del ?? 0;
  return (
    <Show when={props.showZero || a() > 0 || d() > 0}>
      <span class="fstats">
        <Show when={props.showZero || a() > 0}>
          <span class="stat-pill add">+{a()}</span>
        </Show>
        <Show when={props.showZero || d() > 0}>
          <span class="stat-pill del">−{d()}</span>
        </Show>
      </span>
    </Show>
  );
}

/** Muestra ruta relativa con carpeta tenue y nombre de archivo destacado. */
export function FilePathLabel(props: { path: string; class?: string; bold?: boolean }) {
  const parts = () => splitPath(props.path);
  return (
    <span class={`path ${props.class ?? ""}`} title={props.path}>
      <span class="dir">{parts()[0]}</span>
      {props.bold ? <b class="fname">{parts()[1]}</b> : <span class="fname">{parts()[1]}</span>}
    </span>
  );
}

/** Cabecera de archivo en visor de diff con ruta, píldoras +/- y controles opcionales. */
export function DiffHead(props: { path: string; add?: number; del?: number; children?: JSX.Element }) {
  return (
    <div class="dhead">
      <FilePathLabel path={props.path} class="grow" bold={true} />
      <StatPills add={props.add} del={props.del} />
      {props.children}
    </div>
  );
}
