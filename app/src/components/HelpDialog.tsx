import { createSignal, For, Show } from "solid-js";
import { Icon, type IconName } from "../icons";

type Topic = { id: string; icon: IconName; title: string; group: string; what: string; when: string; how: string; note?: string };

const TOPICS: Topic[] = [
  { id: "fetch", icon: "sync", group: "Sincronizar", title: "Fetch", what: "Pregunta a GitHub qué hay de nuevo y descarga esos datos, pero no cambia tu rama ni tus archivos. Gracias a eso Grove sabe cuántos commits tienes por subir (↑) o por traer (↓).", when: "Siempre que quieras saber si alguien subió algo. No tiene riesgo.", how: "Botón superior «Fetch origin», o ⌘/Ctrl+⇧+F. Grove también lo hace solo en segundo plano al abrir la app y al volver a ella." },
  { id: "pull", icon: "arrowDown", group: "Sincronizar", title: "Pull", what: "Hace fetch y además trae esos commits a tu rama actual, fusionándolos con los tuyos.", when: "Cuando el botón superior dice «Pull origin» (hay commits nuevos en el remoto).", how: "Botón superior «Pull origin». Si hay conflictos se abre el diálogo para resolverlos.", note: "Si tienes cambios sin commitear en los mismos archivos, git puede negarse: haz commit o stash antes." },
  { id: "push", icon: "arrowUp", group: "Sincronizar", title: "Push", what: "Sube tus commits locales a GitHub para que los vean los demás.", when: "Después de hacer commit, cuando el botón dice «Push origin».", how: "Botón superior «Push origin». Antes de subir, Grove comprueba que el remoto no tenga novedades; si las tiene, te ofrece hacer pull.", note: "«Forzar push» (--force-with-lease) solo sobrescribe el remoto si nadie subió nada desde tu último fetch." },
  { id: "ff", icon: "arrowDown", group: "Sincronizar", title: "Avance rápido", what: "Si tu rama solo va por detrás del remoto (no tienes commits nuevos propios), traer los cambios es mover el puntero hacia delante: no hay fusión ni conflictos posibles.", when: "Es lo que usa «Actualizar grupo» para poner al día muchos repos a la vez sin riesgo.", how: "Botón de sincronizar (↻) en el encabezado de cada grupo de la lista de repositorios.", note: "Los repos con commits propios sin subir o con la rama divergida no se tocan: se avisa para revisarlos a mano." },
  { id: "merge", icon: "gitMerge", group: "Ramas y commits", title: "Merge (fusionar)", what: "Une en tu rama actual todos los commits de otra rama que aún no tiene. Se crea un commit de fusión que junta ambos historiales.", when: "Cuando una rama terminó (una función, un arreglo) y quieres incorporarla a la principal.", how: "Abre el menú de ramas, pulsa el icono de fusionar junto a la rama que quieres traer y confirma. Estarás recibiendo en la rama actual.", note: "Si ambas ramas cambiaron las mismas líneas, se abre el diálogo de conflictos. Puedes abortar y todo vuelve a como estaba." },
  { id: "cherry", icon: "cherry", group: "Ramas y commits", title: "Cherry-pick", what: "Copia UN commit concreto de otra rama a tu rama actual, como un commit nuevo. El original se queda donde estaba.", when: "Cuando necesitas solo un arreglo de otra rama sin traerte todo lo demás que tiene.", how: "1) Colócate en la rama que va a RECIBIR el commit.  2) En Historial, elige arriba la rama que tiene el commit.  3) Clic derecho en el commit → Cherry-pick.", note: "Por defecto solo ves lo que tu rama aún no tiene. Si el commit ya está en tu rama actual, el cherry-pick no tiene sentido y no se ofrece." },
  { id: "revert", icon: "undo", group: "Ramas y commits", title: "Revert (revertir)", what: "Crea un commit nuevo que deshace los cambios de otro commit. No borra historial.", when: "Para deshacer algo que ya se subió y otros pueden tener. Es la forma segura de «echar atrás».", how: "En Historial (de la rama actual), clic derecho en el commit → Revertir este commit." },
  { id: "undo", icon: "undo", group: "Ramas y commits", title: "Deshacer último commit", what: "Quita tu último commit local y devuelve sus cambios al área de cambios, con su mensaje listo para editar.", when: "Te equivocaste de mensaje o de archivos y todavía no lo subiste.", how: "Aparece bajo el commit recién hecho (Deshacer / Editar).", note: "Solo para commits que aún no subiste." },
  { id: "rebase", icon: "arrowDown", group: "Sincronizar", title: "Pull con rebase", what: "En vez de crear un commit de fusión al traer cambios, reaplica tus commits locales encima de los del remoto. El historial queda en línea recta, más fácil de leer.", when: "Si tu equipo prefiere un historial lineal, o te molestan los commits «Merge branch…» al hacer pull.", how: "Menú desplegable junto al botón de sincronizar → «Pull con rebase». Si hay conflictos, el diálogo te los muestra uno a uno; con varios commits puede pedirte resolver más de una vez.", note: "Si ya habías subido esos commits y alguien más los usa, no reescribas su historia: en ese caso mejor el pull normal. Tus cambios sin commitear se guardan y se devuelven solos." },
  { id: "compare", icon: "gitMerge", group: "Ramas y commits", title: "Comparar ramas", what: "Muestra qué cambia una rama respecto a otra: cuántos commits tiene de más o de menos y el diff de cada archivo, calculado desde su ancestro común (igual que un Pull Request).", when: "Antes de fusionar o de abrir un Pull Request, para ver qué le falta o qué le sobra a una rama.", how: "Menú de ramas → «Comparar ramas…», o ⌘/Ctrl+K → «Comparar ramas…». Elige base y rama a comparar; pulsa un archivo para ver su diff." },
  { id: "hunk", icon: "diffModified", group: "Ramas y commits", title: "Elegir bloques y líneas", what: "En un archivo modificado puedes decidir qué entra al commit: línea a línea con la casilla de cada línea, o un bloque entero con la casilla de su cabecera «@@».", when: "Cuando un archivo mezcla cambios de dos cosas distintas y quieres commits separados.", how: "Pestaña Cambios → abre el archivo → marca o desmarca líneas o bloques. La casilla del bloque queda a medias si solo hay algunas líneas marcadas." },
  { id: "palette", icon: "search", group: "Atajos", title: "Paleta de comandos", what: "Un buscador único para saltar a cualquier repositorio o rama y lanzar acciones (fetch, nueva rama, abrir en el editor…) escribiendo solo unas letras.", when: "Cuando tienes muchos repositorios o ramas y moverte por los menús es lento.", how: "Pulsa ⌘/Ctrl+K, escribe, muévete con ↑↓ y confirma con ⏎. Sin escribir nada, muestra primero las acciones y los repos con novedades." },
  { id: "reflog", icon: "history", group: "Ramas y commits", title: "Recuperar (reflog)", what: "Git apunta todos los sitios donde ha estado HEAD. Aunque un reset, un borrado de rama o una operación abortada te haga «perder» commits, siguen ahí durante semanas.", when: "Hiciste un reset y te arrepentiste, borraste una rama por error o algo salió mal.", how: "Historial → «Recuperar…». Elige el punto al que quieres volver y pulsa «Crear rama…»: recuperas todo ese trabajo en una rama nueva sin tocar nada más." },
  { id: "reset", icon: "undo", group: "Ramas y commits", title: "Volver a un commit (reset)", what: "Mueve la rama actual a un commit anterior. Puedes conservar los cambios de los commits quitados (vuelven a «Cambios») o descartarlos por completo.", when: "Quieres rehacer los últimos commits, o abandonar trabajo que no sirvió.", how: "Historial → clic derecho en el commit → «Volver a este commit…».", note: "«Descartar todo» también borra tus cambios sin commitear. Los commits quitados se pueden recuperar con «Recuperar». Si ya los subiste, tendrás que forzar el push." },
  { id: "branchat", icon: "gitBranch", group: "Ramas y commits", title: "Crear rama desde un commit", what: "Crea una rama que empieza justo en un commit que elijas del historial, sin tener que estar en él.", when: "Quieres retomar trabajo desde un punto anterior o guardar un commit antes de tocar nada.", how: "Historial → clic derecho en el commit → «Crear rama aquí…». Puedes cambiar a ella al crearla." },
  { id: "stale", icon: "gitBranch", group: "Ramas y commits", title: "Ramas obsoletas", what: "Ramas locales cuya versión en GitHub ya se borró (normalmente tras fusionar un Pull Request). Se quedan en tu equipo hasta que las limpies.", when: "Cuando el menú de ramas muestra «remota eliminada» o «sin fusionar».", how: "Menú de ramas → «Limpiar…». Las fusionadas vienen marcadas porque borrarlas no pierde nada; las «sin fusionar» tienen commits que no están en ninguna otra rama, así que no se marcan solas.", note: "Grove limpia solo los registros de worktrees cuya carpeta se borró. Si el worktree estaba en un disco o recurso de red desconectado, lo conserva y te lo avisa: solo lo olvida si tú lo pides." },
  { id: "tag", icon: "tag", group: "Ramas y commits", title: "Tag (etiqueta)", what: "Una marca fija sobre un commit, normalmente para señalar versiones (v1.0.0). A diferencia de una rama, no se mueve.", when: "Al publicar una versión o querer volver a un punto concreto fácilmente.", how: "Historial → clic derecho en el commit → Crear tag aquí. Con mensaje es «anotado»; la casilla lo sube a origin." },
  { id: "stash", icon: "archive", group: "Ramas y commits", title: "Stash", what: "Guarda tus cambios sin commitear en un cajón y deja la carpeta limpia, para poder recuperarlos después.", when: "Necesitas cambiar de rama o hacer pull y no quieres hacer commit de algo a medias.", how: "Botón «Stash» de la barra superior. Desde ahí también puedes aplicarlos o borrarlos." },
  { id: "worktree", icon: "fileDirectory", group: "Ramas y commits", title: "Worktree", what: "Una segunda carpeta del mismo repositorio con otra rama abierta, para trabajar en dos ramas a la vez sin ir cambiando de una a otra.", when: "Tienes que atender un arreglo urgente sin tocar lo que llevas a medias.", how: "Botón de worktrees de la barra superior." },
  { id: "conflict", icon: "warn", group: "Conflictos", title: "Conflictos", what: "Ocurren cuando dos versiones cambian las mismas líneas de un archivo y git no puede decidir solo cuál conservar.", when: "Pueden aparecer en un pull, merge, cherry-pick o revert.", how: "Se abre un diálogo: para cada archivo elige «Mía» (la versión de tu rama), «Suya» (la que llega) o «Ya resuelto» (si lo editaste a mano). Luego pulsa Concluir.", note: "Abortar cancela la operación y deja todo exactamente como estaba. Siempre es seguro." },
  { id: "news", icon: "filter", group: "Repositorios", title: "Novedades", what: "Filtra la lista para ver solo los repos con algo pendiente: cambios sin commitear, commits por subir (↑) o por traer (↓).", when: "Para saber de un vistazo en qué repos tienes trabajo pendiente.", how: "Botón «Novedades» junto al filtro de la lista de repositorios." },
  { id: "group", icon: "repo", group: "Repositorios", title: "Actualizar grupo", what: "Hace fetch de todos los repos de un grupo en paralelo y adelanta los que se pueden adelantar sin riesgo.", when: "Al empezar el día, para poner al día todos los proyectos de un cliente.", how: "Botón ↻ en el encabezado del grupo. Al terminar verás un resumen." },
  { id: "keys", icon: "code", group: "Atajos", title: "Atajos de teclado", what: "⌘/Ctrl+K  Paleta de comandos\n⌘/Ctrl+⏎  Hacer commit\n⌘/Ctrl+⇧+P  Sincronizar (fetch, pull o push según el estado)\n⌘/Ctrl+⇧+F  Fetch\n⌘/Ctrl+1 / 2 / 3 / 4  Cambios / Historial / Pull Requests / Entorno\nEsc  Cerrar el diálogo o menú abierto", when: "", how: "" },
];

