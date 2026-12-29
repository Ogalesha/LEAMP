//! Creates and preserves the private `LEAMP` certificate authority.

use crate::{LeampError, Paths, Result, atomic_write, validate_domain};
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose,
};
use std::{fs, path::PathBuf};

fn migration_lock(base: &std::path::Path) -> Option<std::fs::File> {
    let path = base.join(".ca-migration.lock");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    };
    let file = options.open(path).ok()?;
    file.lock().ok()?;
    Some(file)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MaterialState {
    Missing,
    Complete,
    Incomplete,
}

fn material_state(cert: &std::path::Path, key: &std::path::Path) -> Result<MaterialState> {
    let present = |path: &std::path::Path| -> Result<bool> {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_file() => Ok(true),
            Ok(_) => Err(LeampError::Config(format!(
                "certificate material must be a regular file: {}",
                path.display()
            ))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    };
    Ok(match (present(cert)?, present(key)?) {
        (false, false) => MaterialState::Missing,
        (true, true) => MaterialState::Complete,
        _ => MaterialState::Incomplete,
    })
}

#[derive(Debug, Clone)]
/// Locates the certificate authority and issued leaf certificates.
pub struct CaPaths {
    /// Public CA certificate path.
    pub cert: PathBuf,
    /// Private CA key path.
    pub key: PathBuf,
    /// Directory containing issued leaf certificates.
    pub leaves: PathBuf,
}

impl CaPaths {
    /// Creates certificate paths below `LEAMP`'s private data directory.
    ///
    /// Moves the pre-rename `localweb-ca` pair to the current name once. If
    /// either file is missing or the rename fails, the legacy paths remain in
    /// use so existing CA material is never lost or regenerated.
    #[must_use]
    pub fn new(paths: &Paths) -> Self {
        let base = paths.data.join("certs");
        let leaves = base.join("sites");
        let current = Self {
            cert: base.join("leamp-ca.crt"),
            key: base.join("leamp-ca.key"),
            leaves: leaves.clone(),
        };
        let legacy = Self {
            cert: base.join("localweb-ca.crt"),
            key: base.join("localweb-ca.key"),
            leaves,
        };
        let legacy_present = legacy.cert.exists() || legacy.key.exists();
        if !legacy_present && current.cert.is_file() && current.key.is_file() {
            return current;
        }
        let lock = migration_lock(&base);
        let current_exists = current.cert.exists() || current.key.exists();
        let legacy_exists = legacy.cert.exists() || legacy.key.exists();
        if current.cert.is_file() && current.key.is_file() {
            drop(lock);
            return current;
        }
        let current_cert = current.cert.is_file();
        let current_key = current.key.is_file();
        if legacy.cert.is_file() && legacy.key.is_file() {
            let mut moved_cert = false;
            if !current_cert {
                if fs::rename(&legacy.cert, &current.cert).is_err() {
                    drop(lock);
                    return legacy;
                }
                moved_cert = true;
            }
            if !current_key && fs::rename(&legacy.key, &current.key).is_err() {
                if moved_cert {
                    let _ = fs::rename(&current.cert, &legacy.cert);
                }
                drop(lock);
                return legacy;
            }
            drop(lock);
            return current;
        }
        if !current_cert
            && current_key
            && legacy.cert.is_file()
            && fs::rename(&legacy.cert, &current.cert).is_ok()
        {
            drop(lock);
            return current;
        }
        if current_cert
            && !current_key
            && legacy.key.is_file()
            && fs::rename(&legacy.key, &current.key).is_ok()
        {
            drop(lock);
            return current;
        }
        drop(lock);
        if legacy_exists && !current_exists {
            legacy
        } else {
            current
        }
    }

    /// Serializes access to the CA identity across processes.
    ///
    /// The lock file is separate from the certificate pair so an interrupted
    /// first run cannot masquerade as certificate material.
    fn lock_material(&self) -> Result<std::fs::File> {
        let parent = self
            .cert
            .parent()
            .ok_or_else(|| LeampError::Config("CA certificate path has no parent".into()))?;
        fs::create_dir_all(parent)?;
        let path = self.cert.with_extension("lock");
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600)
        };
        let file = options.open(&path)?;
        file.lock().map_err(|error| {
            LeampError::Service(format!(
                "cannot lock the certificate authority state: {error}"
            ))
        })?;
        Ok(file)
    }

    /// Creates the development certificate authority when absent.
    ///
    /// Existing CA material is preserved. Partial material is reported instead of regenerated.
    /// Concurrent first-run creation is serialized so every caller observes the same pair.
    ///
    /// # Errors
    ///
    /// Returns an error for incomplete CA state, generation failures, or filesystem failures.
    pub fn ensure_ca(&self) -> Result<()> {
        let _lock = self.lock_material()?;
        match material_state(&self.cert, &self.key)? {
            MaterialState::Complete => return validate_ca(&fs::read(&self.cert)?, &fs::read_to_string(&self.key)?),
            MaterialState::Incomplete => return Err(LeampError::Config("incomplete CA state; restore the missing file rather than silently replacing the CA".into())),
            MaterialState::Missing => {}
        }
        let mut params = CertificateParams::new(Vec::<String>::new()).map_err(cert_error)?;
        params.distinguished_name = ca_name();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        let key = KeyPair::generate().map_err(cert_error)?;
        let cert = params.self_signed(&key).map_err(cert_error)?;
        atomic_write(&self.key, key.serialize_pem().as_bytes(), 0o600)?;
        if let Err(err) = atomic_write(&self.cert, cert.pem().as_bytes(), 0o644) {
            let _ = fs::remove_file(&self.key);
            return Err(err);
        }
        Ok(())
    }

    /// Reports whether the CA pair is absent, usable, or incomplete/invalid.
    ///
    /// Returns `None` only when neither file exists. A partial pair, a
    /// non-regular path, or a certificate/key mismatch reports `Some(false)`.
    ///
    /// # Errors
    ///
    /// Returns an error for filesystem read failures while both files exist.
    pub fn ca_pair_state(&self) -> Result<Option<bool>> {
        match material_state(&self.cert, &self.key) {
            Ok(MaterialState::Missing) => Ok(None),
            Ok(MaterialState::Incomplete) | Err(_) => Ok(Some(false)),
            Ok(MaterialState::Complete) => {
                match (fs::read(&self.cert), fs::read_to_string(&self.key)) {
                    (Ok(cert), Ok(key)) => Ok(Some(validate_ca(&cert, &key).is_ok())),
                    (Err(error), _) | (_, Err(error)) => Err(error.into()),
                }
            }
        }
    }

    /// Whether the CA certificate and private key are present and match.
    ///
    /// Unlike [`Self::ensure_ca`], this never creates, repairs or replaces
    /// material; it only reports whether the current pair is usable.
    #[must_use]
    pub fn ca_pair_is_valid(&self) -> bool {
        matches!(self.ca_pair_state(), Ok(Some(true)))
    }

    /// Creates a CA-signed certificate for one validated DNS name.
    ///
    /// Leaf material is derived data: a key without its certificate or a
    /// certificate without its key is removed and issued again.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid domains, cryptographic failures, or I/O.
    pub fn ensure_leaf(&self, domain: &str) -> Result<(PathBuf, PathBuf)> {
        self.ensure_leaf_for_domains(domain, &[domain.to_owned()])
    }

    /// Creates a CA-signed certificate covering every supplied DNS name.
    ///
    /// The certificate and key are stored under the primary domain's name and
    /// reused only while their subject alternative names match the requested
    /// set exactly. An empty or missing primary domain in `domains` is added.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid domains, cryptographic failures, or I/O.
    pub fn ensure_leaf_for_domains(
        &self,
        primary: &str,
        domains: &[String],
    ) -> Result<(PathBuf, PathBuf)> {
        validate_domain(primary)?;
        let mut names = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        seen.insert(primary.to_owned());
        names.push(primary.to_owned());
        for domain in domains {
            validate_domain(domain)?;
            if seen.insert(domain.clone()) {
                names.push(domain.clone());
            }
        }
        self.ensure_ca()?;
        let cert_path = self.leaves.join(format!("{primary}.crt"));
        let key_path = self.leaves.join(format!("{primary}.key"));
        let previous_key = match material_state(&cert_path, &key_path)? {
            MaterialState::Complete => {
                let key = fs::read(&key_path)?;
                if leaf_matches(&fs::read(&cert_path)?, &key, &fs::read(&self.cert)?, &names) {
                    return Ok((cert_path, key_path));
                }
                Some(key)
            }
            MaterialState::Incomplete => {
                // A lone key or certificate cannot be used and is cheap to
                // recreate. Removing both sides prevents a stale partial file
                // from blocking every route write.
                for path in [&cert_path, &key_path] {
                    match fs::remove_file(path) {
                        Ok(()) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error.into()),
                    }
                }
                None
            }
            MaterialState::Missing => None,
        };
        let ca_key = KeyPair::from_pem(&fs::read_to_string(&self.key)?).map_err(cert_error)?;
        let ca_params = CertificateParams::from_ca_cert_pem(&fs::read_to_string(&self.cert)?)
            .map_err(cert_error)?;
        let ca_cert = ca_params.self_signed(&ca_key).map_err(cert_error)?;
        let mut params = CertificateParams::new(names.clone()).map_err(cert_error)?;
        params.distinguished_name.push(DnType::CommonName, primary);
        params.is_ca = IsCa::ExplicitNoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        let key = KeyPair::generate().map_err(cert_error)?;
        let cert = params
            .signed_by(&key, &ca_cert, &ca_key)
            .map_err(cert_error)?;
        fs::create_dir_all(&self.leaves)?;
        atomic_write(&key_path, key.serialize_pem().as_bytes(), 0o600)?;
        if let Err(err) = atomic_write(&cert_path, cert.pem().as_bytes(), 0o644) {
            if let Some(previous) = previous_key {
                atomic_write(&key_path, &previous, 0o600).map_err(|rollback| {
                    LeampError::Config(format!(
                        "certificate write failed: {err}; restoring its key also failed: {rollback}"
                    ))
                })?;
            } else {
                let _ = fs::remove_file(&key_path);
            }
            return Err(err);
        }
        Ok((cert_path, key_path))
    }
}

