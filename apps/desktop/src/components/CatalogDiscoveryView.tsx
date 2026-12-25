import { useMemo, useState } from "react";
import {
  Bookmark,
  ChevronRight,
  Film,
  LayoutGrid,
  List,
  Play,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { cachedImageUrl } from "../imageCache";
import type { TitleSummary } from "../types";

type StatusFilter = "all" | "ongoing" | "completed";
type YearFilter = "all" | "2025-2026" | "2023-2024" | "2020-2022" | "classic";
type SortOption = "default" | "year_desc" | "year_asc" | "title_asc" | "episodes_desc";
type ViewMode = "grid" | "list";

interface CatalogDiscoveryViewProps {
  titles: TitleSummary[];
  loading: boolean;
  error: string | null;
  searchQuery: string;
  onResetSearch: () => void;
  onOpenTitle: (id: string) => void;
  favorites: Set<string>;
  onToggleFavorite: (id: string) => void;
  onOpenWatched: () => void;
  labels: {
    episodes: string;
    loading: string;
    error: string;
    noResults: string;
    resetSearch: string;
  };
}

function matchesStatus(item: TitleSummary, filter: StatusFilter): boolean {
  if (filter === "all") return true;
  const s = (item.status ?? "").toLowerCase();
  if (filter === "ongoing") {
    return s.includes("онгоинг") || s.includes("в работе") || s.includes("ongoing") || s.includes("airing");
  }
  return s.includes("завершен") || s.includes("завершён") || s.includes("completed") || s.includes("finished");
}

function matchesYear(item: TitleSummary, filter: YearFilter): boolean {
  if (filter === "all") return true;
  const y = item.year;
  if (!y) return false;
  switch (filter) {
    case "2025-2026":
      return y >= 2025 && y <= 2026;
    case "2023-2024":
      return y >= 2023 && y <= 2024;
    case "2020-2022":
      return y >= 2020 && y <= 2022;
    case "classic":
      return y < 2020;
  }
}

const YEAR_LABELS: Record<YearFilter, string> = {
  all: "Любой год",
  "2025-2026": "2025–2026",
  "2023-2024": "2023–2024",
  "2020-2022": "2020–2022",
  classic: "До 2020",
};

const STATUS_LABELS: Record<StatusFilter, string> = {
  all: "Все",
  ongoing: "Онгоинги",
  completed: "Завершённые",
};

export function CatalogDiscoveryView({
  titles,
  loading,
  error,
  searchQuery,
  onResetSearch,
  onOpenTitle,
  favorites,
  onToggleFavorite,
  onOpenWatched,
  labels,
}: CatalogDiscoveryViewProps) {
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all");
  const [genreFilter, setGenreFilter] = useState<string>("all");
  const [yearFilter, setYearFilter] = useState<YearFilter>("all");
  const [sortBy, setSortBy] = useState<SortOption>("default");
  const [viewMode, setViewMode] = useState<ViewMode>("grid");

  const availableGenres = useMemo(() => {
    const set = new Set<string>();
    for (const item of titles) {
      for (const g of item.genres) {
        if (g.trim()) set.add(g.trim());
      }
    }
    return Array.from(set).sort((a, b) => a.localeCompare(b, "ru"));
  }, [titles]);

  const filteredTitles = useMemo(() => {
    const list = titles.filter((item) => {
      if (!matchesStatus(item, statusFilter)) return false;
      if (genreFilter !== "all" && !item.genres.includes(genreFilter)) return false;
      if (!matchesYear(item, yearFilter)) return false;
      return true;
    });

    if (sortBy === "default") return list;

    return [...list].sort((a, b) => {
      switch (sortBy) {
        case "year_desc":
          return (b.year ?? 0) - (a.year ?? 0);
        case "year_asc":
          return (a.year ?? 9999) - (b.year ?? 9999);
        case "title_asc":
          return a.title_ru.localeCompare(b.title_ru, "ru");
        case "episodes_desc":
          return (b.episodes_count ?? 0) - (a.episodes_count ?? 0);
      }
    });
  }, [titles, statusFilter, genreFilter, yearFilter, sortBy]);

  const hasActiveFilters =
    statusFilter !== "all" ||
    genreFilter !== "all" ||
    yearFilter !== "all" ||
    Boolean(searchQuery.trim());

  const resetAllFilters = () => {
    setStatusFilter("all");
    setGenreFilter("all");
    setYearFilter("all");
    setSortBy("default");
    if (searchQuery.trim()) {
      onResetSearch();
    }
  };

  const spotlightTitles = useMemo(
    () => (searchQuery.trim() ? [] : titles.slice(0, 3)),
    [titles, searchQuery],
  );

  return (
    <div className="max-w-7xl w-full mx-auto px-6 py-6 space-y-8">
      {/* Spotlight Strip (Apple TV+ Up Next Layout) */}
      {!loading && !error && spotlightTitles.length > 0 && (
        <section aria-labelledby="spotlight-heading" className="space-y-3">
          <div className="flex items-center justify-between gap-3">
            <div className="flex items-baseline gap-3">
              <h1
                id="spotlight-heading"
                className="font-headline text-[20px] leading-[26px] font-bold tracking-[-0.2px] text-dark-on-surface"
              >
                Недавние обновления
              </h1>
              <span className="text-[12px] text-dark-on-surface-variant tabular-nums">
                {spotlightTitles.length} свежих релиза
              </span>
            </div>
            <button
              type="button"
              onClick={onOpenWatched}
              className="inline-flex items-center gap-1 text-[12px] font-semibold text-dark-tertiary hover:underline cursor-pointer"
            >
              <span>Вся история</span>
              <ChevronRight className="h-3.5 w-3.5" />
            </button>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-3 gap-6 items-start">
            {spotlightTitles.map((item) => (
              <article
                key={`spot-${item.id}`}
                onClick={() => onOpenTitle(item.id)}
                className="group cursor-pointer space-y-2"
              >
                <div className="relative aspect-video w-full rounded-xl bg-dark-surface-container-low overflow-hidden ring-1 ring-dark-outline-variant/60 group-hover:ring-dark-primary/50 transition-all duration-150">
                  {item.poster_url ? (
                    <img
                      src={cachedImageUrl(item.poster_url) ?? undefined}
                      alt={item.title_ru}
                      className="w-full h-full object-cover group-hover:scale-[1.03] transition-transform duration-200"
                    />
                  ) : (
                    <div className="w-full h-full flex items-center justify-center text-dark-on-surface-variant">
                      <Film className="h-8 w-8" />
                    </div>
                  )}
                  <div className="absolute inset-0 bg-gradient-to-t from-dark-surface/75 via-dark-surface/20 to-transparent flex items-center justify-center">
                    <span className="w-10 h-10 rounded-full bg-dark-primary/95 text-dark-on-primary flex items-center justify-center shadow-lg group-hover:scale-105 transition-transform">
                      <Play className="h-4 w-4 fill-current ml-0.5" />
                    </span>
                  </div>
                  {item.episodes_count && (
                    <span className="absolute bottom-2.5 right-2.5 px-2 py-0.5 rounded-lg bg-dark-surface/80 backdrop-blur-md text-dark-on-surface font-mono text-[12px] font-medium tabular-nums">
                      {item.episodes_count} {labels.episodes}
                    </span>
                  )}
                </div>
                <div className="px-1">
                  <p className="text-[14px] leading-[20px] font-semibold text-dark-on-surface group-hover:text-dark-primary truncate transition-colors">
                    {item.title_ru}
                  </p>
                  <p className="text-[12px] leading-[16px] text-dark-on-surface-variant truncate">
                    {[
                      item.year,
                      item.season,
                      item.genres.slice(0, 2).join(", "),
                    ]
                      .filter(Boolean)
                      .join(" • ") || "Аниме"}
                  </p>
                </div>
              </article>
            ))}
          </div>
        </section>
      )}

      {/* Catalog Controls: Filter Chips, Facet Dropdowns, Sort & View Mode */}
      <section aria-labelledby="catalog-heading" className="space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3 pb-3 border-b border-dark-outline-variant/60">
          <div className="flex flex-wrap items-center gap-4">
            <h2
              id="catalog-heading"
              className="font-headline text-[24px] leading-[30px] font-bold tracking-[-0.3px] text-dark-on-surface"
            >
              Каталог тайтлов
            </h2>

            {/* Apple Pill Filter Chips */}
            <div className="flex items-center gap-1.5" role="group" aria-label="Статус">
              {(["all", "ongoing", "completed"] as StatusFilter[]).map((key) => {
                const active = statusFilter === key;
                return (
                  <button
                    key={key}
                    type="button"
                    aria-pressed={active}
                    onClick={() => setStatusFilter(key)}
                    className={`inline-flex items-center px-3 py-1 rounded-full text-[12px] font-semibold transition-colors duration-120 cursor-pointer ${
                      active
                        ? "bg-dark-primary text-dark-on-primary"
                        : "bg-dark-surface-container-low border border-dark-outline-variant/60 text-dark-on-surface hover:bg-dark-surface-container"
                    }`}
                  >
                    {STATUS_LABELS[key]}
                  </button>
                );
              })}
            </div>
          </div>

          {/* Right Controls: Facets, Sort & View Toggle */}
          <div className="flex flex-wrap items-center gap-2">
            <select
              aria-label="Фильтр по жанру"
              value={genreFilter}
              onChange={(e) => setGenreFilter(e.target.value)}
              className="rounded-lg bg-dark-surface-container-low border border-dark-outline-variant/60 text-[13px] text-dark-on-surface px-3 py-1.5 focus:outline-none focus:border-dark-tertiary cursor-pointer"
            >
              <option value="all" className="bg-dark-surface-container-low">
                Все жанры
              </option>
              {availableGenres.map((genre) => (
                <option
                  key={genre}
                  value={genre}
                  className="bg-dark-surface-container-low"
                >
                  {genre}
                </option>
              ))}
            </select>

            <select
              aria-label="Фильтр по году"
              value={yearFilter}
              onChange={(e) => setYearFilter(e.target.value as YearFilter)}
              className="rounded-lg bg-dark-surface-container-low border border-dark-outline-variant/60 text-[13px] text-dark-on-surface px-3 py-1.5 focus:outline-none focus:border-dark-tertiary cursor-pointer"
            >
              {(Object.keys(YEAR_LABELS) as YearFilter[]).map((key) => (
                <option
                  key={key}
                  value={key}
                  className="bg-dark-surface-container-low"
                >
                  {YEAR_LABELS[key]}
                </option>
              ))}
            </select>

            <div className="hidden sm:block h-5 w-px bg-dark-outline-variant/60 mx-0.5" aria-hidden="true" />

            <div className="flex items-center gap-1.5">
              <SlidersHorizontal className="h-3.5 w-3.5 text-dark-on-surface-variant" />
              <select
                aria-label="Сортировка"
                value={sortBy}
                onChange={(e) => setSortBy(e.target.value as SortOption)}
                className="rounded-lg bg-dark-surface-container-low border border-dark-outline-variant/60 text-[13px] text-dark-on-surface px-3 py-1.5 focus:outline-none focus:border-dark-tertiary cursor-pointer"
              >
                <option value="default" className="bg-dark-surface-container-low">
                  По умолчанию
                </option>
                <option value="year_desc" className="bg-dark-surface-container-low">
                  Сначала новые
                </option>
                <option value="year_asc" className="bg-dark-surface-container-low">
                  Сначала старые
                </option>
                <option value="episodes_desc" className="bg-dark-surface-container-low">
                  По числу серий
                </option>
                <option value="title_asc" className="bg-dark-surface-container-low">
                  По алфавиту
                </option>
              </select>
            </div>

            <div className="inline-flex items-center rounded-lg bg-dark-surface-container-low border border-dark-outline-variant/60 p-0.5">
              <button
                type="button"
                aria-label="Сетка постеров"
                aria-pressed={viewMode === "grid"}
                onClick={() => setViewMode("grid")}
                className={`p-1.5 rounded-md transition-colors cursor-pointer ${
                  viewMode === "grid"
                    ? "bg-dark-surface-container-high text-dark-on-surface"
                    : "text-dark-on-surface-variant hover:text-dark-on-surface"
                }`}
              >
                <LayoutGrid className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                aria-label="Компактный список"
                aria-pressed={viewMode === "list"}
                onClick={() => setViewMode("list")}
                className={`p-1.5 rounded-md transition-colors cursor-pointer ${
                  viewMode === "list"
                    ? "bg-dark-surface-container-high text-dark-on-surface"
                    : "text-dark-on-surface-variant hover:text-dark-on-surface"
                }`}
              >
                <List className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
        </div>

        {/* Active Filter Tags Row */}
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-2">
            {hasActiveFilters ? (
              <>
                <span className="text-[12px] font-semibold text-dark-on-surface-variant">
                  Активные фильтры:
                </span>
                {searchQuery.trim() && (
                  <FilterChip
                    label={`Поиск: «${searchQuery.trim()}»`}
                    onRemove={onResetSearch}
                  />
                )}
                {statusFilter !== "all" && (
                  <FilterChip
                    label={`Статус: ${STATUS_LABELS[statusFilter]}`}
                    onRemove={() => setStatusFilter("all")}
                    tone="secondary"
                  />
                )}
                {genreFilter !== "all" && (
                  <FilterChip
                    label={genreFilter}
                    onRemove={() => setGenreFilter("all")}
                  />
                )}
                {yearFilter !== "all" && (
                  <FilterChip
                    label={YEAR_LABELS[yearFilter]}
                    onRemove={() => setYearFilter("all")}
                  />
                )}
                <button
                  type="button"
                  onClick={resetAllFilters}
                  className="text-[12px] font-semibold text-dark-tertiary hover:underline px-1.5 cursor-pointer"
                >
                  Сбросить все
                </button>
              </>
            ) : (
              <span className="text-[12px] text-dark-on-surface-variant">
                Показан весь каталог
              </span>
            )}
          </div>
          <span className="font-mono text-[12px] font-medium text-dark-on-surface-variant tabular-nums">
            Найдено: {filteredTitles.length}
          </span>
        </div>

        {/* Content States */}
        {loading ? (
          <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 gap-6">
            {Array.from({ length: 10 }).map((_, idx) => (
              <div key={idx} className="space-y-2 animate-pulse">
                <div className="aspect-[2/3] w-full rounded-xl bg-dark-surface-container-low border border-dark-outline-variant/40" />
                <div className="h-3.5 w-3/4 rounded bg-dark-surface-container-low" />
                <div className="h-3 w-1/2 rounded bg-dark-surface-container-low" />
              </div>
            ))}
          </div>
        ) : error ? (
          <div className="rounded-xl bg-dark-error-container/50 border border-dark-error/30 p-5 space-y-3">
            <p className="text-[13px] text-dark-error">
              {labels.error}: {error}
            </p>
            {searchQuery.trim() && (
              <button
                type="button"
                onClick={onResetSearch}
                className="px-4 py-1.5 rounded-full bg-dark-surface-container hover:bg-dark-surface-container-high text-[12px] font-semibold text-dark-on-surface transition-colors cursor-pointer"
              >
                {labels.resetSearch}
              </button>
            )}
          </div>
        ) : filteredTitles.length === 0 ? (
          <div className="flex flex-col items-center justify-center py-20 gap-4 text-center rounded-xl bg-dark-surface-container-low/40 border border-dark-outline-variant/50">
            <p className="text-[13px] text-dark-on-surface-variant">
              {labels.noResults}
              {searchQuery.trim() ? `: «${searchQuery.trim()}»` : ""}
            </p>
            {hasActiveFilters && (
              <button
                type="button"
                onClick={resetAllFilters}
                className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-full bg-dark-primary text-dark-on-primary text-[12px] font-semibold hover:opacity-90 transition cursor-pointer"
              >
                <X className="h-3.5 w-3.5" />
                Сбросить фильтры
              </button>
            )}
          </div>
        ) : viewMode === "grid" ? (
          /* Borderless 5-Column Apple TV+ Poster Grid */
          <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 gap-x-6 gap-y-6 items-start">
            {filteredTitles.map((item) => {
              const isFav = favorites.has(item.id);
              return (
                <article
                  key={item.id}
                  onClick={() => onOpenTitle(item.id)}
                  className="group flex flex-col cursor-pointer focus-visible:outline-none"
                >
                  <div className="relative aspect-[2/3] w-full rounded-xl bg-dark-surface-container-low overflow-hidden ring-1 ring-dark-outline-variant/60 group-hover:ring-dark-primary/60 mb-2 transition-all duration-120">
                    {item.poster_url ? (
                      <img
                        src={cachedImageUrl(item.poster_url) ?? undefined}
                        alt={item.title_ru}
                        loading="lazy"
                        className="w-full h-full object-cover group-hover:scale-[1.03] transition-transform duration-220"
                      />
                    ) : (
                      <div className="w-full h-full flex items-center justify-center text-dark-on-surface-variant">
                        <Film className="h-8 w-8" />
                      </div>
                    )}

                    {item.episodes_count && (
                      <span className="absolute top-2.5 left-2.5 px-2 py-0.5 rounded-lg bg-dark-surface/80 backdrop-blur-md text-dark-on-surface font-mono text-[11px] font-medium tabular-nums">
                        {item.episodes_count} сер.
                      </span>
                    )}

                    <button
                      type="button"
                      aria-label={
                        isFav ? "Убрать из избранного" : "Добавить в избранное"
                      }
                      onClick={(e) => {
                        e.stopPropagation();
                        onToggleFavorite(item.id);
                      }}
                      className={`absolute top-2.5 right-2.5 w-7 h-7 rounded-full bg-dark-surface/80 backdrop-blur-md flex items-center justify-center transition-colors cursor-pointer ${
                        isFav
                          ? "text-dark-tertiary"
                          : "text-dark-on-surface-variant hover:text-dark-on-surface"
                      }`}
                    >
                      <Bookmark
                        className={`h-3.5 w-3.5 ${isFav ? "fill-current" : ""}`}
                      />
                    </button>
                  </div>

                  <header className="space-y-1 px-1">
                    <h3 className="text-[14px] leading-[20px] font-semibold text-dark-on-surface group-hover:text-dark-primary transition-colors line-clamp-2">
                      {item.title_ru}
                    </h3>
                    <p className="text-[12px] leading-[16px] text-dark-on-surface-variant tabular-nums truncate">
                      {[
                        item.year,
                        item.season,
                        item.genres[0],
                      ]
                        .filter(Boolean)
                        .join(" • ") || "Аниме"}
                    </p>
                  </header>
                </article>
              );
            })}
          </div>
        ) : (
          /* Compact List View */
          <div className="divide-y divide-dark-outline-variant/50 rounded-xl bg-dark-surface-container-low/50 border border-dark-outline-variant/60 overflow-hidden">
            {filteredTitles.map((item) => {
              const isFav = favorites.has(item.id);
              return (
                <div
                  key={item.id}
                  onClick={() => onOpenTitle(item.id)}
                  className="group flex items-center gap-4 px-4 py-3 hover:bg-dark-surface-container/60 transition-colors cursor-pointer"
                >
                  <div className="w-11 h-16 shrink-0 rounded-lg overflow-hidden bg-dark-surface-container ring-1 ring-dark-outline-variant/60">
                    {item.poster_url ? (
                      <img
                        src={cachedImageUrl(item.poster_url) ?? undefined}
                        alt={item.title_ru}
                        loading="lazy"
                        className="w-full h-full object-cover"
                      />
                    ) : (
                      <div className="w-full h-full flex items-center justify-center text-dark-on-surface-variant">
                        <Film className="h-4 w-4" />
                      </div>
                    )}
                  </div>

                  <div className="flex-1 min-w-0">
                    <p className="text-[14px] font-semibold text-dark-on-surface group-hover:text-dark-primary truncate transition-colors">
                      {item.title_ru}
                    </p>
                    <p className="text-[12px] text-dark-on-surface-variant truncate mt-0.5">
                      {[
                        item.title_en,
                        item.genres.slice(0, 3).join(", "),
                      ]
                        .filter(Boolean)
                        .join(" • ")}
                    </p>
                  </div>

                  <div className="hidden sm:flex items-center gap-4 shrink-0 text-[12px] font-mono text-dark-on-surface-variant tabular-nums">
                    {item.year && <span>{item.year}</span>}
                    {item.episodes_count && (
                      <span>{item.episodes_count} сер.</span>
                    )}
                  </div>

                  <button
                    type="button"
                    aria-label={
                      isFav ? "Убрать из избранного" : "Добавить в избранное"
                    }
                    onClick={(e) => {
                      e.stopPropagation();
                      onToggleFavorite(item.id);
                    }}
                    className={`w-8 h-8 rounded-full flex items-center justify-center transition-colors cursor-pointer ${
                      isFav
                        ? "text-dark-tertiary bg-dark-tertiary/10"
                        : "text-dark-on-surface-variant hover:text-dark-on-surface hover:bg-dark-surface-container-high"
                    }`}
                  >
                    <Bookmark
                      className={`h-4 w-4 ${isFav ? "fill-current" : ""}`}
                    />
                  </button>
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
}

function FilterChip({
  label,
  onRemove,
  tone = "neutral",
}: {
  label: string;
  onRemove: () => void;
  tone?: "neutral" | "secondary";
}) {
  return (
    <span
      className={`inline-flex items-center gap-1 pl-3 pr-1 py-1 rounded-full text-[12px] font-semibold border ${
        tone === "secondary"
          ? "bg-dark-secondary-container text-dark-on-secondary-container border-dark-secondary/20"
          : "bg-dark-surface-container text-dark-on-surface border-dark-outline-variant/60"
      }`}
    >
      <span>{label}</span>
      <button
        type="button"
        onClick={onRemove}
        aria-label={`Убрать фильтр ${label}`}
        className="inline-flex items-center justify-center w-5 h-5 rounded-full hover:bg-dark-surface-container-high transition-colors cursor-pointer"
      >
        <X className="h-3 w-3" />
      </button>
    </span>
  );
}
