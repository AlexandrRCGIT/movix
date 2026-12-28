import test from "node:test";
import assert from "node:assert/strict";
import { compact, clearHistory, progressPatch, resumeAt } from "../src/profileData.ts";

const episode = { season: "2", label: "3", number: 3, stream_url: "private" };
const patch = (position, duration = 100) => progressPatch(episode, "kodik", "voice", "r", position, duration);

test("per-episode progress honors rewinds, seasons and the 90% boundary", () => {
  const r = patch(89);
  assert.equal(resumeAt(r, episode), 89);
  assert.equal(resumeAt(r, { ...episode, season: "1" }), 0);
  assert.equal(resumeAt(patch(90), episode), 0);
  assert.equal(resumeAt(patch(7, 0), episode), 7);
  assert.equal(resumeAt({ progress: { episode: 3, season: 2, position_sec: 50 } }, episode), 50);
  assert.equal(resumeAt({ ...r, progress: { episode: "4" } }, episode), 89);
  assert.equal(JSON.stringify(r).includes("private"), false);
});

test("clearing history preserves lists and removes every episode", () => {
  const r = { ...patch(15), status: "planned", favorite: true, "episode:1:1": {} };
  assert.deepEqual(clearHistory(r), { "episode:2:3": null, "episode:1:1": null, watched: null, progress: null });
  assert.equal(JSON.stringify(compact({ poster_url: "private", backdrop: "private" })).includes("private"), false);
});
