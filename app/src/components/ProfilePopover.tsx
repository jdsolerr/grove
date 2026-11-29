import { Show } from "solid-js";
import { Icon } from "../icons";
import { Avatar } from "./Avatar";

export type ThemeMode = "system" | "light" | "dark";

export interface ProfilePopoverProps {
  open: boolean;
  onClose: () => void;
  ghUser: { login: string; avatar_url: string } | null | undefined;
  ghCodeActive: boolean;
  ident: [string, string] | undefined;
  hasRepo: boolean;
  themeMode: ThemeMode;
  onTheme: (mode: ThemeMode) => void;
  onOpenProfile: () => void;
  onOpenPrs: () => void;
  onOpenClone: () => void;
  onLogin: () => void;
  onLogout: () => void;
  onOpenAi: () => void;
  onOpenRepoInfo: () => void;
  onOpenHelp: () => void;
}

/** Menú desplegable de perfil, sesión de GitHub, preferencias y selector de apariencia. */
export function ProfilePopover(props: ProfilePopoverProps) {
  const displayName = () => props.ident?.[0]?.trim() || props.ghUser?.login || "Usuario Local";
  const subtitle = () => (props.ghUser ? `@${props.ghUser.login} · GitHub` : (props.ident?.[1] || "Sin sesión GitHub"));
  const runAndClose = (fn: () => void) => () => {
    props.onClose();
    fn();
  };

  return (
    <Show when={props.open}>
      <div class="scrim z64" onClick={props.onClose} />
      <div class="profile-pop" role="dialog" aria-label="Cuenta y preferencias">
        <div class="profile-card">
          <Avatar
            name={props.ident?.[0] || props.ghUser?.login || "GH"}
            email={props.ident?.[1]}
            src={props.ghUser?.avatar_url}
            size={44}
          />
          <div class="profile-info grow">
            <div class="profile-name ellip" title={displayName()}>{displayName()}</div>
            <div class="profile-sub ellip" title={subtitle()}>{subtitle()}</div>
          </div>
          <span class="status-pill" classList={{ online: !!props.ghUser }}>
            {props.ghUser ? "● En línea" : "Local"}
          </span>
        </div>

        <div class="profile-div" />

        <div class="profile-sec">
          <small class="profile-label">GitHub</small>
          <Show
            when={props.ghUser}
            fallback={
              <Show
                when={props.ghUser === null}
                fallback={<div class="profile-note">Comprobando sesión…</div>}
              >
                <button class="profile-item" disabled={props.ghCodeActive} onClick={runAndClose(props.onLogin)}>
                  <Icon name="logIn" size={15} />
                  <span>Iniciar sesión en GitHub</span>
                </button>
              </Show>
            }
          >
            <button class="profile-item" onClick={runAndClose(props.onOpenProfile)}>
              <Icon name="externalLink" size={15} />
              <span>Ver perfil en GitHub.com ↗</span>
            </button>
            <button class="profile-item" disabled={!props.hasRepo} onClick={runAndClose(props.onOpenPrs)}>
              <Icon name="gitPullRequest" size={15} />
              <span>Pull Requests del repositorio</span>
            </button>
            <button class="profile-item" onClick={runAndClose(props.onOpenClone)}>
              <Icon name="repo" size={15} />
              <span>Clonar desde GitHub…</span>
            </button>
          </Show>
        </div>

        <div class="profile-div" />

        <div class="profile-sec">
          <small class="profile-label">Preferencias de Grove</small>
          <button class="profile-item" onClick={runAndClose(props.onOpenAi)}>
            <Icon name="sparkles" size={15} />
            <span>Configuración de Asistente IA</span>
          </button>
          <Show when={props.hasRepo}>
            <button class="profile-item" onClick={runAndClose(props.onOpenRepoInfo)}>
              <Icon name="info" size={15} />
              <span>Información del repositorio</span>
            </button>
          </Show>
          <button class="profile-item" onClick={runAndClose(props.onOpenHelp)}>
            <Icon name="keyboard" size={15} />
            <span>Guía y Atajos de Teclado</span>
          </button>
        </div>

        <div class="profile-div" />

        <div class="profile-sec">
          <small class="profile-label">Apariencia</small>
          <div class="theme-seg" role="group" aria-label="Tema de la interfaz">
            <button classList={{ on: props.themeMode === "dark" }} onClick={() => props.onTheme("dark")}>Oscuro</button>
            <button classList={{ on: props.themeMode === "light" }} onClick={() => props.onTheme("light")}>Claro</button>
            <button classList={{ on: props.themeMode === "system" }} onClick={() => props.onTheme("system")}>Sistema</button>
          </div>
        </div>

        <Show when={props.ghUser}>
          <div class="profile-div" />
          <div class="profile-sec">
            <button class="profile-item danger" onClick={runAndClose(props.onLogout)}>
              <Icon name="logOut" size={15} />
              <span>Cerrar sesión de GitHub</span>
            </button>
          </div>
        </Show>
      </div>
    </Show>
  );
}
