use crate::errors::ApiError;
use crate::state::ApiAppState;
use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::http::{Request, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

fn trust_proxy_headers() -> bool {
    std::env::var("NETWORK_TRUST_PROXY_HEADERS")
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(false)
}

fn ip_in_cidr(ip: IpAddr, raw_cidr: &str) -> bool {
    let mut parts = raw_cidr.trim().split('/');
    let Some(network_text) = parts.next() else {
        return false;
    };
    let Ok(network) = network_text.parse::<IpAddr>() else {
        return false;
    };
    let prefix = match parts.next() {
        Some(value) => match value.parse::<u8>() {
            Ok(value) => value,
            Err(_) => return false,
        },
        None => match network {
            IpAddr::V4(_) => 32,
            IpAddr::V6(_) => 128,
        },
    };
    if parts.next().is_some() {
        return false;
    }

    match (ip, network) {
        (IpAddr::V4(address), IpAddr::V4(network)) if prefix <= 32 => {
            let mask = if prefix == 0 {
                0
            } else {
                u32::MAX << (32 - prefix)
            };
            u32::from(address) & mask == u32::from(network) & mask
        }
        (IpAddr::V6(address), IpAddr::V6(network)) if prefix <= 128 => {
            let mask = if prefix == 0 {
                0
            } else {
                u128::MAX << (128 - prefix)
            };
            u128::from(address) & mask == u128::from(network) & mask
        }
        _ => false,
    }
}

fn is_trusted_proxy(ip: IpAddr, trusted_proxy_cidrs: &str) -> bool {
    trusted_proxy_cidrs
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .any(|cidr| ip_in_cidr(ip, cidr))
}

/// Only accept a single, normalized X-Forwarded-For address from a socket
/// peer that belongs to an explicitly configured proxy CIDR. The trusted
/// ingress proxy must overwrite (not append to) the incoming header.
fn forwarded_client_ip(
    socket_ip: Option<IpAddr>,
    forwarded_for: Option<&str>,
    enabled: bool,
    trusted_proxy_cidrs: &str,
) -> Option<IpAddr> {
    if !enabled {
        return None;
    }
    let peer_ip = socket_ip?;
    if !is_trusted_proxy(peer_ip, trusted_proxy_cidrs) {
        return None;
    }
    let value = forwarded_for?.trim();
    if value.is_empty() || value.contains(',') {
        return None;
    }
    value.parse::<IpAddr>().ok()
}

pub async fn rate_limit_middleware(
    State(app): State<ApiAppState>,
    req: Request<Body>,
    next: Next,
) -> Result<Response, ApiError> {
    let socket_ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|connection| connection.0.ip());
    let forwarded_for = req
        .headers()
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok());
    let trusted_proxy_cidrs = std::env::var("NETWORK_TRUSTED_PROXY_CIDRS").unwrap_or_default();
    let forwarded_ip = forwarded_client_ip(
        socket_ip,
        forwarded_for,
        trust_proxy_headers(),
        &trusted_proxy_cidrs,
    );

    let ip = forwarded_ip
        .or(socket_ip)
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));

    if !app.rate_limiter.allow(ip) {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "RATE_LIMIT_EXCEEDED",
            "rate limit exceeded",
        ));
    }
    Ok(next.run(req).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cidr_matching_handles_ipv4_and_ipv6() {
        assert!(ip_in_cidr("192.0.2.18".parse().unwrap(), "192.0.2.0/24"));
        assert!(!ip_in_cidr("192.0.3.18".parse().unwrap(), "192.0.2.0/24"));
        assert!(ip_in_cidr("2001:db8::12".parse().unwrap(), "2001:db8::/32"));
        assert!(!ip_in_cidr(
            "2001:db9::12".parse().unwrap(),
            "2001:db8::/32"
        ));
        assert!(!ip_in_cidr("192.0.2.1".parse().unwrap(), "192.0.2.0/129"));
    }

    #[test]
    fn forwarded_ip_requires_an_allowlisted_immediate_proxy_and_single_address() {
        let proxy: IpAddr = "10.1.2.3".parse().unwrap();
        let client: IpAddr = "203.0.113.44".parse().unwrap();
        assert_eq!(
            forwarded_client_ip(Some(proxy), Some("203.0.113.44"), true, "10.1.0.0/16"),
            Some(client)
        );
        assert_eq!(
            forwarded_client_ip(
                Some("203.0.113.9".parse().unwrap()),
                Some("198.51.100.7"),
                true,
                "10.1.0.0/16"
            ),
            None
        );
        assert_eq!(
            forwarded_client_ip(
                Some(proxy),
                Some("198.51.100.7, 203.0.113.44"),
                true,
                "10.1.0.0/16"
            ),
            None
        );
        assert_eq!(
            forwarded_client_ip(Some(proxy), Some("203.0.113.44"), false, "10.1.0.0/16"),
            None
        );
    }
}
