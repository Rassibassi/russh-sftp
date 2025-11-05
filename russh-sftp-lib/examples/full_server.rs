use anyhow::{anyhow, bail, Context, Result};
use log::{error, info, warn, LevelFilter};
use russh::keys::ssh_key::rand_core::OsRng;
use russh::server::{Auth, Msg, Server as _, Session};
use russh::{Channel, ChannelId};
use russh_sftp::protocol::{
    Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, Status, StatusCode,
    Version,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Read as _, Write as _};
use std::net::SocketAddr;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};
use tokio::sync::Mutex;

const CONFIG_DIR: &str = ".sftp_server";
const USERS_FILE: &str = "users.json";
const HOST_KEY_FILE: &str = "host_key";
const PID_FILE: &str = "server.pid";
const DATA_DIR: &str = "sftp_data";

// ============================================================================
// User Management
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
struct User {
    username: String,
    public_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct UserDatabase {
    users: Vec<User>,
}

impl UserDatabase {
    fn load() -> Result<Self> {
        let path = Path::new(CONFIG_DIR).join(USERS_FILE);
        if !path.exists() {
            return Ok(Self::default());
        }
        let content = fs::read_to_string(&path)?;
        let db = serde_json::from_str(&content)?;
        Ok(db)
    }

    fn save(&self) -> Result<()> {
        fs::create_dir_all(CONFIG_DIR)?;
        let path = Path::new(CONFIG_DIR).join(USERS_FILE);
        let content = serde_json::to_string_pretty(self)?;
        fs::write(&path, content)?;
        Ok(())
    }

    fn add_user(&mut self, username: String, public_key: String) -> Result<()> {
        if self.users.iter().any(|u| u.username == username) {
            bail!("User '{}' already exists", username);
        }
        self.users.push(User {
            username,
            public_key,
        });
        self.save()?;
        Ok(())
    }

    fn remove_user(&mut self, username: &str) -> Result<()> {
        let original_len = self.users.len();
        self.users.retain(|u| u.username != username);
        if self.users.len() == original_len {
            bail!("User '{}' not found", username);
        }
        self.save()?;
        Ok(())
    }

    fn verify_user(&self, username: &str, public_key: &russh::keys::PublicKey) -> bool {
        use log::debug;
        self.users
            .iter()
            .any(|u| {
                if u.username != username {
                    return false;
                }
                // Parse the stored public key and compare
                match russh::keys::PublicKey::from_openssh(&u.public_key) {
                    Ok(stored_key) => {
                        // Compare only the key data, ignoring the comment
                        let matches = stored_key.key_data() == public_key.key_data();
                        debug!("Key comparison for user {}: matches={}",username, matches);
                        matches
                    }
                    Err(e) => {
                        debug!("Failed to parse stored key for user {}: {}", username, e);
                        false
                    }
                }
            })
    }

    fn list_users(&self) -> &[User] {
        &self.users
    }
}

// ============================================================================
// Server Configuration
// ============================================================================

fn get_or_create_host_key() -> Result<russh::keys::PrivateKey> {
    let key_path = Path::new(CONFIG_DIR).join(HOST_KEY_FILE);

    if key_path.exists() {
        info!("Loading existing host key from {:?}", key_path);
        let key_data = fs::read(&key_path)?;
        let key = russh::keys::decode_secret_key(&String::from_utf8(key_data)?, None)?;
        Ok(key)
    } else {
        info!("Generating new host key");
        fs::create_dir_all(CONFIG_DIR)?;
        let key = russh::keys::PrivateKey::random(&mut OsRng, russh::keys::Algorithm::Ed25519)?;
        let key_str = key.to_openssh(russh::keys::ssh_key::LineEnding::LF)?;
        fs::write(&key_path, key_str.as_bytes())?;
        Ok(key)
    }
}

// ============================================================================
// SSH Server Implementation
// ============================================================================

#[derive(Clone)]
struct Server {
    users: Arc<Mutex<UserDatabase>>,
}

impl Server {
    fn new(users: UserDatabase) -> Self {
        Self {
            users: Arc::new(Mutex::new(users)),
        }
    }
}

impl russh::server::Server for Server {
    type Handler = SshSession;