fn validate_ca(pem: &[u8], key: &str) -> Result<()> {
    let key = KeyPair::from_pem(key).map_err(cert_error)?;
    let (_, pem) = x509_parser::pem::parse_x509_pem(pem).map_err(cert_error)?;
    let (_, cert) = x509_parser::parse_x509_certificate(&pem.contents).map_err(cert_error)?;
    if !cert.is_ca()
        || !cert.validity().is_valid()
        || cert.public_key().raw != key.public_key_der()
        || cert.subject() != cert.issuer()
        || cert.verify_signature(None).is_err()
    {
        return Err(LeampError::Config(
            "invalid CA certificate or mismatched private key; restore the matching CA files"
                .into(),
        ));
    }
    Ok(())
}

fn leaf_matches(pem: &[u8], key: &[u8], ca: &[u8], domains: &[String]) -> bool {
    let Some(key) = std::str::from_utf8(key)
        .ok()
        .and_then(|key| KeyPair::from_pem(key).ok())
    else {
        return false;
    };
    let Ok((_, pem)) = x509_parser::pem::parse_x509_pem(pem) else {
        return false;
    };
    let Ok((_, ca)) = x509_parser::pem::parse_x509_pem(ca) else {
        return false;
    };
    let Ok((_, cert)) = x509_parser::parse_x509_certificate(&pem.contents) else {
        return false;
    };
    let Ok((_, ca)) = x509_parser::parse_x509_certificate(&ca.contents) else {
        return false;
    };
    let expected: std::collections::BTreeSet<&str> = domains.iter().map(String::as_str).collect();
    let actual: Option<std::collections::BTreeSet<&str>> =
        cert.subject_alternative_name().ok().flatten().map(|names| {
            names
                .value
                .general_names
                .iter()
                .filter_map(|name| match name {
                    x509_parser::extensions::GeneralName::DNSName(name) => Some(*name),
                    _ => None,
                })
                .collect()
        });
    !cert.is_ca()
        && cert.validity().is_valid()
        && cert.public_key().raw == key.public_key_der()
        && cert.extensions().iter().any(|extension| {
            matches!(
                extension.parsed_extension(),
                x509_parser::extensions::ParsedExtension::AuthorityKeyIdentifier(_)
            )
        })
        && cert.issuer() == ca.subject()
        && cert.verify_signature(Some(ca.public_key())).is_ok()
        && actual.as_ref() == Some(&expected)
        && cert
            .extended_key_usage()
            .ok()
            .flatten()
            .is_some_and(|usage| usage.value.server_auth)
}

