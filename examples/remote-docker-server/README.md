# Remote computer server example

This folder runs one Linux desktop computer in Docker on your own Linux VM. It publishes that computer through Caddy at `https://computer.example.com` so you can add it in Pasokon by address and token.

```mermaid
flowchart LR
  P["Pasokon"] -- "https 443" --> C["Caddy"]
  C -- "private" --> D["desktop"]
```

## Before you start

- A Linux VM with at least 2 CPUs, 6 GB memory and 20 GB disk.
- Docker Engine 28 or newer with the Compose plugin and its default iptables firewall. With an older version the desktop may not find names after `firewall.sh` when the VM's own DNS server has a private address, as on most clouds.
- A domain name that points to the VM's address (this guide uses `computer.example.com`; use your own domain in its place).
- Ports 80 and 443 open in your cloud firewall, port 22 only for you, and nothing else.
- Copy this folder (for example `examples/remote-docker-server/` from the pasokon repository) to `/opt/pasokon-remote` on the VM and run the commands below there.

## Start it

```sh
cp .env.example .env
chmod 600 .env
openssl rand -hex 32
```

Edit `.env`: set `DOMAIN` to your domain and `CUA_ENV_TOKEN` to the token printed by `openssl rand -hex 32`.

```sh
sudo sh firewall.sh
docker compose up -d
```

The firewall comes first, so the desktop never runs without it.

## Keep the firewall after a reboot

Create `/etc/systemd/system/pasokon-firewall.service`:

```ini
[Unit]
Description=Pasokon remote desktop firewall
After=ufw.service firewalld.service nftables.service netfilter-persistent.service
Before=docker.service

[Service]
Type=oneshot
ExecStart=/bin/sh /opt/pasokon-remote/firewall.sh
RemainAfterExit=yes

[Install]
WantedBy=multi-user.target
```

It runs before Docker, because Docker starts the desktop again while it starts itself. Then enable it:

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now pasokon-firewall.service
```

If you copied the folder somewhere else, change the path in `ExecStart`.

## Check it

```sh
docker compose ps
curl -i https://computer.example.com/
```

`docker compose ps` shows the desktop as healthy. `curl` answers `404` for `/` (only Cua's API and media paths are open).

## Add it in Pasokon

Choose New computer, then Remote address. Enter `https://computer.example.com` and the token from `.env`.

## Update or restart

Use the image versions from the Pasokon version you run: copy the `image:` lines into `compose.yaml` from the same version of this repository. Then:

```sh
docker compose pull
docker compose up -d
```

To restart without pulling, run `docker compose restart`.

## Change the token

Edit `CUA_ENV_TOKEN` in `.env`, then run:

```sh
docker compose up -d
```

Remove the computer in Pasokon and add it again with the new token.

## Stop and remove

```sh
docker compose down
```

stops the server and keeps its files. To remove it and delete its files:

```sh
docker compose down -v
```

## Without a public address

Tailscale Serve and Cloudflare Tunnel are options we have not tested. Cloudflare's documentation says gRPC on a public hostname is not supported; Cua has a fallback that may work. Cloudflare ends the encryption, so it can read the traffic, the token included.

## Safety

- The token gives full control of the computer, so treat it like a root password.
- Never publish port 3211. Only Caddy's ports 80 and 443 are published.
- Docker's published ports pass ufw, so use the cloud's firewall.
- Run one VM for this only.
- Everybody with the token shares one computer.

Tested with a local certificate; live video over a real public certificate is not tested yet.
