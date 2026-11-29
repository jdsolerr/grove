import { createSignal, Show } from "solid-js";

export const [ghUserNow, setGhUserNow] = createSignal(false);
// Tus propios commits (correo = el de tu git config) muestran tu foto de la sesión, aunque ese correo no esté vinculado en GitHub.
// Se compara también por nombre (mismo autor con otro correo, p. ej. uno viejo); lo que GitHub resuelva por API manda sobre esto.
export const [selfAvatar, setSelfAvatar] = createSignal<{ email: string; name: string; url: string }>();
// correo -> foto devuelta por la API de GitHub (solo con sesión iniciada)
export const [apiAvatars, setApiAvatars] = createSignal<Record<string, string>>({});

const isSelf = (name: string, email?: string) => {
  const me = selfAvatar();
  if (!me) return false;
  return (!!email && email.toLowerCase() === me.email) || (!!me.name && name.trim().toLowerCase() === me.name);
};

const ghAvatar = (email?: string): string | undefined => {
  const m = /^(?:(\d+)\+)?([A-Za-z0-9-]+)@users\.noreply\.github\.com$/i.exec(email ?? "");
  if (!m) return undefined;
  return m[1] ? `https://avatars.githubusercontent.com/u/${m[1]}?s=96&v=4` : `https://github.com/${m[2]}.png?size=96`;
};

const hue = (s: string) => [...s].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7);

/** Calcula iniciales legibles a partir de un nombre o usuario. */
export function initialsOf(raw: string, fallback = "?"): string {
  const n = raw.trim();
  if (!n) return fallback;
  const parts = n.split(/\s+/);
  if (parts.length > 1) return `${parts[0][0] ?? ""}${parts[1][0] ?? ""}`.toUpperCase() || fallback;
  return (parts[0].slice(0, 2) || fallback).toUpperCase();
}

/** Avatar circular con resolución de foto vía GitHub API/noreply y respaldo con iniciales. */
export function Avatar(props: { name: string; email?: string; size?: number; src?: string }) {
  const [broken, setBroken] = createSignal(false);
  const n = () => props.name.trim();
  const ini = () => (n().split(/\s+/).map((w) => w[0]).slice(0, 2).join("") || "?").toUpperCase();
  const sz = () => props.size ?? 24;
  const url = () => (broken() ? undefined : (props.src ?? apiAvatars()[props.email ?? ""] ?? (isSelf(props.name, props.email) ? selfAvatar()!.url : undefined) ?? (ghUserNow() ? ghAvatar(props.email) : undefined)));
  return (
    <span class="avatar" title={n()} style={{ width: `${sz()}px`, height: `${sz()}px`, "font-size": `${Math.round(sz() * 0.42)}px`, background: `hsl(${hue(n())} 45% 38%)` }}>
      <Show when={url()} fallback={ini()}>
        <img src={url()} alt="" referrerpolicy="no-referrer" onError={() => setBroken(true)} />
      </Show>
    </span>
  );
}