    fn new_client(&mut self, peer_addr: Option<SocketAddr>) -> Self::Handler {
        info!("New client connection from {:?}", peer_addr);
        SshSession::new(self.users.clone())
    }
}

struct SshSession {
    clients: Arc<Mutex<HashMap<ChannelId, Channel<Msg>>>>,
    users: Arc<Mutex<UserDatabase>>,
    authenticated_user: Arc<Mutex<Option<String>>>,
}

impl SshSession {
    fn new(users: Arc<Mutex<UserDatabase>>) -> Self {
        Self {
            clients: Arc::new(Mutex::new(HashMap::new())),
            users,
            authenticated_user: Arc::new(Mutex::new(None)),
        }
    }

    async fn get_channel(&mut self, channel_id: ChannelId) -> Option<Channel<Msg>> {
        let mut clients = self.clients.lock().await;
        clients.remove(&channel_id)
    }
}

impl russh::server::Handler for SshSession {
    type Error = anyhow::Error;

    async fn auth_publickey(
        &mut self,
        user: &str,
        public_key: &russh::keys::PublicKey,
    ) -> Result<Auth, Self::Error> {
        info!("Authentication attempt for user: {}", user);
        let users = self.users.lock().await;

        if users.verify_user(user, public_key) {
            info!("User '{}' authenticated successfully", user);
            *self.authenticated_user.lock().await = Some(user.to_string());
            Ok(Auth::Accept)
        } else {
            warn!("Authentication failed for user: {}", user);
            Ok(Auth::Reject {
                proceed_with_methods: None,
                partial_success: false,
            })
        }
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        _session: &mut Session,
    ) -> Result<bool, Self::Error> {
        let mut clients = self.clients.lock().await;
        clients.insert(channel.id(), channel);
        Ok(true)
    }

    async fn channel_eof(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.close(channel)?;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel_id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        info!("Subsystem request: {}", name);

        if name == "sftp" {
            let channel = self.get_channel(channel_id).await.ok_or_else(|| {
                anyhow!("Channel {} not found", channel_id)
            })?;

            let user = self.authenticated_user.lock().await.clone();
            let username = user.ok_or_else(|| anyhow!("No authenticated user"))?;

            session.channel_success(channel_id)?;

            let sftp = SftpSession::new(username)?;
            russh_sftp::server::run(channel.into_stream(), sftp).await;
        } else {
            session.channel_failure(channel_id)?;
        }

        Ok(())
    }
}

// ============================================================================
// SFTP Session Implementation
// ============================================================================

struct SftpSession {
    version: Option<u32>,
    #[allow(dead_code)]
    username: String,
    home_dir: PathBuf,
    open_files: HashMap<String, FileHandle>,
    open_dirs: HashMap<String, DirHandle>,
    handle_counter: u32,
}

struct FileHandle {
    path: PathBuf,
    file: std::fs::File,
}

struct DirHandle {
    #[allow(dead_code)]
    path: PathBuf,
    entries: Vec<File>,
    position: usize,
}

impl SftpSession {
    fn new(username: String) -> Result<Self> {
        let home_dir = Path::new(DATA_DIR).join(&username);
        fs::create_dir_all(&home_dir)?;
        // Canonicalize the home directory to ensure consistent path comparison
        let home_dir = home_dir.canonicalize()?;
        info!("Created SFTP session for user '{}' with home dir {:?}", username, home_dir);

        Ok(Self {
            version: None,
            username,
            home_dir,
            open_files: HashMap::new(),
            open_dirs: HashMap::new(),
            handle_counter: 0,
        })
    }

    fn next_handle(&mut self) -> String {
        self.handle_counter += 1;
        format!("handle_{}", self.handle_counter)
    }

