import { createSignal, For, onCleanup, Show } from "solid-js";
import { Icon } from "../icons";

export type Opt = { value: string; label: string };

/** Desplegable único de Grove (sustituye a `<select>`): mismo diseño que el calendario. */
export function Select(props: { value: string; options: Opt[]; onChange: (v: string) => void; title?: string; block?: boolean; placeholder?: string }) {
  const [open, setOpen] = createSignal(false);
  const [box, setBox] = createSignal({ x: 0, y: 0, w: 0, h: 260, up: false });
  const cur = () => props.options.find((o) => o.value === props.value);
  // Escape cierra solo el desplegable, no el diálogo que lo contiene.
  const esc = (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopPropagation(); setOpen(false); } };
  const close = () => { setOpen(false); window.removeEventListener("keydown", esc, true); };
  onCleanup(close);
  const show = (e: MouseEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const below = window.innerHeight - r.bottom - 12, above = r.top - 12;
    const up = below < 160 && above > below;
    setBox({ x: r.left, y: up ? window.innerHeight - r.top + 6 : r.bottom + 6, w: r.width, h: Math.min(280, up ? above : below), up });
    window.addEventListener("keydown", esc, true);
    setOpen(true);
  };
  const pick = (v: string) => { close(); if (v !== props.value) props.onChange(v); };
  return (
    <>
      <button type="button" class="selbtn" classList={{ block: props.block, ph: !cur() }} title={props.title} onClick={show}>
        <span class="ellip">{cur()?.label ?? props.placeholder ?? "Elegir…"}</span>
        <Icon name="triangleDown" size={14} />
      </button>
      <Show when={open()}>
        <div class="scrim z99" onClick={close} />
        <div class="selpop" style={{ left: `${box().x}px`, "min-width": `${box().w}px`, "max-height": `${box().h}px`, ...(box().up ? { bottom: `${box().y}px` } : { top: `${box().y}px` }) }}>
          <For each={props.options}>
            {(o) => (
              <button type="button" class="selopt" classList={{ on: o.value === props.value }} onClick={() => pick(o.value)}>
                <span class="selck"><Show when={o.value === props.value}><Icon name="check" size={13} /></Show></span>
                <span class="ellip">{o.label}</span>
              </button>
            )}
          </For>
        </div>
      </Show>
    </>
  );
}
