// Run against disposable checkouts of the baseline and candidate.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const tools = path.dirname(fileURLToPath(import.meta.url));
const dir = path.resolve(process.argv[2], "apps/desktop");
if (dir === path.resolve(tools, "../../apps/desktop") || !fs.existsSync(path.join(process.argv[2], ".benchmark-copy"))) {
  throw Error("Refusing to overwrite source checkout");
}
const edit = (name, fn) => {
  const file = path.join(dir,name);
  const old = fs.readFileSync(file,"utf8").replaceAll("\r","");
  const next = fn(old);
  if (old === next) throw Error("Failed to instrument " + name);
  fs.writeFileSync(file,next);
};
const native = "src-tauri/src/";
fs.copyFileSync(path.join(tools, "bench.tsx"),path.join(dir, "src/main.tsx"));
fs.copyFileSync(path.join(tools, "probe.rs"),path.join(dir, native+"probe.rs"));
edit("src-tauri/tauri.conf.json",s=>s.replace('"title": "MoveX",','"title": "MoveX benchmark", "focus": false,'));
edit(native+"lib.rs",s=>"mod probe;\n"+s.replace("            player_load,","            probe::bench,\n            probe::bench_monitor,\n            player_load,")
  .replace(/(async fn player_load\([\s\S]*?Result<\(\), String> \{)/,"$1\n    probe::mark_load();"));
edit("src/components/PlayerOverlay.tsx", s=>s.replace("{/* Top Contextual Vibrancy Toolbar */}",
  '<div style={{position:"fixed",top:0,left:0,zIndex:9999,width:80,height:80,background:state.paused?"#00ff00":"#ff00ff"}}/>' ));
edit(native+"player/mod.rs",s=>s+`
impl PlayerController {
    pub fn bench_properties(&self) -> serde_json::Value {
        let guard = self.mpv.lock().unwrap();
        let Some(m) = guard.as_ref() else { return serde_json::Value::Null };
        let decoder = unsafe {
            let free = m._lib.get::<unsafe extern "C" fn(*mut c_void)>(b"mpv_free\\0").unwrap();
            let mut out: *mut c_char = ptr::null_mut();
            if (m.mpv_get_property)(m.handle,c"hwdec-current".as_ptr(),1,ptr::addr_of_mut!(out).cast()) >= 0 && !out.is_null() {
                let v=CStr::from_ptr(out).to_string_lossy().into_owned();
                free(out.cast());
                v
            } else { String::new() }
        };
        serde_json::json!({
            "hw": decoder,
            "pos": m.get_double("time-pos"),
            "pause": m.get_flag("pause"),
            "cache": m.get_double("demuxer-cache-duration"),
            "stall": m.get_flag("paused-for-cache"),
            "decoder": m.get_double("decoder-frame-drop-count"),
            "output": m.get_double("frame-drop-count"),
            "speed": m.get_double("speed"),
            "width": m.get_double("width"),
            "height": m.get_double("height")
        })
    }
}
`);
fs.appendFileSync(path.join(dir,native+"player/mod.rs"),fs.readFileSync(path.join(tools,"observer.rs")));
const discovery = fs.existsSync(path.join(dir, "src/components/useDiscovery.ts"));
if (discovery) {
  edit("src/components/useDiscovery.ts", s => s.replace("    let disposed = false;", "    return; let disposed = false;"));
}
edit("src/App.tsx", s => s.replace(discovery ? "    const onKeyDown = (e: KeyboardEvent) => {" : "    loadLatest();", `
    const format = document.documentElement.dataset.fixture;
    if (!format) return;
    setSelectedTitle({
      summary: { id: "fixture", provider: "anilibria", title_ru: "MoveX", title_en: null,
        poster_url: null, year: null, season: null, status: null, episodes_count: 1, genres: [] },
      description: "H.264 / 1080p / 25 fps", age_rating: null, type_label: null
    });
    setEpisodes([{ id: format, number: 1, name: null, preview_url: null, duration_sec: 690, skips: null,
      stream_url: "http://127.0.0.1:17841/sample." + format }]);` + (discovery ? "\n    const onKeyDown = (e: KeyboardEvent) => {" : ""))
    .replace('      onClick={onClick}\n      className="group relative aspect-video','      data-play-fixture="yes" onClick={onClick}\n      className="group relative aspect-video'));
const hook = path.join(dir,"src/components/usePlayer.ts");
if (fs.existsSync(hook)) {
  edit("src/components/usePlayer.ts", s => s.replace("        unlisten = off ?? undefined;", `
        if (off) {
          window.benchListeners++;
          unlisten = async () => {
            await off();
            window.benchListeners--;
          };
        }`));
  fs.appendFileSync(path.join(dir,native+"player/mod.rs"),`
impl PlayerController {
    pub fn bench_worker(&self)->bool { self.worker.lock().unwrap().1.is_some() }
}
`);
} else {
  fs.appendFileSync(path.join(dir,native+"player/mod.rs"),`
impl PlayerController {
    pub fn bench_worker(&self)->bool { false }
}
`);
}
// Keep torrent regression local to the synthetic file in a fresh test directory.
edit(native + "lib.rs", s=>s.replace(/let torrent_dir = cache_dir[\s\S]*?;/,
  'let torrent_dir = std::env::current_exe().unwrap().parent().unwrap().join("test-torrent");'));
edit(native + "torrent.rs",s=>s.replace("Session::new(self.cache_dir.clone())",
  "Session::new_with_opts(self.cache_dir.clone(),librqbit::SessionOptions {dht:None,listen:None,connect:None,disable_trackers:true,disable_local_service_discovery:true,..Default::default()})"));
if (fs.existsSync(hook)) {
  // For the 1/2/3 s sweep freeze adaptation in the test build only.
  edit(native + "player/mod.rs", s=>s.replace('raw.set_opt("hwdec", "auto-safe");',
    'raw.set_opt("hwdec", if enabled("MOVEX_BENCH_SOFTWARE") { "no" } else { "auto-safe" });'));
  edit(native + "player/session.rs", s=>s.replace(
    "let threshold = if adaptive { 3.0 } else { 10.0 };",
    `let fixed = std::env::var("MOVEX_BENCH_FIXED").ok()
        .and_then(|v| v.parse::<u8>().ok()).filter(|v| (1..=3).contains(v));
    let adaptive = adaptive && fixed.is_none();
    let threshold = fixed.map(f64::from).unwrap_or(if adaptive {3.0} else {10.0});`));
}
