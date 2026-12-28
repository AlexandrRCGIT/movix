// Disposable test checkout only. Use this file in place of src/main.tsx.
import ReactDOM from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { PlayerOverlay } from "./components/PlayerOverlay";
import "./index.css";

const host = "http://127.0.0.1:17841";
const root = ReactDOM.createRoot(document.getElementById("root")!);
const wait = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
const log = (body: string) => fetch(host + "/result", { method: "POST", body });
const read = () => invoke<{ paused: boolean; position_sec: number }>("player_get_state");
async function run(format: string, manual = false) {
  await fetch(host + "/reset");
  const start = performance.now();
  root.render(<PlayerOverlay titleId="test" titleName="Test" hasNextEpisode={false}
    onNextEpisode={() => {}} onClose={() => root.render(null)}
    labels={{back:"Back", episode:"Episode", skipOpening:"Skip", skipEnding:"Skip",
      nextEpisodeIn:"Next", nextEpisodeNow:"Next", cancel:"Cancel", quality:"Quality",
      upscale:"Anime4K", voiceover:"Voice", buffering:"Loading", playNow:"Play",
      retry:"Retry", playbackError:"Error"} as any}
    episode={{id:format, number:1, name:null, preview_url:null, duration_sec:90, skips:null,
      stream_url:host + "/sample." + format}} />);
  if (manual) return;
  let previous = 0;
  while (performance.now() - start < 20000) {
    await wait(50);
    const s = await read();
    if (!s.paused && s.position_sec > 0.1 && s.position_sec > previous) {
      await log(format + " progress_ms " + Math.round(performance.now()-start));
      break;
    }
    previous = s.position_sec;
  }
  const key = (code: string) => window.dispatchEvent(new KeyboardEvent("keydown", {code, key:code}));
  for (const code of ["Space", "ArrowRight", "Space", "Escape"]) {
    key(code);
    await wait(800);
    const s = await read();
    await log([format, code, s.paused, s.position_sec].join(" "));
  }
}
// Native controller exercise, independent of the UI timing comparison.
async function stress() {
  const waitFor = async (test: (s: { paused: boolean; position_sec: number; phase: string }) => boolean) => {
    for (let n = 0; n < 300; n++) {
      const s = await invoke<{ paused: boolean; position_sec: number; phase: string }>("player_get_state");
      if (test(s)) return;
      if (s.phase === "error") throw Error("player");
      await wait(50);
    }
    throw Error("timeout");
  };
  for (let i = 0; i < 20; i++) {
    const sessionId = Date.now() * 1000;
    const url = host + "/sample.mp4";
    const resume = i % 2 ? 12 : 0;
    try {
      await invoke("player_load", { sessionId, url, paused: true, resume, events: false });
      await waitFor(s => s.phase === "paused" && Math.abs(s.position_sec - resume) < 1);
      if (i === 0) {
        for (const preset of ["mode_a_fast", "mode_b_fast", "mode_a_hq", "mode_c_hq", "off"]) {
          try {
            await invoke("player_set_anime4k", { preset });
            await invoke("player_set_anime4k", { preset });
            await log("ok " + preset);
          } catch { await log("failed " + preset); }
          await wait(500);
        }
      }
      const seek = (order: number, positionSec: number) =>
        invoke("player_seek", { sessionId, order, positionSec, keyframes: false });
      await seek(2, resume + 1);
      await seek(1, 50);
      await waitFor(s => s.paused && Math.abs(s.position_sec - resume - 1) < 0.1);
      await invoke("player_set_pause", { sessionId, order: 1, paused: false });
      await waitFor(s => !s.paused && s.position_sec > resume + 1.15);
      await invoke("player_set_pause", { sessionId, order: 2, paused: true });
      await waitFor(s => s.phase === "paused");
      await log("cycle " + i + " ok");
    } catch { await log("cycle " + i + " failed"); }
    finally { await invoke("player_stop", { sessionId }); }
    await wait(200);
  }
  await log("done");
}

async function main() {
  const mode = await fetch(host + "/mode").then(r => r.text());
  if (mode === "stress") return stress();
  if (mode === "manual") return run("mp4", true);
  for (const format of mode === "hls" ? ["m3u8", "mp4"] : ["mp4", "m3u8"]) await run(format);
  await log("done");
}
void main();
