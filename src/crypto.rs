//! 前后端加密通信：SM2 保护会话密钥、SM4-CBC 加密报文。
//!
//! 协议由 HTTP 头约定，缺少加密头即按明文透传：
//! - 请求头 `X-Encrypted: 1`：声明本次通信加密
//! - 请求头 `X-Encrypt-Key`：SM2 公钥加密的 `{"key","iv"}`（各 32 位 hex），C1C3C2 且省略 04 前缀
//! - 请求体：`{"data":"<SM4-CBC 密文 hex>"}`；无请求体时仅加密响应
//! - 响应头 `X-Encrypted: 1` 与 `X-Encrypt-IV`：响应加密标记与本次使用的 SM4 IV
//! - 响应体：`{"data":"<SM4-CBC 密文 hex>"}`，复用请求携带的 SM4 密钥

use axum::{
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{HeaderName, HeaderValue, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
use rand::RngCore;
use serde::Deserialize;
use sm2::pke::DecryptingKey;

use crate::config::CryptoConfig;
use crate::error::AppError;
use crate::state::AppState;

/// 请求 / 响应头：声明本次通信是否加密。
pub const HEADER_ENCRYPTED: &str = "x-encrypted";
/// 请求头：SM2 加密后的 SM4 密钥与 IV。
pub const HEADER_KEY: &str = "x-encrypt-key";
/// 响应头：本次响应的 SM4 IV。
pub const HEADER_IV: &str = "x-encrypt-iv";

/// 加密请求体上限（密文按 hex 传输，已含膨胀）。
const MAX_REQUEST_BYTES: usize = 16 * 1024 * 1024;
/// 加密响应体上限：超出时拒绝加密，避免把明文或截断内容发给前端。
const MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;

type Sm4CbcEncryptor = cbc::Encryptor<sm4::Sm4>;
type Sm4CbcDecryptor = cbc::Decryptor<sm4::Sm4>;

/// 加密通信上下文：只持有 SM2 私钥，公钥由前端构建时内置。
pub struct Crypto {
    /// SM2 解密密钥（C1C3C2）
    decrypting: DecryptingKey,
}

/// SM2 加密载荷：前端每次请求随机生成的 SM4 密钥与 IV。
#[derive(Debug, Deserialize)]
struct KeyMaterial {
    /// SM4 密钥（32 位 hex）
    key: String,
    /// SM4 IV（32 位 hex）
    iv: String,
}

/// 加密报文信封。
#[derive(Debug, Deserialize)]
struct EncryptedBody {
    /// 密文（hex）
    data: String,
}

impl Crypto {
    /// 由配置构造；未启用时返回 None。
    pub fn from_config(config: &CryptoConfig) -> anyhow::Result<Option<Self>> {
        if !config.enabled {
            return Ok(None);
        }
        let private_key = config.private_key.trim();
        if private_key.is_empty() {
            anyhow::bail!(
                "加密通信已启用但未配置 SM2 私钥：请设置环境变量 SM2_PRIVATE_KEY（可用 script 生成密钥对）"
            );
        }
        Self::new(private_key).map(Some)
    }

    /// 由 64 位 hex 私钥构造。
    fn new(private_key: &str) -> anyhow::Result<Self> {
        let bytes = hex::decode(private_key)
            .map_err(|_| anyhow::anyhow!("SM2 私钥必须是 hex 字符串：SM2_PRIVATE_KEY"))?;
        let decrypting = DecryptingKey::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("SM2 私钥非法：需要 32 字节标量：SM2_PRIVATE_KEY"))?;
        Ok(Self { decrypting })
    }

    /// 解密请求头中的 SM4 密钥与 IV。
    fn key_material(&self, cipher_hex: &str) -> Result<(Vec<u8>, Vec<u8>), AppError> {
        let cipher = hex::decode(cipher_hex)
            .map_err(|_| AppError::bad_request("common.crypto_failed", "加密密钥头格式非法"))?;
        // 前端 sm-crypto 输出省略 SEC1 的 04 前缀，这里补齐后再做 C1C3C2 解析
        let mut payload = Vec::with_capacity(cipher.len() + 1);
        if cipher.first() != Some(&0x04) {
            payload.push(0x04);
        }
        payload.extend_from_slice(&cipher);
        let plain = self
            .decrypting
            .decrypt(&payload)
            .map_err(|_| AppError::bad_request("common.crypto_failed", "加密密钥头解密失败"))?;
        let material: KeyMaterial = serde_json::from_slice(&plain)
            .map_err(|_| AppError::bad_request("common.crypto_failed", "加密密钥头内容非法"))?;
        let key = hex::decode(material.key)
            .map_err(|_| AppError::bad_request("common.crypto_failed", "加密密钥格式非法"))?;
        let iv = hex::decode(material.iv)
            .map_err(|_| AppError::bad_request("common.crypto_failed", "加密 IV 格式非法"))?;
        if key.len() != 16 || iv.len() != 16 {
            return Err(AppError::bad_request(
                "common.crypto_failed",
                "加密密钥或 IV 长度非法",
            ));
        }
        Ok((key, iv))
    }

    /// 解密请求体信封并还原明文 JSON。
    fn decrypt_body(&self, key: &[u8], iv: &[u8], body: &[u8]) -> Result<Vec<u8>, AppError> {
        let envelope: EncryptedBody = serde_json::from_slice(body)
            .map_err(|_| AppError::bad_request("common.crypto_failed", "加密请求体格式非法"))?;
        let cipher = hex::decode(envelope.data)
            .map_err(|_| AppError::bad_request("common.crypto_failed", "加密请求体格式非法"))?;
        Sm4CbcDecryptor::new_from_slices(key, iv)
            .map_err(|_| AppError::bad_request("common.crypto_failed", "加密请求体解析失败"))?
            .decrypt_padded_vec::<Pkcs7>(&cipher)
            .map_err(|_| AppError::bad_request("common.crypto_failed", "加密请求体解密失败"))
    }

    /// 加密响应明文，返回（IV hex, 密文 hex）。
    fn encrypt_body(&self, key: &[u8], plain: &[u8]) -> Result<(String, String), AppError> {
        let mut iv = [0u8; 16];
        rand::rng().fill_bytes(&mut iv);
        let cipher = encrypt_with_iv(key, &iv, plain)?;
        Ok((hex::encode(iv), hex::encode(cipher)))
    }
}

/// SM4-CBC + PKCS#7 加密；IV 固定时输出确定，便于与前端做互通测试。
fn encrypt_with_iv(key: &[u8], iv: &[u8], plain: &[u8]) -> Result<Vec<u8>, AppError> {
    Ok(Sm4CbcEncryptor::new_from_slices(key, iv)
        .map_err(|_| AppError::Internal(anyhow::anyhow!("SM4 密钥或 IV 长度非法")))?
        .encrypt_padded_vec::<Pkcs7>(plain))
}

/// HTTP 加解密中间件：按请求头协商是否加密，位于最外层。
///
/// 请求进入业务前解密，响应离开业务后加密；未声明加密的请求原样透传，
/// 因此文件上传 / 下载、WebSocket 与健康检查不受影响。
pub async fn guard(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let encrypted = req.headers().contains_key(HEADER_ENCRYPTED);
    let Some(crypto) = state.crypto.as_deref() else {
        if encrypted {
            return AppError::bad_request("common.crypto_failed", "服务端未启用加密通信")
                .into_response();
        }
        return next.run(req).await;
    };
    if !encrypted {
        return next.run(req).await;
    }

    let (req, key) = match decrypt_request(crypto, req).await {
        Ok(decrypted) => decrypted,
        Err(response) => return *response,
    };
    let response = next.run(req).await;
    encrypt_response(crypto, response, &key).await
}

/// 解密请求头密钥与请求体，返回还原后的请求与本次 SM4 密钥。
async fn decrypt_request(
    crypto: &Crypto,
    req: Request,
) -> Result<(Request, Vec<u8>), Box<Response>> {
    let Some(key_hex) = req
        .headers()
        .get(HEADER_KEY)
        .and_then(|value| value.to_str().ok())
    else {
        return Err(Box::new(
            AppError::bad_request("common.crypto_failed", "缺少加密密钥头").into_response(),
        ));
    };
    let (key, iv) = crypto
        .key_material(key_hex)
        .map_err(|error| Box::new(error.into_response()))?;

    let (mut parts, body) = req.into_parts();
    let bytes = match to_bytes(body, MAX_REQUEST_BYTES).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::warn!(error = %error, "读取加密请求体失败");
            return Err(Box::new(
                AppError::bad_request("common.invalid_param", "请求体读取失败").into_response(),
            ));
        }
    };
    let plain = if bytes.is_empty() {
        Vec::new()
    } else {
        crypto
            .decrypt_body(&key, &iv, &bytes)
            .map_err(|error| Box::new(error.into_response()))?
    };
    if !plain.is_empty() {
        // 解密后长度变化，重新声明 Content-Length，避免下游按密文长度截断
        if let Ok(value) = HeaderValue::from_str(&plain.len().to_string()) {
            parts.headers.insert(header::CONTENT_LENGTH, value);
        }
    }
    Ok((Request::from_parts(parts, Body::from(plain)), key))
}

