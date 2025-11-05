# Russh SFTP Workspace

This workspace contains SFTP implementations for Rust built on [Russh](https://github.com/warp-tech/russh).

## Workspace Members

### [russh-sftp-lib](./russh-sftp-lib)
SFTP protocol library providing client and server implementations.

### [russh-sftp-server](./russh-sftp-server) ⭐ NEW
Production-ready SFTP server binary with multi-user support.

## Quick Start

```bash
# Build the server
cargo build --release -p russh-sftp-server

# Add a user  
./target/release/russh-sftp-server add-user alice ~/.ssh/id_ed25519.pub

# Start server
./target/release/russh-sftp-server start --port 2222
```

See [russh-sftp-server/README.md](./russh-sftp-server/README.md) for full documentation.

## License

Apache-2.0