/** Diálogo interactivo de ayuda y referencia rápida de atajos. */
export function HelpDialog(props: { open: boolean; onClose: () => void }) {
  const [helpSel, setHelpSel] = createSignal(TOPICS[0].id);
  return (
    <Show when={props.open}>
      <div class="scrim dim" onClick={props.onClose} />
      <div class="dialog help" role="dialog" aria-label="Ayuda">
        <div class="helphead"><h2>Ayuda</h2><button class="x" title="Cerrar" onClick={props.onClose}><Icon name="x" size={16} /></button></div>
        <div class="helpcols">
          <nav class="helpnav" aria-label="Temas">
            <For each={[...new Set(TOPICS.map((t) => t.group))]}>
              {(g) => (<>
                <small>{g}</small>
                <For each={TOPICS.filter((t) => t.group === g)}>
                  {(t) => <button classList={{ on: helpSel() === t.id }} onClick={() => setHelpSel(t.id)}><Icon name={t.icon} size={15} /><span class="ellip">{t.title}</span></button>}
                </For>
              </>)}
            </For>
          </nav>
          <Show when={TOPICS.find((t) => t.id === helpSel())} keyed>
            {(t) => (
              <article class="helpdetail">
                <div class="hd"><span class="big"><Icon name={t.icon} size={26} /></span><div><small>{t.group}</small><h3>{t.title}</h3></div></div>
                <p class="what">{t.what}</p>
                <Show when={t.when}><h4>Cuándo usarlo</h4><p>{t.when}</p></Show>
                <Show when={t.how}><h4>Cómo hacerlo en Grove</h4><p>{t.how}</p></Show>
                <Show when={t.note}><div class="helpnote"><Icon name="warn" size={15} /><span>{t.note}</span></div></Show>
              </article>
            )}
          </Show>
        </div>
      </div>
    </Show>
  );
}
