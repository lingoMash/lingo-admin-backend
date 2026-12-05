use std::time::Duration;

use anyhow::bail;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use reqwest::Client;
use sha2::{Digest, Sha256};

use crate::domain::Storage;

use super::super::outbound;
use super::StorageDriver;

type HmacSha256 = Hmac<Sha256>;

/// S3 兼容对象存储驱动：MinIO / 阿里云 OSS / 腾讯云 COS 等自定义端点。
///
/// 统一使用路径风格（path-style）与 SigV4 签名；预签名下载链接由本驱动直接生成。
pub struct S3Driver {
    client: Client,
    scheme: String,
    host: String,
    /// 端点自带的路径前缀（如网关挂载在 /s3）
    base_path: String,
    region: String,
    bucket: String,
    access_key: String,
    secret_key: String,
}

impl S3Driver {
    /// 按连接配置构造驱动；缺少端点、桶名或密钥时返回错误。
    ///
    /// 端点必须是无 userinfo 的 http(s) URL，且不得指向回环、链路本地或
    /// 云元数据地址；私网地址仅在显式开启内网端点时放行。
    pub fn new(conn: &Storage, allow_private: bool) -> anyhow::Result<Self> {
        let endpoint = conn
            .endpoint
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| anyhow::anyhow!("S3 连接未配置端点"))?;
        let bucket = conn
            .bucket
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| anyhow::anyhow!("S3 连接未配置桶名"))?;
        let access_key = conn
            .access_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| anyhow::anyhow!("S3 连接未配置 AccessKey"))?;
        let secret_key = conn
            .secret_key
            .as_deref()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| anyhow::anyhow!("S3 连接未配置 SecretKey"))?;

        let url = outbound::validate_endpoint(endpoint, allow_private)
            .map_err(|message| anyhow::anyhow!("{message}"))?;
        let raw_host = url
            .host_str()
            .ok_or_else(|| anyhow::anyhow!("S3 端点缺少主机名"))?;
        let host = match url.port() {
            Some(port) => format!("{raw_host}:{port}"),
            None => raw_host.to_string(),
        };
        let base_path = url.path().trim_end_matches('/').to_string();
        let region = conn
            .region
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("us-east-1")
            .to_string();

        Ok(Self {
            client: outbound::guarded_client(allow_private, Duration::from_secs(60))?,
            scheme: url.scheme().to_string(),
            host,
            base_path,
            region,
            bucket: bucket.to_string(),
            access_key: access_key.to_string(),
            secret_key: secret_key.to_string(),
        })
    }

    fn bucket_uri(&self) -> String {
        format!("{}/{}", self.base_path, self.bucket)
    }

    fn object_uri(&self, key: &str) -> String {
        format!("{}/{}", self.bucket_uri(), encode_path(key))
    }

    fn absolute_url(&self, uri: &str) -> String {
        format!("{}://{}{}", self.scheme, self.host, uri)
    }

    /// SigV4 请求头签名。
    fn authorization(
        &self,
        method: &str,
        uri: &str,
        canonical_query: &str,
        payload_hash: &str,
        amz_date: &str,
        date: &str,
    ) -> String {
        let signed_headers = "host;x-amz-content-sha256;x-amz-date";
        let canonical_headers = format!(
            "host:{}\nx-amz-content-sha256:{}\nx-amz-date:{}\n",
            self.host, payload_hash, amz_date
        );
        let canonical_request = format!(
            "{method}\n{uri}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
        );
        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
            sha256_hex(canonical_request.as_bytes())
        );
        let signing_key = signing_key(&self.secret_key, date, &self.region);
        let signature = to_hex(&hmac_sha256(&signing_key, &string_to_sign));
        format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
            self.access_key
        )
    }

    async fn signed_request(
        &self,
        method: reqwest::Method,
        uri: &str,
        body: Option<Vec<u8>>,
    ) -> anyhow::Result<reqwest::Response> {
        let payload = body.unwrap_or_default();
        let payload_hash = sha256_hex(&payload);
        let now = Utc::now();
        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date = now.format("%Y%m%d").to_string();
        let authorization =
            self.authorization(method.as_str(), uri, "", &payload_hash, &amz_date, &date);

        let mut request = self
            .client
            .request(method, self.absolute_url(uri))
            .header("x-amz-date", amz_date)
            .header("x-amz-content-sha256", payload_hash)
            .header("Authorization", authorization);
        if !payload.is_empty() {
            request = request.body(payload);
        }
        Ok(request.send().await?)
    }

    fn presign_at(
        &self,
        key: &str,
        expires_seconds: i64,
        now: DateTime<Utc>,
        force_download: bool,
    ) -> anyhow::Result<String> {
        let expires = expires_seconds.clamp(1, 604_800);
        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date = now.format("%Y%m%d").to_string();
        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let credential = format!("{}/{}", self.access_key, scope);

        let mut params = vec![
            ("X-Amz-Algorithm", "AWS4-HMAC-SHA256".to_string()),
            ("X-Amz-Credential", credential),
            ("X-Amz-Date", amz_date.clone()),
            ("X-Amz-Expires", expires.to_string()),
            ("X-Amz-SignedHeaders", "host".to_string()),
        ];
        if force_download {
            params.push(("response-content-disposition", "attachment".to_string()));
            params.push((
                "response-content-type",
                "application/octet-stream".to_string(),
            ));
        }
        params.sort_by(|left, right| left.0.cmp(right.0));
        let canonical_query = params
            .iter()
            .map(|(name, value)| format!("{}={}", encode_query(name), encode_query(value)))
            .collect::<Vec<_>>()
            .join("&");

        let uri = self.object_uri(key);
        let canonical_headers = format!("host:{}\n", self.host);
        let canonical_request =
            format!("GET\n{uri}\n{canonical_query}\n{canonical_headers}\nhost\nUNSIGNED-PAYLOAD");
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
            sha256_hex(canonical_request.as_bytes())
        );
        let signing_key = signing_key(&self.secret_key, &date, &self.region);
        let signature = to_hex(&hmac_sha256(&signing_key, &string_to_sign));

        Ok(format!(
            "{}?{canonical_query}&X-Amz-Signature={signature}",
            self.absolute_url(&uri)
        ))
    }
}