    fn resolve_path(&self, path: &str) -> Result<PathBuf> {
        // Remove leading slash if present
        let path = path.strip_prefix('/').unwrap_or(path);

        // Resolve relative to home directory
        let full_path = self.home_dir.join(path);

        // Canonicalize to prevent directory traversal attacks
        // But if path doesn't exist yet, we need to check parent
        let canonical = if full_path.exists() {
            full_path.canonicalize()?
        } else {
            // Check if parent exists and canonicalize that
            if let Some(parent) = full_path.parent() {
                if parent.exists() {
                    let canonical_parent = parent.canonicalize()?;
                    if let Some(filename) = full_path.file_name() {
                        canonical_parent.join(filename)
                    } else {
                        canonical_parent
                    }
                } else {
                    full_path
                }
            } else {
                full_path
            }
        };

        // Ensure the path is within the user's home directory
        if !canonical.starts_with(&self.home_dir) {
            bail!("Access denied: path outside home directory");
        }

        Ok(canonical)
    }

    fn get_file_attrs(metadata: &std::fs::Metadata) -> FileAttributes {
        let size = metadata.len();
        let uid = metadata.uid();
        let gid = metadata.gid();
        let permissions = metadata.permissions().mode();
        let atime = metadata.accessed()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as u32);
        let mtime = metadata.modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as u32);

        FileAttributes {
            size: Some(size),
            uid: Some(uid),
            gid: Some(gid),
            user: None,
            group: None,
            permissions: Some(permissions),
            atime,
            mtime,
        }
    }

    fn make_status(id: u32, code: StatusCode, message: &str) -> Status {
        Status {
            id,
            status_code: code,
            error_message: message.to_string(),
            language_tag: "en-US".to_string(),
        }
    }
}

impl russh_sftp::server::Handler for SftpSession {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn init(
        &mut self,
        version: u32,
        extensions: HashMap<String, String>,
    ) -> Result<Version, Self::Error> {
        if self.version.is_some() {
            error!("Duplicate SSH_FXP_VERSION packet");
            return Err(StatusCode::ConnectionLost);
        }

        self.version = Some(version);
        info!("SFTP version: {}, extensions: {:?}", version, extensions);
        Ok(Version::new())
    }

    async fn open(
        &mut self,
        id: u32,
        filename: String,
        pflags: OpenFlags,
        attrs: FileAttributes,
    ) -> Result<Handle, Self::Error> {
        info!("Open file: {} with flags: {:?}", filename, pflags);

        let path = self.resolve_path(&filename).map_err(|e| {
            error!("Path resolution failed: {}", e);
            StatusCode::NoSuchFile
        })?;

        let mut opts = OpenOptions::new();

        if pflags.contains(OpenFlags::READ) {
            opts.read(true);
        }
        if pflags.contains(OpenFlags::WRITE) {
            opts.write(true);
        }
        if pflags.contains(OpenFlags::APPEND) {
            opts.append(true);
        }
        if pflags.contains(OpenFlags::CREATE) {
            opts.create(true);
        }
        if pflags.contains(OpenFlags::TRUNCATE) {
            opts.truncate(true);
        }
        if pflags.contains(OpenFlags::EXCLUDE) {
            opts.create_new(true);
        }

        let file = opts.open(&path).map_err(|e| {
            error!("Failed to open file {:?}: {}", path, e);
            StatusCode::Failure
        })?;

        // Set permissions if specified
        if let Some(perms) = attrs.permissions {
            use std::os::unix::fs::PermissionsExt;
            let permissions = std::fs::Permissions::from_mode(perms);
            fs::set_permissions(&path, permissions).ok();
        }

        let handle = self.next_handle();
        self.open_files.insert(handle.clone(), FileHandle { path, file });

        Ok(Handle {
            id,
            handle: handle,
        })
    }

    async fn close(&mut self, id: u32, handle: String) -> Result<Status, Self::Error> {
        info!("Close handle: {}", handle);

        let closed = self.open_files.remove(&handle).is_some()
            || self.open_dirs.remove(&handle).is_some();

        if closed {
            Ok(Self::make_status(id, StatusCode::Ok, "Ok"))
        } else {
            Err(StatusCode::Failure)
        }
    }

