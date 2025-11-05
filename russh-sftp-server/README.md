# russh-sftp-server

A production-ready, multi-user SFTP server built on top of [russh-sftp](../russh-sftp-lib).

## Features

- 🔐 **SSH Public Key Authentication** - Secure authentication using SSH keys
- 👥 **Multi-User Support** - Each user has their own isolated home directory
- 🔒 **Security** - Path traversal protection and user isolation
- 📝 **Persistent Configuration** - Users and settings stored in JSON
- 🚀 **Simple CLI** - Easy-to-use command-line interface
- ⚡ **Full SFTP Protocol** - All 18 SFTP operations implemented

## Quick Start

### Build

```bash
cargo build --release -p russh-sftp-server
```

### Generate SSH Keys

```bash
ssh-keygen -t ed25519 -f ~/.ssh/alice_key -N ""
```

### Add a User

```bash
./target/release/russh-sftp-server add-user alice ~/.ssh/alice_key.pub
```

### Start the Server

```bash
# Start on port 2222 (no root required)
./target/release/russh-sftp-server start --port 2222

# Or on standard SSH port 22 (requires root)
sudo ./target/release/russh-sftp-server start --port 22
```

### Connect

```bash
sftp -P 2222 -i ~/.ssh/alice_key alice@localhost
```

## Usage

### Commands

```bash
# Server Management
russh-sftp-server start [--host HOST] [--port PORT]    # Start server
russh-sftp-server stop                                  # Stop server

# User Management
russh-sftp-server add-user <username> <ssh-key-path>   # Add user
russh-sftp-server remove-user <username>                # Remove user
russh-sftp-server list-users                            # List all users
```

### Examples

```bash
# Start server on custom port
russh-sftp-server start --host 0.0.0.0 --port 2222

# Add multiple users
russh-sftp-server add-user alice ~/.ssh/alice.pub
russh-sftp-server add-user bob ~/.ssh/bob.pub

# List configured users
russh-sftp-server list-users

# Stop the server
russh-sftp-server stop
```

## Directory Structure

```
.sftp_server/          # Server configuration directory
├── users.json         # User database (usernames & public keys)
├── host_key           # Server host key (Ed25519)
└── server.pid         # Running server PID

sftp_data/             # User home directories
├── alice/             # Alice's isolated directory
└── bob/               # Bob's isolated directory
```

## SFTP Operations Supported

| Operation | Description | Status |
|-----------|-------------|--------|
| `init` | SFTP protocol initialization | ✅ |
| `open` | Open files with flags (read/write/create/truncate) | ✅ |
| `close` | Close file/directory handles | ✅ |
| `read` | Read data from files | ✅ |
| `write` | Write data to files | ✅ |
| `opendir` | Open directory for reading | ✅ |
| `readdir` | Read directory contents | ✅ |
| `remove` | Delete files | ✅ |
| `mkdir` | Create directories | ✅ |
| `rmdir` | Remove directories | ✅ |
| `realpath` | Resolve canonical path | ✅ |
| `stat` | Get file attributes | ✅ |
| `lstat` | Get file attributes (no symlink follow) | ✅ |
| `fstat` | Get file attributes from handle | ✅ |
| `setstat` | Set file attributes | ✅ |
| `fsetstat` | Set file attributes from handle | ✅ |
| `rename` | Rename/move files and directories | ✅ |
| `readlink` | Read symlink target | ✅ |
| `symlink` | Create symbolic links | ✅ |

## Security

- **SSH Key Authentication Only** - No password authentication
- **User Isolation** - Each user is jailed to their home directory
- **Path Traversal Prevention** - All paths validated to prevent directory escaping
- **Persistent Host Key** - Server identity remains consistent across restarts

## Configuration

The server stores configuration in `.sftp_server/`:
- `users.json` - User database with public keys
- `host_key` - Server's Ed25519 private key
- `server.pid` - Process ID when server is running

User data is stored in `sftp_data/<username>/`.

## Troubleshooting

### Server Won't Start
```bash
# Check if already running
cat .sftp_server/server.pid

# Remove stale PID file if needed
rm .sftp_server/server.pid
```

### Authentication Fails
- Verify the public key was added correctly
- Check you're using the correct private key
- Ensure the username matches

### Permission Denied
- Check file permissions in user's home directory
- Verify user has ownership of files

## Development

This is part of the russh-sftp workspace:

```bash
# Build the entire workspace
cargo build --all

# Run tests
cargo test --all

# Build release version
cargo build --release --all
```

## Roadmap

- [ ] Configuration file support (TOML/JSON)
- [ ] User groups and permissions
- [ ] Quota management
- [ ] Activity logging
- [ ] Rate limiting
- [ ] TLS/encryption options

## License

Apache-2.0

## Related Projects

- [russh-sftp](../russh-sftp-lib) - The underlying SFTP library
- [russh](https://github.com/warp-tech/russh) - SSH library for Rust

## Contributing

This is currently a fork of [russh-sftp](https://github.com/AspectUnk/russh-sftp). Contributions are welcome!
