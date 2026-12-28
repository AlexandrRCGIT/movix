import type { Rating, TitleSummary } from "./types";

function valid(rating: Rating) {
  const score = Number(rating.score);
  return (typeof rating.score === "number" || typeof rating.score === "string") && score > 0 && score <= 10;
}

export function titleRatings(title: TitleSummary) {
  return title.ratings?.filter(valid) ?? [];
}

// Keep the provider order and thresholds in sync with catalog_store.
export function ratingScore(title: TitleSummary) {
  return Number(title.ratings?.find(valid)?.score) || 0;
}

export function compareRatings(a: TitleSummary, b: TitleSummary, ascending: boolean) {
  const left = ratingScore(a);
  const right = ratingScore(b);
  return ascending && left && right ? left - right : right - left;
}