    async fn read(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        len: u32,
    ) -> Result<Data, Self::Error> {
        info!("Read from handle: {} at offset: {} len: {}", handle, offset, len);

        let file_handle = self.open_files.get_mut(&handle)
            .ok_or(StatusCode::Failure)?;

        use std::io::Seek;
        file_handle.file.seek(std::io::SeekFrom::Start(offset))
            .map_err(|_| StatusCode::Failure)?;

        let mut buffer = vec![0u8; len as usize];
        let bytes_read = file_handle.file.read(&mut buffer)
            .map_err(|_| StatusCode::Failure)?;

        if bytes_read == 0 {
            return Err(StatusCode::Eof);
        }

        buffer.truncate(bytes_read);

        Ok(Data {
            id,
            data: buffer,
        })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, Self::Error> {
        info!("Write to handle: {} at offset: {} len: {}", handle, offset, data.len());

        let file_handle = self.open_files.get_mut(&handle)
            .ok_or(StatusCode::Failure)?;

        use std::io::Seek;
        file_handle.file.seek(std::io::SeekFrom::Start(offset))
            .map_err(|_| StatusCode::Failure)?;

        file_handle.file.write_all(&data)
            .map_err(|_| StatusCode::Failure)?;

        file_handle.file.flush()
            .map_err(|_| StatusCode::Failure)?;

        Ok(Self::make_status(id, StatusCode::Ok, "Ok"))
    }

    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, Self::Error> {
        info!("Open directory: {}", path);

        let dir_path = self.resolve_path(&path).map_err(|e| {
            error!("Path resolution failed: {}", e);
            StatusCode::NoSuchFile
        })?;

        let entries = fs::read_dir(&dir_path).map_err(|e| {
            error!("Failed to read directory {:?}: {}", dir_path, e);
            StatusCode::Failure
        })?;

        let mut files = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|_| StatusCode::Failure)?;
            let metadata = entry.metadata().map_err(|_| StatusCode::Failure)?;
            let filename = entry.file_name().to_string_lossy().to_string();
            let attrs = Self::get_file_attrs(&metadata);

            files.push(File {
                filename,
                longname: format!("{}", entry.path().display()),
                attrs,
            });
        }

        let handle = self.next_handle();
        self.open_dirs.insert(handle.clone(), DirHandle {
            path: dir_path,
            entries: files,
            position: 0,
        });