#[async_trait]
impl StorageDriver for S3Driver {
    async fn exists(&self, key: &str) -> anyhow::Result<bool> {
        let response = self
            .signed_request(reqwest::Method::HEAD, &self.object_uri(key), None)
            .await?;
        if response.status().is_success() {
            return Ok(true);
        }
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(false);
        }
        bail!("探测对象失败: HTTP {}", response.status())
    }

    async fn put(&self, key: &str, content: &[u8], mime: Option<&str>) -> anyhow::Result<()> {
        let payload_hash = sha256_hex(content);
        let now = Utc::now();
        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date = now.format("%Y%m%d").to_string();
        let uri = self.object_uri(key);
        let authorization = self.authorization("PUT", &uri, "", &payload_hash, &amz_date, &date);

        let mut request = self
            .client
            .put(self.absolute_url(&uri))
            .header("x-amz-date", amz_date)
            .header("x-amz-content-sha256", payload_hash)
            .header("Authorization", authorization)
            .body(content.to_vec());
        if let Some(mime) = mime.filter(|value| !value.is_empty()) {
            request = request.header(reqwest::header::CONTENT_TYPE, mime);
        }
        // 仅白名单栅格图片允许内联展示，其余对象一律以附件形式返回
        if crate::utils::mime::inline_image_mime(mime).is_none() {
            request = request.header(reqwest::header::CONTENT_DISPOSITION, "attachment");
        }
        let response = request.send().await?;
        if !response.status().is_success() {
            bail!("写入对象失败: HTTP {}", response.status());
        }
        Ok(())
    }

    async fn read(&self, key: &str) -> anyhow::Result<Vec<u8>> {
        let response = self
            .signed_request(reqwest::Method::GET, &self.object_uri(key), None)
            .await?;
        if !response.status().is_success() {
            bail!("读取对象失败: HTTP {}", response.status());
        }
        Ok(response.bytes().await?.to_vec())
    }

    async fn delete(&self, key: &str) -> anyhow::Result<()> {
        let response = self
            .signed_request(reqwest::Method::DELETE, &self.object_uri(key), None)
            .await?;
        if response.status().is_success() || response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(());
        }
        bail!("删除对象失败: HTTP {}", response.status())
    }

    async fn presign_get(
        &self,
        key: &str,
        expires_seconds: i64,
        force_download: bool,
    ) -> anyhow::Result<String> {
        self.presign_at(key, expires_seconds, Utc::now(), force_download)
    }

    async fn health(&self) -> anyhow::Result<()> {
        let response = self
            .signed_request(reqwest::Method::HEAD, &self.bucket_uri(), None)
            .await?;
        if response.status().is_success() {
            return Ok(());
        }
        if response.status() == reqwest::StatusCode::FORBIDDEN {
            bail!("存储桶不可访问（AccessKey / 权限不足）");
        }
        bail!("存储桶不可用: HTTP {}", response.status())
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    to_hex(&Sha256::digest(bytes))
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn hmac_sha256(key: &[u8], data: &str) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC 支持任意长度密钥");
    mac.update(data.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

fn signing_key(secret: &str, date: &str, region: &str) -> Vec<u8> {
    let k_date = hmac_sha256(format!("AWS4{secret}").as_bytes(), date);
    let k_region = hmac_sha256(&k_date, region);
    let k_service = hmac_sha256(&k_region, "s3");
    hmac_sha256(&k_service, "aws4_request")
}

fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~')
}

fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if is_unreserved(byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn encode_path(value: &str) -> String {
    value
        .split('/')
        .map(encode_component)
        .collect::<Vec<_>>()
        .join("/")
}

fn encode_query(value: &str) -> String {
    encode_component(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn driver() -> S3Driver {
        S3Driver {
            client: Client::new(),
            scheme: "http".into(),
            host: "127.0.0.1:9000".into(),
            base_path: String::new(),
            region: "us-east-1".into(),
            bucket: "lingo".into(),
            access_key: "ak".into(),
            secret_key: "sk".into(),
        }
    }

    #[test]
    fn encodes_path_segments_without_touching_slashes() {
        assert_eq!(encode_path("files/ab/demo.bin"), "files/ab/demo.bin");
        assert_eq!(
            encode_path("files/空 格/a+b"),
            "files/%E7%A9%BA%20%E6%A0%BC/a%2Bb"
        );
    }

    #[test]
    fn presign_contains_sorted_query_and_signature() {
        let driver = driver();
        let now = DateTime::parse_from_rfc3339("2024-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let url = driver.presign_at("files/ab/demo", 900, now, false).unwrap();
        assert!(url.starts_with("http://127.0.0.1:9000/lingo/files/ab/demo?"));
        assert!(url.contains("X-Amz-Algorithm=AWS4-HMAC-SHA256"));
        assert!(url.contains("X-Amz-Expires=900"));
        assert!(url.contains("X-Amz-Signature="));
        let query = url.split_once('?').unwrap().1;
        let algorithm = query.find("X-Amz-Algorithm").unwrap();
        let signature = query.find("X-Amz-Signature").unwrap();
        assert!(algorithm < signature, "签名参数必须排在末尾");
    }

    #[test]
    fn presign_force_download_adds_response_overrides() {
        let driver = driver();
        let now = DateTime::parse_from_rfc3339("2024-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let url = driver.presign_at("files/ab/demo", 900, now, true).unwrap();
        let query = url.split_once('?').unwrap().1;
        assert!(query.contains("response-content-disposition=attachment"));
        assert!(query.contains("response-content-type=application%2Foctet-stream"));
        let disposition = query.find("response-content-disposition").unwrap();
        let signature = query.find("X-Amz-Signature").unwrap();
        assert!(
            disposition < signature,
            "响应覆盖参数必须参与签名且排在签名之前"
        );
    }

    #[test]
    fn signing_key_is_deterministic() {
        assert_eq!(
            to_hex(&signing_key("secret", "20240101", "us-east-1")),
            to_hex(&signing_key("secret", "20240101", "us-east-1"))
        );
    }

    fn connection(endpoint: &str) -> Storage {
        Storage {
            id: 1,
            name: "qa".into(),
            driver: "s3".into(),
            root_path: None,
            endpoint: Some(endpoint.into()),
            region: Some("us-east-1".into()),
            bucket: Some("lingo".into()),
            access_key: Some("ak".into()),
            secret_key: Some("sk".into()),
            is_default: false,
            status: 1,
            remark: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn driver_construction_blocks_internal_endpoints() {
        for endpoint in [
            "http://127.0.0.1:9000",
            "http://169.254.169.254",
            "http://[::1]:9000",
            "https://user:pass@s3.example.com",
        ] {
            assert!(
                S3Driver::new(&connection(endpoint), false).is_err(),
                "{endpoint} 必须拒绝"
            );
        }
        assert!(
            S3Driver::new(&connection("https://s3.example.com"), false).is_ok(),
            "公网端点应放行"
        );
        assert!(
            S3Driver::new(&connection("http://10.0.0.8:9000"), true).is_ok(),
            "显式开启后私网端点应放行"
        );
        assert!(
            S3Driver::new(&connection("http://127.0.0.1:9000"), true).is_err(),
            "回环地址不受内网开关影响"
        );
    }

    #[tokio::test]
    async fn health_blocks_loopback_hostname_before_connecting() {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let driver =
            S3Driver::new(&connection(&format!("http://localhost:{port}")), false).unwrap();

        let error = driver.health().await.unwrap_err();
        assert!(
            format!("{error:#}").contains("内网或保留网段"),
            "错误应说明地址被拒绝：{error:#}"
        );
        assert!(
            listener.accept().is_err(),
            "解析到回环地址的端点不得建立任何连接"
        );
    }
}
