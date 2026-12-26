// Single-file, private, trackerless local fixture, no peer or DHT traffic.
import fs from "node:fs";
import path from "node:path";
import { createHash } from "node:crypto";
const size = 262144;
const data = fs.readFileSync("sample.mp4");
const hashes = [];
for (let offset=0;offset<data.length;offset+=size) {
  hashes.push(createHash("sha1").update(data.subarray(offset,offset+size)).digest());
}
const pieces = Buffer.concat(hashes);
const info = Buffer.from(`d4:infod6:lengthi${data.length}e4:name10:sample.mp412:piece lengthi${size}e6:pieces${pieces.length}:`);
fs.writeFileSync("fixture.torrent", Buffer.concat([info,pieces,Buffer.from("7:privatei1eee")]));
for (const target of process.argv.slice(2)) {
  if (!fs.existsSync(path.join(target,".benchmark-copy"))) throw Error("not a disposable copy");
  const folder = path.join(target,"test-torrent");
  fs.mkdirSync(folder,{recursive:true});
  fs.copyFileSync("sample.mp4",path.join(folder,"sample.mp4"),fs.constants.COPYFILE_EXCL);
}