fn ca_name() -> DistinguishedName {
    let mut name = DistinguishedName::new();
    name.push(DnType::CommonName, crate::platform::CA_COMMON_NAME);
    name
}

fn cert_error(error: impl std::fmt::Display) -> LeampError {
    LeampError::Config(format!("certificate error: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (PathBuf, CaPaths) {
        let base = std::env::temp_dir().join(format!("leamp-ca-state-{}", uuid::Uuid::new_v4()));
        let paths = Paths {
            config: base.join("c"),
            data: base.join("d"),
            state: base.join("s"),
            runtime: base.join("r"),
        };
        paths.create().unwrap();
        (base, CaPaths::new(&paths))
    }

    #[test]
    fn moves_legacy_ca_pair_once_and_preserves_partial_legacy_state() {
        let base = std::env::temp_dir().join(format!("leamp-ca-migrate-{}", uuid::Uuid::new_v4()));
        let paths = Paths {
            config: base.join("c"),
            data: base.join("d"),
            state: base.join("s"),
            runtime: base.join("r"),
        };
        paths.create().unwrap();
        let ca = CaPaths::new(&paths);
        ca.ensure_ca().unwrap();
        let legacy_cert = paths.data.join("certs/localweb-ca.crt");
        let legacy_key = paths.data.join("certs/localweb-ca.key");
        fs::rename(&ca.cert, &legacy_cert).unwrap();
        fs::rename(&ca.key, &legacy_key).unwrap();
        let certificate = fs::read(&legacy_cert).unwrap();
        let private_key = fs::read(&legacy_key).unwrap();
        let migrated = CaPaths::new(&paths);
        assert_eq!(migrated.cert, ca.cert);
        assert_eq!(migrated.key, ca.key);
        assert_eq!(fs::read(&migrated.cert).unwrap(), certificate);
        assert_eq!(fs::read(&migrated.key).unwrap(), private_key);
        assert!(!legacy_cert.exists());
        assert!(!legacy_key.exists());
        assert!(migrated.ca_pair_is_valid());

        let partial_base = base.join("partial");
        let partial_paths = Paths {
            config: partial_base.join("c"),
            data: partial_base.join("d"),
            state: partial_base.join("s"),
            runtime: partial_base.join("r"),
        };
        partial_paths.create().unwrap();
        let partial_certs = partial_paths.data.join("certs");
        fs::write(partial_certs.join("localweb-ca.crt"), &certificate).unwrap();
        fs::write(partial_certs.join("localweb-ca.key"), &private_key).unwrap();
        fs::remove_file(partial_certs.join("localweb-ca.key")).unwrap();
        let partial = CaPaths::new(&partial_paths);
        assert_eq!(partial.cert, partial_certs.join("localweb-ca.crt"));
        assert!(partial.ensure_ca().is_err());
        assert_eq!(fs::read(&partial.cert).unwrap(), certificate);
        assert!(!partial_certs.join("leamp-ca.crt").exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn mismatched_or_partial_ca_is_preserved_and_rejected() {
        let (base, ca) = fixture();
        ca.ensure_ca().unwrap();
        let certificate = fs::read(&ca.cert).unwrap();
        fs::write(&ca.key, KeyPair::generate().unwrap().serialize_pem()).unwrap();
        assert!(ca.ensure_ca().is_err());
        assert_eq!(fs::read(&ca.cert).unwrap(), certificate);
        fs::remove_file(&ca.key).unwrap();
        assert!(ca.ensure_ca().is_err());
        assert!(!ca.key.exists());
        assert_eq!(fs::read(&ca.cert).unwrap(), certificate);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn concurrent_legacy_migration_publishes_one_pair() {
        use std::sync::{Arc, Barrier};
        let (base, ca) = fixture();
        ca.ensure_ca().unwrap();
        let legacy_cert = base.join("d/certs/localweb-ca.crt");
        let legacy_key = base.join("d/certs/localweb-ca.key");
        fs::rename(&ca.cert, &legacy_cert).unwrap();
        fs::rename(&ca.key, &legacy_key).unwrap();
        let paths = Arc::new(Paths {
            config: base.join("c"),
            data: base.join("d"),
            state: base.join("s"),
            runtime: base.join("r"),
        });
        let barrier = Arc::new(Barrier::new(8));
        let workers = (0..8)
            .map(|_| {
                let paths = Arc::clone(&paths);
                let barrier = Arc::clone(&barrier);
                let expected = base.join("d/certs/leamp-ca.crt");
                std::thread::spawn(move || {
                    barrier.wait();
                    let ca = CaPaths::new(&paths);
                    ca.ensure_ca().unwrap();
                    assert_eq!(ca.cert, expected);
                    assert!(ca.ca_pair_is_valid());
                })
            })
            .collect::<Vec<_>>();
        for worker in workers {
            worker.join().unwrap();
        }
        assert!(!legacy_cert.exists());
        assert!(!legacy_key.exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn ca_pair_state_distinguishes_absent_partial_and_invalid() {
        let (base, ca) = fixture();
        assert_eq!(ca.ca_pair_state().unwrap(), None);
        let cert = ca.cert.clone();
        fs::write(&cert, b"partial").unwrap();
        assert_eq!(ca.ca_pair_state().unwrap(), Some(false));
        fs::remove_file(&cert).unwrap();
        fs::write(&ca.key, KeyPair::generate().unwrap().serialize_pem()).unwrap();
        assert_eq!(ca.ca_pair_state().unwrap(), Some(false));
        fs::remove_file(&ca.key).unwrap();
        ca.ensure_ca().unwrap();
        assert_eq!(ca.ca_pair_state().unwrap(), Some(true));
        fs::write(&ca.key, KeyPair::generate().unwrap().serialize_pem()).unwrap();
        assert_eq!(ca.ca_pair_state().unwrap(), Some(false));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn ca_pair_is_valid_distinguishes_missing_mismatched_and_valid() {
        let (base, ca) = fixture();
        assert!(!ca.ca_pair_is_valid(), "missing material is not valid");
        ca.ensure_ca().unwrap();
        assert!(ca.ca_pair_is_valid());
        // A present but unrelated key must not read as valid just because both
        // files exist; that is what `ensure_ca` refuses to overwrite.
        fs::write(&ca.key, KeyPair::generate().unwrap().serialize_pem()).unwrap();
        assert!(!ca.ca_pair_is_valid());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn certificate_only_leaf_material_is_replaced() {
        let (base, ca) = fixture();
        let (cert, key) = ca.ensure_leaf("acme.dev").unwrap();
        let stale_certificate = fs::read(&cert).unwrap();
        let stale_key = fs::read(&key).unwrap();
        fs::remove_file(&key).unwrap();
        ca.ensure_leaf("acme.dev").unwrap();
        assert!(cert.is_file());
        assert!(key.is_file());
        assert_ne!(fs::read(&cert).unwrap(), stale_certificate);
        assert_ne!(fs::read(&key).unwrap(), stale_key);
        assert!(leaf_matches(
            &fs::read(&cert).unwrap(),
            &fs::read(&key).unwrap(),
            &fs::read(&ca.cert).unwrap(),
            &["acme.dev".to_owned()]
        ));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn key_only_leaf_material_is_replaced() {
        let (base, ca) = fixture();
        let (cert, key) = ca.ensure_leaf("acme.dev").unwrap();
        let stale_certificate = fs::read(&cert).unwrap();
        let stale_key = fs::read(&key).unwrap();
        fs::remove_file(&cert).unwrap();
        ca.ensure_leaf("acme.dev").unwrap();
        assert!(cert.is_file());
        assert!(key.is_file());
        assert_ne!(fs::read(&cert).unwrap(), stale_certificate);
        assert_ne!(fs::read(&key).unwrap(), stale_key);
        assert!(leaf_matches(
            &fs::read(&cert).unwrap(),
            &fs::read(&key).unwrap(),
            &fs::read(&ca.cert).unwrap(),
            &["acme.dev".to_owned()]
        ));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn concurrent_first_run_publishes_one_matching_ca_pair() {
        use std::sync::{Arc, Barrier};
        let (base, ca) = fixture();
        let ca = Arc::new(ca);
        let barrier = Arc::new(Barrier::new(8));
        let workers = (0..8)
            .map(|_| {
                let ca = Arc::clone(&ca);
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    ca.ensure_ca()
                })
            })
            .collect::<Vec<_>>();
        for worker in workers {
            worker.join().unwrap().unwrap();
        }
        validate_ca(
            &fs::read(&ca.cert).unwrap(),
            &fs::read_to_string(&ca.key).unwrap(),
        )
        .unwrap();
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn cached_leaf_from_another_ca_or_domain_is_reissued() {
        let (base, ca) = fixture();
        let (other_base, other_ca) = fixture();
        let (other_cert, other_key) = other_ca.ensure_leaf("acme.dev").unwrap();
        let (cert, key) = ca.ensure_leaf("acme.dev").unwrap();
        fs::copy(other_cert, &cert).unwrap();
        fs::copy(other_key, &key).unwrap();
        let stale = fs::read(&cert).unwrap();
        ca.ensure_leaf("acme.dev").unwrap();
        assert_ne!(fs::read(&cert).unwrap(), stale);
        assert!(leaf_matches(
            &fs::read(&cert).unwrap(),
            &fs::read(&key).unwrap(),
            &fs::read(&ca.cert).unwrap(),
            &["acme.dev".to_owned()]
        ));
        let (different_cert, different_key) = ca.ensure_leaf("different.dev").unwrap();
        fs::copy(different_cert, &cert).unwrap();
        fs::copy(different_key, &key).unwrap();
        ca.ensure_leaf("acme.dev").unwrap();
        assert!(leaf_matches(
            &fs::read(&cert).unwrap(),
            &fs::read(&key).unwrap(),
            &fs::read(&ca.cert).unwrap(),
            &["acme.dev".to_owned()]
        ));
        fs::remove_dir_all(base).unwrap();
        fs::remove_dir_all(other_base).unwrap();
    }
    #[test]
    fn ca_is_stable_and_leaf_has_san() {
        let base = std::env::temp_dir().join(format!("leamp-ca-test-{}", uuid::Uuid::new_v4()));
        let paths = Paths {
            config: base.join("config"),
            data: base.join("data"),
            state: base.join("state"),
            runtime: base.join("runtime"),
        };
        paths.create().unwrap();
        let ca = CaPaths::new(&paths);
        ca.ensure_ca().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(
                fs::metadata(&ca.key).unwrap().permissions().mode() & 0o777,
                0o600
            );
            assert_eq!(
                fs::metadata(&ca.cert).unwrap().permissions().mode() & 0o777,
                0o644
            );
        };
        let original = fs::read(&ca.cert).unwrap();
        ca.ensure_ca().unwrap();
        assert_eq!(original, fs::read(&ca.cert).unwrap());
        let (cert, key) = ca.ensure_leaf("acme.dev").unwrap();
        let bytes = fs::read(&cert).unwrap();
        let (_, pem) = x509_parser::pem::parse_x509_pem(&bytes).unwrap();
        let (_, leaf) = x509_parser::parse_x509_certificate(&pem.contents).unwrap();
        assert!(leaf.extensions().iter().any(|extension| matches!(
            extension.parsed_extension(),
            x509_parser::extensions::ParsedExtension::AuthorityKeyIdentifier(_)
        )));
        assert!(
            fs::read_to_string(cert)
                .unwrap()
                .contains("BEGIN CERTIFICATE")
        );
        assert!(fs::read_to_string(&key).unwrap().contains("PRIVATE KEY"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(
                fs::metadata(&key).unwrap().permissions().mode() & 0o777,
                0o600
            );
        };
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn leaf_certificate_covers_all_domains_and_reissues_when_the_set_changes() {
        let (base, ca) = fixture();
        let domains = vec![
            "acme.dev".to_owned(),
            "www.acme.dev".to_owned(),
            "shop.acme.dev".to_owned(),
        ];
        let (cert, key) = ca.ensure_leaf_for_domains("acme.dev", &domains).unwrap();
        assert!(leaf_matches(
            &fs::read(&cert).unwrap(),
            &fs::read(&key).unwrap(),
            &fs::read(&ca.cert).unwrap(),
            &domains
        ));
        let first = fs::read(&cert).unwrap();
        ca.ensure_leaf_for_domains("acme.dev", &domains).unwrap();
        assert_eq!(fs::read(&cert).unwrap(), first);
        let reduced = vec!["acme.dev".to_owned()];
        ca.ensure_leaf_for_domains("acme.dev", &reduced).unwrap();
        let second = fs::read(&cert).unwrap();
        assert_ne!(first, second);
        assert!(leaf_matches(
            &second,
            &fs::read(&key).unwrap(),
            &fs::read(&ca.cert).unwrap(),
            &reduced
        ));
        std::fs::remove_dir_all(base).unwrap();
    }
}
