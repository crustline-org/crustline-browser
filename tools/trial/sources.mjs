// Trial: shows what the FiveM and MTA lists report for the listed projects.
const USER_AGENT = "OpenTrack/1.0 (+https://opentrack.online)";
const codes = "r8q73g vqqlm4e zjj9ldp m44p6jd dgg9eo5 5oolb97 oaaj5r7 xllp54e y99pba5 kqqp6z7 qqqr539 4dqv7v vqqvm75 3yg39oz xjz9k5 qda4v6 kqqoomd 8lla53 vq3g63r a44zr3z z75e35 rmablpx qqag9o9 rol96x oemxzx y9dxrqj 9kpyay y9vjr5k e6elvam".split(" ");

console.log("## FiveM, asking each server itself");
for (const code of codes) {
  try {
    const join = await fetch(`https://cfx.re/join/${code}`, { headers: { "user-agent": USER_AGENT }, redirect: "manual", signal: AbortSignal.timeout(20000) });
    const home = join.headers.get("x-citizenfx-url");
    await join.body?.cancel();
    if (!home) { console.log(code, "no address, HTTP", join.status); continue; }
    const base = home.startsWith("http") ? home : `http://${home}`;
    const r = await fetch(new URL("dynamic.json", base.endsWith("/") ? base : `${base}/`), { headers: { "user-agent": USER_AGENT }, signal: AbortSignal.timeout(15000) });
    if (!r.ok) { console.log(code, home, "dynamic.json HTTP", r.status); await r.body?.cancel(); continue; }
    const d = await r.json();
    console.log([code, home, d.clients, d.sv_maxclients, String(d.hostname ?? "").slice(0, 70)].join(" | "));
  } catch (error) { console.log(code, "failed", error.message, error.cause?.code ?? ""); }
  await new Promise((done) => setTimeout(done, 300));
}
process.exit(0);
console.log("## MTA");
try {
  const r = await fetch("https://master.mtasa.com/ase/mta/", { headers: { "user-agent": USER_AGENT }, signal: AbortSignal.timeout(30000) });
  const data = Buffer.from(await r.arrayBuffer());
  console.log("bytes", data.length, "end marker", data.readUInt32BE(data.length - 4).toString(16), "head", data.subarray(0, 16).toString("hex"));
  let at = 4;
  const flags = data.readUInt32BE(at); at += 4;
  at += 4;
  let count = data.readUInt32BE(at); at += 4;
  console.log("flags", flags.toString(16), "count", count);
  const text = () => { const n = data[at]; const s = data.toString("utf8", at + 1, at + 1 + n); at += 1 + n; return s; };
  let total = 0;
  while (at + 6 <= data.length - 4 && count--) {
    const length = data.readUInt16BE(at);
    const next = at + length;
    at += 2;
    const ip = [data[at + 3], data[at + 2], data[at + 1], data[at]].join(".");
    const raw = [data[at], data[at + 1], data[at + 2], data[at + 3]].join(".");
    at += 4;
    const port = data.readUInt16BE(at); at += 2;
    let players = null, name = "";
    if (flags & 0x4) { players = data.readUInt16BE(at); at += 2; }
    if (flags & 0x8) at += 2;
    if (flags & 0x10) text();
    if (flags & 0x20) name = text();
    total++;
    if (/\bcit\b|saes|next ?rp|некст|провинц|province|ffs|ccd|grand theft auto: ?cit/i.test(name) || total <= 3) console.log([ip, raw, port, players, name.slice(0, 80)].join(" | "));
    at = next;
  }
  console.log("parsed", total);
} catch (error) { console.log("failed", error.message); }
