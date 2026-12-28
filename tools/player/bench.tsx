// Test-only entrypoint copied into a disposable checkout by instrument.mjs.
import { App } from "./App";
import ReactDOM from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { PlayerOverlay } from "./components/PlayerOverlay";
import "./index.css";

declare global { interface Window { benchListeners: number } }
window.benchListeners = 0;
const host = "http://127.0.0.1:17841";
const root = ReactDOM.createRoot(document.getElementById("root")!);
const wait = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
const log = (body: string) => fetch(host + "/result", { method: "POST", body });
const probe = <T,>(op: string, args = {}) => invoke<T>("bench", { op, ...args });
const read = () => probe<number[]>("read");
type Props = { hw: string; pos: number; pause: boolean; cache: number; stall: boolean;
  decoder: number; output: number; width: number; height: number; speed: number };
const props = () => probe<Props>("properties");
const now = () => performance.now();
let offset = 0;
const fromQpc = (q: number) => q / 10000 - offset;
const interval = (q: number, start: number) => (fromQpc(q) - start).toFixed(2);
const labels = { back:"Back", episode:"Episode", episodes:"Episodes", autoplay:"Autoplay", skipOpening:"Skip", skipEnding:"Skip",
  nextEpisodeIn:"Next", nextEpisodeNow:"Next", cancel:"Cancel", quality:"Quality",
  upscale:"Anime4K", voiceover:"Voice", buffering:"Loading", playNow:"Play",
  retry:"Retry", playbackError:"Error" };

async function sync() {
  let best = Infinity;
  for (let i=0; i<12; ++i) {
    const start = now();
    const q = await probe<number>("now");
    const end = now();
    if (end - start < best) {
      best = end - start;
      offset = q / 10000 - (start + end) / 2;
    }
  }
  await log("clock_ms " + best.toFixed(3));
}

let advances = 0;
function show(format: string, url = host + "/sample." + format, next = false) {
  root.render(<PlayerOverlay titleId="test" titleName="Test" hasNextEpisode={next}
    onNextEpisode={() => { advances++; }} onClose={() => root.render(null)} labels={labels}
    episode={{id:format, number:1, name:null, preview_url:null, duration_sec:90, skips:null,
      stream_url:url}} />);
}
function key(code: string) {
  window.dispatchEvent(new KeyboardEvent("keydown", {code, key:code}));
}
async function closePlayer() {
  key("Escape");
  await wait(300);
  if (document.querySelector("input[type=range]")) throw Error("not_closed");
}
async function start(format: string, capture: boolean) {
  await fetch(host + "/reset");
  let action = 0;
  root.render(<button id="watch" onClick={() => { action = now(); show(format); }}>Смотреть</button>);
  await wait(100);
  if (capture) {
    await sync();
    await probe("begin", {frame: 0});
  }
  document.getElementById("watch")!.click();
  while (now()-action < 20000) {
    await wait(40);
    if (capture) {
      const [status, first, next, n, , load] = await read();
      if (status < 0) throw Error("capture_" + status);
      if (!(first && next && load)) continue;
      const p = await props();
      if (p && p.pos > n/25 && !p.pause) {
        await log(["visible",format,interval(first,action),((first-load)/10000).toFixed(2),
          interval(next,action),n,p.hw,p.width,p.height,p.speed].join(" "));
        return;
      }
    } else {
      const p = await props();
      if (p && p.pos > 0.1 && !p.pause) return;
    }
  }
  if (capture) await log("missing " + (await read()).join(" "));
  throw Error("start_timeout");
}

async function toggle(pause: boolean) {
  await probe("begin", {button: Number(pause)});
  const t = now();
  key("Space");
  let actual = 0;
  while (now()-t < 2000) {
    const [, , , , paint] = await read();
    if (!actual && (await props()).pause === pause) actual = now();
    if (paint && actual) {
      await log(["button",Number(pause),interval(paint,t),(actual-t).toFixed(2)].join(" "));
      return;
    }
    await wait(4);
  }
  throw Error("toggle_timeout");
}

async function seek(sec: number, kind: string) {
  const element = document.querySelector<HTMLInputElement>("input[type=range]")!;
  const p = await props();
  if (kind === "near" && p.pos + p.cache < sec + 0.1) throw Error("not_cached");
  if (kind === "far" && p.pos + p.cache >= sec) throw Error("already_cached");
  await probe("begin", {frame: sec * 25});
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(element,String(sec));
  const t = now();
  // Only one of these events has a commit handler in each revision.
  element.dispatchEvent(new PointerEvent("pointerup", { bubbles:true }));
  element.dispatchEvent(new MouseEvent("mouseup", { bubbles:true }));
  while (now()-t < 12000) {
    await wait(10);
    const [, first, , n] = await read();
    if (first) {
      await log(["seek",kind,sec,interval(first,t),n,p.pos.toFixed(3),p.cache.toFixed(3)].join(" "));
      return;
    }
  }
  throw Error("seek_timeout");
}

async function until(test: () => boolean | Promise<boolean>, ms = 10000) {
  const started = now();
  while (now()-started < ms) {
    if (await test()) return;
    await wait(50);
  }
  throw Error("condition_timeout");
}

