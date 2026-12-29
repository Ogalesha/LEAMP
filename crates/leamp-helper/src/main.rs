use anyhow::{Context, Result, bail};
use leamp_core::{
    atomic_write,
    hosts::{HostsSync, remove_managed_block, transform_hosts_at},
    platform::TrustStore,
};
use serde::Deserialize;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
#[cfg(unix)]
use std::process::Command;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

const MAX_INPUT: u64 = 64 * 1024;
#[cfg(all(unix, not(target_os = "macos")))]
const GATEWAY: &str = "/usr/lib/leamp/leamp-gateway";
#[cfg(target_os = "macos")]
const USER_REGISTRY: &str = "/usr/local/var/lib/leamp/users";
#[cfg(all(unix, not(target_os = "macos")))]
const USER_REGISTRY: &str = "/var/lib/leamp/users";

#[derive(Debug, Deserialize)]
#[cfg(unix)]
struct UserPaths {
    config: PathBuf,
    data: PathBuf,
    state: PathBuf,
    runtime: PathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum HostsInput {
    Current(HostsSync),
    Legacy(Vec<String>),
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let operation = args.next().context("missing helper operation")?;
    let input_file = match (args.next(), args.next()) {
        (None, None) => None,
        (Some(flag), Some(path)) if flag == "--input" => Some(PathBuf::from(path)),
        _ => bail!("unexpected helper arguments"),
    };
    if args.next().is_some() {
        bail!("unexpected helper arguments");
    }
    #[cfg(unix)]
    {
        let uid = Command::new("/usr/bin/id").arg("-u").output()?;
        if !uid.status.success() || String::from_utf8_lossy(&uid.stdout).trim() != "0" {
            bail!("leamp-helper requires administrator authorization");
        }
    }
    #[cfg(windows)]
    require_administrator()?;
    let package_removal = operation == "package-remove"
        && matches!(
            std::env::var("DPKG_MAINTSCRIPT_PACKAGE").as_deref(),
            Ok("leamp" | "localweb")
        )
        && std::env::var("DPKG_MAINTSCRIPT_NAME").as_deref() == Ok("prerm");
    if !package_removal {
        #[cfg(unix)]
        invoking_uid().context("leamp-helper requires administrator authorization")?;
    }
    let _integration = IntegrationLock::acquire()?;
    match operation.as_str() {
        "sync-hosts" => sync_hosts(input_file.as_deref()),
        "install-ca" => install_ca(input_file.as_deref()),
        "remove-ca" => remove_ca(input_file.as_deref()),
        #[cfg(all(unix, not(target_os = "macos")))]
        "set-gateway-cap" => set_gateway_cap(),
        #[cfg(unix)]
        "register-paths" => register_paths(input_file.as_deref()),
        #[cfg(windows)]
        "register-paths" => Ok(()),
        "remove-integration" => remove_system_integration(),
        "package-remove" if package_removal => remove_system_integration(),
        _ => bail!("unknown privileged operation"),
    }
}

/// One system-wide transaction, independent of the invoking user's profile.
struct IntegrationLock(fs::File);

impl IntegrationLock {
    fn acquire() -> Result<Self> {
        let path = hosts_path()?.with_file_name(".leamp-integration.lock");
        if path.exists() {
            ensure_regular_root_owned(&path)?;
        }
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600)
        };
        let file = options.open(&path)?;
        ensure_regular_root_owned(&path)?;
        file.lock()?;
        Ok(Self(file))
    }
}

impl Drop for IntegrationLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

#[cfg(unix)]
fn invoking_uid() -> Result<u32> {
    let raw = if cfg!(target_os = "macos") {
        std::env::var("LEAMP_INVOKING_UID")
            .or_else(|_| std::env::var("LOCALWEB_INVOKING_UID"))
            .context("LEAMP_INVOKING_UID is required")?
    } else {
        std::env::var("PKEXEC_UID").context("PKEXEC_UID is required")?
    };
    raw.parse::<u32>().context("invalid invoking user id")
}

/// Elevation on Windows is granted by the UAC launcher; verify the token can
/// write the hosts file before performing privileged work.
#[cfg(windows)]
fn require_administrator() -> Result<()> {
    if fs::OpenOptions::new()
        .append(true)
        .open(hosts_path()?)
        .is_err()
    {
        bail!("leamp-helper requires administrator authorization");
    }
    Ok(())
}

/// Returns a validated system hosts file for the current platform.
fn hosts_path() -> Result<PathBuf> {
    #[cfg(windows)]
    let path = leamp_core::platform::windows_system_directory()?
        .join("drivers")
        .join("etc")
        .join("hosts");
    #[cfg(not(windows))]
    let path = PathBuf::from("/etc/hosts");
    ensure_regular_root_owned(&path)?;
    Ok(path)
}

