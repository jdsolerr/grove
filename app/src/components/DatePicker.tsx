import { createMemo, createSignal, For, Show } from "solid-js";
import { Icon } from "../icons";

const iso = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
const parse = (v: string) => (/^\d{4}-\d{2}-\d{2}$/.test(v) ? new Date(+v.slice(0, 4), +v.slice(5, 7) - 1, +v.slice(8, 10)) : undefined);
const MONTH = new Intl.DateTimeFormat("es", { month: "long", year: "numeric" });
const SHOWN = new Intl.DateTimeFormat("es", { day: "2-digit", month: "short", year: "numeric" });
const DAYS = ["L", "M", "X", "J", "V", "S", "D"];

/** Calendario con el estilo de Grove (sustituye a `<input type="date">`). `value`/`min`/`max` son `YYYY-MM-DD` o "". */
export function DatePicker(props: { value: string; placeholder: string; min?: string; max?: string; onChange: (v: string) => void }) {
  const [open, setOpen] = createSignal(false);
  const [view, setView] = createSignal(new Date());
  const [pos, setPos] = createSignal({ x: 0, y: 0 });
  const sel = () => parse(props.value);
  const days = createMemo(() => {
    const v = view();
    const first = new Date(v.getFullYear(), v.getMonth(), 1);
    const lead = (first.getDay() + 6) % 7; // semana desde el lunes
    return Array.from({ length: 42 }, (_, i) => new Date(v.getFullYear(), v.getMonth(), 1 - lead + i));
  });
  const blocked = (d: Date) => (!!props.min && iso(d) < props.min) || (!!props.max && iso(d) > props.max);
  const pick = (v: string) => { props.onChange(v); setOpen(false); };
  const show = (e: MouseEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    setPos({ x: Math.max(8, Math.min(r.left, window.innerWidth - 268)), y: r.bottom + 6 });
    setView(sel() ?? parse(props.max ?? "") ?? new Date());
    setOpen(true);
  };
  const step = (n: number) => setView(new Date(view().getFullYear(), view().getMonth() + n, 1));
  return (
    <>
      <button type="button" class="dpick" classList={{ set: !!props.value }} title={props.placeholder} onClick={show}>
        <Icon name="calendar" size={13} />
        <span class="ellip">{sel() ? SHOWN.format(sel()!) : props.placeholder}</span>
      </button>
      <Show when={open()}>
        <div class="scrim z60" onClick={() => setOpen(false)} />
        <div class="dpop" style={{ left: `${pos().x}px`, top: `${pos().y}px` }}>
          <div class="dhead">
            <button type="button" class="ibtn" onClick={() => step(-1)}><Icon name="chevronLeft" size={15} /></button>
            <b>{MONTH.format(view())}</b>
            <button type="button" class="ibtn" onClick={() => step(1)}><Icon name="chevronRight" size={15} /></button>
          </div>
          <div class="dgrid">
            <For each={DAYS}>{(d) => <span class="dow">{d}</span>}</For>
            <For each={days()}>
              {(d) => (
                <button type="button" class="dday" disabled={blocked(d)}
                  classList={{ out: d.getMonth() !== view().getMonth(), today: iso(d) === iso(new Date()), on: iso(d) === props.value }}
                  onClick={() => pick(iso(d))}>{d.getDate()}</button>
              )}
            </For>
          </div>
          <div class="dfoot">
            <button type="button" class="btn sm" disabled={!props.value} onClick={() => pick("")}>Quitar</button>
            <button type="button" class="btn sm" disabled={blocked(new Date())} onClick={() => pick(iso(new Date()))}>Hoy</button>
          </div>
        </div>
      </Show>
    </>
  );
}
