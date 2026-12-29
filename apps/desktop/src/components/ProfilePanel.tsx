import { useLayoutEffect, useRef, useState } from "react";
import { CircleUserRound, Eye, EyeOff, X, Cloud, CloudOff, ListPlus, LogOut, Play, RefreshCw, RotateCcw, Trash2 } from "lucide-react";
import { dictionaries, type Locale } from "../i18n";
import { MenuSelect } from "./MenuSelect";
import type { ProfileConflict, ProfileProgress, ProfileRecord } from "./profileTypes";
import type { TitleSummary } from "../types";
import { Artwork } from "./Artwork";
import "./Profile.css";

type HeaderProps = {
  locale: Locale;
  username?: string | null;
  attention?: boolean;
  onClick: () => void;
};

export function HeaderProfile({ locale, username, attention, onClick }: HeaderProps) {
  const en = locale === "en";
  const label = (username ? (en ? "Profile" : "Профиль") + " · " + username : en ? "Sign in" : "Войти") +
    (attention ? (en ? " · Check profile" : " · Проверьте профиль") : "");
  return <button type="button" className="profile-avatar" title={label} aria-label={label} onClick={onClick}>
    {username ? Array.from(username)[0].toUpperCase() : <CircleUserRound size={17} aria-hidden />}
    {attention && <span />}
  </button>;
}

type StatusProps = {
  locale: Locale;
  status?: string | null;
  onChange: (status: string | null) => void;
};

export function LibraryStatus({ locale, status, onChange }: StatusProps) {
  const { statusLabel, statuses } = dictionaries[locale].title;
  return <div className="profile-status">
    <MenuSelect label={statusLabel} value={status ?? ""} icon={<ListPlus size={16} />}
      options={[{ id: "", label: locale === "en" ? "No status" : "Без статуса", shortLabel: statusLabel },
        ...Object.entries(statuses).map(([id, label]) => ({ id, label }))]}
      onChange={value => onChange(value || null)} />
  </div>;
}

const errors: Record<string, Record<Locale, string>> = {
  network: { ru: "Нет связи с сервером. Проверьте подключение и повторите попытку.", en: "Can't reach the server. Check your connection and try again." },
  unauthorized: { ru: "Сессия истекла. Войдите в тот же аккаунт для синхронизации.", en: "Session expired. Sign in to the same account to sync." },
  storage: { ru: "Не удалось сохранить данные профиля. Проверьте место на диске и права доступа.", en: "Can't save profile data. Check disk space and permissions." },
  vault: { ru: "Системное хранилище учётных данных недоступно. Проверьте права доступа и повторите попытку.", en: "Can't access the system credential store. Check permissions and try again." },
  credentials: { ru: "Проверьте логин и пароль.", en: "Check your username and password." },
  invalid: { ru: "Проверьте введённые данные.", en: "Check the details you entered." },
  taken: { ru: "Этот логин уже занят. Выберите другой.", en: "That username is taken. Choose another." },
  short_password: { ru: "Пароль должен содержать хотя бы 6 символов.", en: "Use at least 6 characters for your password." },
  unavailable: { ru: "Сервис недоступен. Повторите попытку позже.", en: "Service unavailable. Try again later." },
  logout_offline: { ru: "Вы вышли на этом устройстве. Сервер недоступен для отзыва сессии.", en: "Signed out on this device. The server was unreachable to revoke the session." },
};

type PanelProps = {
  server: string;
  onClose: () => void;
  locale: Locale;
  user?: { id: string; username: string } | null;
  busy?: boolean;
  error?: string | null;
  pending?: number;
  merge_available?: boolean;
  conflicts?: ProfileConflict[];
  records?: ProfileRecord[];
  onAuth: (mode: "login" | "register", username: string, password: string) => void;
  onLogout: () => void;
  onMerge: (accept: boolean) => void;
  onSync: () => void;
  onResolve: (titleId: string, field: string, useLocal: boolean) => void;
};