        Ok(Handle {
            id,
            handle,
        })
    }

    async fn readdir(&mut self, id: u32, handle: String) -> Result<Name, Self::Error> {
        info!("Read directory handle: {}", handle);

        let dir_handle = self.open_dirs.get_mut(&handle)
            .ok_or(StatusCode::Failure)?;

        if dir_handle.position >= dir_handle.entries.len() {
            return Err(StatusCode::Eof);
        }

        // Return a batch of entries (max 100 at a time)
        let batch_size = 100;
        let end_pos = (dir_handle.position + batch_size).min(dir_handle.entries.len());
        let files = dir_handle.entries[dir_handle.position..end_pos].to_vec();
        dir_handle.position = end_pos;

        Ok(Name { id, files })
    }

    async fn realpath(&mut self, id: u32, path: String) -> Result<Name, Self::Error> {
        info!("Realpath: {}", path);

        // For root path, return /
        if path == "." || path == "/" || path.is_empty() {
            return Ok(Name {
                id,
                files: vec![File::dummy("/")],
            });
        }

        let resolved = self.resolve_path(&path).map_err(|e| {
            error!("Path resolution failed: {}", e);
            StatusCode::NoSuchFile
        })?;

        // Convert back to relative path from home_dir
        let relative = resolved.strip_prefix(&self.home_dir)
            .map(|p| format!("/{}", p.display()))
            .unwrap_or_else(|_| "/".to_string());

        Ok(Name {
            id,
            files: vec![File::dummy(&relative)],
        })
    }

    async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        info!("Stat: {}", path);

        let file_path = self.resolve_path(&path).map_err(|e| {
            error!("Path resolution failed: {}", e);
            StatusCode::NoSuchFile
        })?;

        let metadata = fs::metadata(&file_path).map_err(|e| {
            error!("Failed to stat {:?}: {}", file_path, e);
            StatusCode::NoSuchFile
        })?;

        Ok(Attrs {
            id,
            attrs: Self::get_file_attrs(&metadata),
        })
    }

    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        info!("Lstat: {}", path);

        let file_path = self.resolve_path(&path).map_err(|e| {
            error!("Path resolution failed: {}", e);
            StatusCode::NoSuchFile
        })?;

        let metadata = fs::symlink_metadata(&file_path).map_err(|e| {
            error!("Failed to lstat {:?}: {}", file_path, e);
            StatusCode::NoSuchFile
        })?;

        Ok(Attrs {
            id,
            attrs: Self::get_file_attrs(&metadata),
        })
    }

    async fn fstat(&mut self, id: u32, handle: String) -> Result<Attrs, Self::Error> {
        info!("Fstat handle: {}", handle);

        let file_handle = self.open_files.get(&handle)
            .ok_or(StatusCode::Failure)?;

        let metadata = file_handle.file.metadata()
            .map_err(|_| StatusCode::Failure)?;

        Ok(Attrs {
            id,
            attrs: Self::get_file_attrs(&metadata),
        })
    }

    async fn setstat(
        &mut self,
        id: u32,
        path: String,
        attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        info!("Setstat: {} attrs: {:?}", path, attrs);

        let file_path = self.resolve_path(&path).map_err(|e| {
            error!("Path resolution failed: {}", e);
            StatusCode::NoSuchFile
        })?;

        // Set permissions
        if let Some(perms) = attrs.permissions {
            let permissions = std::fs::Permissions::from_mode(perms);
            fs::set_permissions(&file_path, permissions)
                .map_err(|_| StatusCode::Failure)?;
        }

        // Set times
        if attrs.atime.is_some() || attrs.mtime.is_some() {
            // Note: Setting times requires additional system calls
            // This is a simplified implementation
            warn!("Setting atime/mtime not fully implemented");
        }

        Ok(Self::make_status(id, StatusCode::Ok, "Ok"))
    }

    async fn fsetstat(
        &mut self,
        id: u32,
        handle: String,
        attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        info!("Fsetstat handle: {} attrs: {:?}", handle, attrs);

        let file_handle = self.open_files.get(&handle)
            .ok_or(StatusCode::Failure)?;

        // Set permissions
        if let Some(perms) = attrs.permissions {
            let permissions = std::fs::Permissions::from_mode(perms);
            fs::set_permissions(&file_handle.path, permissions)
                .map_err(|_| StatusCode::Failure)?;
        }

        Ok(Self::make_status(id, StatusCode::Ok, "Ok"))
    }

    async fn remove(&mut self, id: u32, filename: String) -> Result<Status, Self::Error> {
        info!("Remove file: {}", filename);

        let file_path = self.resolve_path(&filename).map_err(|e| {
            error!("Path resolution failed: {}", e);
            StatusCode::NoSuchFile
        })?;

        fs::remove_file(&file_path).map_err(|e| {
            error!("Failed to remove file {:?}: {}", file_path, e);
            StatusCode::Failure
        })?;

        Ok(Self::make_status(id, StatusCode::Ok, "Ok"))
    }

    async fn mkdir(
        &mut self,
        id: u32,
        path: String,
        attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        info!("Make directory: {}", path);

        let dir_path = self.resolve_path(&path).map_err(|e| {
            error!("Path resolution failed: {}", e);
            StatusCode::Failure
        })?;

        fs::create_dir(&dir_path).map_err(|e| {
            error!("Failed to create directory {:?}: {}", dir_path, e);
            StatusCode::Failure
        })?;

        // Set permissions if specified
        if let Some(perms) = attrs.permissions {
            let permissions = std::fs::Permissions::from_mode(perms);
            fs::set_permissions(&dir_path, permissions).ok();
        }

        Ok(Self::make_status(id, StatusCode::Ok, "Ok"))
    }

    async fn rmdir(&mut self, id: u32, path: String) -> Result<Status, Self::Error> {
        info!("Remove directory: {}", path);

        let dir_path = self.resolve_path(&path).map_err(|e| {
            error!("Path resolution failed: {}", e);
            StatusCode::NoSuchFile
        })?;

        fs::remove_dir(&dir_path).map_err(|e| {
            error!("Failed to remove directory {:?}: {}", dir_path, e);
            StatusCode::Failure
        })?;

        Ok(Self::make_status(id, StatusCode::Ok, "Ok"))
    }

    async fn rename(
        &mut self,
        id: u32,
        oldpath: String,
        newpath: String,
    ) -> Result<Status, Self::Error> {
        info!("Rename: {} -> {}", oldpath, newpath);

        let old = self.resolve_path(&oldpath).map_err(|e| {
            error!("Old path resolution failed: {}", e);
            StatusCode::NoSuchFile
        })?;

        let new = self.resolve_path(&newpath).map_err(|e| {
            error!("New path resolution failed: {}", e);
            StatusCode::Failure
        })?;

        fs::rename(&old, &new).map_err(|e| {
            error!("Failed to rename {:?} to {:?}: {}", old, new, e);
            StatusCode::Failure
        })?;

        Ok(Self::make_status(id, StatusCode::Ok, "Ok"))
    }

    async fn readlink(&mut self, id: u32, path: String) -> Result<Name, Self::Error> {
        info!("Read symlink: {}", path);

        let link_path = self.resolve_path(&path).map_err(|e| {
            error!("Path resolution failed: {}", e);
            StatusCode::NoSuchFile
        })?;

        let target = fs::read_link(&link_path).map_err(|e| {
            error!("Failed to read symlink {:?}: {}", link_path, e);
            StatusCode::Failure
        })?;

        Ok(Name {
            id,
            files: vec![File::dummy(&target.display().to_string())],
        })
    }

    async fn symlink(
        &mut self,
        id: u32,
        linkpath: String,
        targetpath: String,
    ) -> Result<Status, Self::Error> {
        info!("Create symlink: {} -> {}", linkpath, targetpath);

        let link = self.resolve_path(&linkpath).map_err(|e| {
            error!("Link path resolution failed: {}", e);
            StatusCode::Failure
        })?;

        let target = self.resolve_path(&targetpath).map_err(|e| {
            error!("Target path resolution failed: {}", e);
            StatusCode::Failure
        })?;

        std::os::unix::fs::symlink(&target, &link).map_err(|e| {
            error!("Failed to create symlink {:?} -> {:?}: {}", link, target, e);
            StatusCode::Failure
        })?;

        Ok(Self::make_status(id, StatusCode::Ok, "Ok"))
    }
}

