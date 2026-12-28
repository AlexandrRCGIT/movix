import test from "node:test";
import assert from "node:assert/strict";
import { localCard, sameEpisode } from "../src/catalogCard.ts";

const player = path => ({ origin_key: "kodik_player", path });
const season = label => ({
  label, available: true, episodes: [
    { id: "x", label: "1", available: true, player: player("/seria/1/key"), opening: { start: 5, stop: 10 } },
    { id: "y", label: "2", available: false, player: player("/seria/2/key") },
  ],
});
const sample = {
  title_id: "mx:17", id: "legacy", title_ru: "Север", genres: [], poster: "a".repeat(64),
  episodes_count: 12, available_episodes: 2,
  sources: [
    { provider: "kodik", material_id: "serial-184", available: true, seasons: [season("2"), season("1")] },
    { provider: "anilibria", material_id: "614", available: true, seasons: [season("1")] },
  ],
};

test("offline cards use local metadata, stable IDs and exact season matching", () => {
  const { details, episodes, voices } = localCard(sample, "http://localhost:8080/");
  assert.equal(details.summary.id, "mx:17");
  assert.equal(details.summary.episodes_count, 2);
  assert.equal(details.release_id, "614");
  assert.equal(details.summary.poster_url, "http://localhost:8080/api/v1/media/" + sample.poster + "/480");
  assert.equal(episodes[0].skips.opening_end, 10);
  assert.equal(episodes[0].kodik_path, undefined);
  const items = voices[0].episodes;
  assert.equal(items.length, 2);
  assert.equal(items[0].kodik_path, "/seria/1/key");
  assert.equal(items[0].kodik_origin, undefined);
  assert.ok(sameEpisode(items[0], episodes[0]));
  assert.ok(!sameEpisode(items[1], episodes[0]));
});

test("movies can play directly, unavailable serials and invalid paths do not fabricate episodes", () => {
  for (const [path, count] of [["/video/1/key", 1], ["/serial/2/key", 0], ["//other.example/video/1", 0]]) {
    const source = { provider: "kodik", material_id: "1", available: true, player: player(path) };
    assert.equal(localCard({ ...sample, sources: [source] }, "http://localhost").voices[0].episodes.length, count);
  }
});
