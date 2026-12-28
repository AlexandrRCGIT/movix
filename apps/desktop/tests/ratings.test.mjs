import test from "node:test";
import assert from "node:assert/strict";
import { localCard } from "../src/catalogCard.ts";
import { compareRatings, ratingScore, titleRatings } from "../src/ratings.ts";

test("the first valid provider score drives the card and both sort orders", () => {
  const ratings = [
    { source: "shikimori", score: 0 },
    { source: "kinopoisk", score: "7.7" },
    { source: "imdb", score: 8 },
  ];
  const { details } = localCard({ sources: [], ratings }, "");
  assert.deepEqual(details.metadata, []);
  assert.deepEqual(titleRatings(details.summary), ratings.slice(1));
  assert.equal(ratingScore(details.summary), 7.7);
  const items = [{}, details.summary, { ratings: [{ source: "imdb", score: 9 }] }];
  assert.deepEqual(items.sort((a,b) => compareRatings(a,b,false)).map(ratingScore), [9,7.7,0]);
  assert.deepEqual(items.sort((a,b) => compareRatings(a,b,true)).map(ratingScore), [7.7,9,0]);
});
