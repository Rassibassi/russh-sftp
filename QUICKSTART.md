# Quick Start Guide - Full SFTP Server

Get your multi-user SFTP server running in 5 minutes!

## Prerequisites

- Rust toolchain installed
- SSH client (sftp command or any SFTP client)

## Quick Setup

### 1. Build the Server

```bash
cargo build --example full_server --release
```

### 2. Create an Alias (Optional but Convenient)

```bash
alias sftp-server="./target/release/examples/full_server"
```

### 3. Generate SSH Keys for Users

```bash
# Generate keys for your first user
ssh-keygen -t ed25519 -f ~/.ssh/alice_key -N ""
```

This creates:
- `~/.ssh/alice_key` (private key - give to user)
- `~/.ssh/alice_key.pub` (public key - add to server)

### 4. Add User to Server

```bash
sftp-server add-user alice ~/.ssh/alice_key.pub
```

### 5. Start the Server

```bash
# Start on port 2222 (no root required)
sftp-server start --port 2222

# Or on standard SSH port 22 (requires root)
sudo sftp-server start --port 22
```

### 6. Connect!

```bash
# Connect with command-line sftp client
sftp -P 2222 -i ~/.ssh/alice_key alice@localhost

# Or with scp
scp -P 2222 -i ~/.ssh/alice_key myfile.txt alice@localhost:/
```

## Common Commands

### Server Management

```bash
# List all users
sftp-server list-users

# Add a new user
sftp-server add-user bob ~/.ssh/bob_key.pub

# Remove a user
sftp-server remove-user bob

# Stop the server
sftp-server stop
```

### SFTP Client Commands

Once connected via `sftp`:

```bash
ls                    # List files
pwd                   # Current directory
mkdir mydir           # Create directory
cd mydir              # Change directory
put localfile.txt     # Upload file
get remotefile.txt    # Download file
rm file.txt           # Delete file
rename old.txt new.txt # Rename/move file
rmdir mydir           # Remove directory
bye                   # Disconnect
```

## Quick Test

Run the comprehensive test suite:

```bash
./test_full_server.sh
```

This will:
- Build the server
- Add test users
- Start the server
- Test all SFTP operations
- Verify user isolation
- Clean up automatically

## Configuration Files

The server creates these directories:

```
.sftp_server/          # Server config
├── users.json         # User database
├── host_key           # Server SSH key
└── server.pid         # Running server PID

sftp_data/             # User home directories
├── alice/             # Alice's files
└── bob/               # Bob's files
```

## Using with FileZilla

1. Open FileZilla
2. File → Site Manager → New Site
3. Protocol: SFTP
4. Host: localhost (or your server IP)
5. Port: 2222 (or whatever you configured)
6. Logon Type: Key file
7. User: alice (or your username)
8. Key file: Browse to private key (~/.ssh/alice_key)
9. Click Connect

## Security Notes

- Users can only access their own home directory
- Only SSH key authentication (no passwords)
- Path traversal attacks are prevented
- Each user is completely isolated

## Troubleshooting

**Server won't start:**
```bash
# Check if already running
cat .sftp_server/server.pid

# Remove stale PID file if needed
rm .sftp_server/server.pid
```

**Authentication fails:**
```bash
# Verify key format
ssh-keygen -l -f ~/.ssh/alice_key.pub

# Check user is in database
sftp-server list-users
```

**Permission denied:**
```bash
# Check file ownership in user's directory
ls -la sftp_data/alice/
```

## Next Steps

- Read the full documentation: `examples/FULL_SERVER_README.md`
- Check the implementation: `examples/full_server.rs`
- Run the test suite: `./test_full_server.sh`

## Example Multi-User Scenario

```bash
# Setup for a team
ssh-keygen -t ed25519 -f keys/alice -N ""
ssh-keygen -t ed25519 -f keys/bob -N ""
ssh-keygen -t ed25519 -f keys/charlie -N ""

sftp-server add-user alice keys/alice.pub
sftp-server add-user bob keys/bob.pub
sftp-server add-user charlie keys/charlie.pub

# Start server
sftp-server start --port 2222

# Team members can now connect
# Alice: sftp -P 2222 -i keys/alice alice@server.com
# Bob: sftp -P 2222 -i keys/bob bob@server.com
# Charlie: sftp -P 2222 -i keys/charlie charlie@server.com
```

Each team member has their own isolated directory and cannot access others' files!
