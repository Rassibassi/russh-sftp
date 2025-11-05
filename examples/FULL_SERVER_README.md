# Full SFTP Server Example

A production-ready SFTP server implementation with multi-user support, SSH key authentication, and a convenient CLI wrapper.

## Features

### Complete SFTP Protocol Support
- ✅ File operations: upload, download, delete, move/rename
- ✅ Directory operations: list, create, delete
- ✅ File attributes: stat, lstat, fstat, setstat, fsetstat
- ✅ Symlink support: create and read symlinks
- ✅ Path resolution with security (prevents directory traversal)
- ✅ Proper EOF and error handling

### Multi-User System
- Multiple users with individual SSH key authentication
- Per-user home directories (isolated storage)
- Persistent user database (JSON file)
- Users are jailed to their home directory

### Server Management
- Start/stop server control
- Persistent host key (Ed25519)
- PID file management
- User management (add/remove users)

## Building

```bash
cargo build --example full_server --release
```

The binary will be available at:
```
target/release/examples/full_server
```

## Usage

### 1. Add Users

First, generate SSH keys for your users (if they don't have them):

```bash
# Generate a new SSH key pair
ssh-keygen -t ed25519 -f ~/.ssh/testuser_key -N ""
```

Add a user to the SFTP server:

```bash
./target/release/examples/full_server add-user alice ~/.ssh/testuser_key.pub
```

This will:
- Add the user 'alice' to the user database
- Create a home directory at `sftp_data/alice/`
- Store the SSH public key for authentication

### 2. List Users

```bash
./target/release/examples/full_server list-users
```

### 3. Start the Server

```bash
# Start on default port 2222
./target/release/examples/full_server start

# Or specify custom host/port
./target/release/examples/full_server start --host 0.0.0.0 --port 22
```

The server will:
- Load or generate a host key
- Load the user database
- Start listening for connections
- Create a PID file for management

### 4. Connect to the Server

Users can connect with any SFTP client:

```bash
# Using sftp command-line client
sftp -P 2222 -i ~/.ssh/testuser_key alice@localhost

# Using scp to upload files
scp -P 2222 -i ~/.ssh/testuser_key myfile.txt alice@localhost:/

# Using FileZilla or other GUI clients
# Protocol: SFTP
# Host: localhost
# Port: 2222
# User: alice
# Use SSH key authentication with the private key
```

### 5. SFTP Operations

Once connected, you can use all standard SFTP commands:

```bash
sftp> ls                    # List files
sftp> pwd                   # Print working directory
sftp> mkdir test            # Create directory
sftp> cd test               # Change directory
sftp> put localfile.txt     # Upload file
sftp> get remotefile.txt    # Download file
sftp> rm file.txt           # Delete file
sftp> rename old.txt new.txt # Rename/move file
sftp> rmdir test            # Remove directory
sftp> ln -s target link     # Create symlink
sftp> quit                  # Disconnect
```

### 6. Stop the Server

```bash
./target/release/examples/full_server stop
```

### 7. Remove Users

```bash
./target/release/examples/full_server remove-user alice

# Note: This doesn't delete the user's home directory
# Remove it manually if needed:
rm -rf sftp_data/alice
```

## Directory Structure

```
.sftp_server/          # Server configuration directory
├── users.json         # User database (usernames & public keys)
├── host_key           # Server host key (Ed25519)
└── server.pid         # PID file when server is running

sftp_data/             # User home directories
├── alice/             # Alice's isolated directory
├── bob/               # Bob's isolated directory
└── charlie/           # Charlie's isolated directory
```

## Testing the Full Server

Here's a comprehensive test script:

```bash
#!/bin/bash
set -e

echo "=== Full SFTP Server Test ==="

# Build the server
echo "Building server..."
cargo build --example full_server --release

SERVER="./target/release/examples/full_server"

# Generate test SSH keys
echo "Generating test SSH keys..."
mkdir -p test_keys
ssh-keygen -t ed25519 -f test_keys/user1 -N "" -q
ssh-keygen -t ed25519 -f test_keys/user2 -N "" -q

# Add users
echo "Adding users..."
$SERVER add-user testuser1 test_keys/user1.pub
$SERVER add-user testuser2 test_keys/user2.pub

# List users
echo "Current users:"
$SERVER list-users

# Start server in background
echo "Starting server..."
$SERVER start --port 2222 &
SERVER_PID=$!
sleep 2

# Test connection and operations
echo "Testing SFTP operations..."

# Create test file
echo "Hello from SFTP!" > test_upload.txt

# Test with user1
echo "Testing with user1..."
sftp -P 2222 -i test_keys/user1 -o StrictHostKeyChecking=no testuser1@localhost <<EOF
ls
mkdir testdir
cd testdir
put test_upload.txt
ls
get test_upload.txt downloaded.txt
rename test_upload.txt renamed.txt
ls
rm renamed.txt
cd ..
rmdir testdir
bye
EOF

echo "Verifying downloaded file..."
if [ -f downloaded.txt ]; then
    echo "✓ File operations successful!"
    cat downloaded.txt
    rm downloaded.txt
fi

# Stop server
echo "Stopping server..."
$SERVER stop

# Cleanup
echo "Cleaning up..."
rm -rf test_keys test_upload.txt sftp_data .sftp_server

echo "=== Test completed successfully! ==="
```

Save this as `test_full_server.sh` and run:

```bash
chmod +x test_full_server.sh
./test_full_server.sh
```

## Security Features

1. **SSH Key Authentication Only**: No password authentication
2. **User Isolation**: Each user is jailed to their home directory
3. **Path Traversal Prevention**: All paths are validated to prevent escaping the home directory
4. **Persistent Host Key**: Server identity remains consistent across restarts

## Architecture

### Components

1. **User Management** (`UserDatabase`)
   - Stores user credentials in JSON format
   - Validates SSH public keys
   - Persists changes to disk

2. **SSH Server** (`Server`, `SshSession`)
   - Handles SSH authentication
   - Manages client connections
   - Routes SFTP subsystem requests

3. **SFTP Handler** (`SftpSession`)
   - Implements all SFTP protocol operations
   - Manages file and directory handles
   - Provides filesystem access within user's home directory

4. **CLI** (`main`)
   - Command-line interface for server management
   - User administration commands
   - Server lifecycle control

### SFTP Operations Implemented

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

## Troubleshooting

### "Server is already running"
```bash
# Check if server is actually running
cat .sftp_server/server.pid
ps aux | grep full_server

# If it's stuck, manually remove PID file
rm .sftp_server/server.pid
```

### "Authentication failed"
- Ensure the public key was added correctly
- Check that you're using the correct private key
- Verify the username matches the one added to the server

### "Permission denied" errors
- Check file permissions in the user's home directory
- Ensure the user has appropriate ownership of files

### "Cannot start server on port 22"
- Port 22 requires root privileges
- Use port 2222 or higher for non-root operation
- Or run with sudo: `sudo ./target/release/examples/full_server start --port 22`

## Performance Considerations

- File reads/writes are buffered for efficiency
- Directory listings are batched (100 entries at a time)
- Multiple concurrent connections are supported
- Each user session is isolated with separate state

## Future Enhancements

Possible improvements:
- [ ] User groups and permissions
- [ ] Quota management per user
- [ ] Activity logging and audit trail
- [ ] Rate limiting
- [ ] Configuration file support
- [ ] TLS/encryption options
- [ ] Chroot support for additional security
- [ ] Integration with system users

## License

Same as the russh-sftp project (Apache-2.0)
