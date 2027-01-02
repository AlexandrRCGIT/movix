// Serve only generated test media, including byte ranges for MP4 seeking.
import { execFileSync } from "node:child_process";
import { createReadStream, statSync, mkdirSync } from "node:fs";
import { createServer } from "node:http";
import { fileURLToPath } from "node:url";

const dir = fileURLToPath(new URL("../../target/engine-fixture/", import.meta.url));
mkdirSync(dir, { recursive: true });
function generate(...args) {
  execFileSync("ffmpeg", ["-loglevel", "error", "-y", ...args], { cwd: dir });
}
generate("-f", "lavfi", "-i", "testsrc2=size=480x270:rate=24", "-f", "lavfi", "-i",
  "sine=frequency=330:sample_rate=44100", "-t", "12", "-c:v", "libx264", "-g", "24",
  "-c:a", "aac", "-movflags", "+faststart", "test.mp4");
generate("-i", "test.mp4", "-c", "copy", "-hls_time", "2", "-hls_list_size", "0", "test.m3u8");

createServer((req, res) => {
  if (!/^\/test(?:\.mp4|\.m3u8|[0-5]\.ts)$/.test(req.url)) {
    res.writeHead(404).end();
    return;
  }
  const path = dir + req.url.slice(1);
  const { size } = statSync(path);
  const range = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? "");
  const start = Number(range?.[1] ?? 0);
  const end = Math.min(Number(range?.[2] || size - 1), size - 1);
  if (start > end) {
    res.writeHead(416).end();
    return;
  }
  if (range) res.setHeader("Content-Range", `bytes ${start}-${end}/${size}`);
  res.writeHead(range ? 206 : 200, { "Accept-Ranges": "bytes", "Content-Length": end - start + 1 });
  createReadStream(path, { start, end }).pipe(res);
}).listen(17861, "127.0.0.1", () => console.log("Fixture ready on 127.0.0.1:17861"));
