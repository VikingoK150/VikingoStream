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