#[cfg(unix)]
fn register_paths(input: Option<&Path>) -> Result<()> {
    let uid = invoking_uid()?;
    if uid == 0 {
        bail!("LEAMP cannot register root as an application user");
    }
    let paths: UserPaths =
        serde_json::from_slice(&read_input(input)?).context("invalid path registration")?;
    let home = home_for_uid(uid)?;
    #[cfg(target_os = "macos")]
    let runtime_parent = runtime_parent(uid, &paths.runtime)?;
    #[cfg(not(target_os = "macos"))]
    let runtime_parent = runtime_parent(uid, &paths.runtime);
    let registered = [
        validate_user_directory(&paths.config, &home, uid)?,
        validate_user_directory(&paths.data, &home, uid)?,
        validate_user_directory(&paths.state, &home, uid)?,
        validate_user_directory(&paths.runtime, &runtime_parent, uid)?,
    ];
    let contents = registered
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::create_dir_all(USER_REGISTRY)?;
    atomic_write(
        &Path::new(USER_REGISTRY).join(format!("{uid}.paths")),
        contents.as_bytes(),
        0o600,
    )?;
    Ok(())
}

#[cfg(unix)]
fn validate_user_directory(path: &Path, parent: &Path, uid: u32) -> Result<PathBuf> {
    if path
        .as_os_str()
        .to_string_lossy()
        .chars()
        .any(char::is_control)
    {
        bail!("registered paths cannot contain control characters");
    }
    let canonical = path
        .canonicalize()
        .with_context(|| format!("cannot resolve {}", path.display()))?;
    let parent = parent
        .canonicalize()
        .with_context(|| format!("cannot resolve {}", parent.display()))?;
    let metadata = fs::symlink_metadata(&canonical)?;
    if !canonical.starts_with(&parent)
        || canonical == parent
        || !metadata.is_dir()
        || metadata.uid() != uid
    {
        bail!(
            "{} is not an owned directory below {}",
            canonical.display(),
            parent.display()
        );
    }
    Ok(canonical)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn runtime_parent(uid: u32, _runtime: &Path) -> PathBuf {
    PathBuf::from(format!("/run/user/{uid}"))
}

#[cfg(target_os = "macos")]
fn runtime_parent(uid: u32, runtime: &Path) -> Result<PathBuf> {
    let reported = std::env::var_os("LEAMP_RUNTIME_DIR")
        .or_else(|| std::env::var_os("LOCALWEB_RUNTIME_DIR"))
        .context("LEAMP_RUNTIME_DIR is required")?;
    if Path::new(&reported) != runtime {
        bail!("runtime directory does not match the registration request");
    }
    let parent = runtime
        .parent()
        .context("runtime directory has no parent")?;
    let metadata = fs::symlink_metadata(parent)?;
    if metadata.uid() != uid {
        bail!("runtime directory is not owned by the invoking user");
    }
    Ok(parent.to_path_buf())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn home_for_uid(uid: u32) -> Result<PathBuf> {
    let passwd = fs::read_to_string("/etc/passwd")?;
    passwd
        .lines()
        .find_map(|line| {
            let mut fields = line.split(':');
            let _name = fields.next()?;
            let _password = fields.next()?;
            let parsed_uid = fields.next()?.parse::<u32>().ok()?;
            let _gid = fields.next()?;
            let _gecos = fields.next()?;
            let home = fields.next()?;
            (parsed_uid == uid).then(|| PathBuf::from(home))
        })
        .context("the invoking user is absent from /etc/passwd")
}

#[cfg(target_os = "macos")]
fn home_for_uid(uid: u32) -> Result<PathBuf> {
    let user = Command::new("/usr/bin/id")
        .arg("-un")
        .arg(uid.to_string())
        .output()?;
    if !user.status.success() {
        bail!("cannot resolve the invoking user name");
    }
    let name = String::from_utf8_lossy(&user.stdout).trim().to_owned();
    if name.is_empty() {
        bail!("cannot resolve the invoking user name");
    }
    let record = Command::new("/usr/bin/dscl")
        .args([".", "-read"])
        .arg(format!("/Users/{name}"))
        .arg("NFSHomeDirectory")
        .output()?;
    if !record.status.success() {
        bail!("cannot resolve the invoking user home directory");
    }
    String::from_utf8_lossy(&record.stdout)
        .lines()
        .find_map(|line| line.split_once(": "))
        .map(|(_, home)| PathBuf::from(home.trim()))
        .context("invoking user record has no home directory")
}

fn trust_candidates(store: TrustStore) -> Vec<PathBuf> {
    let current = store.certificate_path();
    let mut paths = vec![current];
    for path in store.legacy_certificate_paths() {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

fn existing_trust_copies(store: TrustStore) -> Result<Vec<PathBuf>> {
    let mut existing = Vec::new();
    for path in trust_candidates(store) {
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                ensure_regular_root_owned(&path)?;
                existing.push(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(existing)
}

fn remove_system_integration() -> Result<()> {
    let hosts = hosts_path()?;
    let updated = remove_managed_block(&fs::read_to_string(&hosts)?)?;
    atomic_write(&hosts, updated.as_bytes(), 0o644)?;

    let store = TrustStore::detect()?;
    let existing = existing_trust_copies(store)?;
    if let Some(trust) = existing.first() {
        revoke_trust_copies(store, trust, &existing)?;
    } else {
        #[cfg(unix)]
        store.untrust_certificate()?;
    }
    Ok(())
}

fn read_input(input: Option<&Path>) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    match input {
        Some(path) => {
            let metadata = fs::symlink_metadata(path)?;
            if !metadata.file_type().is_file() || metadata.len() > MAX_INPUT {
                bail!("input file must be a small regular file");
            }
            fs::File::open(path)?
                .take(MAX_INPUT + 1)
                .read_to_end(&mut data)?;
        }
        None => {
            io::stdin().take(MAX_INPUT + 1).read_to_end(&mut data)?;
        }
    }
    if data.len() as u64 > MAX_INPUT {
        bail!("input exceeds 64 KiB");
    }
    Ok(data)
}

fn sync_hosts(input: Option<&Path>) -> Result<()> {
    let request: HostsInput = serde_json::from_slice(&read_input(input)?)
        .context("expected a LEAMP hosts synchronization request")?;
    let request = match request {
        HostsInput::Current(request) => request,
        HostsInput::Legacy(domains) => HostsSync {
            address: std::net::Ipv4Addr::LOCALHOST,
            domains,
        },
    };
    if request.domains.len() > 1000 {
        bail!("too many hostnames");
    }
    let path = hosts_path()?;
    let original = fs::read_to_string(&path)?;
    let updated = transform_hosts_at(&original, request.address, &request.domains)?;
    atomic_write(&path, updated.as_bytes(), 0o644)?;
    Ok(())
}

fn install_ca(input: Option<&Path>) -> Result<()> {
    let pem_bytes = read_input(input)?;
    let text = std::str::from_utf8(&pem_bytes).context("CA certificate must be UTF-8 PEM")?;
    if text.matches("-----BEGIN CERTIFICATE-----").count() != 1 || text.contains("PRIVATE KEY") {
        bail!("exactly one PEM certificate and no private key required");
    }
    let parsed = pem::parse(text).context("invalid PEM")?;
    if parsed.tag() != "CERTIFICATE" {
        bail!("not a certificate");
    }
    let (_, cert) = x509_parser::parse_x509_certificate(parsed.contents())
        .map_err(|error| anyhow::anyhow!("invalid X.509 certificate: {error}"))?;
    let constraints = cert
        .basic_constraints()
        .context("invalid CA basic constraints")?;
    if !constraints.is_some_and(|bc| bc.value.ca) {
        bail!("certificate is not a CA");
    }
    let common_name = cert
        .subject()
        .iter_common_name()
        .next()
        .and_then(|cn| cn.as_str().ok());
    // Accept the pre-rename common name so existing installations keep
    // working without rotating their private CA.
    let mut trusted = vec![leamp_core::platform::CA_COMMON_NAME];
    trusted.extend(leamp_core::platform::LEGACY_CA_COMMON_NAMES);
    if !common_name.is_some_and(|name| trusted.contains(&name)) {
        bail!(
            "certificate subject is not {}",
            leamp_core::platform::CA_COMMON_NAME
        );
    }
    let store = TrustStore::detect()?;
    let trust = store.certificate_path();
    let candidates = trust_candidates(store);
    for path in &candidates {
        if !path.exists() {
            continue;
        }
        ensure_regular_root_owned(path)?;
        if fs::read(path)? != pem_bytes {
            bail!(
                "a different LEAMP CA is already trusted; refusing to overwrite it. Run `leamp ca remove` from the account that installed it after confirming no other account still relies on it"
            );
        }
    }
    if !trust.exists() {
        atomic_write(&trust, &pem_bytes, 0o644)?;
    }
    // Keep the macOS migration inside macos_trust so the keychain entry is
    // replaced only after the current copy exists.
    #[cfg(not(target_os = "macos"))]
    for path in &candidates {
        if path != &trust && path.exists() {
            let _ = fs::remove_file(path);
        }
    }
    store.trust_certificate()?;
    Ok(())
}

fn remove_ca(input: Option<&Path>) -> Result<()> {
    let pem_bytes = read_input(input)?;
    let text = std::str::from_utf8(&pem_bytes).context("CA certificate must be UTF-8 PEM")?;
    if text.matches("-----BEGIN CERTIFICATE-----").count() != 1 || text.contains("PRIVATE KEY") {
        bail!("exactly one PEM certificate and no private key required");
    }
    let store = TrustStore::detect()?;
    let existing = existing_trust_copies(store)?;
    let Some(trust) = existing.first() else {
        // A previous attempt may have removed the anchor but failed to
        // rebuild native trust. Reconciliation must still run on retry.
        #[cfg(unix)]
        store.untrust_certificate()?;
        return Ok(());
    };
    for path in &existing {
        if fs::read(path)? != pem_bytes {
            bail!("the trusted LEAMP CA belongs to a different account; refusing to remove it");
        }
    }
    revoke_trust_copies(store, trust, &existing)?;
    Ok(())
}

fn revoke_trust_copies(store: TrustStore, trust: &Path, existing: &[PathBuf]) -> Result<()> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = trust;
        revoke_anchors(existing, || store.untrust_certificate())?;
        Ok(())
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        revoke_ca(store, trust)?;
        // Remove any other legacy trust copies left behind by older
        // installations after native revocation succeeded.
        for path in existing {
            if path.exists() {
                let _ = fs::remove_file(path);
            }
        }
        Ok(())
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn revoke_ca(store: TrustStore, trust: &Path) -> Result<()> {
    revoke_native(store, trust)
}

#[cfg(any(windows, target_os = "macos"))]
fn revoke_native(store: TrustStore, trust: &Path) -> Result<()> {
    // The exact identity remains available until native revocation succeeds.
    store.untrust_certificate()?;
    // macOS removes all trust copies during revocation; Windows stores only
    // the native entry, so clean any legacy copy files afterward.
    for path in std::iter::once(trust.to_path_buf()).chain(trust_candidates(store)) {
        if path.exists() {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn revoke_anchors(
    trusts: &[PathBuf],
    untrust: impl FnOnce() -> leamp_core::Result<()>,
) -> Result<()> {
    let mut previous = Vec::with_capacity(trusts.len());
    for trust in trusts {
        previous.push((trust, fs::read(trust)?));
    }
    for (trust, _) in &previous {
        fs::remove_file(trust)?;
    }
    if let Err(error) = untrust() {
        for (trust, bytes) in &previous {
            atomic_write(trust, bytes, 0o644)
                .context("native revocation failed and the retry anchor could not be restored")?;
        }
        return Err(error.into());
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn set_gateway_cap() -> Result<()> {
    ensure_regular_root_owned(Path::new(GATEWAY))?;
    let tool = if Path::new("/usr/sbin/setcap").is_file() {
        "/usr/sbin/setcap"
    } else {
        "/usr/bin/setcap"
    };
    let status = Command::new(tool)
        .arg("cap_net_bind_service=+ep")
        .arg(GATEWAY)
        .status()?;
    if !status.success() {
        bail!("setcap failed for dedicated gateway binary");
    }
    Ok(())
}

#[cfg(unix)]
fn ensure_regular_root_owned(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() || meta.uid() != 0 || meta.nlink() != 1 {
        bail!(
            "{} must be a regular root-owned file with one link",
            path.display()
        );
    }
    Ok(())
}

#[cfg(windows)]
fn ensure_regular_root_owned(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        bail!("{} must be a regular file", path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn failed_revocation_retains_the_anchor_and_a_retry_rebuilds_trust() {
        let trust = std::env::temp_dir().join(format!("lw-revoke-{}", std::process::id()));
        fs::write(&trust, b"exact CA").unwrap();
        revoke_anchors(std::slice::from_ref(&trust), || {
            assert!(!trust.exists());
            Err(leamp_core::LeampError::Service("rebuild failed".into()))
        })
        .unwrap_err();
        assert_eq!(fs::read(&trust).unwrap(), b"exact CA");
        revoke_anchors(std::slice::from_ref(&trust), || {
            assert!(!trust.exists());
            Ok(())
        })
        .unwrap();
        assert!(!trust.exists());
    }

    #[test]
    fn hosts_payload_preserves_the_selected_loopback_address() {
        let input: HostsInput =
            serde_json::from_str(r#"{"address":"127.0.0.2","domains":["site.dev"]}"#).unwrap();
        let HostsInput::Current(request) = input else {
            panic!("current hosts payload parsed as legacy");
        };
        assert_eq!(request.address, std::net::Ipv4Addr::new(127, 0, 0, 2));
        assert_eq!(request.domains, ["site.dev"]);
    }

    #[test]
    fn legacy_hosts_payload_remains_parseable_for_safe_upgrades() {
        let input: HostsInput = serde_json::from_str(r#"["legacy.dev"]"#).unwrap();
        let HostsInput::Legacy(domains) = input else {
            panic!("legacy hosts payload parsed as current");
        };
        assert_eq!(domains, ["legacy.dev"]);
    }
}
