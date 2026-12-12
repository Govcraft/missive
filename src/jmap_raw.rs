use acton_service::prelude::{error, trace};
use jmap_client::client::Client;

use crate::error::{JmapErrorKind, MissiveError};

/// Build a JMAP request envelope with the given namespace URIs and method calls.
///
/// Each method call is a tuple of (method_name, args_json, call_id).
/// The `accountId` is automatically injected into each method call's arguments.
pub fn build_jmap_request(
    account_id: &str,
    using: &[&str],
    method_calls: Vec<(&str, serde_json::Value, &str)>,
) -> serde_json::Value {
    let calls: Vec<serde_json::Value> = method_calls
        .into_iter()
        .map(|(method, mut args, call_id)| {
            args.as_object_mut()
                .map(|obj| obj.insert("accountId".to_string(), serde_json::json!(account_id)));
            serde_json::json!([method, args, call_id])
        })
        .collect();

    serde_json::json!({
        "using": using,
        "methodCalls": calls
    })
}

fn raw_http_client() -> reqwest::ClientBuilder {
    // These requests carry the account's Authorization header. Use the system
    // trust store and never forward credentials on a redirect or over HTTP.
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .http1_only()
}

/// Send a raw JMAP request to the server, reusing auth from a `jmap_client::Client`.
pub async fn send_raw_jmap_request(
    client: &Client,
    request_body: &serde_json::Value,
) -> Result<serde_json::Value, MissiveError> {
    let session = client.session();
    let api_url = session.api_url();
    let headers = client.headers().clone();

    let http = raw_http_client()
        .default_headers(headers)
        .timeout(client.timeout())
        .build()
        .map_err(|e| {
            MissiveError::Jmap(JmapErrorKind::ConnectionFailed {
                url: api_url.to_string(),
                message: e.to_string(),
            })
        })?;

    let body = serde_json::to_vec(request_body).map_err(|e| {
        MissiveError::Jmap(JmapErrorKind::Unknown {
            message: format!("serialize request: {e}"),
        })
    })?;

    trace!("JMAP raw request to {api_url}");

    let response = http
        .post(api_url)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| {
            MissiveError::Jmap(JmapErrorKind::ConnectionFailed {
                url: api_url.to_string(),
                message: e.to_string(),
            })
        })?;

    if !response.status().is_success() {
        let status = response.status();
        error!("JMAP raw request failed: HTTP {status}");
        return Err(MissiveError::Jmap(JmapErrorKind::Unknown {
            message: format!("JMAP HTTP {status}"),
        }));
    }

    let bytes = response.bytes().await.map_err(|e| {
        MissiveError::Jmap(JmapErrorKind::Unknown {
            message: format!("response read: {e}"),
        })
    })?;

    serde_json::from_slice(&bytes).map_err(|e| {
        MissiveError::Jmap(JmapErrorKind::Unknown {
            message: format!("response parse: {e}"),
        })
    })
}

/// Extract a specific method response from the JMAP response by call ID.
///
/// Returns the response data (2nd element of the method response tuple).
/// Returns an error if the call ID is not found or the server returned an error.
pub fn extract_method_response<'a>(
    response: &'a serde_json::Value,
    call_id: &str,
) -> Result<&'a serde_json::Value, MissiveError> {
    let calls = response["methodResponses"].as_array().ok_or_else(|| {
        MissiveError::Jmap(JmapErrorKind::QueryFailed {
            method: call_id.to_string(),
            message: "no methodResponses array".to_string(),
        })
    })?;

    for call in calls {
        let arr = call.as_array();
        if let Some(arr) = arr
            && arr.len() >= 3
            && arr[2].as_str() == Some(call_id)
        {
            if arr[0].as_str() == Some("error") {
                let err_type = arr[1]["type"].as_str().unwrap_or("unknown");
                let err_desc = arr[1]["description"].as_str().unwrap_or("");
                return Err(MissiveError::Jmap(JmapErrorKind::QueryFailed {
                    method: call_id.to_string(),
                    message: format!("{err_type}: {err_desc}"),
                }));
            }
            return Ok(&arr[1]);
        }
    }

    Err(MissiveError::Jmap(JmapErrorKind::QueryFailed {
        method: call_id.to_string(),
        message: "call ID not found in response".to_string(),
    }))
}

/// JMAP namespace URIs for contacts operations.
pub const USING_CONTACTS: &[&str] = &["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:contacts"];

/// JMAP namespace URIs for calendar operations.
pub const USING_CALENDARS: &[&str] = &[
    "urn:ietf:params:jmap:core",
    "urn:ietf:params:jmap:calendars",
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio_rustls::{TlsAcceptor, rustls};

    // Exercise the real transport on loopback without a mail account or system trust changes.
    async fn tls_request(
        name: &str,
        trust: bool,
    ) -> Result<Result<reqwest::Response, reqwest::Error>, Box<dyn std::error::Error>> {
        let pair = rcgen::generate_simple_self_signed(vec![name.to_owned()])?;
        let cert = pair.cert.der().clone();
        let key = rustls::pki_types::PrivatePkcs8KeyDer::from(pair.signing_key.serialize_der());
        let server = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(vec![cert.clone()], key.into())?;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("https://{}/jmap", listener.local_addr()?);
        let mut builder = raw_http_client()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(5));
        if trust {
            builder = builder.tls_certs_only([reqwest::Certificate::from_der(&cert)?]);
        }
        let client = builder.build()?;
        let serve = async {
            let (stream, _) = listener.accept().await?;
            let mut stream = TlsAcceptor::from(Arc::new(server)).accept(stream).await?;
            let mut request = BufReader::new(&mut stream).lines();
            assert_eq!(
                request.next_line().await?.as_deref(),
                Some("POST /jmap HTTP/1.1")
            );
            while let Some(line) = request.next_line().await? {
                if line.is_empty() {
                    break;
                }
            }
            stream.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").await?;
            stream.shutdown().await
        };
        let (response, _) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
            tokio::join!(client.post(url).send(), serve)
        })
        .await?;
        Ok(response)
    }

    #[tokio::test]
    async fn rejects_plaintext_api_url() -> Result<(), reqwest::Error> {
        let response = raw_http_client()
            .build()?
            .post("http://127.0.0.1/jmap")
            .send()
            .await;
        assert!(response.is_err_and(|e| e.is_builder()));
        Ok(())
    }

    #[tokio::test]
    async fn untrusted_certificate_is_rejected() -> Result<(), Box<dyn std::error::Error>> {
        assert!(
            tls_request("127.0.0.1", false)
                .await?
                .is_err_and(|e| e.is_connect())
        );
        Ok(())
    }

    #[tokio::test]
    async fn wrong_host_is_rejected_even_when_trusted() -> Result<(), Box<dyn std::error::Error>> {
        assert!(
            tls_request("other.example", true)
                .await?
                .is_err_and(|e| e.is_connect())
        );
        Ok(())
    }

    #[tokio::test]
    async fn matching_trusted_certificate_is_accepted() -> Result<(), Box<dyn std::error::Error>> {
        let response = tls_request("127.0.0.1", true).await??;
        assert_eq!(response.status(), reqwest::StatusCode::NO_CONTENT);
        Ok(())
    }
}
