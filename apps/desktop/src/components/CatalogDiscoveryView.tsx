import { transitionView, useSelectionTrack } from "./motion";
import { TitleRatings } from "./TitleRatings";
import { compareRatings, ratingScore } from "../ratings";
import { MenuSelect } from "./MenuSelect";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Bookmark, Check, ChevronLeft, ChevronRight, LayoutGrid, List, SlidersHorizontal, X } from "lucide-react";
import { Artwork } from "./Artwork";
import type { TitleSummary } from "../types";
import type { Locale } from "../i18n";
import { CatalogNotice } from "./CatalogSettings";
import { pageSize, useCatalogPage, type CatalogFilters as Filters, type Discovery } from "./useDiscovery";
import "./Discovery.css";

type Props = {
  titles: TitleSummary[];
  catalog: Discovery;
  scope: "catalog" | "favorites" | "watched";
  locale: Locale;
  query: string;
  error: string | null;
  clearError: () => void;
  resetSearch: () => void;
  open: (id: string) => void;
  favorites: Set<string>;
  preferences: TitleSummary[];
  bookmark: (item: TitleSummary) => void;
};

const defaults = { genres: [] as string[], source: 0, status: 0, era: 0, length: 0, rating: 0, sort: 0 };

function matches(t: TitleSummary, f: Filters) {
  const count = t.episodes_count ?? 0;
  const year = t.year ?? 0;
  const ani = t.provider === "anilibria";
  const kodik = !!t.kodik_id || t.provider === "kodik";
  return (!f.source || (f.source === 1 ? ani : f.source === 2 ? kodik : ani && kodik)) &&
    (!f.status || (f.status === 1 ? t.status === "Онгоинг" : t.status === "Завершён")) &&
    (!f.era || (f.era === 1 ? year >= 2020 : f.era === 2 ? year >= 2010 && year < 2020 : year > 0 && year < 2010)) &&
    (!f.length || (f.length === 1 ? t.format === "MOVIE" : f.length === 2 ? count >= 2 && count <= 13 :
      f.length === 3 ? count >= 14 && count <= 26 : count > 26)) &&
    (!f.rating || ratingScore(t) >= 5 + f.rating) &&
    f.genres.every(g => t.genres.includes(g));
}