function AuthForm({ locale, user, busy, onAuth, server, error }: Pick<PanelProps,
  "locale" | "user" | "busy" | "onAuth" | "server" | "error">) {
  const en = locale === "en";
  const [register, setRegister] = useState(false);
  const [validation, setValidation] = useState("");
  const [visible, setVisible] = useState(false);
  const reveal = visible ? (en ? "Hide password" : "Скрыть пароль") : (en ? "Show password" : "Показать пароль");
  return <form className="auth-form" noValidate onChange={() => setValidation("")} onSubmit={event => {
    event.preventDefault();
    if (busy) return;
    const data = new FormData(event.currentTarget);
    const username = String(data.get("username") ?? "").trim();
    const password = String(data.get("password") ?? "");
    if (username.length < (register ? 3 : 1)) {
      setValidation(register ? "short_username" : "credentials");
    } else if (password.length < (register ? 6 : 1)) {
      setValidation(register ? "short_password" : "credentials");
    } else {
      setValidation("");
      onAuth(register ? "register" : "login", username, password);
    }
  }}>
    <h2 id="profile-heading">{register ? (en ? "Create account" : "Регистрация") : (en ? "Sign in" : "Вход в профиль")}</h2>
    <p className="text-zinc-400">{server}</p>
    <fieldset disabled={busy} className="grid gap-4 my-5">
      <label>{en ? "Username" : "Логин"}
        <input name="username" defaultValue={user?.username} readOnly={!!user} autoComplete="username" spellCheck={false} autoCapitalize="none" required />
      </label>
      <div>
        <label htmlFor="profile-password">{en ? "Password" : "Пароль"}</label>
        <div className="relative">
          <input id="profile-password" key={String(register)} type={visible ? "text" : "password"} name="password" required
            autoComplete={register ? "new-password" : "current-password"} />
          <button type="button" className="auth-reveal" aria-label={reveal} title={reveal} onClick={() => setVisible(!visible)}>
            {visible ? <EyeOff size={17} /> : <Eye size={17} />}
          </button>
        </div>
      </div>
    </fieldset>
    {register && <p className="text-xs text-zinc-400">{en
      ? "Use at least 3 characters for your username and 6 for your password."
      : "Логин от 3 символов, пароль от 6."}</p>}
    {error && !validation && <p role="alert">{errors[error]?.[locale] ?? errors.unavailable[locale]}</p>}
    {validation && <p role="alert">{validation === "short_username"
      ? (en ? "Use at least 3 characters for your username." : "Логин должен содержать хотя бы 3 символа.")
      : errors[validation][locale]}</p>}
    <div className="grid gap-3 mt-4">
      <button type="submit" className="profile-button primary" disabled={busy}>
        {busy ? (en ? "Please wait…" : "Подождите…") : register ? (en ? "Create account" : "Создать аккаунт") : (en ? "Sign in" : "Войти")}
      </button>
      {!user && <button type="button" className="auth-switch" disabled={busy}
        onClick={() => { setVisible(false); setValidation(""); setRegister(!register); }}>
        {register ? (en ? "Back to sign in" : "Вернуться ко входу") : (en ? "Register" : "Регистрация")}
      </button>}
    </div>
  </form>;
}

function conflictValue(locale: Locale, field: string, value: unknown) {
  const en = locale === "en";
  if (value == null) return en ? "Removed" : "Удалено";
  if (field === "favorite" || field === "watched") return value ? (en ? "Yes" : "Да") : (en ? "No" : "Нет");
  if (field === "status") {
    const statuses: Record<string, string> = dictionaries[locale].title.statuses;
    return statuses[String(value)] ?? (en ? "No status" : "Без статуса");
  }
  if (field === "progress" || field.startsWith("episode:")) {
    return progressLabel(locale, value as ProfileProgress);
  }
  if (field === "summary") {
    const title = value as TitleSummary;
    return (en && title.title_en) || title.title_ru || title.id;
  }
  return String(value);
}

function ConflictChoice({ locale, conflict, records, busy, onResolve }: {
  locale: Locale;
  conflict: ProfileConflict;
  records: ProfileRecord[];
  busy: boolean;
  onResolve: PanelProps["onResolve"];
}) {
  const en = locale === "en";
  const { field, title_id, local, remote } = conflict;
  const title = records.find(r => r.title_id === title_id)?.summary;
  const labels: Record<string, string> = {
    favorite: en ? "Favorite" : "Избранное",
    status: dictionaries[locale].title.statusLabel,
    watched: en ? "Watched" : "Просмотрено",
    summary: en ? "Title" : "Карточка",
    progress: en ? "Playback position" : "Позиция просмотра",
  };
  return <fieldset disabled={busy} className="grid gap-2 sm:grid-cols-2">
    <legend className="mb-2 font-medium">
      {(en && title?.title_en) || title?.title_ru || title_id} · {labels[field] ?? labels.progress}
    </legend>
    {[true, false].map(useLocal => <button key={String(useLocal)} type="button" className="profile-choice"
      onClick={() => onResolve(title_id, field, useLocal)}>
      <span>{useLocal ? (en ? "Keep this device's version" : "Оставить с этого устройства")
        : (en ? "Keep server version" : "Оставить с сервера")}</span>
      {conflictValue(locale, field, useLocal ? local : remote)}
    </button>)}
  </fieldset>;
}

