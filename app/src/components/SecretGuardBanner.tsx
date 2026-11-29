import { For, Show } from "solid-js";
import { Icon } from "../icons";
import type { SecretFinding } from "./devTypes";

export interface SecretGuardBannerProps {
  findings: SecretFinding[];
  confirmPending: boolean;
  onUncheckSensitive: () => void;
  onCancelConfirm: () => void;
  onConfirmCommit: () => void;
}

/** Banner compacto pre-commit que alerta sobre archivos o líneas con posibles secretos (sin mostrar valores). */
export function SecretGuardBanner(props: SecretGuardBannerProps) {
  return (
    <Show when={props.findings.length > 0}>
      <section class="secret-guard" role="alert" aria-live="polite">
        <div class="sg-head">
          <span class="sg-title">
            <Icon name="shieldAlert" size={14} />
            <b>
              {props.findings.length === 1
                ? "1 posible secreto detectado"
                : `${props.findings.length} posibles secretos detectados`}
            </b>
          </span>
          <button
            type="button"
            class="btn sm sg-uncheck"
            title="Desmarca los archivos afectados antes de hacer commit"
            onClick={props.onUncheckSensitive}
          >
            Desmarcar sensibles
          </button>
        </div>

        <ul class="sg-list">
          <For each={props.findings}>
            {(f) => (
              <li class="sg-item" title={f.description}>
                <span class="sg-path ellip mono">{f.path}</span>
                <span class="sg-meta">
                  <span class="sg-loc">{f.line > 0 ? `L${f.line}` : "Archivo"}</span>
                  <span class="sg-rule">{f.rule}</span>
                </span>
              </li>
            )}
          </For>
        </ul>

        <Show when={props.confirmPending}>
          <div class="sg-confirm">
            <span>¿Confirmas commitear estos archivos igualmente?</span>
            <span class="sg-confirm-acts">
              <button type="button" class="btn sm" onClick={props.onCancelConfirm}>
                Cancelar
              </button>
              <button type="button" class="btn sm danger" onClick={props.onConfirmCommit}>
                Commitear igual
              </button>
            </span>
          </div>
        </Show>
      </section>
    </Show>
  );
}
