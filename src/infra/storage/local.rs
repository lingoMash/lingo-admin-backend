use std::path::{Component, Path, PathBuf};

use async_trait::async_trait;

use super::StorageDriver;

/// 本地磁盘驱动：按对象 key 落盘到连接配置的根目录。
pub struct LocalDriver {
    root: PathBuf,
}

impl LocalDriver {
    /// 以根目录构造驱动；根目录不能为空。
    pub fn new(root: impl Into<PathBuf>) -> anyhow::Result<Self> {
        let root = root.into();
        if root.as_os_str().is_empty() {
            anyhow::bail!("本地存储根目录不能为空");
        }
        Ok(Self { root })
    }

    /// 解析 key 到根目录内的路径，拒绝绝对路径与向上穿越。
    fn resolve(&self, key: &str) -> anyhow::Result<PathBuf> {
        let relative = Path::new(key);
        if relative.is_absolute()
            || relative.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            anyhow::bail!("非法对象 key");
        }
        Ok(self.root.join(relative))
    }
}

#[async_trait]
impl StorageDriver for LocalDriver {
    async fn exists(&self, key: &str) -> anyhow::Result<bool> {
        Ok(tokio::fs::metadata(self.resolve(key)?).await.is_ok())
    }

    async fn put(&self, key: &str, content: &[u8], _mime: Option<&str>) -> anyhow::Result<()> {
        let path = self.resolve(key)?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(&path, content).await?;
        Ok(())
    }

    async fn read(&self, key: &str) -> anyhow::Result<Vec<u8>> {
        Ok(tokio::fs::read(self.resolve(key)?).await?)
    }

    async fn delete(&self, key: &str) -> anyhow::Result<()> {
        match tokio::fs::remove_file(self.resolve(key)?).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    async fn presign_get(
        &self,
        _key: &str,
        _expires_seconds: i64,
        _force_download: bool,
    ) -> anyhow::Result<String> {
        anyhow::bail!("本地存储的临时链接由服务端签发")
    }

    async fn health(&self) -> anyhow::Result<()> {
        tokio::fs::create_dir_all(&self.root).await?;
        let probe = self.root.join(format!(".health-{}", uuid::Uuid::new_v4()));
        tokio::fs::write(&probe, b"ok").await?;
        let _ = tokio::fs::remove_file(&probe).await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn writes_reads_and_deletes_inside_root() {
        let root = std::env::temp_dir().join(format!("lingo-local-{}", uuid::Uuid::new_v4()));
        let driver = LocalDriver::new(&root).unwrap();
        driver.put("files/ab/demo", b"hello", None).await.unwrap();
        assert!(driver.exists("files/ab/demo").await.unwrap());
        assert_eq!(driver.read("files/ab/demo").await.unwrap(), b"hello");
        driver.delete("files/ab/demo").await.unwrap();
        assert!(!driver.exists("files/ab/demo").await.unwrap());
        let _ = tokio::fs::remove_dir_all(root).await;
    }

    #[tokio::test]
    async fn rejects_traversal_keys() {
        let root = std::env::temp_dir().join("lingo-local-traversal");
        let driver = LocalDriver::new(root).unwrap();
        assert!(driver.exists("../escape").await.is_err());
        assert!(driver.exists("/absolute").await.is_err());
    }
}