/// 加密 JSON 响应；非 JSON（文件、事件流等）保持原样。
async fn encrypt_response(crypto: &Crypto, response: Response, key: &[u8]) -> Response {
    if !is_json(&response) {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let bytes = match to_bytes(body, MAX_RESPONSE_BYTES).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::error!(error = %error, "读取待加密响应体失败");
            return AppError::Internal(anyhow::anyhow!("响应体读取失败")).into_response();
        }
    };
    if bytes.is_empty() {
        return Response::from_parts(parts, Body::empty());
    }
    let (iv, cipher) = match crypto.encrypt_body(key, &bytes) {
        Ok(material) => material,
        Err(error) => return error.into_response(),
    };
    let payload = serde_json::json!({ "data": cipher }).to_string();
    parts.headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    if let Ok(value) = HeaderValue::from_str(&payload.len().to_string()) {
        parts.headers.insert(header::CONTENT_LENGTH, value);
    }
    parts.headers.insert(
        HeaderName::from_static(HEADER_ENCRYPTED),
        HeaderValue::from_static("1"),
    );
    match HeaderValue::from_str(&iv) {
        Ok(value) => {
            parts
                .headers
                .insert(HeaderName::from_static(HEADER_IV), value);
        }
        Err(_) => return AppError::Internal(anyhow::anyhow!("响应 IV 非法")).into_response(),
    }
    Response::from_parts(parts, Body::from(payload))
}

