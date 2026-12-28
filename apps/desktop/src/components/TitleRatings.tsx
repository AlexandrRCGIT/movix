import { Star } from "lucide-react";
import { titleRatings } from "../ratings";
import type { TitleSummary } from "../types";

const names: Record<string, string> = {
  shikimori: "Shikimori", kinopoisk: "Кинопоиск", imdb: "IMDb", mydramalist: "MyDramaList",
};

export function TitleRatings({ item, compact = false }: { item: TitleSummary; compact?: boolean }) {
  const ratings = titleRatings(item);
  if (!ratings.length) return null;
  return <div className={compact ? "poster-rating" : "title-ratings"}>
    {(compact ? ratings.slice(0, 1) : ratings).map(({ source, score }) => {
      const label = names[source] ?? source;
      const text = label + " · " + Number(score);
      return <strong key={source} title={text} aria-label={text}>
        <Star size={compact ? 13 : 16} fill="currentColor" aria-hidden="true" />
        {Number(score)}
        {!compact && <small>{label}</small>}
      </strong>;
    })}
  </div>;
}
