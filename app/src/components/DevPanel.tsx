import { createEffect, createSignal, For, Show } from "solid-js";
import { Icon } from "../icons";
import {
  type DevLogLine,
  type DevRunInfo,
  type DevTask,
  type EnvReport,
  type LocalPortDto,
  shortLocalUrl,
} from "./devTypes";

const stackLabel = (s: string) =>
  s === "node" ? "Node.js" : s === "rust" ? "Rust" : s === "python" ? "Python" : s === "deno" ? "Deno" : s === "make" ? "Make" : s === "shell" ? "Shell" : s;

export interface DevSidebarProps {
  worktree: string;
  report: EnvReport | undefined;
  loading: boolean;
  error: string;
  trusted: boolean | undefined;
  runs: DevRunInfo[];
  ports: LocalPortDto[];
  portsLoading: boolean;
  envBusy: boolean;
  onRefresh: () => void;
  onScanPorts: () => void;
  onInitEnv: () => void;
  onOpenUrl: (url: string) => void;
  onStopTask: (runId: number) => void;
}

/** Barra lateral de Entorno: tarjetas de estado rápido (stacks, dependencias y paridad `.env`). */
export function DevSidebar(props: DevSidebarProps) {
  const missingOrEmpty = () => {
    const env = props.report?.env;
    if (!env) return 0;
    return env.missing_keys.length + env.empty_keys.length;
  };

  return (
    <div class="dev-side">
      <div class="dev-side-head">
        <div class="grow">
          <small class="dev-kicker">Worktree activo</small>
          <div class="dev-wt-path mono ellip" title={props.worktree}>{props.worktree}</div>
        </div>
        <button
          type="button"
          class="btn sm"
          disabled={props.loading}
          onClick={props.onRefresh}
          title="Reinspeccionar stacks, scripts y archivos .env"
        >
          <span classList={{ spin: props.loading }}><Icon name="sync" size={13} /></span>
          <span>Actualizar</span>
        </button>
      </div>

      <Show when={props.error}>
        <p class="err">{props.error}</p>
      </Show>

      <div class="dev-side-cards">
        <Show when={props.loading && !props.report}>
          <p class="muted">Inspeccionando entorno…</p>
        </Show>

        <Show when={props.report}>
          {(rep) => (
            <>
              {/* Tarjeta 1: Stacks y dependencias */}
              <section class="dev-card">
                <div class="dev-card-head">
                  <span class="dev-card-title">
                    <Icon name="cpu" size={14} />
                    <b>Stacks y dependencias</b>
                  </span>
                  <span class="dev-badge-row">
                    <For each={rep().stacks} fallback={<span class="dev-pill muted">Sin stack detectado</span>}>
                      {(st) => <span class="dev-pill accent">{stackLabel(st)}</span>}
                    </For>
                  </span>
                </div>

                <Show when={rep().node}>
                  {(nd) => (
                    <div class="dev-kv-block">
                      <div class="dev-kv-row">
                        <span>Gestor</span>
                        <span class="mono">{nd().manager}{nd().is_workspace ? " · workspace" : ""}</span>
                      </div>
                      <Show when={nd().lockfiles.length > 0}>
                        <div class="dev-kv-row">
                          <span>Lockfiles</span>
                          <span class="mono ellip" title={nd().lockfiles.join(", ")}>{nd().lockfiles.join(", ")}</span>
                        </div>
                      </Show>
                      <div class="dev-kv-row">
                        <span>Dependencias</span>
                        <span class={`dev-pill ${nd().missing_node_modules ? "warn" : "ok"}`}>
                          {nd().missing_node_modules
                            ? "Falta node_modules"
                            : nd().has_dependencies
                              ? "node_modules listo"
                              : "Sin dependencias"}
                        </span>
                      </div>
                    </div>
                  )}
                </Show>

                <Show when={rep().rust}>
                  {(rs) => (
                    <div class="dev-kv-block">
                      <div class="dev-kv-row">
                        <span>Cargo</span>
                        <span class="mono">
                          {rs().is_workspace ? "workspace" : "crate"}
                          {rs().has_bin ? " · binario" : " · librería"}
                        </span>
                      </div>
                    </div>
                  )}
                </Show>

                <Show when={rep().python}>
                  {(py) => (
                    <div class="dev-kv-block">
                      <div class="dev-kv-row">
                        <span>Python</span>
                        <span class="mono">{py().manager}</span>
                      </div>
                      <div class="dev-kv-row">
                        <span>Entorno virtual</span>
                        <span class={`dev-pill ${py().missing_venv ? "warn" : "ok"}`}>
                          {py().missing_venv ? "Falta .venv" : ".venv listo"}
                        </span>
                      </div>
                    </div>
                  )}
                </Show>
              </section>

              {/* Tarjeta 2: Paridad .env vs plantilla */}
              <section class="dev-card">
                <div class="dev-card-head">
                  <span class="dev-card-title">
                    <Icon name="keyRound" size={14} />
                    <b>Variables de entorno</b>
                  </span>
                  <span class={`dev-pill ${!rep().env.has_env && rep().env.template ? "warn" : missingOrEmpty() > 0 ? "warn" : "ok"}`}>
                    {rep().env.has_env
                      ? missingOrEmpty() > 0
                        ? `${missingOrEmpty()} por revisar`
                        : ".env completo"
                      : rep().env.template
                        ? "Falta .env"
                        : "Sin plantilla"}
                  </span>
                </div>

                <Show when={rep().env.template}>
                  {(tpl) => (
                    <div class="dev-kv-row">
                      <span>Plantilla</span>
                      <span class="mono">{tpl()}</span>
                    </div>
                  )}
                </Show>

                <Show when={rep().env.missing_keys.length > 0}>
                  <div class="dev-env-keys">
                    <small>Claves faltantes en .env:</small>
                    <div class="dev-key-chips">
                      <For each={rep().env.missing_keys}>
                        {(k) => <span class="dev-key-chip warn mono">{k}</span>}
                      </For>
                    </div>
                  </div>
                </Show>

                <Show when={rep().env.empty_keys.length > 0}>
                  <div class="dev-env-keys">
                    <small>Claves vacías en .env:</small>
                    <div class="dev-key-chips">
                      <For each={rep().env.empty_keys}>
                        {(k) => <span class="dev-key-chip mono">{k}</span>}
                      </For>
                    </div>
                  </div>
                </Show>

                <Show when={!rep().env.has_env && rep().env.template}>
                  <div class="dev-card-actions">
                    <button
                      type="button"
                      class="btn sm primary"
                      disabled={props.envBusy}
                      onClick={props.onInitEnv}
                    >
                      {props.envBusy ? "Creando…" : "Crear .env desde plantilla"}
                    </button>
                  </div>
                </Show>
              </section>

              {/* Tarjeta 3: Puertos Locales (LISTEN) */}
              <section class="dev-card dev-ports-card">
                <div class="dev-card-head">
                  <span class="dev-card-title">
                    <Icon name="monitor" size={14} />
                    <b>Puertos Locales (LISTEN)</b>
                  </span>
                  <button
                    type="button"
                    class="btn sm"
                    disabled={props.portsLoading}
                    onClick={props.onScanPorts}
                    title="Escanear puertos locales en escucha (LISTEN)"
                  >
                    <span classList={{ spin: props.portsLoading }}><Icon name="sync" size={12} /></span>
                    <span>Escanear</span>
                  </button>
                </div>

                <Show
                  when={props.ports.length > 0}
                  fallback={
                    <small class="dev-muted-note">
                      {props.portsLoading
                        ? "Escaneando puertos locales…"
                        : "Sin puertos locales en escucha (LISTEN)."}
                    </small>
                  }
                >
                  <div class="dev-port-list">
                    <For each={props.ports}>
                      {(pt) => {
                        const targetUrl = () => pt.url || `http://localhost:${pt.port}`;
                        const isManaged = () => pt.managed_run_id !== null;
                        return (
                          <div class="dev-port-item">
                            <span class="dev-port-dot" classList={{ managed: isManaged() }} />
                            <div class="grow">
                              <div class="dev-port-head">
                                <span class="dev-port-num mono">:{pt.port}</span>
                                <span class="dev-port-proc ellip" title={pt.process_name ?? `PID ${pt.pid}`}>
                                  {pt.process_name ?? "proceso"}
                                </span>
                                <Show
                                  when={isManaged()}
                                  fallback={<span class="dev-pill">Externo</span>}
                                >
                                  <span
                                    class="dev-pill accent"
                                    title={pt.managed_task_id ? `Tarea Grove: ${pt.managed_task_id}` : "Gestionado por Grove"}
                                  >
                                    Grove
                                  </span>
                                </Show>
                              </div>
                              <small class="dev-port-meta mono">PID {pt.pid} · {pt.address}</small>
                            </div>
                            <button
                              type="button"
                              class="dev-url-badge"
                              title={`Abrir ${targetUrl()} en el navegador`}
                              onClick={() => props.onOpenUrl(targetUrl())}
                            >
                              {shortLocalUrl(targetUrl())} ↗
                            </button>
                          </div>
                        );
                      }}
                    </For>
                  </div>
                </Show>
              </section>

              {/* Tarjeta 4: Procesos activos */}
              <section class="dev-card">
                <div class="dev-card-head">
                  <span class="dev-card-title">
                    <Icon name="terminal" size={14} />
                    <b>En ejecución</b>
                  </span>
                  <span class={`dev-pill ${props.runs.length > 0 ? "accent" : "muted"}`}>
                    {props.runs.length === 0
                      ? "Inactivo"
                      : `${props.runs.length} ${props.runs.length === 1 ? "activa" : "activas"}`}
                  </span>
                </div>

                <Show when={props.runs.length > 0} fallback={<small class="dev-muted-note">Ninguna tarea corriendo en este worktree.</small>}>
                  <div class="dev-run-list">
                    <For each={props.runs}>
                      {(run) => (
                        <div class="dev-run-item">
                          <span class="dev-run-dot" />
                          <div class="grow">
                            <div class="dev-run-name ellip">{run.label}</div>
                            <small class="mono">PID {run.pid}</small>
                            <Show when={run.urls.length > 0}>
                              <div class="dev-url-row">
                                <For each={run.urls}>
                                  {(u) => (
                                    <button type="button" class="dev-url-badge" onClick={() => props.onOpenUrl(u)}>
                                      {shortLocalUrl(u)} ↗
                                    </button>
                                  )}
                                </For>
                              </div>
                            </Show>
                          </div>
                          <button
                            type="button"
                            class="btn sm danger"
                            title={`Detener ${run.label}`}
                            onClick={() => props.onStopTask(run.run_id)}
                          >
                            <Icon name="square" size={11} />
                          </button>
                        </div>
                      )}
                    </For>
                  </div>
                </Show>
              </section>
            </>
          )}
        </Show>
      </div>
    </div>
  );
}

