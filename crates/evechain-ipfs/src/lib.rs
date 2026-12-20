use evechain_types::StorageCommitment;
use futures::future::join_all;
use futures::StreamExt;
use reqwest::{Client, RequestBuilder};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::env;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use thiserror::Error;
use url::Url;

const DEFAULT_MAX_UPLOAD_BYTES: usize = 32 * 1024 * 1024;
const MAX_IPFS_REPLICAS: usize = 16;
const MAX_FILENAME_BYTES: usize = 128;

#[derive(Debug, Error)]
pub enum IpfsError {
    #[error("invalid IPFS configuration: {0}")]
    Configuration(String),
    #[error("Kubo HTTP request failed")]
    Http(#[from] reqwest::Error),
    #[error("Kubo returned HTTP status {0}")]
    RemoteStatus(u16),
    #[error("Kubo returned an invalid CID")]
    InvalidCid,
    #[error("content size {actual} exceeds configured limit {limit}")]
    TooLarge { actual: usize, limit: usize },
    #[error("only {available} replicas accepted the content; {required} are required")]
    InsufficientReplicas { available: usize, required: usize },
    #[error("configured Kubo replicas produced different CIDs")]
    CidMismatch,
    #[error("content could not be retrieved from any configured Kubo replica")]
    ContentUnavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpfsUploadReceipt {
    pub cid: String,
    pub uri: String,
    pub size: u64,
    pub pinned_replicas: usize,
    pub configured_replicas: usize,
    pub required_replicas: usize,
    /// Reproducible BLAKE3 chunk-Merkle commitment used by on-ledger audits.
    pub storage_commitment: StorageCommitment,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpfsReplicaStatus {
    pub replica: String,
    pub healthy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpfsPoolStatus {
    pub enabled: bool,
    pub ready: bool,
    pub configured_replicas: usize,
    pub healthy_replicas: usize,
    pub required_replicas: usize,
    pub max_upload_bytes: usize,
    pub replicas: Vec<IpfsReplicaStatus>,
}

#[derive(Clone)]
struct KuboNode {
    label: String,
    base_url: Url,
    client: Client,
    username: Option<String>,
    password: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AddResponse {
    #[serde(rename = "Hash")]
    hash: String,
}

impl KuboNode {
    fn new(
        label: String,
        base_url: Url,
        username: Option<String>,
        password: Option<String>,
        timeout: Duration,
    ) -> Result<Self, IpfsError> {
        let client = Client::builder()
            .timeout(timeout)
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            label,
            base_url,
            client,
            username,
            password,
        })
    }

    fn rpc_url(&self, method: &str, query: &[(&str, String)]) -> Url {
        let mut url = self.base_url.clone();
        url.set_path(&format!("/api/v0/{method}"));
        url.set_query(None);
        {
            let mut pairs = url.query_pairs_mut();
            for (key, value) in query {
                pairs.append_pair(key, value);
            }
        }
        url
    }

    fn authorize(&self, request: RequestBuilder) -> RequestBuilder {
        match (&self.username, &self.password) {
            (Some(username), Some(password)) => request.basic_auth(username, Some(password)),
            _ => request,
        }
    }

    async fn check_health(&self) -> bool {
        let url = self.rpc_url("id", &[]);
        match self.authorize(self.client.post(url)).send().await {
            Ok(response) if response.status().is_success() => {
                response.json::<serde_json::Value>().await.is_ok()
            }
            _ => false,
        }
    }

    async fn pin(&self, cid: &str) -> Result<(), IpfsError> {
        let url = self.rpc_url("pin/add", &[("arg", cid.to_string())]);
        let response = self.authorize(self.client.post(url)).send().await?;
        if !response.status().is_success() {
            return Err(IpfsError::RemoteStatus(response.status().as_u16()));
        }
        Ok(())
    }

    async fn add_and_pin(&self, content: &[u8], filename: &str) -> Result<String, IpfsError> {
        static NEXT_BOUNDARY: AtomicU64 = AtomicU64::new(0);
        let epoch_nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let boundary = format!(
            "evechain-ipfs-{epoch_nanos:x}-{:x}",
            NEXT_BOUNDARY.fetch_add(1, Ordering::Relaxed)
        );
        let mut multipart_body = Vec::with_capacity(content.len() + filename.len() + 256);
        multipart_body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        multipart_body.extend_from_slice(content);
        multipart_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let query = [
            ("cid-version", "1".to_string()),
            ("raw-leaves", "true".to_string()),
            ("hash", "sha2-256".to_string()),
            ("chunker", "size-262144".to_string()),
            ("pin", "false".to_string()),
            ("wrap-with-directory", "false".to_string()),
            ("progress", "false".to_string()),
        ];
        let url = self.rpc_url("add", &query);
        let response = self
            .authorize(
                self.client
                    .post(url)
                    .header(
                        reqwest::header::CONTENT_TYPE,
                        format!("multipart/form-data; boundary={boundary}"),
                    )
                    .body(multipart_body),
            )
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(IpfsError::RemoteStatus(response.status().as_u16()));
        }
        let added: AddResponse = response.json().await?;
        if !is_cid_v1(&added.hash) {
            return Err(IpfsError::InvalidCid);
        }
        self.pin(&added.hash).await?;
        Ok(added.hash)
    }

    async fn cat(&self, cid: &str, max_bytes: usize) -> Result<Vec<u8>, IpfsError> {
        let url = self.rpc_url("cat", &[("arg", cid.to_string())]);
        let response = self.authorize(self.client.post(url)).send().await?;
        if !response.status().is_success() {
            return Err(IpfsError::RemoteStatus(response.status().as_u16()));
        }
        if response
            .content_length()
            .is_some_and(|length| length > max_bytes as u64)
        {
            return Err(IpfsError::TooLarge {
                actual: max_bytes.saturating_add(1),
                limit: max_bytes,
            });
        }
        let mut stream = response.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            if bytes.len().saturating_add(chunk.len()) > max_bytes {
                return Err(IpfsError::TooLarge {
                    actual: bytes.len().saturating_add(chunk.len()),
                    limit: max_bytes,
                });
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }
}

/// A small pool of Kubo RPC endpoints. Each successful upload is pinned on
/// every configured replica; the operation fails unless the required count
/// agrees on the same content identifier.
#[derive(Clone)]
pub struct KuboPool {
    nodes: Vec<KuboNode>,
    required_replicas: usize,
    max_upload_bytes: usize,
}

impl KuboPool {
    /// Build from environment. No endpoint means IPFS is intentionally disabled.
    ///
    /// BETA/LIVE default to two required Kubo replicas; SANDBOX defaults to one.
    pub fn from_env() -> Result<Option<Self>, IpfsError> {
        Self::from_env_with_profile(None)
    }

    pub fn from_env_with_profile(
        profile_override: Option<&str>,
    ) -> Result<Option<Self>, IpfsError> {
        let raw_urls = match env::var("EVECHAIN_IPFS_API_URLS") {
            Ok(value) => value,
            Err(env::VarError::NotPresent) => return Ok(None),
            Err(error) => {
                return Err(IpfsError::Configuration(format!(
                    "could not read EVECHAIN_IPFS_API_URLS: {error}"
                )))
            }
        };
        let urls: Vec<String> = raw_urls
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if urls.is_empty() {
            return Err(IpfsError::Configuration(
                "EVECHAIN_IPFS_API_URLS is set but contains no endpoints".to_string(),
            ));
        }
        if urls.len() > MAX_IPFS_REPLICAS {
            return Err(IpfsError::Configuration(format!(
                "EVECHAIN_IPFS_API_URLS may contain at most {MAX_IPFS_REPLICAS} endpoints"
            )));
        }

        let username = env::var("EVECHAIN_IPFS_API_USERNAME")
            .ok()
            .filter(|value| !value.trim().is_empty());
        let password = env::var("EVECHAIN_IPFS_API_PASSWORD")
            .ok()
            .filter(|value| !value.is_empty());
        if username.is_some() != password.is_some() {
            return Err(IpfsError::Configuration(
                "EVECHAIN_IPFS_API_USERNAME and EVECHAIN_IPFS_API_PASSWORD must be set together"
                    .to_string(),
            ));
        }
        let timeout_seconds = parse_env_usize("EVECHAIN_IPFS_TIMEOUT_SECONDS", 30)?;
        if !(1..=300).contains(&timeout_seconds) {
            return Err(IpfsError::Configuration(
                "EVECHAIN_IPFS_TIMEOUT_SECONDS must be between 1 and 300".to_string(),
            ));
        }
        let max_upload_bytes =
            parse_env_usize("EVECHAIN_IPFS_MAX_UPLOAD_BYTES", DEFAULT_MAX_UPLOAD_BYTES)?;
        if max_upload_bytes == 0 || max_upload_bytes > DEFAULT_MAX_UPLOAD_BYTES {
            return Err(IpfsError::Configuration(
                "EVECHAIN_IPFS_MAX_UPLOAD_BYTES must be between 1 byte and 32 MiB".to_string(),
            ));
        }
        let profile = profile_override
            .map(ToOwned::to_owned)
            .or_else(|| env::var("EVECHAIN_PROFILE").ok())
            .or_else(|| env::var("NETWORK_PROFILE").ok())
            .unwrap_or_else(|| "SANDBOX".to_string());
        let default_required = if matches!(
            profile.trim().to_ascii_uppercase().as_str(),
            "BETA" | "LIVE"
        ) {
            2
        } else {
            1
        };
        let required_replicas =
            parse_env_usize("EVECHAIN_IPFS_REQUIRED_REPLICAS", default_required)?;
        if required_replicas == 0 || required_replicas > MAX_IPFS_REPLICAS {
            return Err(IpfsError::Configuration(
                "EVECHAIN_IPFS_REQUIRED_REPLICAS must be between 1 and 16".to_string(),
            ));
        }

        let mut seen = BTreeSet::new();
        let mut nodes = Vec::with_capacity(urls.len());
        for (index, raw) in urls.iter().enumerate() {
            let url = validate_kubo_url(raw)?;
            if username.is_some() && url.scheme() != "https" {
                return Err(IpfsError::Configuration(
                    "Kubo RPC credentials may only be sent to HTTPS endpoints".to_string(),
                ));
            }
            let normalized = url.as_str().trim_end_matches('/').to_string();
            if !seen.insert(normalized) {
                return Err(IpfsError::Configuration(
                    "EVECHAIN_IPFS_API_URLS contains duplicate endpoints".to_string(),
                ));
            }
            nodes.push(KuboNode::new(
                format!("replica-{}", index + 1),
                url,
                username.clone(),
                password.clone(),
                Duration::from_secs(timeout_seconds as u64),
            )?);
        }

        Ok(Some(Self {
            nodes,
            required_replicas,
            max_upload_bytes,
        }))
    }

    pub fn max_upload_bytes(&self) -> usize {
        self.max_upload_bytes
    }

    pub async fn status(&self) -> IpfsPoolStatus {
        let results = join_all(self.nodes.iter().map(|node| node.check_health())).await;
        let replicas: Vec<IpfsReplicaStatus> = self
            .nodes
            .iter()
            .zip(results.iter())
            .map(|(node, healthy)| IpfsReplicaStatus {
                replica: node.label.clone(),
                healthy: *healthy,
            })
            .collect();
        let healthy_replicas = results.iter().filter(|healthy| **healthy).count();
        IpfsPoolStatus {
            enabled: true,
            ready: self.nodes.len() >= self.required_replicas
                && healthy_replicas >= self.required_replicas,
            configured_replicas: self.nodes.len(),
            healthy_replicas,
            required_replicas: self.required_replicas,
            max_upload_bytes: self.max_upload_bytes,
            replicas,
        }
    }

    pub async fn upload(
        &self,
        content: &[u8],
        filename: &str,
    ) -> Result<IpfsUploadReceipt, IpfsError> {
        if content.is_empty() {
            return Err(IpfsError::Configuration(
                "empty content cannot be uploaded".to_string(),
            ));
        }
        if content.len() > self.max_upload_bytes {
            return Err(IpfsError::TooLarge {
                actual: content.len(),
                limit: self.max_upload_bytes,
            });
        }
        if self.nodes.len() < self.required_replicas {
            return Err(IpfsError::InsufficientReplicas {
                available: self.nodes.len(),
                required: self.required_replicas,
            });
        }
        let safe_name = sanitize_filename(filename);
        let results = join_all(
            self.nodes
                .iter()
                .map(|node| node.add_and_pin(content, &safe_name)),
        )
        .await;

        let mut successes: Vec<(usize, String)> = Vec::new();
        for (index, result) in results.into_iter().enumerate() {
            if let Ok(cid) = result {
                successes.push((index, cid));
            }
        }
        let Some((_, canonical_cid)) = successes.first().cloned() else {
            return Err(IpfsError::InsufficientReplicas {
                available: 0,
                required: self.required_replicas,
            });
        };

        if successes.iter().any(|(_, cid)| cid != &canonical_cid) {
            // Never unpin during failed-upload compensation: a CID may already
            // be pinned by another application on the same Kubo node. Kubo
            // pins are node-global, not owned by this request.
            return Err(IpfsError::CidMismatch);
        }

        if successes.len() < self.required_replicas {
            // Successful replicas may retain an extra pin. Reclaiming it safely
            // requires a durable pin-ownership/reference-count protocol; a
            // blind pin/rm could delete another application's content.
            return Err(IpfsError::InsufficientReplicas {
                available: successes.len(),
                required: self.required_replicas,
            });
        }

        let storage_commitment = StorageCommitment::from_content(&canonical_cid, content)
            .map_err(|error| IpfsError::Configuration(error.to_string()))?;
        Ok(IpfsUploadReceipt {
            cid: canonical_cid.clone(),
            uri: format!("ipfs://{canonical_cid}"),
            size: content.len() as u64,
            pinned_replicas: successes.len(),
            configured_replicas: self.nodes.len(),
            required_replicas: self.required_replicas,
            storage_commitment,
        })
    }

    pub async fn get(&self, cid: &str) -> Result<Vec<u8>, IpfsError> {
        if !is_cid_v1(cid) {
            return Err(IpfsError::InvalidCid);
        }
        let mut too_large = false;
        for node in &self.nodes {
            match node.cat(cid, self.max_upload_bytes).await {
                Ok(bytes) => return Ok(bytes),
                Err(IpfsError::TooLarge { .. }) => too_large = true,
                Err(_) => {}
            }
        }
        if too_large {
            return Err(IpfsError::TooLarge {
                actual: self.max_upload_bytes.saturating_add(1),
                limit: self.max_upload_bytes,
            });
        }
        Err(IpfsError::ContentUnavailable)
    }
}

fn parse_env_usize(name: &str, default: usize) -> Result<usize, IpfsError> {
    match env::var(name) {
        Ok(value) => value
            .trim()
            .parse::<usize>()
            .map_err(|_| IpfsError::Configuration(format!("{name} must be a positive integer"))),
        Err(env::VarError::NotPresent) => Ok(default),
        Err(error) => Err(IpfsError::Configuration(format!(
            "could not read {name}: {error}"
        ))),
    }
}

fn validate_kubo_url(raw: &str) -> Result<Url, IpfsError> {
    let url = Url::parse(raw).map_err(|_| {
        IpfsError::Configuration("each Kubo endpoint must be an absolute HTTP(S) URL".to_string())
    })?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !matches!(url.path(), "" | "/")
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(IpfsError::Configuration(
            "Kubo endpoint URL must contain only an HTTP(S) scheme and host; credentials belong in environment variables"
                .to_string(),
        ));
    }
    if url.scheme() == "http" && !is_local_or_private_host(url.host_str().unwrap_or_default()) {
        return Err(IpfsError::Configuration(
            "non-local Kubo endpoints must use HTTPS; never expose the Kubo RPC API over public HTTP"
                .to_string(),
        ));
    }
    Ok(url)
}

fn is_local_or_private_host(host: &str) -> bool {
    let host = host
        .trim()
        .trim_matches(|ch| ch == '[' || ch == ']')
        .to_ascii_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host.ends_with(".svc")
        || (!host.contains('.') && !host.contains(':'))
    {
        return true;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
            IpAddr::V6(ip) => is_local_or_private_ipv6(ip),
        };
    }
    false
}

fn is_local_or_private_ipv6(ip: Ipv6Addr) -> bool {
    let first = ip.segments()[0];
    ip.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
}

fn sanitize_filename(raw: &str) -> String {
    if raw == "." || raw == ".." {
        return "content.bin".to_string();
    }

    let chars: Vec<char> = raw.chars().take(MAX_FILENAME_BYTES).collect();
    let clean: String = chars
        .iter()
        .enumerate()
        .map(|(index, ch)| {
            let part_of_dot_segment = *ch == '.'
                && ((index > 0 && chars[index - 1] == '.')
                    || chars.get(index + 1) == Some(&'.'));
            if part_of_dot_segment {
                '_'
            } else if ch.is_ascii_alphanumeric() || matches!(*ch, '.' | '-' | '_') {
                *ch
            } else {
                '_'
            }
        })
        .collect();

    if clean.is_empty() {
        "content.bin".to_string()
    } else {
        clean
    }
}

/// The adapter requests CIDv1 so links are stable and suitable for ipfs:// URIs.
pub fn is_cid_v1(value: &str) -> bool {
    (32..=128).contains(&value.len())
        && value.starts_with('b')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || (b'2'..=b'7').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_cidv1_base32_and_rejects_injected_values() {
        assert!(is_cid_v1(
            "bafybeigdyrzt5sfp7udm7hu76uhy26nf3j6x3o5v4x3w3q5w6l4p6y7q3a"
        ));
        assert!(!is_cid_v1("QmYwAPJzv5CZsnAzt8auVTLV7E4g6C3zG5C7P4uR7JX9f3"));
        assert!(!is_cid_v1("bafyvalid?arg=evil"));
        assert!(!is_cid_v1("bafyINVALID"));
    }

    #[test]
    fn only_local_http_rpc_endpoints_are_accepted() {
        assert!(validate_kubo_url("http://127.0.0.1:5001").is_ok());
        assert!(validate_kubo_url("http://ipfs:5001").is_ok());
        assert!(validate_kubo_url("https://ipfs.example.org:5443").is_ok());
        assert!(validate_kubo_url("http://ipfs.example.org:5001").is_err());
        assert!(validate_kubo_url("https://ipfs.example.org/api/v0").is_err());
        assert!(validate_kubo_url("https://user:pass@ipfs.example.org").is_err());
    }

    #[test]
    fn filenames_are_sanitized_before_sending_to_kubo() {
        assert_eq!(
            sanitize_filename("../../hello world.txt"),
            "______hello_world.txt"
        );
        assert_eq!(
            sanitize_filename(r"..\\..\\hello world.txt"),
            "______hello_world.txt"
        );
        assert_eq!(sanitize_filename("report..txt"), "report__txt");
        assert_eq!(sanitize_filename(".hidden.txt"), ".hidden.txt");
        assert_eq!(sanitize_filename(".."), "content.bin");
    }
}