fn is_json(response: &Response) -> bool {
    response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("application/json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试密钥对（仅用于用例，不可用于任何环境）。
    const TEST_PRIVATE_KEY: &str =
        "134d0f4946ac0eeb790832bef47d92546613fccc34171f2fac0b3b4360b5da33";
    /// 前端固定 key/iv 下生成的互通样本。
    const TEST_KEY: &str = "00112233445566778899aabbccddeeff";
    const TEST_IV: &str = "ffeeddccbbaa99887766554433221100";
    /// 前端 sm-crypto 生成的 SM2 密钥头（C1C3C2，无 04 前缀）。
    const TEST_KEY_HEADER: &str = "3a6d326445150d7cb1dd10ff434f6fd2ebcbf064488d6eb4cfab0f3734634aa15774a58e454ed40b24b389017af1051d89d1cb232305b82f2b1722a1428d41cf611fd67ca45023ae70006a22035dc639b1e1e9788ed4e16bfce904b34625560a0609e03595a1d1a2aa4660d1b9b1a79aa5cbd9141f7d3fc5b00517d4bfc5743a24ba013b5c4e58a8708fcb05fccaddf1da4318264eabdabb4a40359d952dd21c8dfe74dbdc97b74a1520727b71a9f3d94c7b";
    /// 同一 key/iv 下前端生成的请求体密文与明文。
    const TEST_BODY_CIPHER: &str = "8d38c1eec286293a854734144e74ca2fd59542bd6f27f7089004602300ded2af11850a2b7a8d93dcbdd58659979252a6bd5bf83a718e4da619eed8d5a6705469";
    const TEST_BODY_PLAIN: &str = r#"{"code":200,"message":"ok","data":{"hello":"世界"}}"#;
    /// 同一 key/iv 下前端生成的短明文密文，用于校验 CBC 输出逐字节一致。
    const TEST_SHORT_CIPHER: &str = "a55b6b5bff536c53ff20166e4d6a0777";

    fn crypto() -> Crypto {
        Crypto::new(TEST_PRIVATE_KEY).expect("构造测试密钥失败")
    }

    fn test_key() -> Vec<u8> {
        hex::decode(TEST_KEY).expect("测试密钥非法")
    }

    fn test_iv() -> Vec<u8> {
        hex::decode(TEST_IV).expect("测试 IV 非法")
    }

    #[test]
    fn decrypts_frontend_key_material() {
        let (key, iv) = crypto()
            .key_material(TEST_KEY_HEADER)
            .expect("密钥头解密失败");
        assert_eq!(hex::encode(key), TEST_KEY);
        assert_eq!(hex::encode(iv), TEST_IV);
    }

    #[test]
    fn decrypts_frontend_request_body() {
        let envelope = serde_json::json!({ "data": TEST_BODY_CIPHER }).to_string();
        let plain = crypto()
            .decrypt_body(&test_key(), &test_iv(), envelope.as_bytes())
            .expect("请求体解密失败");
        assert_eq!(
            String::from_utf8(plain).expect("明文不是 UTF-8"),
            TEST_BODY_PLAIN
        );
    }

    #[test]
    fn sm4_cbc_output_matches_frontend() {
        let cipher = encrypt_with_iv(&test_key(), &test_iv(), b"hello-sm4").expect("SM4 加密失败");
        assert_eq!(hex::encode(cipher), TEST_SHORT_CIPHER);
    }

    #[test]
    fn encrypts_response_decryptable_with_same_key() {
        let (iv_hex, cipher_hex) = crypto()
            .encrypt_body(&test_key(), TEST_BODY_PLAIN.as_bytes())
            .expect("响应加密失败");
        let iv = hex::decode(iv_hex).expect("响应 IV 非法");
        let cipher = hex::decode(cipher_hex).expect("响应密文非法");
        let plain = Sm4CbcDecryptor::new_from_slices(&test_key(), &iv)
            .expect("构造解密器失败")
            .decrypt_padded_vec::<Pkcs7>(&cipher)
            .expect("响应解密失败");
        assert_eq!(
            String::from_utf8(plain).expect("明文不是 UTF-8"),
            TEST_BODY_PLAIN
        );
    }

    #[test]
    fn rejects_invalid_key_headers() {
        assert!(crypto().key_material("not-hex").is_err());
        assert!(crypto().key_material("04").is_err());
    }

    #[tokio::test]
    async fn middleware_decrypts_request_and_encrypts_response() {
        let crypto = crypto();
        let envelope = serde_json::json!({ "data": TEST_BODY_CIPHER }).to_string();
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/login")
            .header(HEADER_ENCRYPTED, "1")
            .header(HEADER_KEY, TEST_KEY_HEADER)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(envelope))
            .expect("构造请求失败");

        let (request, key) = decrypt_request(&crypto, request)
            .await
            .expect("请求解密失败");
        let expected_len = TEST_BODY_PLAIN.len().to_string();
        assert_eq!(
            request
                .headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|value| value.to_str().ok()),
            Some(expected_len.as_str())
        );
        let plain = to_bytes(request.into_body(), usize::MAX)
            .await
            .expect("读取明文失败");
        assert_eq!(plain.as_ref(), TEST_BODY_PLAIN.as_bytes());
        assert_eq!(hex::encode(&key), TEST_KEY);

        let response = Response::builder()
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(TEST_BODY_PLAIN))
            .expect("构造响应失败");
        let response = encrypt_response(&crypto, response, &key).await;
        assert_eq!(
            response
                .headers()
                .get(HEADER_ENCRYPTED)
                .and_then(|value| value.to_str().ok()),
            Some("1")
        );
        let iv = response
            .headers()
            .get(HEADER_IV)
            .and_then(|value| value.to_str().ok())
            .expect("缺少响应 IV")
            .to_string();
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("读取密文失败");
        let envelope: serde_json::Value = serde_json::from_slice(&body).expect("响应信封不是 JSON");
        let cipher = hex::decode(
            envelope
                .get("data")
                .and_then(serde_json::Value::as_str)
                .expect("缺少 data 字段"),
        )
        .expect("密文不是 hex");
        let plain = Sm4CbcDecryptor::new_from_slices(&key, &hex::decode(iv).expect("IV 不是 hex"))
            .expect("构造解密器失败")
            .decrypt_padded_vec::<Pkcs7>(&cipher)
            .expect("响应解密失败");
        assert_eq!(plain, TEST_BODY_PLAIN.as_bytes());
    }

    #[tokio::test]
    async fn leaves_non_json_response_untouched() {
        let response = Response::builder()
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(Body::from(vec![1u8, 2, 3]))
            .expect("构造响应失败");
        let response = encrypt_response(&crypto(), response, &test_key()).await;
        assert!(response.headers().get(HEADER_ENCRYPTED).is_none());
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("读取响应失败");
        assert_eq!(body.as_ref(), &[1u8, 2, 3]);
    }
}
