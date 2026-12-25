# GTA server monitoring

A public list of GTA multiplayer servers that are online right now. It is an independent hub on the open Crustline network and is not part of the Crustline project site.

![The server list on a desktop screen](docs/preview-desktop.png)

## Status

This is the first working page. It reads its data from one JSON file, and that file holds sample servers. The service that fills it from real Hubs does not exist yet.

## Running

The page is plain HTML, CSS and JavaScript with no build step. Any static file server works:

```sh
python3 -m http.server 8080
```

Then open <http://localhost:8080>.

## What the page does

- Shows only servers that are online, sorted by the number of players.
- Splits servers by game: GTA San Andreas, GTA V and GTA VI.
- Filters by platform and by mode, and searches by name and tag.
- Shows uptime as the number of days in a row a server has stayed online.
- Turns each table row into a card on a phone.
- Reloads the data every minute.

## Data

`index.html` names the data source in `data-api` on the `<html>` element. The response is one JSON object:

| Field | Meaning |
|---|---|
| `updated_at` | When the data was collected, in ISO 8601 |
| `peak_today` | The highest number of players online today |
| `history_24h` | Players online over the last 24 hours, oldest first |
| `servers` | The servers that are online |

Each server has:

| Field | Meaning |
|---|---|
| `id` | A stable identifier |
| `name`, `tags` | What the owner calls the server |
| `game` | `gta-sa`, `gta-v` or `gta-vi` |
| `platform`, `mode` | For example `FiveM` and `Roleplay` |
| `players`, `max_players` | Players online and the limit |
| `uptime_days` | Days in a row the server has stayed online |
| `image` | The address of a small square picture, or `null` |
| `address` | `host:port`, copied when a player presses Connect |
| `connect_url` | A link that opens the game, or `null` |

## Structure

| File | Purpose |
|---|---|
| `index.html` | The page |
| `assets/styles.css` | The look: near black, bronze and warm white |
| `assets/app.js` | Loading, filtering and rendering |
| `data/servers.sample.json` | Sample data |
| `docs/` | Screenshots of the page on a desktop and on a phone |