export function ProfilePanel({ server, onClose, locale, user, busy = false, error, pending = 0, merge_available,
  conflicts = [], records = [], onAuth, onLogout, onMerge, onSync, onResolve }: PanelProps) {
  const en = locale === "en";
  const expired = error === "unauthorized";
  const syncText = busy ? (en ? "Syncing…" : "Синхронизация…")
    : pending ? (en ? "Pending changes: " : "Изменений в очереди: ") + pending
    : conflicts.length ? (en ? "Choose which changes to keep" : "Выберите, какие изменения сохранить")
    : error ? (en ? "Sync paused" : "Синхронизация приостановлена")
    : (en ? "Library synced" : "Библиотека синхронизирована");
  const dialog = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const node = dialog.current!;
    node.showModal();
    node.querySelector<HTMLInputElement>("input:not([readonly])")?.focus();
    return () => node.close();
  }, []);
  return <dialog ref={dialog} className="profile-panel" aria-labelledby="profile-heading"
    onCancel={onClose} onClick={event => {
      if (event.target !== event.currentTarget) return;
      const r = event.currentTarget.getBoundingClientRect();
      if (event.clientX < r.left || event.clientX > r.right || event.clientY < r.top || event.clientY > r.bottom) onClose();
    }}>
    <button className="profile-close" type="button" aria-label={en ? "Close" : "Закрыть"} onClick={onClose}><X size={18} /></button>
    {(!user || expired) ? <>
      <AuthForm key={user?.id} locale={locale} user={user} busy={busy} onAuth={onAuth} server={server} error={error} />
      {user ? <button className="auth-switch mt-4 w-full" disabled={busy} onClick={onLogout}>
        {en ? "Sign out" : "Выйти"}
      </button> : <p className="auth-hint">{en
        ? "Guest history stays on this device. After signing in, you can add it to your account."
        : "История гостя хранится на этом устройстве. После входа её можно добавить в профиль."}</p>}
    </> : <div className="space-y-4">
      <div>
        <h2 id="profile-heading">{user.username}</h2>
        <p className="text-zinc-400">{server}</p>
      </div>
      <p className="flex items-center gap-2 text-zinc-300" role="status">
        {error ? <CloudOff size={16} /> : <Cloud size={16} />}{syncText}
      </p>
      {error && <p role="alert">{errors[error]?.[locale] ?? errors.unavailable[locale]}</p>}
      <div className="flex flex-wrap gap-2">
        <button type="button" className="profile-button" disabled={busy} onClick={onSync}>
          <RefreshCw size={14} />{en ? "Sync" : "Обновить"}
        </button>
        <button type="button" className="profile-button" disabled={busy} onClick={onLogout}>
          <LogOut size={14} />{en ? "Sign out" : "Выйти"}
        </button>
      </div>
    </div>}
    {user && !expired && merge_available && <div className="profile-merge space-y-2">
      <h3 className="font-semibold">{en ? "Merge guest library with " : "Объединить библиотеку гостя с "}«{user.username}»?</h3>
      <p className="text-zinc-300">{en
        ? "Add this device’s guest favorites, lists and history to your account."
        : "Избранное, списки и история гостя с этого устройства попадут в ваш аккаунт."}</p>
      <div className="flex flex-wrap gap-2">
        <button type="button" disabled={busy} className="profile-button primary" onClick={() => onMerge(true)}>
          {en ? "Merge libraries" : "Объединить"}
        </button>
        <button type="button" disabled={busy} className="profile-button" onClick={() => onMerge(false)}>
          {en ? "Keep separate" : "Оставить отдельно"}
        </button>
      </div>
    </div>}
    {user && !expired && conflicts.length > 0 && <div className="space-y-3">
      <h3 className="text-zinc-300">{en
        ? "This device and the server have different changes. Choose a version for each item."
        : "На устройстве и сервере разные изменения. Выберите версию для каждого пункта."}</h3>
      {conflicts.map(conflict => <ConflictChoice key={JSON.stringify([conflict.title_id, conflict.field])}
        locale={locale} conflict={conflict} busy={busy} records={records} onResolve={onResolve} />)}
    </div>}
  </dialog>;
}

