# Ubuntu 24.04 rendezvous deployment

On the VPS, install Rust using rustup and the Ubuntu build tools. Copy the repository to the VPS, then run:

```bash
sudo apt update
sudo apt install build-essential curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
. "$HOME/.cargo/env"
cargo build --release -p vikingo-rendezvous
sudo install -m 0755 target/release/vikingo-rendezvous /usr/local/bin/
sudo install -m 0644 deploy/vikingo-rendezvous.service /etc/systemd/system/
sudo install -m 0600 /dev/null /etc/vikingo-rendezvous.env
sudoedit /etc/vikingo-rendezvous.env
```

Set `VPS_SECRET=your-long-random-secret` in the environment file. Use a separate, strong session token on both endpoints. The registration secret is transmitted to the VPS and should never be reused as the E2E token.

```bash
sudo ufw allow 38810/udp
sudo systemctl daemon-reload
sudo systemctl enable --now vikingo-rendezvous
sudo systemctl status vikingo-rendezvous
sudo journalctl -u vikingo-rendezvous -f
```

Only UDP 38810 is required at the VPS. Configure the identical VPS address, host ID and VPS secret on both launchers. The endpoint session token is separate.

## VikingoCloud v2.2 (cuentas, hosts y códigos)

Compila dentro del mismo repositorio en Ubuntu 24.04. SQLite se incluye con la
feature bundled. El directorio privado de datos se administra por systemd.

```bash
cargo build --release -p vikingo-cloud
sudo install -m 0755 target/release/vikingo-cloud /usr/local/bin/
sudo install -m 0644 deploy/vikingo-cloud.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now vikingo-cloud
curl http://127.0.0.1:38820/health
sudo apt install caddy
sudo install -m 0644 deploy/Caddyfile.example /etc/caddy/Caddyfile
sudo caddy validate --config /etc/caddy/Caddyfile
sudo systemctl enable --now caddy
sudo systemctl reload caddy
curl https://stream.vikingonet.com/health
```

Configura DNS de stream.vikingonet.com hacia el VPS y permite TCP 80/443
para Caddy. Conserva UDP 38810 para rendezvous. Mantén TCP 38820 en loopback.
El ejemplo sobrescribe X-Real-IP con la dirección del cliente para el límite de
solicitudes. Evita registrar URLs completas que contengan poll_secret.

El servidor puede recibir un --default-vps opcional y VPS_SECRET mediante
/etc/vikingo-rendezvous.env (permisos 0600). El host debe configurar y usar
el rendezvous correspondiente. Haz copias privadas de
/var/lib/vikingo-cloud/vikingo-cloud.db mediante un backup SQLite consistente;
la base contiene perfiles y credenciales de conexión. Protege el VPS y usa HTTPS.
Las contraseñas usan Argon2id y los tokens de sesión se almacenan como hashes.
La nube almacena el perfil de conexión para compartirlo tras aprobación.