// ============================================================================
// CLI Implementation
// ============================================================================

fn print_usage() {
    println!("SFTP Server Manager");
    println!();
    println!("USAGE:");
    println!("  full_server start [--host HOST] [--port PORT]");
    println!("  full_server stop");
    println!("  full_server add-user <username> <ssh-key-path>");
    println!("  full_server remove-user <username>");
    println!("  full_server list-users");
    println!();
    println!("COMMANDS:");
    println!("  start           Start the SFTP server");
    println!("  stop            Stop the running SFTP server");
    println!("  add-user        Add a user with SSH key authentication");
    println!("  remove-user     Remove a user");
    println!("  list-users      List all configured users");
    println!();
    println!("OPTIONS:");
    println!("  --host HOST     Host address to bind (default: 0.0.0.0)");
    println!("  --port PORT     Port to listen on (default: 2222)");
}

async fn start_server(host: &str, port: u16) -> Result<()> {
    // Check if server is already running
    let pid_path = Path::new(CONFIG_DIR).join(PID_FILE);
    if pid_path.exists() {
        let pid_str = fs::read_to_string(&pid_path)?;
        if let Ok(pid) = pid_str.trim().parse::<i32>() {
            // Check if process is running
            if std::path::Path::new(&format!("/proc/{}", pid)).exists() {
                bail!("Server is already running with PID {}", pid);
            }
        }
    }

    // Load users
    let users = UserDatabase::load()?;
    if users.users.is_empty() {
        warn!("No users configured. Use 'add-user' command to add users.");
    }

    info!("Starting SFTP server on {}:{}", host, port);

    // Get or create host key
    let host_key = get_or_create_host_key()?;

    let config = russh::server::Config {
        auth_rejection_time: Duration::from_secs(3),
        auth_rejection_time_initial: Some(Duration::from_secs(0)),
        keys: vec![host_key],
        ..Default::default()
    };

    // Save PID
    fs::create_dir_all(CONFIG_DIR)?;
    fs::write(&pid_path, std::process::id().to_string())?;

    let mut server = Server::new(users);

    info!("SFTP server started successfully");
    info!("Users can connect with: sftp -P {} <username>@{}", port, host);

    server
        .run_on_address(Arc::new(config), (host, port))
        .await?;

    // Clean up PID file
    fs::remove_file(&pid_path).ok();

    Ok(())
}

