import assert from "node:assert/strict";
import test from "node:test";
import { playerOrigin, episodePath, embedUrl, kodikPlayerUrl } from "../src/kodikUrl.ts";

test("a fresh player origin replaces the old host and keeps the episode path", () => {
  const path = episodePath("//old.example/seria/1/abc/720p?x=1#test");
  const origin = playerOrigin("//new.example/serial/123");
  assert.equal(path, "/seria/1/abc/720p?x=1#test");
  assert.equal(embedUrl(origin, path), "https://new.example/seria/1/abc/720p?x=1#test");
  const frame = new URL(kodikPlayerUrl(embedUrl(origin, path), 42));
  assert.equal(frame.origin, origin);
  assert.equal(frame.searchParams.get("start_from"), "42");
  assert.equal(frame.searchParams.get("x"), "1");
});

test("paths cannot override the configured host", () => {
  for (const bad of ["//evil.example/seria/x", "/invalid", "javascript:alert(1)", "/seria/../bad"]) {
    assert.equal(embedUrl("https://player.example", bad), null);
  }
  for (const bad of ["https://user:a@example.com", "https://127.0.0.1", "file:///tmp/file", "https://tauri.localhost"]) {
    assert.equal(playerOrigin(bad), null);
  }
});

test("rejects encoded traversal, credentials and path separators", () => {
  for (const path of ["/seria/a/../b", "/seria/%2e%2e/b", "/video/%252fhost", "/serial/path%5cname", "//a:b@host.example/video/id"]) {
    assert.equal(episodePath(path), null);
  }
});
