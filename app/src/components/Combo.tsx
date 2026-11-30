import { createMemo, createSignal, For, Show } from "solid-js";

/** Campo de texto con sugerencias propias de Grove (sustituye a `<input list>` + `<datalist>`). */
export function Combo(props: { value: string; options: string[]; placeholder?: string; onInput: (v: string) => void }) {
  const [open, setOpen] = createSignal(false);
  const [box, setBox] = createSignal({ x: 0, y: 0, w: 0 });
  const shown = createMemo(() => {
    const q = props.value.trim().toLowerCase();
    return props.options.filter((o) => o.toLowerCase().includes(q) && o !== props.value);
  });
  const show = (el: HTMLElement) => {
    const r = el.getBoundingClientRect();
    setBox({ x: r.left, y: r.bottom + 6, w: r.width });
    setOpen(true);
  };
  return (
    <>
      <input
        placeholder={props.placeholder}
        value={props.value}
        onFocus={(e) => show(e.currentTarget.parentElement ?? e.currentTarget)}
        onInput={(e) => { props.onInput(e.currentTarget.value); setOpen(true); }}
        onBlur={() => setOpen(false)}
        onKeyDown={(e) => { if (e.key === "Escape" && open()) { e.stopPropagation(); setOpen(false); } }}
      />
      <Show when={open() && shown().length > 0}>
        <div class="selpop" style={{ left: `${box().x}px`, top: `${box().y}px`, width: `${box().w}px`, "max-height": "220px" }}>
          {/* mousedown (no click): se elige antes de que el input pierda el foco y cierre la lista */}
          <For each={shown()}>{(o) => <button type="button" class="selopt" onMouseDown={(e) => { e.preventDefault(); props.onInput(o); setOpen(false); }}><span class="ellip">{o}</span></button>}</For>
        </div>
      </Show>
    </>
  );
}
