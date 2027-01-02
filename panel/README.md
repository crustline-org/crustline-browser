# The panel

Owners manage their servers at panel.opentrack.online without running a panel themselves. This program serves the page and talks to the servers.

- The server of an owner connects to the panel by itself, so no port has to be open for it. The protocol and what the panel may ask for are in [remote-panel.md](https://github.com/crustline-org/crustline-core/blob/main/docs/remote-panel.md) of the core. The settings of the server name the panel, or it does not connect.
- `sudo crustline-setup panel` on the machine of the server prints a link that works once and makes whoever opens it its owner.
- `/add` shows a command with a short code. The installer that it starts tells the page how it goes, and the page asks which game servers to connect and when to restart them. These servers belong to whoever has the page: the browser with its cookie, not the code. Several servers become a project with one card.
- Only a link or this page creates an account.
- People sign in with a passkey, which Windows Hello, a phone or a security key keeps. There are no passwords and no email addresses.
- An owner can give others access to the bans, or to everything except the list of people.
- Players and bans are kept on the server. The panel keeps the last overview and the first page of bans, to show something while the server is away, and decisions that the server has not heard of yet.

## Running

```sh
cargo run -- --address http://localhost:8090 --listen 127.0.0.1:8090
```

On the internet, a web server with a certificate stands before it and passes everything on. It has to allow requests of 30 seconds and runs on the same machine, because only then its `X-Forwarded-For` is believed: from it, the installer learns the public address of its machine. `--address` is what browsers and servers use. Changing its domain later makes all passkeys useless.

`panel.db` holds who may manage which server. Back it up. Links and sessions in it are hashed.

### In a container

`Dockerfile` makes an image that keeps the database in `/data` and listens on port 8090. The workflow `Panel image` builds it for a tag such as `panel-1`, or by hand, and puts it into the packages of this repository.

```sh
docker build -t panel -f panel/Dockerfile .   # in the root of the repository
docker run -v panel:/data -e PANEL_BACKUP=https://storage.bunnycdn.com/ZONE/panel -e PANEL_BACKUP_KEY=... panel
```

- **One instance only.** The connections of the servers are in its memory and the database is one file. An update means a short pause, after which the servers connect again by themselves.
- The image believes `X-Forwarded-For`, so only the proxy of the hosting may reach the port. At Bunny, that is a CDN endpoint and not an Anycast endpoint.
- With `PANEL_BACKUP`, changes are copied within ten minutes and when the panel stops: into `latest.db`, and into `day-00.db` to `day-29.db` for the last month. The key is the password of the storage zone. Copies hold the names of owners and players, so no pull zone may be connected to this storage.
- If the disk is new, the panel starts with `latest.db`. If the storage does not answer or the copy is damaged, it does not start at all, because an empty panel would replace the copy. To go back to an earlier day, stop the panel and put that file at `/data/panel.db`.

## When a Hub is down

Give the panel the webhook of a channel in `PANEL_ALERTS`, and it writes there when a Hub has not answered for three minutes, and once more when it is back. It asks the Hubs of `--hub` every minute, from another machine than theirs.

- In Fluxer, the settings of a channel make the webhook. Take a channel that only you read. Whoever has the address can write there, so keep it with the other secrets.
- Without `PANEL_ALERTS`, nobody is told.
- Nobody is told either when the panel itself is down.

## The servers for the site

`GET /servers.json` is what opentrack.online reads, because a browser does not accept the certificates of the Hubs. Once a minute the panel asks the Hubs for the servers with a node and for those from the official lists, and keeps what the signed list allows. `opentrack-approved` from the launcher decides that, so the site shows the same servers. Only the games in `src/servers.rs` are shown: a new one in `brand.json` of the launcher has to be added there.

- There are no addresses in it, only links that open the launcher.
- Approved pictures come from the Hubs as well, and the panel passes them on at `/servers/pictures/<SHA-256>`. If no Hub has one, `image` is its address in the folder that the signed list names.
- If all Hubs are silent, the last answer counts for ten minutes. After that, and without a signed list, the answer is 503 and the site shows its listed projects alone.

## Texts

They are in `page/i18n.js`, with English as the base. The language comes from the browser, and the menu at the bottom overrides it.

## Not there yet

- Bans on all servers of OpenTrack. A player has another key on each server, so the launcher needs a common one first.
- The reason why a card was refused.
