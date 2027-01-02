// Synthetic 1080p30/AAC fixture for renderer, decoder and playback acceptance.
// Uses FFmpeg only to generate QA assets, never for the application's own playback.
// Start after . ./tools/player/prepare-engine.ps1:
//   node tools/player/qa-fixture.mjs [--regenerate]
// HTTP: 127.0.0.1:17862/qa-1080p.mp4 or /qa-1080p.m3u8
// Let QA_FIXTURE_SECONDS=90 and QA_FIXTURE_PORT=17863 use a separate longer fixture.
// This remuxes the generated 60s fixture without re-encoding when available.
import { execFileSync } from "node:child_process";
import { createReadStream, existsSync, mkdirSync, readFileSync, statSync, writeFileSync, unlinkSync } from "node:fs";
import { createHash } from "node:crypto";
import { createServer } from "node:http";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const duration = Number(process.env.QA_FIXTURE_SECONDS ?? 60);
if (!Number.isInteger(duration) || duration < 12 || duration > 300 || duration % 2 !== 0) {
  throw new Error("QA_FIXTURE_SECONDS must be an even integer from 12 to 300");
}
const baseDir = fileURLToPath(new URL("../../target/qa-fixture-v1/", import.meta.url));
const dir = duration === 60 ? baseDir : fileURLToPath(new URL("../../target/qa-fixture-v1-" + duration + "s/", import.meta.url));
const port = Number(process.env.QA_FIXTURE_PORT ?? (duration === 60 ? 17862 : 17863));
if (!Number.isInteger(port) || port < 1024 || port > 65535) {
  throw new Error("QA_FIXTURE_PORT must be an integer from 1024 to 65535");
}
const mp4 = "qa-1080p.mp4";
const playlist = "qa-1080p.m3u8";
const marker = ".complete-v1";
const segment = /^qa-1080p-\d{3}\.ts$/;
const mediaType = (name) => {
  if (name === mp4) return "video/mp4";
  if (name === playlist) return "application/vnd.apple.mpegurl";
  if (segment.test(name)) return "video/mp2t";
  return null;
};

mkdirSync(dir, { recursive: true });
function validCache() {
  if (![marker, mp4, playlist].every((name) => existsSync(join(dir, name)))) return false;
  try {
    const listing = readFileSync(join(dir, playlist), "utf8");
    const names = listing.split(/\r?\n/).filter((line) => line && !line.startsWith("#"));
    return listing.includes("#EXT-X-ENDLIST") && names.length >= Math.floor(duration / 2) && names.length <= Math.ceil(duration / 2) + 1 &&
      statSync(join(dir, mp4)).size > 0 &&
      names.every((name) => segment.test(name) && statSync(join(dir, name)).size > 0);
  } catch {
    return false;
  }
}
function ffmpeg(...args) {
  execFileSync("ffmpeg", ["-hide_banner", "-loglevel", "error", "-y", ...args], {
    cwd: dir,
    stdio: "inherit",
  });
}
if (process.argv.includes("--regenerate") || !validCache()) {
  if (existsSync(join(dir, marker))) unlinkSync(join(dir, marker));
  const source = join(baseDir, mp4);
  if (duration !== 60 && existsSync(join(baseDir, marker)) && existsSync(source)) {
    console.log("Remuxing " + duration + " seconds from the synthetic 60s fixture (stream copy)...");
    ffmpeg("-stream_loop", "-1", "-i", source, "-t", String(duration), "-c", "copy", "-movflags", "+faststart", mp4);
  } else {
    console.log("Generating " + duration + " seconds of synthetic 1920x1080 30 FPS H.264/AAC...");
    ffmpeg(
    "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=30",
    "-f", "lavfi", "-i", "sine=frequency=330:sample_rate=48000",
    "-t", String(duration), "-c:v", "libx264", "-preset", "fast", "-crf", "18",
    "-pix_fmt", "yuv420p", "-g", "60", "-keyint_min", "60", "-sc_threshold", "0",
    "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv",
    "-c:a", "aac", "-b:a", "160k", "-ac", "2", "-ar", "48000",
    "-movflags", "+faststart", mp4,
    );
  }
  ffmpeg(
    "-i", mp4, "-c", "copy", "-hls_time", "2", "-hls_list_size", "0",
    "-hls_playlist_type", "vod", "-hls_segment_filename", "qa-1080p-%03d.ts", playlist,
  );
  writeFileSync(join(dir, marker), "1080p30:h264+aac:" + duration + "s:2s-hls:v1\n");
  if (!validCache()) throw new Error("QA fixture generation incomplete");
}

const hash = createHash("sha256");
for await (const chunk of createReadStream(join(dir, mp4))) hash.update(chunk);
console.log("MP4 SHA-256:", hash.digest("hex"));

function byteRange(header, size) {
  if (!header) return { start: 0, end: size - 1, partial: false };
  // Only a single HTTP range is needed for FFmpeg. Reject malformed/multiple ranges.
  const match = /^bytes=(\d*)-(\d*)$/.exec(header);
  if (!match || (!match[1] && !match[2])) return null;
  let start, end;
  if (!match[1]) {
    const suffix = Number(match[2]);
    if (!Number.isSafeInteger(suffix) || suffix < 1) return null;
    start = Math.max(0, size - suffix);
    end = size - 1;
  } else {
    start = Number(match[1]);
    end = match[2] ? Number(match[2]) : size - 1;
    if (!Number.isSafeInteger(start) || !Number.isSafeInteger(end) || start >= size) return null;
    end = Math.min(end, size - 1);
  }
  if (start > end) return null;
  return { start, end, partial: true };
}

const server = createServer((req, res) => {
  if (!["GET", "HEAD"].includes(req.method)) {
    res.writeHead(405, { Allow: "GET, HEAD" }).end();
    return;
  }
  // Serve only the fixture filenames, never arbitrary paths or directory listings.
  const name = (req.url ?? "").split("?")[0].slice(1);
  const contentType = mediaType(name);
  if (!contentType || !req.url?.startsWith("/")) {
    res.writeHead(404).end();
    return;
  }
  const path = join(dir, name);
  let size;
  try {
    const st = statSync(path);
    if (!st.isFile() || st.size === 0) throw new Error("unavailable");
    size = st.size;
  } catch {
    res.writeHead(404).end();
    return;
  }
  const range = byteRange(req.headers.range, size);
  if (!range) {
    res.writeHead(416, { "Accept-Ranges": "bytes", "Content-Range": "bytes */" + size }).end();
    return;
  }
  const { start, end, partial } = range;
  const headers = {
    "Content-Type": contentType,
    "Accept-Ranges": "bytes",
    "Content-Length": end - start + 1,
    "Cache-Control": "no-store",
  };
  if (partial) headers["Content-Range"] = "bytes " + start + "-" + end + "/" + size;
  res.writeHead(partial ? 206 : 200, headers);
  if (req.method === "HEAD") {
    res.end();
    return;
  }
  const stream = createReadStream(path, { start, end });
  stream.on("error", (error) => res.destroy(error));
  res.on("close", () => stream.destroy());
  stream.pipe(res);
});
server.listen(port, "127.0.0.1", () => {
  console.log("QA MP4: http://127.0.0.1:" + port + "/" + mp4);
  console.log("QA HLS: http://127.0.0.1:" + port + "/" + playlist);
});

