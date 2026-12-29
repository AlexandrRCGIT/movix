import type { Locale } from "../i18n";
import type { Discovery } from "./useDiscovery";

type Props = { catalog: Discovery; locale: Locale };

function CatalogProgress({ catalog, locale }: Props) {
  const { status, busy } = catalog;
  const en = locale === "en";
  const phase = status?.phase;
  const problem = status?.error;
  const messages = en ? {
    network: status?.revision != null ? "Server unavailable. Browsing the saved catalog." : "Can't reach the server. Check your connection.",
    not_ready: "The server is preparing the catalog. Try again later.",
    storage: "Can't save the catalog. Check available disk space and permissions.",
    invalid: "Catalog verification failed. Download the catalog again.",
    upgrade: "Update AnimeView to use this catalog version.",
  } : {
    network: status?.revision != null ? "Сервер недоступен. Открыта локальная копия каталога." : "Нет связи с сервером. Проверьте подключение.",
    not_ready: "Сервер готовит каталог. Повторите попытку позже.",
    storage: "Не удалось сохранить каталог. Проверьте место на диске и права на запись.",
    invalid: "Каталог не прошёл проверку. Загрузите его заново.",
    upgrade: "Для этой версии каталога нужно обновить AnimeView.",
  };
  const phases = en ? {
    checking: "Checking for updates…", downloading: "Downloading catalog…", importing: "Importing catalog…",
  } : {
    checking: "Проверяем обновления…", downloading: "Загружаем каталог…", importing: "Импортируем каталог…",
  };
  const active = phase === "downloading" || phase === "importing";
  const progress = active ? status?.progress : null;
  const label = busy ? phases[active ? phase : "checking"] :
    problem ? messages[problem] : status?.revision != null ?
      (en ? "Catalog is up to date" : "Каталог актуален") : (en ? "No local catalog" : "Каталог ещё не загружен");
  return <div className="catalog-state">
    <span role="status">{label}</span>
    {active && busy && <>
      <progress aria-label={label} max={100} value={progress ?? undefined} />
      {progress != null && <span>{Math.round(progress)}%</span>}
    </>}
  </div>;
}

export function CatalogNotice({ catalog, locale }: Props) {
  if (catalog.status?.revision != null && (catalog.busy || !catalog.status.error)) return null;
  return <div className={catalog.status?.revision != null ? "catalog-offline" : "catalog-note"}>
    <CatalogProgress catalog={catalog} locale={locale} />
    {!catalog.busy && catalog.status?.error !== "upgrade" &&
      <button onClick={catalog.retry}>{locale === "en" ? "Retry" : "Повторить"}</button>}
  </div>;
}

export function CatalogSettings({ catalog, locale }: Props) {
  const { status, busy, retry, restore } = catalog;
  const en = locale === "en";
  const formatDate = (time?: number | null) => time == null ? "—" :
    new Date(time * 1000).toLocaleString(en ? "en-US" : "ru-RU", { dateStyle: "medium", timeStyle: "short" });
  const size = ((status?.size_bytes ?? 0) / 1024 / 1024).toLocaleString(en ? "en-US" : "ru-RU", {
    maximumFractionDigits: 1, minimumFractionDigits: 1,
  });
  const items = [
    [en ? "Revision" : "Версия", status?.revision ?? "—"],
    [en ? "Size on disk" : "Размер на диске", size + (en ? " MB" : " МБ")],
    [en ? "Last checked" : "Последняя проверка", formatDate(status?.checked_at)],
    [en ? "Last updated" : "Последнее обновление", formatDate(status?.applied_at)],
  ];
  return <div className="catalog-settings">
    <div className="settings-row">
      <CatalogProgress catalog={catalog} locale={locale} />
      <button disabled={busy} className="profile-button" onClick={retry}>
        {en ? "Update" : "Обновить"}
      </button>
    </div>
    <p>{en
      ? "A local copy lets you search and browse titles offline. Update to get new titles and episodes."
      : "Локальная копия позволяет искать и открывать карточки без сети. Обновите каталог, чтобы увидеть новые тайтлы и серии."}</p>
    <details>
      <summary>{en ? "Details and recovery" : "Сведения и восстановление"} · {items[1][1]}</summary>
      <dl className="grid gap-2 text-sm tabular-nums my-4">
        {items.map(([label, value]) => <div key={label} className="flex flex-wrap justify-between gap-x-3">
          <dt className="text-zinc-400">{label}</dt>
          <dd>{value}</dd>
        </div>)}
      </dl>
      <p className="mb-3">{en ?
        "If titles fail to open, download the full catalog again. Favorites, history and settings stay intact." :
        "Если карточки не открываются, загрузите каталог заново. Избранное, история и настройки сохранятся."}</p>
      <button disabled={busy} className="profile-button" onClick={restore}>
        {en ? "Restore catalog" : "Восстановить каталог"}
      </button>
    </details>
  </div>;
}
