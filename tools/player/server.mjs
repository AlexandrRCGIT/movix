import http from "node:http";
import fs from "node:fs";
import { setTimeout as sleep } from "node:timers/promises";

// Run from the fixture directory. One client per server.
const profile = process.argv[2] ?? "fast";
const rate = fs.statSync("sample.mp4").size / Number(process.argv[3] ?? 90)
  * (profile === "fast" ? 5 : 1.3);
let epoch = performance.now();
let available = 0;
let canRetry = false;
async function until(deadline) {
  while (performance.now() < deadline) await sleep(Math.max(1, deadline - performance.now()));
}
http.createServer(async (req, res) => {
  res.setHeader("Access-Control-Allow-Origin", "*");
  res.setHeader("Cache-Control", "no-store");
  if (req.url === "/mode") {
    const mode = fs.existsSync("mode.txt") ? fs.readFileSync("mode.txt","utf8").trim() : "";
    return res.end(["manual","hls","stress"].includes(mode) ? mode : "mp4");
  }
  if (req.url === "/reset") {
    canRetry = false;
    epoch = available = performance.now();
    return res.end();
  }
  if (req.url === "/result" && req.method === "POST") {
    let line = "";
    for await (const chunk of req) if (line.length < 512) line += chunk;
    if (/^[a-z0-9 ._-]{1,512}$/i.test(line)) console.log(line);
    return res.end();
  }
  if (req.url === "/hang.mp4") {
    await sleep(22000);
    if (!res.destroyed) res.writeHead(408).end();
    return;
  }
  if (req.url === "/short.mp4" || req.url === "/fixture.torrent") {
    const local = req.url.slice(1);
    if (fs.existsSync(local)) {
      res.writeHead(200, {
        "Content-Length": fs.statSync(local).size,
        "Content-Type": local.endsWith(".torrent") ? "application/x-bittorrent" : "video/mp4",
      });
      fs.createReadStream(local).pipe(res);
      return;
    }
  }
  if (req.url === "/enable-retry") {
    canRetry = true;
    return res.end();
  }
  const file = canRetry && req.url === "/retry.mp4" ? "sample.mp4" : req.url.slice(1);
  if (!/^sample(?:\.mp4|\.m3u8|\d+\.ts)$/.test(file) || !fs.existsSync(file)) {
    res.writeHead(404);
    return res.end();
  }
  const started = epoch;
  await until(performance.now() + (profile === "fast" ? 30 : 100));
  const size = fs.statSync(file).size;
  const range = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? "");
  const start = Number(range?.[1] ?? 0);
  const end = Math.min(Number(range?.[2] || size - 1), size - 1);
  if (start > end) {
    res.writeHead(416);
    return res.end();
  }
  if (range) res.setHeader("Content-Range", `bytes ${start}-${end}/${size}`);
  res.writeHead(range ? 206 : 200, {
    "Accept-Ranges": "bytes", "Content-Length": end - start + 1,
    "Content-Type": file.endsWith("mp4") ? "video/mp4" :
      file.endsWith("ts") ? "video/mp2t" : "application/vnd.apple.mpegurl",
  });
  if (req.method === "HEAD") return res.end();
  for await (const data of fs.createReadStream(file, { start, end, highWaterMark: 16384 })) {
    if (res.destroyed || epoch !== started) break;
    // Keep a shared byte budget across Range and segment requests. Correct
    // short timer overruns without accumulating credit across idle periods.
    const now = performance.now();
    const duration = data.length * 1000 / rate;
    available = Math.max(available, now - 32) + duration;
    await until(available);
    const elapsed = performance.now() - epoch;
    if (profile === "unstable" && elapsed >= 120000 && elapsed % 120000 < 5000) {
      await until(epoch + elapsed - elapsed % 120000 + 5000);
      available = performance.now();
    }
    if (res.destroyed || epoch !== started) break;
    if (!res.write(data)) {
      if (res.destroyed) break;
      await new Promise(resolve => {
        function done() {
          res.off("close", done);
          res.off("drain", done);
          resolve();
        }
        res.once("drain", done).once("close", done);
      });
    }
  }
  res.end();
}).listen(17841, "127.0.0.1");
