# OpenTrack

OpenTrack is a public list of GTA multiplayer servers that are online right now. It is an independent hub on the open Crustline network and is not part of the Crustline project site.

![The server list on a desktop screen](docs/preview-desktop.png)

## Status

The page and the collector work. The page reads two JSON files. `site/data/projects.json` is a directory of real GTA multiplayer projects that OpenTrack lists by hand, each with a link to its own site. The second file holds servers with live numbers, and the [collector](#collector) writes it from real Hubs. Until a collector runs, the page shows the directory alone, without player numbers.

## Running

The page is plain HTML, CSS and JavaScript with no build step. Any static file server works:

```sh
python3 -m http.server 8080 --directory site
```

Then open <http://localhost:8080>.

## What the page does

- Shows only servers that are online, sorted by the number of players.
- Splits servers by game: GTA San Andreas, GTA V and GTA VI.
- Filters by platform and by mode, and searches by name and tag.
- Shows uptime as the number of days in a row a server has stayed online.
- Turns each table row into a card on a phone.
- Reloads the data every minute.

## Adding a server

The "Add your server" button in the header and the button in the owners section lead to https://crustline.online/, the site of the network this hub runs on. Servers join the hub through Crustline.

## The launcher

`site/launcher.html` leads players to the latest release of the [launcher](https://github.com/crustline-org/opentrack-launcher) and says what they need for it. The button always opens the newest release, so a new version needs no change here.

## Panel for owners

[`panel/`](panel/README.md) is the program behind panel.opentrack.online.

## Languages

The interface is translated in `site/assets/i18n.js`. English is the base, and a text missing in another language falls back to it. To add a language, add one more block with the same keys.

- The interface language comes from the browser's language list. The switch in the header overrides it, and the choice is remembered in the browser.
- The default sorting is by players online. With the sorting "In my language first", projects in the visitor's languages come first, English ones second and the rest after them, each group by players online. A visitor whose browser language is Dutch, Swedish, Danish, Norwegian, Finnish or another one from a country where English is widely spoken sees English projects in the first group as well.
- The language filter and the sorting menu sit above the table. Search matches language names too.
- Each row shows its languages with a small flag, drawn in `site/assets/flags.js`.
- Nothing about the visitor is sent anywhere for this. Only the browser's own settings are read.

## Data

`site/index.html` names the data source in `data-api` on the `<html>` element. The panel answers there with [the servers that the launcher shows](panel/README.md#the-servers-for-the-site). Without an answer, the page shows its listed projects alone. To work on the page without the panel, put `data/servers.sample.json` there. The response is one JSON object:

| Field | Meaning |
|---|---|
| `updated_at` | When the data was collected: Unix time in milliseconds, or ISO 8601 |
| `peak_today` | The highest number of players online today. May be missing |
| `history_24h` | Players online over the last 24 hours, one value for each half hour, oldest first. Without it, the chart shows the [hourly counts](#player-counts-of-listed-projects) |
| `servers` | The servers that are online |

Each server has:

| Field | Meaning |
|---|---|
| `id` | A stable identifier |
| `name`, `tags`, `description` | What the owner says about the server |
| `game` | `gta-sa`, `gta-v` or `gta-vi` |
| `platform`, `mode` or `modes` | For example `FiveM` and `Roleplay` |
| `languages` | Codes such as `en` |
| `is_outside` | `true` for a server that runs no node. The page says so |
| `players`, `max_players` | Players online and the limit |
| `uptime_days` | Days in a row the server has stayed online. May be missing |
| `image` | The address of a small square picture, or `null` |
| `address` | `host:port`, copied when a player presses Connect, or `null` |
| `connect_url` | The link of the Join button, or `null`. The panel gives `opentrack://server/<id>`, which opens the launcher. The page cannot learn whether it is installed, so it also says where to get it |

## Listed projects

`site/data/projects.json` holds projects that are not on the network. OpenTrack does not run them and is not connected to them, and the page says so. A listed project shows no player count and no uptime, because nobody measures them here.

Each entry has `id`, `name`, `game` (`gta-sa`, `gta-v` or `gta-vi`), `platform`, `modes` (a list, because a server may mix modes), `languages` (two-letter codes such as `en` or `ru`, the languages the project is played in), `tags`, `description` (one short sentence in English) and `website`. Translated descriptions live in `site/data/projects.<language>.json`, keyed by `id`; a project without one shows the English sentence. To add a project:

1. Open its site and make sure that it is the project's own official site, that it works, and that the project is still running. When the site cannot be read by a program, confirm its address from an independent source that names it, such as a server catalog or the project's official social page.
2. Take the platform and the mode from what the site says.
3. Add the entry and set `checked_on` to the date of the check.

Only `https` links are shown.

### Pictures

A project may have a small picture: the icon or the preview picture that it publishes on its own site, the icon its server shows in the FiveM server list, or the icon of the Discord server that its own site links to. A project without a confirmed picture gets a tile with its initials. The picture is stored in `site/assets/projects/` as a 104 pixel square and served from this site. `image_source` in the entry records where it came from. Names and logos belong to their projects, and the page says so. The game pictures in `site/assets/games/` mark which game a project is for; they belong to the maker of the games.

`node tools/pictures/fetch.mjs` fetches the candidates into `out/raw/`. Look at each one before adding it. Leave out a picture that is blurred, cropped badly or not a logo; the page then shows the initials of the project. A site that refuses the request is left alone.

A mobile project is listed when it is built on a GTA game. Its platform is `Mobile`. A mobile game with a world of its own is not a GTA server and stays out.

## Player counts of listed projects

Every hour the publish job runs `tools/online/collect.mjs`. It reads a public server list and writes `site/data/online.json`, which the page shows next to each project together with the time the numbers were taken.

A project is counted only when its entry names its servers:

```json
"online": { "source": "open.mp", "addresses": ["203.0.113.10:7777"] }
```

Servers are matched by address and never by name, because anyone can give a server the name of a known project. Take the addresses from what the project itself publishes. Mirrors of one server are counted once.

There are three sources:

| `source` | What is read | The entry names |
|---|---|---|
| `open.mp` | The open.mp server list, which covers SA-MP and open.mp servers | `addresses` |
| `mta` | The MTA master server list | `addresses` |
| `fivem` | Each server's own public status, found through its Cfx.re join code | `codes` and `match` |
| `site` | The number the project shows on its own page | `url` and `pattern`, a regular expression with one group around the number |
| `status` | The status file the project publishes for its launcher, summed over its servers | `url` |

A FiveM server is counted only when its name carries the text in `match`, so a join code that has moved to another server adds nothing. A server that does not answer is left out of the sum.

The page shows only projects with a known number. When a source does not answer, a project keeps its last number, with the time it was taken, for up to two days. Each run also adds the total to a history of the last two days, kept in the same file, and the chart on the page draws the last 24 hours of it. The servers of the launcher count there as one number, `opentrack`. The job reads the published file to carry both forward, so nothing is committed to the repository.

Run the tests with `node --test tools/online/collect.test.mjs`.

## Collector

The collector is a small program in `collector/`. Every minute it reads the catalogs of the Hubs you name, verifies each announcement, and writes `site/data/servers.json` and the [player history](#player-history). The Hubs are not trusted: a Hub can neither add a server nor change one.

```sh
cd collector
cp collector.example.toml collector.toml   # then fill it in
cargo run --release -- --config collector.toml
```

Then point the page at the result: set `data-api="data/servers.json"` in `site/index.html`.

Building needs Rust 1.89 or later and read access to the `crustline-core` repository, from which the collector takes the code that reads and verifies Hubs.

To run it on a server, build one program that carries all its libraries and install it as a service. The unit file [`deploy/opentrack-collector.service`](deploy/opentrack-collector.service) lists the commands. The service opens no ports, runs as its own user and may use at most 128 MB of memory.

```sh
rustup target add x86_64-unknown-linux-musl
cargo build --release --locked --target x86_64-unknown-linux-musl
```

| Shown on the page | Where it comes from |
|---|---|
| Name, players, player limit, address | The announcement that the server signs |
| Game and platform | The game identifier of the announcement, through the `[games]` table of the configuration |
| Mode, tags, picture, connect link | The `[servers]` table of the configuration, by ServerID. The network does not carry them yet |
| Uptime in days | Counted by the collector, from the moment it first saw the server |
| Online | A server is listed while its announcement is valid. Servers that stopped announcing disappear |

Things to know:

- Uptime starts at zero when the collector first sees a server, and again after the server was missing for longer than `grace_minutes`.
- The collector keeps its memory in the file named by `state`. Without that file every uptime and the player history start again.
- If no Hub answers, the collector leaves the last list in place.
- A server with a game identifier that is not in `[games]` is not shown.

### Player history

The OpenTrack module in the game draws charts of the players online. The Hubs keep no history, so the collector does. It writes one file for each game in `[games]`, as `history/<game identifier>.json` next to the file named by `output`:

| Field | Meaning |
|---|---|
| `version` | `1`. A reader must refuse other versions |
| `game` | The game identifier |
| `updated_at` | When the file was written, Unix time in milliseconds |
| `day` | All servers of the game together over the last 24 hours: 48 points of half an hour |
| `week` | The same over the last 7 days: 84 points of two hours |
| `servers` | By ServerID in hexadecimal, the points of each server, at the same times as those of `day` |

`day` and `week` have `from`, the time at which the first point begins, `step`, the length of a point, both in milliseconds, and `players`, the points from the oldest to the newest. The newest one is not over yet.

- A point is the average number of players over all rounds in that time. A server that was missing in a round had no players in it. Averages add up, so the history of a project is the sum of those of its servers.
- `null` means that nothing was measured: the collector did not run, or it had not seen the server yet in the last 24 hours. `0` means that nobody was playing.
- A round in which no Hub gave its whole list is left out.
- A server counts with no more players than it has places, and with no more than 10,000.
- The history is not signed. The module draws charts from it and nothing else: which servers exist and how many players they have now comes from the Hubs.

## Publishing

The site is hosted at [bunny.net](https://bunny.net) under the address <https://opentrack.online>. Every change of `site/` on `main` is published by the workflow in `.github/workflows/bunny-sites.yml`. It can also be started by hand from the Actions tab.

Only the `site/` folder is published. The collector and the documentation stay in the repository.

One-time setup, done with the [bunny.net command line tool](https://docs.bunny.net/cli):

```sh
bunny login
bunny sites create opentrack
bunny sites domains add opentrack.online   # prints the DNS record to create
bunny sites domains ssl opentrack.online   # once the DNS record resolves
gh secret set BUNNYNET_API_KEY             # the key that the workflow uses
```

To go back to the previous version of the site:

```sh
bunny sites deployments publish --previous
```

The published site shows the directory of listed projects. Live numbers appear once the collector runs somewhere and the page is pointed at its output.

Each publish stamps the addresses of the script and the styles in `site/index.html` with the commit, so a returning visitor never runs an old script against a new page.

## Structure

| File | Purpose |
|---|---|
| `site/index.html` | The page |
| `site/assets/styles.css` | The look: near black, bronze and warm white |
| `site/assets/app.js` | Loading, filtering and rendering |
| `site/data/projects.json` | Listed projects with links to their own sites |
| `tools/pictures/` | Fetches candidate pictures of listed projects |
| `tools/online/` | Collects player counts of listed projects |
| `site/data/servers.sample.json` | Sample data for trying the live view |
| `collector/` | The program that writes the data from real Hubs |
| `.github/workflows/bunny-sites.yml` | Publishes `site/` when `main` changes |
| `bunny.jsonc` | The name of the site at bunny.net and the folder to publish |
| `deploy/` | The service file for running the collector on a server |
| `docs/` | Screenshots of the page on a desktop and on a phone |
