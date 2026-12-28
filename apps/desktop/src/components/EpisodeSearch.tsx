import { Search } from "lucide-react";
import type { Episode } from "../types";

function normalize(value: string) {
  return value.trim().toLowerCase().replaceAll("ё", "е");
}

export function searchEpisodes(episodes: Episode[], query: string) {
  const text = normalize(query);
  if (!text) return episodes;
  const number = text.match(/^(?:(?:серия|episode)\s*)?#?0*(\d+)$/);
  return episodes.filter(ep => number ? ep.number === Number(number[1]) :
    normalize([ep.label, ep.name].join(" ")).includes(text));
}

export function EpisodeSearch({ query, setQuery, en, empty, onEnter }: {
  query: string;
  setQuery: (value: string) => void;
  en: boolean;
  empty: boolean;
  onEnter?: () => void;
}) {
  const label = en ? "Episode number or title" : "Номер или название серии";
  return <>
    <label className="episode-search">
      <Search size={15} />
      <input type="search" placeholder={label} aria-label={label} value={query}
        onChange={e => setQuery(e.target.value)}
        onKeyDown={e => {
          if (e.key === "Escape" && query) {
            e.preventDefault();
            e.stopPropagation();
            setQuery("");
          }
          if (e.key === "Enter" && !e.nativeEvent.isComposing && !empty) {
            e.preventDefault();
            onEnter?.();
          }
        }}/>
    </label>
    {empty && <p role="status" className="text-sm py-2 text-white/60">{en ? "No episodes found" : "Серии не найдены"}</p>}
  </>;
}