fn stop_server() -> Result<()> {
    let pid_path = Path::new(CONFIG_DIR).join(PID_FILE);
    if !pid_path.exists() {
        bail!("Server is not running (PID file not found)");
    }

    let pid_str = fs::read_to_string(&pid_path)?;
    let pid = pid_str.trim().parse::<i32>()
        .context("Invalid PID in file")?;

    // Send SIGTERM
    unsafe {
        if libc::kill(pid, libc::SIGTERM) == 0 {
            println!("Sent SIGTERM to server process (PID {})", pid);
            fs::remove_file(&pid_path)?;
            Ok(())
        } else {
            bail!("Failed to stop server (PID {})", pid);
        }
    }
}

fn add_user(username: &str, key_path: &str) -> Result<()> {
    let key_content = fs::read_to_string(key_path)
        .context("Failed to read SSH public key file")?;

    // Parse to validate it's a valid public key
    let _key = russh::keys::PublicKey::from_openssh(key_content.trim())
        .context("Invalid SSH public key format")?;

    let mut db = UserDatabase::load()?;
    db.add_user(username.to_string(), key_content.trim().to_string())?;

    // Create user's home directory
    let user_dir = Path::new(DATA_DIR).join(username);
    fs::create_dir_all(&user_dir)?;

    println!("User '{}' added successfully", username);
    println!("Home directory: {:?}", user_dir);

    Ok(())
}

fn remove_user(username: &str) -> Result<()> {
    let mut db = UserDatabase::load()?;
    db.remove_user(username)?;

    println!("User '{}' removed successfully", username);
    println!("Note: Home directory was not deleted. Remove manually if needed:");
    println!("  rm -rf {}/{}", DATA_DIR, username);

    Ok(())
}

fn list_users() -> Result<()> {
    let db = UserDatabase::load()?;
    let users = db.list_users();

    if users.is_empty() {
        println!("No users configured");
    } else {
        println!("Configured users:");
        for user in users {
            println!("  - {} (key: {}...)", user.username, &user.public_key[..50.min(user.public_key.len())]);
        }
    }

    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    env_logger::builder()
        .filter_level(LevelFilter::Debug)
        .init();

    let args: Vec<String> = std::env::args().collect();

    if args.len() < 2 {
        print_usage();
        return Ok(());
    }

    match args[1].as_str() {
        "start" => {
            let mut host = "0.0.0.0";
            let mut port = 2222u16;

            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--host" => {
                        if i + 1 < args.len() {
                            host = &args[i + 1];
                            i += 2;
                        } else {
                            bail!("--host requires a value");
                        }
                    }
                    "--port" => {
                        if i + 1 < args.len() {
                            port = args[i + 1].parse()?;
                            i += 2;
                        } else {
                            bail!("--port requires a value");
                        }
                    }
                    _ => {
                        bail!("Unknown option: {}", args[i]);
                    }
                }
            }

            start_server(host, port).await?;
        }
        "stop" => {
            stop_server()?;
        }
        "add-user" => {
            if args.len() != 4 {
                bail!("Usage: full_server add-user <username> <ssh-key-path>");
            }
            add_user(&args[2], &args[3])?;
        }
        "remove-user" => {
            if args.len() != 3 {
                bail!("Usage: full_server remove-user <username>");
            }
            remove_user(&args[2])?;
        }
        "list-users" => {
            list_users()?;
        }
        _ => {
            print_usage();
            bail!("Unknown command: {}", args[1]);
        }
    }

    Ok(())
}
