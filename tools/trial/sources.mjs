// Trial: which projects publish a player count that a plain request can read.
const UA = "OpenTrack/1.0 (+https://opentrack.online)";
const get = (url) => fetch(url, { headers: { "user-agent": UA }, signal: AbortSignal.timeout(15000) });
const json = ["https://api1master.majestic-files.com/meta/servers", "https://arizona-ping.react.group/desktop/ping/Arizona/ping.json", "https://arizona-ping.react.group/desktop/ping/Rodina/ping.json"];
for (const url of json) {
  try { const r = await get(url); const t = await r.text(); console.log("JSON", url, r.status, t.length, t.slice(0, 600).replace(/\s+/g, " ")); }
  catch (e) { console.log("JSON", url, "failed", e.message); }
}
const pages = ["https://gta5rp.com/", "https://radmir.online/", "https://amazing-online.com/", "https://blackrussia.online/", "https://rmrp.ru/", "https://redage.net/", "https://qnt5.fun/", "https://grnd.gg/", "https://nextrp.ru/", "https://www.gvmp.de/", "https://www.luckyv.de/", "https://global.gta.world/", "https://www.crazybobs.net/connecting-to-crazybobs", "https://brasilroleplaysamp.com/", "https://uniquerpg.com/", "https://agsa.arsacia.ir/", "https://fenixzone.com/", "https://redcountyrp.com/", "https://newdayrp.com/", "https://echorp.net/", "https://www.dojrp.com/", "https://privaterp.city/", "https://luv.in.th/"];
for (const url of pages) {
  try {
    const r = await get(url); const t = (await r.text()).replace(/<script[\s\S]*?<\/script>|<style[\s\S]*?<\/style>/g, " ").replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");
    const hits = [...t.matchAll(/.{0,60}(онлайн|online|играют|players|игроков|cfx\.re\/join\/\w+|\d+\.\d+\.\d+\.\d+:\d+).{0,60}/gi)].slice(0, 6).map((m) => m[0]);
    console.log("PAGE", url, r.status, t.length, JSON.stringify(hits));
  } catch (e) { console.log("PAGE", url, "failed", e.message); }
}