export function CatalogDiscoveryView({titles, catalog, scope, query, error, clearError, resetSearch, open,
  favorites, bookmark, locale, preferences}: Props) {
  const en = locale === "en";
  const l = (ru: string, english: string) => en ? english : ru;
  const key = "discovery-" + scope;
  const [filters, setFilters] = useState<Filters>(() => {
    try { return { ...defaults, ...JSON.parse(sessionStorage.getItem(key) ?? "{}") }; }
    catch { return defaults; }
  });
  const [list, setList] = useState(() => localStorage.getItem("movex_layout") === "list");
  const [expanded, setExpanded] = useState(false);
  const track = useSelectionTrack(String(list), locale);
  const [closing, setClosing] = useState(false);
  const filterButton = useRef<HTMLButtonElement>(null);
  function toggleFilters() {
    setClosing(expanded && !matchMedia("(prefers-reduced-motion: reduce)").matches);
    setExpanded(!expanded);
    if (expanded) {
      filterButton.current?.focus({ preventScroll: true });
      filterButton.current?.scrollIntoView({ block: "nearest" });
    }
  }
  useEffect(() => {
    if (!closing) return;
    const timer = window.setTimeout(() => setClosing(false), 300);
    return () => window.clearTimeout(timer);
  }, [closing]);
  const [slide, setSlide] = useState(0);
  const [limit, setLimit] = useState(() => sessionStorage.getItem(key + "-scroll") ?
    Number(sessionStorage.getItem(key + "-limit")) || pageSize : pageSize);
  const local = scope !== "catalog";
  const weights = useMemo(() => {
    if (filters.sort !== 5) return null;
    const scores = new Map<string, number>();
    for (const item of preferences) for (const genre of item.genres) {
      scores.set(genre, (scores.get(genre) ?? 0) + (favorites.has(item.id) ? 2 : 1));
    }
    return Object.fromEntries(scores);
  }, [filters.sort, preferences, favorites]);
  const request = useMemo(() => local ? null : { query, filters, weights: weights ?? {} },
    [local, query, filters, weights]);
  const { page, loading, failed, retry } = useCatalogPage(catalog, request, limit);
  const lastQuery = useRef(query);
  const restoreScroll = useRef(Number(sessionStorage.getItem(key + "-scroll")) || 0);
  useLayoutEffect(() => {
    if (lastQuery.current !== query) {
      setLimit(pageSize);
      restoreScroll.current = 0;
      window.scrollTo({ top: 0 });
    }
    lastQuery.current = query;
    sessionStorage.removeItem(key + "-scroll");
  }, [key, query]);
  useLayoutEffect(() => {
    if (restoreScroll.current && (local || page)) {
      window.scrollTo({ top: restoreScroll.current, behavior: "instant" });
      restoreScroll.current = 0;
    }
  }, [local, page]);
  function showTitle(id: string) {
    sessionStorage.setItem(key + "-scroll", String(window.scrollY));
    sessionStorage.setItem(key + "-limit", String(limit));
    open(id);
  }
  const change = (patch: Partial<Filters>) => {
    const next = { ...filters, ...patch };
    setFilters(next);
    sessionStorage.setItem(key, JSON.stringify(next));
    setLimit(pageSize);
  };
  const genres = useMemo(() => {
    if (!local) return page?.genres ?? [];
    const counts = new Map<string, number>();
    const popularity = new Map<string, number>();
    for (const t of titles) {
      for (const g of t.genres) popularity.set(g, (popularity.get(g) ?? 0) + 1);
      if (!matches(t, filters)) continue;
      for (const g of t.genres) counts.set(g, (counts.get(g) ?? 0) + 1);
    }
    return [...new Set([...filters.genres, ...popularity.keys()])]
      .sort((a,b) => (popularity.get(b) ?? 0) - (popularity.get(a) ?? 0) || a.localeCompare(b))
      .map(g => [g, counts.get(g) ?? 0] as const);
  }, [titles, filters, local, page]);
  const result = useMemo(() => {
    if (!local) return page?.titles ?? [];
    const data = titles.filter(t => matches(t, filters));
    if (filters.sort === 1) data.sort((a,b) => (b.year ?? 0) - (a.year ?? 0));
    if (filters.sort === 2) data.sort((a,b) => (a.year ?? 9999) - (b.year ?? 9999));
    if (filters.sort === 3) data.sort((a,b) => a.title_ru.localeCompare(b.title_ru, "ru"));
    if (filters.sort === 4) data.sort((a,b) => (b.episodes_count ?? 0) - (a.episodes_count ?? 0));
    if (filters.sort === 6 || filters.sort === 7) {
      data.sort((a, b) => compareRatings(a, b, filters.sort === 7));
    }
    if (weights) {
      const scores = new Map(data.map(t => [t.id, t.genres.reduce((sum,g) =>
        sum + (weights[g] ?? 0), 0) / Math.sqrt(Math.max(1,t.genres.length))]));
      data.sort((a,b) => scores.get(b.id)! - scores.get(a.id)!);
    }
    return data;
  }, [titles, filters, weights, local, page]);
  const total = local ? result.length : page?.total ?? 0;
  const busy = !local && loading;
  const readError = !local && failed;
  const source = [l("Уникальные тайтлы","Unique titles"), "AniLibria", "Kodik", l("В обоих источниках","On both services")];
  const status = en ? ["All", "Airing", "Completed"] : ["Все", "Выходят", "Завершены"];
  const era = en ? ["All years", "From 2020", "2010–2019", "Before 2010"] : ["Любой год", "С 2020", "2010–2019", "До 2010"];
  const length = en ? ["Any length", "Films", "2–13 episodes", "14–26 episodes", "27+ episodes"] :
    ["Любая длина", "Фильмы", "2–13 серий", "14–26 серий", "27+ серий"];
  const rating = [l("Любой рейтинг", "Any rating"), "★ 6+", "★ 7+", "★ 8+", "★ 9+"];
  const flip = (g: string) => change({genres: filters.genres.includes(g) ?
    filters.genres.filter(v => v !== g) : [...filters.genres, g]});
  const active = Number(!!filters.rating) + Number(!!filters.source) + filters.genres.length + Number(!!filters.era) + Number(!!filters.length) + Number(!!filters.status);
  const featured = page?.featured ?? [];
  const hero = scope === "catalog" && featured.length > 0 && featured[slide % featured.length];
  const heading = scope === "favorites" ? l("Избранное","Favorites") : scope === "watched" ?
    l("История просмотра","Watch history") : query ? l("Поиск","Search") : l("Каталог","Catalog");
  const save = (item: TitleSummary) => {
    const saved = favorites.has(item.id);
    const label = saved ? l("Убрать из избранного","Remove from favorites") : l("В избранное","Save to favorites");
    return <button className="save" aria-label={label + " · " + item.title_ru}
      title={label} aria-pressed={saved} onClick={() => scope === "favorites" ? transitionView(() => bookmark(item)) : bookmark(item)}>
      <Bookmark size={17} fill={saved ? "currentColor" : "none"} />
    </button>;
  };
  const showAdvanced = expanded || closing;
  const counts = useMemo(() => {
    if (!local) return page?.counts;
    const countField = (field: "rating" | "era" | "length" | "source" | "status", size: number) =>
      Array.from({ length: size }, (_, index) => {
        const candidate = { ...filters, [field]: index };
        return titles.reduce((sum, title) => sum + Number(matches(title, candidate)), 0);
      });
    return {
      status: countField("status", status.length),
      source: showAdvanced ? countField("source", source.length) : [],
      era: showAdvanced ? countField("era", era.length) : [],
      rating: showAdvanced ? countField("rating", rating.length) : [],
      length: showAdvanced ? countField("length", length.length) : [],
    };
  }, [local, page, titles, filters, showAdvanced, status.length, source.length, era.length, length.length, rating.length]);
  const choices = (field: "rating" | "era" | "length" | "source" | "status", options: string[]) =>
    options.map((label, index) => {
      const n = counts?.[field]?.[index];
      return <button key={label} aria-pressed={filters[field] === index}
        onClick={() => change({[field]: index})}>{label} <small>{n}</small></button>;
    });
  const info = (t: TitleSummary) => [t.year, ...t.genres.slice(0,2)].filter(Boolean).join("  ·  ");
  const amount = (t: TitleSummary) => t.format === "MOVIE" ? l("Фильм","Film") :
    t.episodes_count ? t.episodes_count + l(" сер.", " ep.") : t.season;

  return <div className="discovery">
    {hero && <div className="feature-slot" inert={expanded || !!active || !!query}><section className="feature">
      {featured.map(item => <Artwork key={item.id} data-current={item === hero}
        src={item.backdrop} fallback={item.poster_url} fetchPriority={item === hero ? "high" : "low"} />)}
      <div className="feature-copy" key={hero.id}>
        <p>{l("Недавно обновлено","Recently updated")} <span>·</span> {info(hero)}</p>
        <h1>{hero.title_ru}</h1>
        <div className="line-clamp-2">{hero.synopsis}</div>
        <div className="mt-5 flex items-center gap-2">
          <button className="more" onClick={() => showTitle(hero.id)}>{l("Подробнее","Details")} <ChevronRight size={16}/></button>
          {save(hero)}
        </div>
      </div>
      {featured.length > 1 && <div className="slides">
        <button aria-label={l("Назад","Previous")} onClick={() => setSlide((slide + featured.length - 1) % featured.length)}><ChevronLeft/></button>
        {featured.map((t,i) => <button key={t.id} title={t.title_ru} aria-pressed={i === slide % featured.length}
          className="slide-dot" onClick={() => setSlide(i)} />)}
        <button aria-label={l("Дальше","Next")} onClick={() => setSlide((slide + 1) % featured.length)}><ChevronRight/></button>
      </div>}
    </section></div>}
    <div className="discover-head">
      <h2>{heading} <span key={total} aria-live="polite">{total}{busy && !page ? "…" : ""}</span></h2>
      <button ref={filterButton} className="filter-btn" aria-expanded={expanded} onClick={toggleFilters}>
        <SlidersHorizontal size={15}/>{l("Фильтры","Filters")} {active || ""}</button>
      <MenuSelect label={l("Сортировка","Sort")} value={String(filters.sort)}
        onChange={id => transitionView(() => change({sort: Number(id)}))}
        options={[scope === "catalog" && !query ? l("По обновлению","Latest") : l("По умолчанию","Default"),
          l("Сначала новые","Newest"), l("Сначала старые","Oldest"), l("По названию","Title"),
          l("Больше серий","Most episodes"), l("По моим вкусам","For you"),
          l("Рейтинг ↓","Highest rated"), l("Рейтинг ↑","Lowest rated")]
          .map((label,i) => ({ id: String(i), label, disabled: i === 5 && !preferences.length }))} />
      <div ref={track} className="selection-track layouts">
        {[LayoutGrid,List].map((Icon,i) => <button key={i} aria-label={i ? l("Список","List") : l("Сетка","Grid")}
          aria-pressed={Number(list) === i} onClick={() => {
            if (list !== !!i) transitionView(() => setList(!!i));
            localStorage.setItem("movex_layout", i ? "list" : "grid");
          }}>
          <Icon size={16}/></button>)}
      </div>
    </div>
    <div className="facets">
      {choices("status", status)}
      {!expanded && !!filters.source && <button aria-pressed="true" onClick={() => change({source:0})}>{source[filters.source]}<X size={12}/></button>}
      {!expanded && !active && genres.slice(0,4).map(([g,n]) =>
        <button key={g} onClick={() => flip(g)}>{g}<small>{n}</small></button>)}
      {!expanded && (["era","length","rating"] as const).map(field => !!filters[field] &&
        <button key={field} aria-pressed="true" onClick={() => change({[field]:0})}>
          {(field === "era" ? era : field === "rating" ? rating : length)[filters[field]]}<X size={12}/></button>)}
      {!expanded && filters.genres.map(g => <button key={g} aria-pressed="true" onClick={() => flip(g)}>{g}<X size={12}/></button>)}
      {!!active && <button className="clear" onClick={() => change(defaults)}>{l("Сбросить","Reset")}</button>}
    </div>
    {filters.sort === 5 && <p className="text-sm text-white/60 mt-3">{l("Сначала похожие по жанрам на избранное и историю просмотра","Based on genres in your favorites and watch history")}</p>}
    <div className="filter-slot" inert={!expanded}><div>
      {showAdvanced && <section className="filter-sheet">
        <div className="facets">{choices("source",source)}</div>
        <p className="source-note">{l("Если тайтл есть на обеих площадках, он входит в оба счётчика. В каталоге он учитывается один раз.", "Each title counts once in the total. Shared titles count toward both services.")}</p>
        <div className="facets">{choices("rating",rating)}</div>
        <div className="facets">{choices("era",era)}</div>
        <div className="facets">{choices("length",length)}</div>
        <h3>{l("Жанры","Genres")} <small>{l("Совпадение по всем выбранным","Match all selected")}</small></h3>
        <GenreSearch genres={genres} selected={filters.genres} flip={flip} en={en} />
        <button className="more mt-4" onClick={toggleFilters}>{l("Показать","Show")} · {total}</button>
      </section>}
    </div></div>
    {!local && <CatalogNotice catalog={catalog} locale={locale} />}
    {error && <div role="alert" className="catalog-note">{error} <button onClick={clearError}>{l("Закрыть","Dismiss")}</button></div>}
    {readError && catalog.status?.revision != null && <div role="alert" className="catalog-note">
      {l("Не удалось прочитать локальный каталог.","Can't read the local catalog.")}
      <button onClick={retry}>{l("Повторить","Retry")}</button>
    </div>}
    {!result.length && !error && !readError && (local || catalog.status?.revision != null) && <div className="catalog-note">{busy ? l("Загружаем каталог…","Loading…") :
      active || query ? l("По этим условиям ничего нет","No matches") : scope === "favorites" ?
      l("Нажмите на закладку у тайтла, чтобы сохранить его здесь.","Bookmark a title to save it here.") :
      scope === "watched" ? l("Здесь появятся начатые тайтлы.","Start watching to build your history.") :
      l("В каталоге пока нет тайтлов.","The catalog is empty.")}
      {query && <button onClick={resetSearch}>{l("Сбросить поиск","Clear search")}</button>}</div>}
    <div className={list ? "library rows" : "library"}>
      {result.slice(0,limit).map(t => <article key={t.id}>
        <button className="title-link" onClick={() => showTitle(t.id)}>
          <div className="art">
            <Artwork loading="lazy" src={t.poster_url} fallback={t.backdrop} />
            <TitleRatings item={t} compact />
            {amount(t) && <span>{amount(t)}</span>}
          </div>
          <div className="caption">
            <h3 title={t.title_ru}>{t.title_ru}</h3>
            <p>{info(t)}</p>
            {list && <p>{[t.provider === "kodik" ? "Kodik" : t.kodik_id ? "AniLibria + Kodik" : "AniLibria", t.status, amount(t)].filter(Boolean).join(" · ")}</p>}
          </div>
        </button>
        {save(t)}
      </article>)}
    </div>
    {total > limit && <button disabled={busy || readError} className="more mx-auto mt-8" onClick={() => setLimit(limit + pageSize)}>
      {l("Показать ещё","Show more")} · {total - limit}</button>}
  </div>;
}

function normalizeGenre(value: string) {
  return value.trim().toLowerCase().replaceAll("ё", "е");
}

function GenreSearch({ genres, selected, flip, en }: {
  genres: (readonly [string, number])[];
  selected: string[];
  flip: (genre: string) => void;
  en: boolean;
}) {
  const [genreQuery, setGenreQuery] = useState("");
  const needle = normalizeGenre(genreQuery);
  const visibleGenres = genres.filter(([g]) => normalizeGenre(g).includes(needle));
  const placeholder = en ? "Search genres" : "Найти жанр";
  return <>
    <input className="genre-search" type="search" value={genreQuery}
      aria-label={placeholder} placeholder={placeholder}
      onChange={e => setGenreQuery(e.target.value)} />
    {!visibleGenres.length && <p className="source-note" role="status">{en ? "No genres found" : "Жанры не найдены"}</p>}
    <div className="facets genre-grid" key={needle}>
      {visibleGenres.map(([g, n]) => <button key={g} aria-pressed={selected.includes(g)}
        disabled={!n && !selected.includes(g)} onClick={() => flip(g)}>
        <Check size={13} aria-hidden="true"/>{g} <small>{n}</small>
      </button>)}
    </div>
  </>;
}
