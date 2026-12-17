---
title: Self-host LettAi Server
description: Build and run LettAi Server, set up two HTTPS origins, and back up and restore your data.
sidebar:
  label: Self-hosting
---

LettAi Server hosts the browser workspace for multiple users. Each user gets a separate mailbox store, including server-persisted local folders with `.eml`/`.mbox` browser import (up to 100 files and 64 MiB per upload; keep reverse-proxy body limits at least `64m`) and streaming `.eml`/`.mbox` downloads. Run one instance on a machine with persistent local storage and give it two HTTPS origins, one for the workspace and one for isolated mail content.

## Deploy with Compose

From the repository root, prepare the bind mounts on the Linux host. The container runs as UID and GID 10001. Generate the key once and keep a separate protected copy.

```sh
umask 077
mkdir -p lettai-data secrets
(set -C; openssl rand -hex 32 > secrets/lettai-master-key)
sudo chown 10001:10001 lettai-data secrets/lettai-master-key
sudo chmod 0400 secrets/lettai-master-key
```

Create a `.env` file beside `compose.example.yaml` with your origins and the proxy peer address as seen by the container. The example peer below must be replaced with the actual address, such as the Docker bridge gateway for a host proxy. Publish only ports 80 and 443 at the proxy.

```dotenv
LETTAI_PUBLIC_ORIGIN=https://mail.example.com
LETTAI_BODY_ORIGIN=https://mail-body.example.net
LETTAI_TRUSTED_PROXIES=172.17.0.1/32
```

```sh
docker compose -f compose.example.yaml up -d --build
docker compose -f compose.example.yaml ps
docker compose -f compose.example.yaml exec lettai cat /data/auth/local-setup.token
```

With local sign-in enabled, enter the one-time token on the workspace setup page and save your TOTP recovery codes. Local mode creates a single administrator account: once the token is used, there is no way to add a local account, and multi-user hosting requires OIDC. For OIDC, register `https://mail.example.com/api/v1/auth/oidc/callback` at the identity provider and configure its issuer and client ID. Set the following options on the `lettai` service under `environment` and recreate the container when you change them.

## Environment variables

| Variable | Purpose and default |
| --- | --- |
| `LETTAI_BIND`, `LETTAI_BODY_BIND` | Listen on `0.0.0.0:8080` and `0.0.0.0:8081` by default. Compose publishes each port on the host loopback. |
| `LETTAI_PUBLIC_ORIGIN`, `LETTAI_BODY_ORIGIN` | Bare, distinct public HTTPS origins. Without explicit values the binary uses HTTP loopback and the listener ports. |
| `LETTAI_TRUSTED_PROXIES` | Comma-separated peer IPs or CIDRs trusted for `X-Forwarded-For`. Defaults to loopback. Use the narrowest range and overwrite incoming forwarding headers at the public proxy. |
| `LETTAI_DATA_DIR`, `LETTAI_STATIC_DIR` | Persistent data and built frontend. The image uses `/data` and `/app/static`. |
| `LETTAI_MASTER_KEY_FILE` or `LETTAI_MASTER_KEY` | Required 32-byte key in hex, Base64 or Base64url. The file form reads a read-only secret mounted outside `/data`. |
| `LETTAI_AUTH_MODE` | `local`, `oidc` or `both`. Defaults to `local`, or `both` when OIDC is configured. `local` creates one administrator account and cannot add local users; multi-user hosting needs OIDC. |
| `LETTAI_OIDC_ISSUER`, `LETTAI_OIDC_CLIENT_ID`, `LETTAI_OIDC_CLIENT_SECRET_FILE` | HTTPS issuer, client ID and optional client secret file. `LETTAI_OIDC_CLIENT_SECRET` also accepts the secret directly. |
| `LETTAI_OIDC_REDIRECT_URI`, `LETTAI_OIDC_SCOPES` | Defaults to the main origin plus `/api/v1/auth/oidc/callback`, and `openid profile email`. |
| `LETTAI_OIDC_PROVIDER_NAME`, `LETTAI_OIDC_ROLE_CLAIM`, `LETTAI_OIDC_ALLOWED_SUBS` | Display name, optional role claim and comma-separated allowed subjects. An empty subject list admits identities from the configured issuer. |
| `LETTAI_MAX_ACTIVE_USERS`, `LETTAI_IDLE_EVICT_SECS` | Active runtime limit and idle eviction threshold. Default to 64 and 1800 seconds. |
| `LETTAI_REMOTE_MCP_ENABLED`, `LETTAI_MCP_OAUTH_MODE` | Default to `false` and `disabled` (`none` is equivalent). Remote MCP requires an explicit choice of `builtin` or `external_oidc`. |
| `LETTAI_MCP_OAUTH_SCOPES` | External OIDC resource scopes. Defaults to the configured OIDC scopes. |
| `LETTAI_MCP_OAUTH_DCR_ENABLED`, `LETTAI_MCP_OAUTH_DCR_ALLOWED_HOSTS` | DCR is off by default. Enabling it requires remote MCP, built-in OAuth and a nonempty comma-separated list of exact callback hosts. |
| `LETTAI_ALLOWED_PRIVATE_HOSTS`, `LETTAI_ALLOW_PRIVATE_OUTBOUND` | Exact hostnames or IPs allowed to reach private addresses, and a broad private-network opt-in. Default to an empty list and `false`. Link-local and known EC2 IPv6 metadata addresses remain blocked. |
| `LETTAI_ALLOW_CUSTOM_PROXIES` | Defaults to `false`. Enable it for trusted SOCKS5 or HTTP CONNECT proxies configured on the relevant account or service. A private proxy also needs a private host exception. |