export interface DevPanelProps {
  worktree: string;
  report: EnvReport | undefined;
  loading: boolean;
  trusted: boolean | undefined;
  trustBusy: boolean;
  runs: DevRunInfo[];
  ports: LocalPortDto[];
  portsLoading: boolean;
  logs: DevLogLine[];
  startingTaskId: string | undefined;
  onTrustRepo: () => void;
  onScanPorts: () => void;
  onStartTask: (task: DevTask) => void;
  onStopTask: (runId: number) => void;
  onStopAllWorktree: () => void;
  onClearLogs: () => void;
  onOpenUrl: (url: string) => void;
}

/** Panel principal de Entorno: compuerta Workspace Trust, píldoras de scripts y consola compacta integrada. */
export function DevPanel(props: DevPanelProps) {
  let consoleEndRef: HTMLDivElement | undefined;
  let consoleBoxRef: HTMLDivElement | undefined;
  const [copied, setCopied] = createSignal(false);
  // Preferencias de tareas por worktree (fijadas en orden, ocultas, secciones plegadas): solo UI, en localStorage.
  type Prefs = { pins: string[]; hidden: string[]; closed: string[] };
  const prefKey = () => `grove.tasks:${props.worktree}`;
  const loadPrefs = (): Prefs => {
    try { return { pins: [], hidden: [], closed: ["hidden"], ...JSON.parse(localStorage.getItem(prefKey()) ?? "{}") }; }
    catch { return { pins: [], hidden: [], closed: ["hidden"] }; }
  };
  const [prefs, setPrefs] = createSignal(loadPrefs());
  createEffect(() => { props.worktree; setPrefs(loadPrefs()); });
  const save = (n: Prefs) => { localStorage.setItem(prefKey(), JSON.stringify(n)); setPrefs(n); };
  const toggle = (k: "pins" | "hidden" | "closed", id: string) => {
    const p = prefs();
    const list = p[k].includes(id) ? p[k].filter((x) => x !== id) : [...p[k], id];
    // Fijar y ocultar son excluyentes.
    save({ ...p, [k]: list, ...(k === "pins" ? { hidden: p.hidden.filter((x) => x !== id) } : k === "hidden" ? { pins: p.pins.filter((x) => x !== id) } : {}) });
  };
  const tasks = () => props.report?.tasks ?? [];
  const pinned = () => prefs().pins.map((id) => tasks().find((t) => t.id === id)).filter((t): t is DevTask => !!t);
  const hiddenTasks = () => tasks().filter((t) => prefs().hidden.includes(t.id));
  const others = () => tasks().filter((t) => !prefs().pins.includes(t.id) && !prefs().hidden.includes(t.id));
  // Arrastrar un fijado sobre otro cambia el orden.
  let dragId: string | undefined;
  const dropOn = (target: string) => {
    if (!dragId || dragId === target) return;
    const pins = prefs().pins.filter((x) => x !== dragId);
    pins.splice(pins.indexOf(target), 0, dragId);
    save({ ...prefs(), pins });
  };

  const runsForTask = (taskId: string) => props.runs.filter((r) => r.task_id === taskId);
  const allUrls = () => {
    const seen = new Set<string>();
    const out: string[] = [];
    for (const r of props.runs) {
      for (const u of r.urls) {
        if (!seen.has(u)) {
          seen.add(u);
          out.push(u);
        }
      }
    }
    return out;
  };

  // Auto-scroll suave al fondo cuando llegan nuevas líneas si el usuario está cerca del final.
  createEffect(() => {
    props.logs.length;
    const box = consoleBoxRef;
    if (!box) return;
    const nearBottom = box.scrollHeight - box.scrollTop - box.clientHeight < 96;
    if (nearBottom) {
      queueMicrotask(() => {
        consoleEndRef?.scrollIntoView({ block: "end" });
      });
    }
  });

  async function copyLogs() {
    const text = props.logs.map((l) => l.text).join("\n");
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      /* sin acceso al portapapeles */
    }
  }

  const TaskChip = (t: DevTask) => {
                const active = () => runsForTask(t.id);
                const isRunning = () => active().length > 0;
                const isStarting = () => props.startingTaskId === t.id;
                return (
                  <div class="dev-task-chip" classList={{ running: isRunning(), pinned: prefs().pins.includes(t.id) }} title={t.command_preview}
                    draggable={prefs().pins.includes(t.id)}
                    onDragStart={() => (dragId = t.id)}
                    onDragOver={(e) => prefs().pins.includes(t.id) && e.preventDefault()}
                    onDrop={() => dropOn(t.id)}>
                    <button
                      type="button"
                      class="dev-task-run"
                      disabled={props.trusted !== true || isStarting()}
                      onClick={() => props.onStartTask(t)}
                      title={
                        props.trusted !== true
                          ? "Confía primero en este repositorio"
                          : `Ejecutar ${t.command_preview}`
                      }
                    >
                      <span class="dev-task-dot" classList={{ on: isRunning() }}>
                        <Show when={isRunning()} fallback={<Icon name="play" size={11} />}>
                          <span class="dev-live-dot" />
                        </Show>
                      </span>
                      <span class="dev-task-label">{t.label}</span>
                      <small class="dev-task-stack">{stackLabel(t.stack)}</small>
                    </button>

                    <span class="dev-task-acts">
                      <button type="button" class="dev-task-act" classList={{ on: prefs().pins.includes(t.id) }}
                        title={prefs().pins.includes(t.id) ? "Quitar de fijados" : "Fijar arriba (arrastra los fijados para ordenarlos)"}
                        onClick={() => toggle("pins", t.id)}><Icon name="pin" size={12} /></button>
                      <button type="button" class="dev-task-act"
                        title={prefs().hidden.includes(t.id) ? "Volver a mostrar" : "Ocultar"}
                        onClick={() => toggle("hidden", t.id)}><Icon name={prefs().hidden.includes(t.id) ? "eye" : "eyeOff"} size={12} /></button>
                    </span>
                    <Show when={isRunning()}>
                      <button
                        type="button"
                        class="dev-task-stop"
                        title={`Detener ${t.label}`}
                        onClick={() => props.onStopTask(active()[active().length - 1].run_id)}
                      >
                        <Icon name="square" size={11} />
                      </button>
                    </Show>
                  </div>
                );
              };

  const Section = (q: { id: string; title: string; items: DevTask[] }) => (
    <Show when={q.items.length > 0}>
      <button type="button" class="dev-task-sub" classList={{ shut: prefs().closed.includes(q.id) }} onClick={() => toggle("closed", q.id)}>
        <Icon name="triangleDown" size={13} />
        <span>{q.title}</span>
        <b>{q.items.length}</b>
      </button>
      <Show when={!prefs().closed.includes(q.id)}>
        <div class="dev-task-grid">
          <For each={q.items}>{TaskChip}</For>
        </div>
      </Show>
    </Show>
  );

  return (
    <div class="dev-main">
      {/* Compuerta Workspace Trust */}
      <Show when={props.trusted === false}>
        <section class="dev-trust-card" role="region" aria-label="Confianza del repositorio">
          <div class="dev-trust-icon">
            <Icon name="shieldCheck" size={22} />
          </div>
          <div class="grow">
            <h3>Confía en este repositorio para ejecutar scripts</h3>
            <p>
              Por seguridad, Grove bloquea la ejecución de tareas (<span class="mono">npm</span>,{" "}
              <span class="mono">pnpm</span>, <span class="mono">cargo</span>, <span class="mono">uv</span>) hasta que
              confirmes que confías en el código de este repositorio.
            </p>
          </div>
          <button
            type="button"
            class="btn primary"
            disabled={props.trustBusy}
            onClick={props.onTrustRepo}
          >
            <Icon name="shieldCheck" size={15} />
            <span>{props.trustBusy ? "Guardando…" : "Confiar en este repositorio"}</span>
          </button>
        </section>
      </Show>

      {/* Píldoras de Scripts del Worktree */}
      <section class="dev-scripts-card">
        <div class="dev-sec-head">
          <div class="dev-sec-title">
            <Icon name="package" size={15} />
            <b>Scripts y tareas del worktree</b>
            <Show when={props.trusted}>
              <span class="dev-trust-pill" title="Repositorio de confianza habilitado">
                <Icon name="shieldCheck" size={12} />
                <span>Repositorio confiable</span>
              </span>
            </Show>
          </div>

          <Show when={allUrls().length > 0}>
            <div class="dev-url-row">
              <For each={allUrls()}>
                {(u) => (
                  <button
                    type="button"
                    class="dev-url-badge"
                    title={`Abrir ${u} en el navegador`}
                    onClick={() => props.onOpenUrl(u)}
                  >
                    {shortLocalUrl(u)} ↗
                  </button>
                )}
              </For>
            </div>
          </Show>
        </div>

        <Show
          when={(props.report?.tasks.length ?? 0) > 0}
          fallback={
            <p class="dev-muted-note">
              {props.loading
                ? "Buscando scripts disponibles…"
                : "No se detectaron scripts ejecutables (package.json, Cargo.toml, uv.lock, Makefile o scripts/*.sh)."}
            </p>
          }
        >
          <Section id="pins" title="Fijados" items={pinned()} />
          <Section id="all" title="Scripts" items={others()} />
          <Section id="hidden" title="Ocultos" items={hiddenTasks()} />
        </Show>
      </section>

      {/* Franja compacta de Puertos Locales (LISTEN) */}
      <section class="dev-ports-bar" aria-label="Puertos locales en escucha">
        <span class="dev-ports-bar-label">
          <Icon name="monitor" size={13} />
          <b>Puertos LISTEN</b>
        </span>
        <div class="dev-ports-bar-list">
          <Show
            when={props.ports.length > 0}
            fallback={
              <small class="dev-muted-note">
                {props.portsLoading ? "Escaneando…" : "Sin puertos en escucha"}
              </small>
            }
          >
            <For each={props.ports}>
              {(pt) => {
                const targetUrl = () => pt.url || `http://localhost:${pt.port}`;
                const isManaged = () => pt.managed_run_id !== null;
                return (
                  <button
                    type="button"
                    class="dev-port-chip"
                    classList={{ managed: isManaged() }}
                    title={`${pt.process_name ?? "Proceso"} (PID ${pt.pid}) · Abrir ${targetUrl()}`}
                    onClick={() => props.onOpenUrl(targetUrl())}
                  >
                    <span class="dev-port-dot" classList={{ managed: isManaged() }} />
                    <span class="mono">{shortLocalUrl(targetUrl())}</span>
                    <Show when={pt.process_name}>
                      <small class="dev-port-chip-proc">{pt.process_name}</small>
                    </Show>
                    <span aria-hidden="true">↗</span>
                  </button>
                );
              }}
            </For>
          </Show>
        </div>
        <button
          type="button"
          class="btn sm"
          disabled={props.portsLoading}
          onClick={props.onScanPorts}
          title="Escanear puertos locales en escucha (LISTEN)"
        >
          <span classList={{ spin: props.portsLoading }}><Icon name="sync" size={12} /></span>
          <span>Escanear</span>
        </button>
      </section>

      {/* Consola Compacta Integrada */}
      <section class="dev-console">
        <div class="dev-console-head">
          <span class="dev-sec-title">
            <Icon name="terminal" size={14} />
            <b>Consola</b>
            <small class="dev-line-count">{props.logs.length}/500 líneas</small>
          </span>
          <div class="dev-console-actions">
            <button
              type="button"
              class="btn sm"
              disabled={props.logs.length === 0}
              onClick={props.onClearLogs}
              title="Limpiar salida de la consola"
            >
              <Icon name="eraser" size={13} />
              <span>Limpiar</span>
            </button>
            <button
              type="button"
              class="btn sm"
              disabled={props.logs.length === 0}
              onClick={copyLogs}
              title="Copiar salida al portapapeles"
            >
              <Icon name="copy" size={13} />
              <span>{copied() ? "Copiado" : "Copiar"}</span>
            </button>
            <button
              type="button"
              class="btn sm danger"
              disabled={props.runs.length === 0}
              onClick={props.onStopAllWorktree}
              title="Detener tareas en ejecución de este worktree"
            >
              <Icon name="square" size={12} />
              <span>Detener</span>
            </button>
          </div>
        </div>

        <div class="dev-console-body mono" ref={consoleBoxRef}>
          <Show
            when={props.logs.length > 0}
            fallback={
              <div class="dev-console-empty">
                Ejecuta un script del worktree para ver su salida en tiempo real aquí.
              </div>
            }
          >
            <For each={props.logs}>
              {(line) => (
                <div class={`dev-log-line ${line.stream}`}>
                  {line.text || " "}
                </div>
              )}
            </For>
          </Show>
          <div ref={consoleEndRef} />
        </div>
      </section>
    </div>
  );
}
