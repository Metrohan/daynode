# Installation & Deployment Guide

Compilation should always happen on a development machine, never on EVNODE. Only the compiled binary or container image should be deployed to EVNODE.

## Option 1: Docker Compose (Recommended for EVNODE)

### 1. Build image on development machine

```bash
docker build -t daynode:latest .
docker save daynode:latest | gzip > daynode-image.tar.gz
```

Transfer `daynode-image.tar.gz` and `docker-compose.yml` to EVNODE, then on EVNODE:

```bash
gunzip -c daynode-image.tar.gz | docker load
cp .env.example .env
# Edit .env (set DAYNODE_COOKIE_SECURE=true if behind HTTPS reverse proxy)
docker compose up -d
```

The provided `docker-compose.yml` enforces:
- Non-root user (`uid 10001`)
- Memory limit (`96m`) and CPU limit (`1.0`)
- Persistent volume `daynode_data:/data`
- Health check on `GET /healthz`

## Option 2: Standalone Binary + systemd

### 1. Build release binary on development machine

`.cargo/config.toml` already enforces `-C target-cpu=x86-64`:

```bash
CFLAGS="-march=x86-64" cargo build --release --locked
```

### 2. Install on EVNODE (Debian 13)

```bash
sudo useradd --system --home /var/lib/daynode --shell /usr/sbin/nologin daynode
sudo mkdir -p /var/lib/daynode /etc/daynode
sudo chown daynode:daynode /var/lib/daynode

sudo install -m 755 target/release/daynode /usr/local/bin/daynode
sudo install -m 644 deploy/daynode.service /etc/systemd/system/daynode.service
sudo cp .env.example /etc/daynode/daynode.env
sudo chown root:daynode /etc/daynode/daynode.env
sudo chmod 640 /etc/daynode/daynode.env

sudo systemctl daemon-reload
sudo systemctl enable --now daynode
sudo systemctl status daynode
```

## Remote Access (NetBird & HTTPS)

- Bind `DAYNODE_HOST=127.0.0.1` and place a lightweight reverse proxy (Caddy or Nginx) in front on your NetBird interface with HTTPS enabled, then set `DAYNODE_COOKIE_SECURE=true`.
- If accessing directly over HTTP inside a private NetBird mesh without TLS termination, keep `DAYNODE_COOKIE_SECURE=false` so browsers send the session cookie.
- Application-level authentication remains mandatory regardless of network isolation.

## Environment Variables

| Variable | Default | Description |
| --- | --- | --- |
| `DAYNODE_HOST` | `127.0.0.1` | Bind address |
| `DAYNODE_PORT` | `8080` | HTTP listen port |
| `DAYNODE_DATABASE_URL` | `sqlite://./data/daynode.db?mode=rwc` | SQLite database URL |
| `DAYNODE_DEFAULT_TIMEZONE` | `Europe/Istanbul` | Default IANA timezone for new users |
| `DAYNODE_COOKIE_SECURE` | `false` | Set `true` behind HTTPS |
| `DAYNODE_SESSION_DAYS` | `30` | Persistent session lifetime (1–365) |
| `RUST_LOG` | `daynode=info,tower_http=info` | Tracing filter |