### Enable optional access

To expose remote MCP, set `LETTAI_REMOTE_MCP_ENABLED=true` and choose the OAuth mode explicitly. Use `builtin` for LettAi's own consent page, or configure an OIDC issuer and choose `external_oidc`. Then enable MCP for the user in Web Settings. Copy the endpoint from the MCP settings page.

For dynamic registration, additionally set `LETTAI_MCP_OAUTH_DCR_ENABLED=true` in built-in mode and set `LETTAI_MCP_OAUTH_DCR_ALLOWED_HOSTS` to your clients' exact callback hostnames. Each callback must use HTTPS or loopback HTTP. The list uses exact host matching without wildcards or implicit subdomains.

For private mail, identity or AI endpoints, set `LETTAI_ALLOWED_PRIVATE_HOSTS` to just the trusted hosts. Use the broad setting only on an instance whose users you trust to reach its private network. Enable custom proxies separately. Web Account & Security and MCP Settings show the instance's current choices.

### Network compatibility

A local TUN proxy such as Clash/Mihomo or sing-box resolves IMAP, SMTP and remote-image hosts into its own fake-IP ranges (`198.18.0.0/15`, `2001:2::/48`). LettAi accepts those addresses only when the target is given as a hostname: TLS still verifies the certificate for that name, so the mapping cannot redirect the connection to an unverified peer. A target written as a literal fake-IP address is still rejected, and link-local and cloud metadata addresses stay blocked.

Where the proxy offers a SOCKS5 or HTTP CONNECT endpoint, configure it on the account or service instead and let the proxy resolve the name, rather than relying on the fake-IP range.

## Terminate TLS on two origins

Point both DNS names to the reverse proxy. Keep its upstreams separate. Do not share cookies between origins, log body URLs containing temporary tokens, or strip LettAi's isolation headers. Serve both origins over HTTPS and preserve the host and scheme when forwarding.

### Caddy

```caddyfile
mail.example.com {
    reverse_proxy 127.0.0.1:8080 {
        header_up X-Forwarded-For {http.request.remote.host}
    }
}

mail-body.example.net {
    log {
        output discard
    }
    reverse_proxy 127.0.0.1:8081
}
```

### Nginx

Supply certificates for both DNS names using your certificate manager.

```nginx
server {
    listen 443 ssl;
    server_name mail.example.com;
    ssl_certificate /etc/letsencrypt/live/mail.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/mail.example.com/privkey.pem;
    client_max_body_size 64m;

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-Proto https;
        proxy_set_header X-Forwarded-For $remote_addr;
        proxy_buffering off;
        proxy_read_timeout 3600s;
    }
}

server {
    listen 443 ssl;
    server_name mail-body.example.net;
    ssl_certificate /etc/letsencrypt/live/mail-body.example.net/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/mail-body.example.net/privkey.pem;
    access_log off;

    location / {
        proxy_pass http://127.0.0.1:8081;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-Proto https;
    }
}
```

## Back up and restore

Stop LettAi before copying `/data` for a consistent snapshot of SQLite, attachments and credentials. Include `auth/lettai-auth.sqlite3`, each `users/<UUID>/lettai.sqlite3`, its `vault.enc`, and all other files under `/data`. Keep the matching master key in a separate protected backup. An online SQLite backup with the SQLite `.backup` command is consistent for one database, but it does not capture attachments or provide a whole-instance snapshot. Avoid copying an individual SQLite file while it is being written.

```sh
docker compose -f compose.example.yaml stop lettai
sudo tar -czf lettai-data-backup.tar.gz lettai-data
sudo chmod 0600 lettai-data-backup.tar.gz
docker compose -f compose.example.yaml start lettai
```

To restore, stop the target instance, extract the archive into an empty data directory, restore its ownership for UID/GID 10001 and mount the matching master key. Preserve the user directory names and restore the authentication database together with tenant data. Start once and verify sign-in, a known message and attachment, and a mailbox connection.

## Build amd64 and arm64 images

Docker Buildx can build each target with the repository's Dockerfile. For a multi-platform push, configure a builder with both platforms available through native workers or emulation, and authenticate to your registry. Replace the image name with a registry and repository you control.

```sh
docker buildx build --platform linux/amd64,linux/arm64 \
  --tag registry.example.com/team/lettai-server:your-tag --push .
docker buildx imagetools inspect registry.example.com/team/lettai-server:your-tag
# Build a single platform into the local image store instead.
docker buildx build --platform linux/arm64 --tag lettai-server:local --load .
```

For a registry image, set `LETTAI_IMAGE` in `.env`, then use `docker compose -f compose.example.yaml pull` and `docker compose -f compose.example.yaml up -d --no-build`.
