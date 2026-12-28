import fs from "node:fs";
import path from "node:path";

// PowerShell Export-Csv quotes every numeric field. Support decimal commas.
function readCsv(file) {
  const [header,...data] = fs.readFileSync(file,"utf8").trim().split(/\r?\n/);
  const fields = line => line.split('","').map(f=>f.replaceAll('"',""));
  const names = fields(header);
  return data.map(line => Object.fromEntries(fields(line).map((v,i)=>[names[i],Number(v.replace(",","."))])));
}
const mean = a => a.reduce((x,y)=>x+y,0)/a.length;
const round = n => Number(n.toFixed(3));
const dir = process.argv[2];
const table = [];
for (const filename of fs.readdirSync(dir).sort().filter(f=>/^cycles-.*\.txt$/.test(f))) {
  const base = path.join(dir,filename.slice(0,-4));
  const lines = fs.readFileSync(base+".txt","utf8").trim().split(/\r?\n/);
  const rows = readCsv(base+".csv");
  if (!lines.includes("done") || lines.some(line=>line.startsWith("failed "))) throw Error(filename);
  for (let i=0;i<20;i++) {
    const closed = Number(lines.find(line=>line.startsWith("closed "+i+" "))?.split(" ")[2]);
    const [, , listeners, worker, stamp] = lines.find(line=>line.startsWith("released "+i+" ")).split(" ");
    const target = closed + 30e7;
    const nearest = rows.reduce((a,b)=>Math.abs(a.qpc-target)<Math.abs(b.qpc-target)?a:b);
    if (!closed || stamp-closed < 29.99e7 || Math.abs(nearest.qpc-target)>1e7 || nearest.processes<2) {
      throw Error(filename+" cycle "+i);
    }
    const {privateMiB,threads,handles,processes} = nearest;
    table.push({test:filename.slice(0,-4),cycle:i+1,seconds:round((nearest.qpc-closed)/1e7),
      privateMiB,threads,handles,processes,listeners,worker});
  }
}
for (const filename of fs.readdirSync(dir).sort().filter(f=>f.endsWith(".json"))) {
  const base = path.join(dir,filename.slice(0,-5));
  const {stamp,samples,changes} = JSON.parse(fs.readFileSync(base+".json","utf8"));
  const info = fs.readFileSync(base+".txt","utf8").trim().split(/\r?\n/);
  const raw = readCsv(base+".csv");
  const card = Number(info.find(x=>x.startsWith("card "))?.split(" ")[1]);
  const duration = samples.length-1;
  const warmup = duration===660 ? 60 : 0;
  const start = stamp + warmup*1e7;
  const end = stamp + duration*1e7;
  const before = raw.filter(r=>r.qpc>=card && r.qpc<card+(warmup ? 5 : 2)*1e7);
  const rows = raw.filter(r=>r.qpc>start && r.qpc<=end);
  if (!before.length || !rows.length || rows.some(r=>r.processes<2) ||
      Math.abs(duration-warmup-rows.length)>1 || !info.includes("done") ||
      info.some(line=>line.startsWith("failed ")) || samples.some(([ms],i)=>Math.abs(ms-i*1000)>1000)) {
    throw Error("missing tree or samples: "+filename+" "+before.length+" "+rows.length);
  }
  const average = key => round(mean(rows.map(r=>r[key])));
  const peak = key => Math.max(...rows.map(r=>r[key]));
  let opened = null;
  let stalls = 0, stallMs = 0;
  for (const [ms,on] of [...changes,[duration*1000,false]]) {
    if (opened===null && on) {
      opened=ms;
      stalls++;
    } else if (opened!==null && !on) {
      stallMs+=ms-opened;
      opened=null;
    }
  }
  const initial = samples[warmup][1];
  const final = samples.at(-1)[1];
  const cache = samples.slice(warmup).map(s=>s[1].cache);
  table.push({
    test:filename.slice(0,-5), samples:rows.length, cpu:average("cpuPercent"),
    cardMiB:round(mean(before.map(r=>r.privateMiB))), privateMiB:average("privateMiB"),
    deltaMiB:round(average("privateMiB")-mean(before.map(r=>r.privateMiB))),
    peakMiB:peak("privateMiB"), gpuDecode:average("gpuDecode"), gpu3D:average("gpu3D"),
    peakDecode:peak("gpuDecode"), peak3D:peak("gpu3D"),
    stalls, stallMs, decoder:final.decoder-initial.decoder, output:final.output-initial.output,
    hw:final.hw, endPos:round(final.pos), cacheSec:round(mean(cache)), peakCacheSec:round(Math.max(...cache)),
    uninterrupted:samples.slice(warmup).every(([,s])=>s.hw==="d3d11va" && s.width===1920 && s.height===1080 && s.speed===1 && !s.pause),
  });
}
if (table.length) {
  console.log(Object.keys(table[0]).join(","));
  for (const row of table) console.log(Object.values(row).join(","));
}
