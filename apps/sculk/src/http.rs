//! Operator-configured HTTPS API profiles.
use reqwest::{
    header::{HeaderMap, HeaderName, HeaderValue},
    Client, Method, Url,
};
use sculk_script::{
    addon::{AddonContext, AddonError, Capability, Registry, Syntax},
    Type, Value,
};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc, time::Duration};

const MAX_BODY: usize = 16_384;

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    profiles: BTreeMap<String, Profile>,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    origin: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
}
struct Endpoint {
    origin: Url,
    headers: HeaderMap,
}

fn origin(value: &str) -> crate::Result<Url> {
    let url = Url::parse(value).map_err(|_| "invalid HTTP profile origin")?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("HTTP profiles require a bare HTTPS origin".into());
    }
    Ok(url)
}
fn target(origin: &Url, path: &str) -> Result<Url, AddonError> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains('\\')
        || path.len() > 4096
        || path.chars().any(char::is_control)
    {
        return Err(AddonError::Failed);
    }
    let url = origin.join(path).map_err(|_| AddonError::Failed)?;
    if url.origin() != origin.origin()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(AddonError::Failed);
    }
    Ok(url)
}
fn endpoints(settings: &Settings) -> crate::Result<BTreeMap<String, Endpoint>> {
    if settings.profiles.len() > 16 {
        return Err("too many HTTP profiles".into());
    }
    let mut endpoints = BTreeMap::new();
    for (name, profile) in &settings.profiles {
        if name.is_empty()
            || name.len() > 64
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || profile.headers.len() > 16
        {
            return Err("invalid HTTP profile".into());
        }
        let mut headers = HeaderMap::new();
        for (key, env) in &profile.headers {
            let header = HeaderName::from_bytes(key.as_bytes())
                .map_err(|_| "invalid HTTP profile header")?;
            if matches!(
                header.as_str(),
                "host"
                    | "connection"
                    | "content-length"
                    | "transfer-encoding"
                    | "proxy-authorization"
                    | "upgrade"
                    | "te"
                    | "trailer"
                    | "accept-encoding"
            ) {
                return Err("HTTP profile cannot override transport headers".into());
            }
            if env.is_empty() || !env.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                return Err("invalid HTTP secret environment variable name".into());
            }
            let secret =
                std::env::var(env).map_err(|_| "HTTP profile environment variable missing")?;
            if secret.is_empty() || secret.len() > 8192 {
                return Err("invalid HTTP profile header value".into());
            }
            let mut value =
                HeaderValue::from_str(&secret).map_err(|_| "invalid HTTP profile header value")?;
            value.set_sensitive(true);
            headers.insert(header, value);
        }
        endpoints.insert(
            name.clone(),
            Endpoint {
                origin: origin(&profile.origin)?,
                headers,
            },
        );
    }
    Ok(endpoints)
}
fn string(args: &[Value], index: usize) -> Result<&str, AddonError> {
    args.get(index)
        .and_then(Value::as_string)
        .ok_or(AddonError::Type)
}
async fn request(
    client: &Client,
    endpoints: &BTreeMap<String, Endpoint>,
    ctx: AddonContext,
    args: Vec<Value>,
) -> Result<(), AddonError> {
    ctx.begin_http()?;
    let method = match string(&args, 0)? {
        "GET" => Method::GET,
        "HEAD" => Method::HEAD,
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "PATCH" => Method::PATCH,
        "DELETE" => Method::DELETE,
        _ => return Err(AddonError::Failed),
    };
    let body = string(&args, 2)?;
    if body.len() > MAX_BODY
        || ((method == Method::GET || method == Method::HEAD) && !body.is_empty())
    {
        return Err(AddonError::Failed);
    }
    let endpoint = endpoints.get(string(&args, 3)?).ok_or(AddonError::Failed)?;
    let url = target(&endpoint.origin, string(&args, 1)?)?;
    let mut request = client
        .request(method, url)
        .headers(endpoint.headers.clone());
    if !body.is_empty() {
        if !endpoint.headers.contains_key(reqwest::header::CONTENT_TYPE) {
            request = request.header(reqwest::header::CONTENT_TYPE, "application/json");
        }
        request = request.body(body.to_owned());
    }
    let operation = async {
        let mut response = request.send().await.map_err(|_| AddonError::Failed)?;
        let status = response.status().as_u16();
        if response
            .content_length()
            .is_some_and(|size| size > MAX_BODY as u64)
        {
            return Err(AddonError::StringLimit);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| AddonError::Failed)? {
            if bytes.len() + chunk.len() > MAX_BODY {
                return Err(AddonError::StringLimit);
            }
            bytes.extend_from_slice(&chunk);
        }
        let text = String::from_utf8(bytes).map_err(|_| AddonError::Failed)?;
        ctx.set_http_response(status, text)
    };
    tokio::select! {
        biased;
        _ = ctx.cancelled() => Err(AddonError::Cancelled),
        result = operation => result,
    }
}
pub(crate) fn registry(settings: &Settings) -> crate::Result<Registry> {
    let endpoints = Arc::new(endpoints(settings)?);
    let client = Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| "HTTP client initialization failed")?;
    let mut registry = Registry::new();
    registry.effect(
        Syntax::new("http request %method% to %path% with %body% using %profile%")
            .parameter("method", Type::String)
            .parameter("path", Type::String)
            .parameter("body", Type::String)
            .parameter("profile", Type::String)
            .cost(64)
            .requires(Capability::Http),
        move |ctx, args| {
            let client = client.clone();
            let endpoints = endpoints.clone();
            async move { request(&client, &endpoints, ctx, args).await }
        },
    )?;
    registry.expression(
        Syntax::new("http response status")
            .returns(Type::Integer)
            .cost(2)
            .requires(Capability::Http),
        |ctx, _| Ok(Value::Integer(i64::from(ctx.http_response()?.0))),
    )?;
    registry.expression(
        Syntax::new("http response body")
            .returns(Type::String)
            .cost(4)
            .requires(Capability::Http),
        |ctx, _| Ok(Value::String(ctx.http_response()?.1.into())),
    )?;
    registry.expression(
        Syntax::new("http json text at %pointer%")
            .parameter("pointer", Type::String)
            .returns(Type::String)
            .cost(16)
            .requires(Capability::Http),
        |ctx, args| {
            let (_, body) = ctx.http_response()?;
            let json: serde_json::Value =
                serde_json::from_str(&body).map_err(|_| AddonError::Failed)?;
            let value = json
                .pointer(string(args, 0)?)
                .and_then(serde_json::Value::as_str)
                .ok_or(AddonError::Context)?;
            Ok(Value::String(value.into()))
        },
    )?;
    registry.expression(
        Syntax::new("json quote %text%")
            .parameter("text", Type::String)
            .returns(Type::String)
            .cost(8),
        |_, args| {
            Ok(Value::String(
                serde_json::to_string(string(args, 0)?)
                    .map_err(|_| AddonError::Failed)?
                    .into(),
            ))
        },
    )?;
    Ok(registry)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_profile_origin_paths_are_allowed() {
        let base = origin("https://example.com").unwrap();
        assert!(target(&base, "/v1/chat?q=hi").is_ok());
        for path in [
            "https://evil.example/x",
            "//evil.example/x",
            "/\\evil.example/x",
            "/x#fragment",
        ] {
            assert!(target(&base, path).is_err());
        }
        assert!(origin("http://example.com").is_err());
        assert!(origin("https://user@example.com").is_err());
    }
    #[test]
    fn http_syntax_compiles_with_existing_json_and_commands() {
        let compiler = sculk_script::Compiler::default()
            .with_registry(registry(&Settings::default()).unwrap())
            .capabilities([Capability::Http]);
        let result = compiler.compile(&[sculk_script::Source {
            filename: "api.sc",
            text: "command ask <question>:\n    trigger:\n        set {_q} to json quote arg-1\n        http request \"POST\" to \"/v1/chat\" with {_q} using \"api\"\n        if http response status is 200:\n            reply (http json text at \"/answer\")\n",
        }]);
        assert!(result.is_ok(), "HTTP script must compile");
    }
}
