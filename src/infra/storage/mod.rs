pub mod local;
pub mod s3;

use async_trait::async_trait;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::domain::Storage;

type HmacSha256 = Hmac<Sha256>;

/// 存储驱动统一接口：业务层只依赖本接口，不感知本地磁盘或对象存储差异。
#[async_trait]
pub trait StorageDriver: Send + Sync {
    /// 对象是否已存在（相同内容只需写入一次）。
    async fn exists(&self, key: &str) -> anyhow::Result<bool>;

    /// 写入对象。
    async fn put(&self, key: &str, content: &[u8], mime: Option<&str>) -> anyhow::Result<()>;

    /// 读取对象字节（本地驱动与回源下载使用）。
    async fn read(&self, key: &str) -> anyhow::Result<Vec<u8>>;

    /// 删除对象；对象不存在视为成功。
    async fn delete(&self, key: &str) -> anyhow::Result<()>;

    /// 生成临时下载链接；本地驱动由服务端另行签发。
    ///
    /// `force_download` 为真时，对象存储需通过响应覆盖把内容标记为附件下载。
    async fn presign_get(
        &self,
        key: &str,
        expires_seconds: i64,
        force_download: bool,
    ) -> anyhow::Result<String>;

    /// 连通性探测。
    async fn health(&self) -> anyhow::Result<()>;
}

/// 按连接配置构造驱动：形态差异只出现在数据访问层（规范 01 / 04）。
///
/// `allow_private_endpoint` 仅影响 S3 端点的私网地址放行；回环、链路本地与
/// 云元数据地址始终拒绝。
pub fn build(
    conn: &Storage,
    allow_private_endpoint: bool,
) -> anyhow::Result<Box<dyn StorageDriver>> {
    match conn.driver.as_str() {
        "local" => {
            let root = conn
                .root_path
                .as_deref()
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| anyhow::anyhow!("本地存储连接未配置根目录"))?;
            Ok(Box::new(local::LocalDriver::new(root)?))
        }
        "s3" => Ok(Box::new(s3::S3Driver::new(conn, allow_private_endpoint)?)),
        other => anyhow::bail!("未知存储驱动: {other}"),
    }
}

/// 对象 key 由内容哈希派生：不同后端共用同一布局，业务表无需存储路径。
pub fn object_key(content_hash: &str) -> String {
    let prefix = content_hash.get(..2).unwrap_or(content_hash);
    format!("files/{prefix}/{content_hash}")
}

/// SHA-256 十六进制摘要。
pub fn sha256_hex(bytes: &[u8]) -> String {
    to_hex(&Sha256::digest(bytes))
}

/// HMAC-SHA256 十六进制摘要，用于本地存储临时链接签名。
pub fn hmac_sha256_hex(secret: &str, data: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC 支持任意长度密钥");
    mac.update(data.as_bytes());
    to_hex(&mac.finalize().into_bytes())
}

/// 字节序列转小写十六进制。
pub fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_key_uses_hash_prefix_and_same_layout() {
        let hash = "ab".repeat(32);
        assert_eq!(object_key(&hash), format!("files/ab/{hash}"));
    }

    #[test]
    fn sha256_matches_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