async function regressions() {
  const button = (text: string) => Array.from(document.querySelectorAll("button")).find(el=>el.textContent === text);
  const loaded = async () => (await props())?.pos > 0.1;
  await fetch(host + "/reset");
  show("hang", host + "/hang.mp4");
  await wait(400);
  await closePlayer();
  await wait(600);
  if ((await props())?.pos != null) throw Error("late_load");
  await log("close_loading ok");
  const started = now();
  show("hang",host + "/hang.mp4");
  await until(() => !!button("Retry"), 18000);
  await log("timeout " + Math.round(now() - started));
  await closePlayer();

  show("retry",host + "/retry.mp4");
  await until(() => !!button("Retry"));
  await fetch(host + "/enable-retry");
  button("Retry")!.click();
  await until(loaded);
  await log("retry ok");
  await closePlayer();
  show("mp4");
  await until(loaded);
  key("Space");
  await until(async () => (await props()).pause);
  key("ArrowRight");
  await until(async () => (await props()).pos > 10);
  await invoke("player_set_speed", {speed:1.25});
  await invoke("player_set_volume", {volume:37});
  await invoke("player_set_anime4k", {preset:"mode_a_fast"});
  const pos = (await props()).pos;
  show("m3u8");
  await wait(250);
  show("mp4");
  await wait(250);
  show("m3u8");
  await wait(3500);
  const native = await props();
  const ui = await invoke<{preset:string; volume:number; phase:string}>("player_get_state");
  await log(["switch",pos,native.pos,native.pause,native.speed,ui.preset,ui.volume,ui.phase].join(" "));
  if (Math.abs(native.pos-pos)>1 || !native.pause || native.speed !== 1.25 ||
      ui.volume !== 37 || ui.preset !== "mode_a_fast" || ui.phase !== "paused") throw Error("restore");
  await invoke("player_set_speed", {speed:1});
  await invoke("player_set_volume", {volume:100});
  await invoke("player_set_anime4k", {preset:"off"});
  await closePlayer();

  show("short",host + "/short.mp4",true);
  await until(() => !!button("Cancel"));
  button("Cancel")!.click();
  await wait(5500);
  if (advances || button("Cancel")) throw Error("cancel");
  await closePlayer();
  show("short",host + "/short.mp4",true);
  await until(() => advances === 1);
  await wait(1200);
  if (advances!==1 || button("Cancel")) throw Error("advance");
  await log("autoplay ok");
  await closePlayer();
}

async function main() {
  const [mode,format] = await probe<string[]>("init");
  await log("begin " + mode + " " + format);
  await wait(400);
  if (mode === "errors") {
    await regressions();
  } else if (mode === "torrent") {
    const torrent = await invoke<{files: {stream_url:string}[]}>("torrent_open", {url:host + "/fixture.torrent"});
    show("torrent",torrent.files[0].stream_url);
    await until(async () => (await props())?.pos > 0.2, 20000);
    key("Space");
    await until(async () => (await props()).pause);
    key("ArrowRight");
    await until(async () => (await props()).pos >= 10);
    key("Space");
    await until(async () => !(await props()).pause && (await props()).pos > 11);
    await log("torrent ok");
    await closePlayer();
  } else if (mode === "launch") {
    for (let i=0;i<2;++i) {
      await start(format,true);
      await closePlayer();
    }
  } else if (mode === "controls") {
    await start(format,true);
    for (let i=0;i<20;i++) {
      await sync();
      await wait(220);
      await toggle(true);
      await wait(220);
      await toggle(false);
    }
    await wait(300);
    await toggle(true);
    for (let i=0;i<20;i++) {
      await sync();
      const far = 100 + i * 28;
      await wait(300);
      await seek(far, "far");
      await wait(900);
      await seek(far + 1, "near");
    }
    await closePlayer();
  } else if (mode === "resources" || mode === "profile" || mode === "preset") {
    document.documentElement.dataset.fixture = format;
    root.render(<App />);
    await wait(2000);
    const play = document.querySelector<HTMLButtonElement>("[data-play-fixture]");
    if (!play) throw Error("no_card");
    await log("card " + await probe("now"));
    await wait(mode === "resources" ? 6000 : 2500);
    await fetch(host + "/reset");
    const start = now();
    play.click();
    let started = false;
    while (now()-start < 30000) {
      await wait(50);
      const p = await props();
      if (p && p.pos > 0.1 && !p.pause) {
        await log("progress " + (now() - start).toFixed(2) + " " + p.hw);
        started = true;
        break;
      }
    }
    if (!started) throw Error("start_timeout");
    if (mode === "preset") {
      const preset = await probe<string>("preset");
      await invoke("player_set_anime4k", {preset});
      await log("preset " + preset);
      await wait(2500);
    }
    await invoke("bench_monitor", {seconds: mode === "resources" ? 660 : 30});
    await closePlayer();
  } else if (mode === "cycles") {
    for (let i=0;i<20;i++) {
      await start(format,false);
      await closePlayer();
      await log("closed " + i + " " + await probe("now"));
      await wait(30000);
      await log(["released",i,window.benchListeners,await probe("worker"),await probe("now")].join(" "));
      await wait(1000);
    }
  } else {
    throw Error("bad_mode");
  }
}

main().catch(async e => {
  const msg = String(e.message ?? "");
  await log("failed " + (/^[a-z_0-9-]+$/.test(msg) ? msg : "runtime"));
}).finally(async () => {
  await probe("finish");
  await log("done");
});
