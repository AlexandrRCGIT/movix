import fs from "node:fs";
import path from "node:path";
const dir = process.argv[2];
const numbers = new Map();
const lines = [];
function add(group, metric, revision, value) {
  if (!Number.isFinite(value) || value < 0) throw Error(group + " invalid " + metric);
  const key = group + "|" + metric;
  if (!numbers.has(key)) numbers.set(key, {before: [], after: []});
  numbers.get(key)[revision].push(value);
}
const files = fs.readdirSync(dir).filter(n => /^(launch|controls)-.+\.txt$/.test(n)).sort();
for (const file of files) {
  const [mode,format,revision,run] = file.slice(0,-4).split("-");
  const data = fs.readFileSync(path.join(dir,file),"utf8").trim().split(/\r?\n/);
  const label = format === "mp4" ? "MP4" : "HLS";
  if (data.at(-1) !== "done" || data.some(line=>line.startsWith("failed"))) throw Error(file);
  let launch = 0, pause = 0;
  let clock = NaN;
  for (const row of data) {
    const [tag,a,b,c,d,e,f,g,h,i] = row.split(" ");
    if (tag === "clock_ms") clock = +a;
    if (tag === "visible") {
      if (a !== format || +d <= +b || +e > 3 || f !== "d3d11va" ||
          +g !== 1920 || +h !== 1080 || +i !== 1 || !(clock < 5)) throw Error(file + " " + row);
      const group = label + (launch++ ? " повторный" : " первый");
      if (mode === "launch") {
        add(group, "от нажатия", revision, +b);
        add(group, "от player_load", revision, +c);
        lines.push([format,revision,run,launch,clock,b,c,d,e,f,g,h,i]);
      }
    }
    if (tag === "button") {
      if (+a === 1 && ++pause > 20) continue;
      const group = label + (+a ? " пауза" : " продолжение");
      add(group, "интерфейс", revision, +b);
      add(group, "mpv", revision, +c);
    }
    if (tag === "seek") {
      if (Math.abs(+d - (+b * 25)) > 3 || (a === "near") !== (+e + +f >= +b)) throw Error(row);
      add(label + (a === "near" ? " в кеше" : " вне кеша"), "переход", revision, +c);
    }
  }
  if (launch !== (mode === "launch" ? 2 : 1)) throw Error(file + " count");
}
function percentile(arr, q) {
  const data = arr.slice().sort((a,b)=>a-b);
  if (q === 0.5 && data.length%2===0) return (data[data.length/2-1] + data[data.length/2])/2;
  return data[Math.ceil(q*data.length)-1];
}
console.log("| Сценарий | Метрика, мс | До | После | Изменение | Вывод |");
console.log("|---|---|---:|---:|---:|---|");
for (const [k,v] of numbers) {
  const [group,metric] = k.split("|");
  if (v.before.length !== 20 || v.after.length !== 20) {
    console.log(k,v.before.length,v.after.length);
    continue;
  }
  for (const q of [0.5,0.95]) {
    const a=percentile(v.before,q), b=percentile(v.after,q);
    const change=(b/a-1)*100;
    const goal = metric === "от player_load" && q === 0.5 ? (change <= -20 || a <= 1000 && b <= a) :
      metric === "от нажатия" && q === 0.5 ? b <= 1500 :
      metric === "интерфейс" && q === 0.95 ? b <= 50 :
      metric === "переход" && q === 0.95 ? change <= 5 && (!group.endsWith(" в кеше") || b <= 500) :
      metric === "от нажатия" && q === 0.95 ? change <= 5 : null;
    const verdict = goal == null ? "Справочно" : goal ? "В пределах порога" : "Вне порога";
    console.log(`| ${group} | ${q===0.5 ? "Медиана" : "p95"}, ${metric} | ${a.toFixed(2)} | ${b.toFixed(2)} | ${change.toFixed(1)}% | ${verdict} |`);
  }
}
if (process.argv[3]) {
  if (lines.length !== 160) throw Error("Incomplete launch series");
  const header = "format,revision,run,launch,rtt_ms,click_ms,load_ms,next_ms,first_index,hwdec,width,height,speed";
  fs.writeFileSync(process.argv[3], [header,...lines.map(x=>x.join(","))].join("\n")+"\n");
}