function clock(seconds: number) {
  const time = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(time / 3600);
  const minutes = Math.floor(time / 60) % 60;
  return (hours ? hours + ":" + String(minutes).padStart(2, "0") : minutes) + ":" + String(time % 60).padStart(2, "0");
}

function progressLabel(locale: Locale, progress: ProfileProgress) {
  const { season, episode, voice, position_sec, duration_sec, watched } = progress;
  const en = locale === "en";
  return [
    season != null && season !== "" && (en ? "Season " : "Сезон ") + season,
    episode != null && episode !== "" && dictionaries[locale].title.episode + " " + episode,
    voice,
    position_sec != null && clock(position_sec) + (duration_sec && duration_sec > 0 ? " / " + clock(duration_sec) : ""),
    watched && (en ? "Watched" : "Просмотрено"),
  ].filter(Boolean).join(" · ");
}

type HistoryProps = {
  locale: Locale;
  records: ProfileRecord[];
  query?: string;
  onResume: (record: ProfileRecord) => void;
  onOpen: (summary: TitleSummary) => void;
  onRemove?: (record: ProfileRecord) => void;
  onStatus?: (record: ProfileRecord, status: string | null) => void;
};

export function HistoryList({ locale, records, query = "", onOpen, onResume, onStatus, onRemove }: HistoryProps) {
  const en = locale === "en";
  const [filter, setFilter] = useState("all");
  const search = query.trim().toLowerCase();
  const items = records.filter(record => {
    const title = record.summary;
    if (filter !== "all" && record.status !== filter) return false;
    return !search || [title?.title_ru, title?.title_en, ...(title?.aliases ?? []), record.title_id]
      .some(name => name?.toLowerCase().includes(search));
  });
  const { statuses, statusLabel } = dictionaries[locale].title;
  return <div className="profile-history max-w-5xl mx-auto p-6">
    <div className="flex items-center justify-between gap-3 mb-4">
      <h2 className="text-2xl font-semibold">{en ? "Watch history" : "История просмотра"}</h2>
      <MenuSelect label={statusLabel} value={filter} onChange={setFilter}
        options={[{ id: "all", label: en ? "All statuses" : "Все статусы" },
          ...Object.entries(statuses).map(([id, label]) => ({ id, label }))]} />
    </div>
    {!items.length && <p role="status" className="catalog-note">{search || filter !== "all"
      ? dictionaries[locale].catalog.noResults : (en ? "Your watch history is empty" : "История просмотра пока пуста")}</p>}
    <ul className="divide-y divide-white/8">
      {items.map(record => {
        const { summary, progress, title_id } = record;
        const name = (en && summary?.title_en) || summary?.title_ru ||
          (en ? "Watch history" : "История просмотра") + " · " + title_id;
        const duration = progress?.duration_sec ?? 0;
        const watched = progress?.watched ?? record.watched;
        const resume = watched ? (en ? "Replay" : "Пересмотреть") : (en ? "Resume" : "Продолжить");
        const remove = (en ? "Remove from history" : "Удалить из истории") + " · " + name;
        return <li key={title_id}>
          <div className="profile-title">
            <Artwork src={summary?.poster_url} className="w-16 h-22 object-cover rounded-lg shrink-0" />
            <div className="min-w-0">
              <button type="button" className="block truncate text-left w-full font-semibold hover:text-blue-200"
                disabled={!summary} onClick={() => summary && onOpen(summary)}>{name}</button>
              <p className="text-sm text-zinc-400 mt-1 truncate">{progress ? progressLabel(locale, progress)
                : watched ? (en ? "Watched" : "Просмотрено") : summary?.year}</p>
              {duration > 0 && <progress max={duration} value={Math.min(duration, Math.max(0, progress?.position_sec ?? 0))}
                aria-label={(en ? "Watch progress" : "Прогресс просмотра") + " · " + name} />}
            </div>
          </div>
          <div className="flex items-center flex-wrap gap-2">
            {onStatus && <LibraryStatus locale={locale} status={record.status} onChange={status => onStatus(record, status)} />}
            {progress && <button type="button" className="profile-button" aria-label={resume + " · " + name}
              onClick={() => onResume(record)}>
              {watched ? <RotateCcw size={14} /> : <Play size={14} fill="currentColor" />}{resume}
            </button>}
            {onRemove && (progress || record.watched) && <button type="button" title={remove} aria-label={remove}
              className="p-2 rounded-full text-zinc-400 hover:bg-white/10 hover:text-white" onClick={() => onRemove(record)}>
              <Trash2 size={16} />
            </button>}
          </div>
        </li>;
      })}
    </ul>
  </div>;
}
