use std::path::PathBuf;
use std::time::Duration;

use image::RgbaImage;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::cache::Cache;
use crate::config::{CaptchaConfig, CaptchaTrigger};
use crate::error::AppError;

mod render;

/// 挑战答案：只存服务端缓存，不返回前端。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChallengeState {
    /// 缺口左边缘的正确横坐标
    pub answer_x: u32,
    /// 缺口上边缘的纵坐标
    pub piece_y: u32,
    /// 背景图宽度
    pub width: u32,
    /// 背景图高度
    pub height: u32,
    /// 拼图块边长
    pub piece_size: u32,
}

/// 签发给前端的挑战视图。
#[derive(Debug)]
pub struct ChallengeView {
    /// 挑战 ID，校验时回传
    pub challenge_id: String,
    /// 背景图 data URI
    pub background: String,
    /// 拼图块 data URI
    pub puzzle: String,
    /// 背景图宽度（逻辑像素）
    pub width: u32,
    /// 背景图高度（逻辑像素）
    pub height: u32,
    /// 拼图块边长（逻辑像素）
    pub piece_size: u32,
    /// 拼图块纵向位置
    pub piece_y: u32,
    /// 挑战过期时间（毫秒时间戳）
    pub expire_at: i64,
}

/// 校验通过后签发的一次性票据。
#[derive(Debug)]
pub struct TicketView {
    /// 一次性登录票据
    pub captcha_ticket: String,
    /// 票据过期时间（毫秒时间戳）
    pub expire_at: i64,
}

/// 验证码背景图池：启动时加载，按配置尺寸居中裁剪并缩放。
#[derive(Default)]
pub struct CaptchaBackgrounds {
    images: Vec<RgbaImage>,
}

impl CaptchaBackgrounds {
    /// 从配置目录加载 PNG；目录为空、缺失或全部解码失败时返回空池，由调用方回退程序化背景。
    pub fn load(config: &CaptchaConfig) -> Self {
        let dir = config.background_dir.trim();
        if dir.is_empty() {
            tracing::info!("验证码背景图目录未配置，使用程序化背景");
            return Self::default();
        }

        let dir_path = std::path::Path::new(dir);
        if !dir_path.is_dir() {
            tracing::warn!(dir, "验证码背景图目录不存在，使用程序化背景");
            return Self::default();
        }

        let entries = match std::fs::read_dir(dir_path) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(dir, %error, "读取验证码背景图目录失败，使用程序化背景");
                return Self::default();
            }
        };

        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
            })
            .collect();
        files.sort();

        let mut images = Vec::with_capacity(files.len());
        for path in files {
            match image::open(&path) {
                Ok(source) => {
                    images.push(render::fit_background(source, config.width, config.height))
                }
                Err(error) => {
                    tracing::warn!(path = %path.display(), %error, "加载验证码背景图失败，跳过");
                }
            }
        }

        if images.is_empty() {
            tracing::warn!(dir, "验证码背景图为空，使用程序化背景");
        } else {
            tracing::info!(dir, count = images.len(), "验证码背景图加载完成");
        }
        Self { images }
    }

    /// 只读图片切片。
    pub fn images(&self) -> &[RgbaImage] {
        &self.images
    }
}

/// 登录滑块验证服务：挑战、票据、风险计数与图片生成。
pub struct CaptchaService<'a> {
    cache: &'a Cache,
    config: &'a CaptchaConfig,
    backgrounds: &'a [RgbaImage],
}

impl<'a> CaptchaService<'a> {
    /// 绑定缓存与配置；使用程序化背景（测试与空池回退）。
    #[cfg(test)]
    pub fn new(cache: &'a Cache, config: &'a CaptchaConfig) -> Self {
        Self {
            cache,
            config,
            backgrounds: &[],
        }
    }

    /// 绑定缓存、配置与启动时加载的背景图池。
    pub fn with_backgrounds(
        cache: &'a Cache,
        config: &'a CaptchaConfig,
        backgrounds: &'a CaptchaBackgrounds,
    ) -> Self {
        Self {
            cache,
            config,
            backgrounds: backgrounds.images(),
        }
    }

    /// 签发挑战：先做 IP 频率限制，再生成图片与答案。
    pub async fn issue(&self, ip: &str) -> Result<ChallengeView, AppError> {
        self.ensure_enabled()?;
        self.limit(&issue_key(ip), self.config.issue_limit_per_minute)
            .await?;

        let generated = generate_challenge(self.config, self.backgrounds)?;
        let challenge_id = Uuid::new_v4().simple().to_string();
        let ttl = Duration::from_secs(self.config.challenge_ttl_seconds);
        self.cache
            .set(&challenge_key(&challenge_id), &generated.state, ttl)
            .await
            .map_err(AppError::Cache)?;

        Ok(ChallengeView {
            challenge_id,
            background: generated.background,
            puzzle: generated.puzzle,
            width: generated.state.width,
            height: generated.state.height,
            piece_size: generated.state.piece_size,
            piece_y: generated.state.piece_y,
            expire_at: now_ms() + ttl_ms(self.config.challenge_ttl_seconds),
        })
    }

    /// 校验位置并签发一次性票据；每个挑战最多尝试 `max_attempts` 次。
    pub async fn verify(
        &self,
        ip: &str,
        challenge_id: &str,
        x: u32,
    ) -> Result<TicketView, AppError> {
        self.ensure_enabled()?;
        self.limit(&verify_key(ip), self.config.verify_limit_per_minute)
            .await?;

        if !is_token(challenge_id) {
            return Err(AppError::bad_request(
                "auth.captcha_expired",
                "安全验证已过期，请刷新",
            ));
        }

        let challenge_key = challenge_key(challenge_id);
        let challenge: Option<ChallengeState> = self
            .cache
            .get(&challenge_key)
            .await
            .map_err(AppError::Cache)?;
        let challenge = challenge.ok_or_else(|| {
            AppError::bad_request("auth.captcha_expired", "安全验证已过期，请刷新")
        })?;

        let attempts_key = attempts_key(challenge_id);
        let attempts = self
            .cache
            .incr(
                &attempts_key,
                Duration::from_secs(self.config.challenge_ttl_seconds),
            )
            .await
            .map_err(AppError::Cache)?;
        if attempts > self.config.max_attempts {
            let _ = self.cache.delete(&challenge_key).await;
            let _ = self.cache.delete(&attempts_key).await;
            return Err(AppError::bad_request(
                "auth.captcha_invalid",
                "安全验证已失效，请刷新",
            ));
        }

        let diff = (x as i64 - challenge.answer_x as i64).abs();
        if diff > self.config.tolerance_px as i64 {
            if attempts >= self.config.max_attempts {
                let _ = self.cache.delete(&challenge_key).await;
                let _ = self.cache.delete(&attempts_key).await;
                return Err(AppError::bad_request(
                    "auth.captcha_invalid",
                    "安全验证已失效，请刷新",
                ));
            }
            return Err(AppError::bad_request(
                "auth.captcha_failed",
                "安全验证未通过，请重试",
            ));
        }

        self.cache
            .delete(&challenge_key)
            .await
            .map_err(AppError::Cache)?;
        self.cache
            .delete(&attempts_key)
            .await
            .map_err(AppError::Cache)?;

        let ticket = Uuid::new_v4().simple().to_string();
        let ttl = Duration::from_secs(self.config.ticket_ttl_seconds);
        self.cache
            .set(&ticket_key(&ticket), &challenge_id, ttl)
            .await
            .map_err(AppError::Cache)?;

        Ok(TicketView {
            captcha_ticket: ticket,
            expire_at: now_ms() + ttl_ms(self.config.ticket_ttl_seconds),
        })
    }

    /// 判断本次登录是否必须携带票据。
    pub async fn requires_verification(&self, user_name: &str, ip: &str) -> Result<bool, AppError> {
        match self.config.trigger {
            CaptchaTrigger::Off => Ok(false),
            CaptchaTrigger::Always => Ok(true),
            CaptchaTrigger::Risk => {
                let user_failures: Option<i64> = self
                    .cache
                    .get(&user_fail_key(user_name))
                    .await
                    .map_err(AppError::Cache)?;
                if user_failures.unwrap_or(0) >= self.config.fail_threshold_user {
                    return Ok(true);
                }

                let ip_failures: Option<i64> = self
                    .cache
                    .get(&ip_fail_key(ip))
                    .await
                    .map_err(AppError::Cache)?;
                Ok(ip_failures.unwrap_or(0) >= self.config.fail_threshold_ip)
            }
        }
    }

    /// 消费票据：成功返回 true；缺失、过期或已使用返回 false。
    pub async fn consume_ticket(&self, ticket: &str) -> Result<bool, AppError> {
        if !is_token(ticket) {
            return Ok(false);
        }

        let value: Option<String> = self
            .cache
            .take(&ticket_key(ticket))
            .await
            .map_err(AppError::Cache)?;
        Ok(value.is_some())
    }

    /// 记录一次认证失败；计数写入失败不阻断登录响应。
    pub async fn record_login_failure(&self, user_name: &str, ip: &str) {
        if self.config.trigger.is_off() {
            return;
        }

        let ttl = Duration::from_secs(self.config.fail_window_minutes * 60);
        if let Err(error) = self.cache.incr(&user_fail_key(user_name), ttl).await {
            tracing::error!(error = %error, user_name, "记录账号登录失败计数失败");
        }
        if let Err(error) = self.cache.incr(&ip_fail_key(ip), ttl).await {
            tracing::error!(error = %error, ip, "记录 IP 登录失败计数失败");
        }
    }

    /// 登录成功后清除账号维度计数；IP 维度保留到窗口自然过期。
    pub async fn clear_account_failures(&self, user_name: &str) {
        if self.config.trigger.is_off() {
            return;
        }

        if let Err(error) = self.cache.delete(&user_fail_key(user_name)).await {
            tracing::error!(error = %error, user_name, "清除账号登录失败计数失败");
        }
    }

    fn ensure_enabled(&self) -> Result<(), AppError> {
        if self.config.trigger.is_off() {
            return Err(AppError::bad_request(
                "auth.captcha_disabled",
                "验证码未启用",
            ));
        }
        Ok(())
    }

    async fn limit(&self, key: &str, limit: i64) -> Result<(), AppError> {
        let count = self
            .cache
            .incr(key, Duration::from_secs(60))
            .await
            .map_err(AppError::Cache)?;
        if count > limit {
            return Err(AppError::bad_request(
                "auth.rate_limited",
                "请求过于频繁，请稍后再试",
            ));
        }
        Ok(())
    }
}

struct GeneratedChallenge {
    state: ChallengeState,
    background: String,
    puzzle: String,
}

fn generate_challenge(
    config: &CaptchaConfig,
    backgrounds: &[RgbaImage],
) -> Result<GeneratedChallenge, AppError> {
    let width = config.width;
    let height = config.height;
    let piece_size = config.piece_size;
    let min_x = piece_size + 10;
    let max_x = width - piece_size - 10;
    let answer_x = rand::random_range(min_x..=max_x);
    let piece_y = (height - piece_size) / 2;

    let mut background = if backgrounds.is_empty() {
        render::build_background(width, height)
    } else {
        let index = rand::random_range(0..backgrounds.len());
        let mut image = backgrounds[index].clone();
        // 图片背景只叠加轻量噪点，保留原图观感，同时避免同一张图完全固定。
        render::add_noise(&mut image, (width * height / 800).max(40));
        image
    };
    let puzzle = render::cut_piece(&background, answer_x, piece_y, piece_size)?;
    render::darken_hole(&mut background, answer_x, piece_y, piece_size);

    Ok(GeneratedChallenge {
        state: ChallengeState {
            answer_x,
            piece_y,
            width,
            height,
            piece_size,
        },
        background: render::encode_png(&background)?,
        puzzle: render::encode_png(&puzzle)?,
    })
}

/// 挑战 ID 与票据均为 32 位十六进制；格式不符直接按无效处理。
fn is_token(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn ttl_ms(seconds: u64) -> i64 {
    (seconds as i64).saturating_mul(1000)
}

fn challenge_key(challenge_id: &str) -> String {
    format!("auth:captcha:challenge:{challenge_id}")
}

fn attempts_key(challenge_id: &str) -> String {
    format!("auth:captcha:attempts:{challenge_id}")
}

fn ticket_key(ticket: &str) -> String {
    format!("auth:captcha:ticket:{ticket}")
}

fn issue_key(ip: &str) -> String {
    format!("auth:captcha:issue:ip:{ip}")
}

fn verify_key(ip: &str) -> String {
    format!("auth:captcha:verify:ip:{ip}")
}

fn user_fail_key(user_name: &str) -> String {
    format!("auth:login:fail:user:{user_name}")
}

fn ip_fail_key(ip: &str) -> String {
    format!("auth:login:fail:ip:{ip}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::MemoryCache;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64;
    use image::Rgba;

    fn test_config(trigger: CaptchaTrigger) -> CaptchaConfig {
        CaptchaConfig {
            trigger,
            fail_threshold_user: 2,
            fail_threshold_ip: 2,
            fail_window_minutes: 15,
            challenge_ttl_seconds: 60,
            ticket_ttl_seconds: 60,
            tolerance_px: 6,
            max_attempts: 3,
            issue_limit_per_minute: 100,
            verify_limit_per_minute: 100,
            width: 320,
            height: 160,
            piece_size: 50,
            background_dir: String::new(),
        }
    }

    fn memory_cache() -> Cache {
        Cache::Memory(MemoryCache::new())
    }

    async fn challenge_state(cache: &Cache, challenge_id: &str) -> ChallengeState {
        cache
            .get(&challenge_key(challenge_id))
            .await
            .unwrap()
            .unwrap()
    }

    #[tokio::test]
    async fn issue_returns_png_and_valid_answer_range() {
        let cache = memory_cache();
        let config = test_config(CaptchaTrigger::Risk);
        let service = CaptchaService::new(&cache, &config);

        let view = service.issue("127.0.0.1").await.unwrap();
        assert!(view.background.starts_with("data:image/png;base64,"));
        assert!(view.puzzle.starts_with("data:image/png;base64,"));

        let raw = BASE64
            .decode(view.background.trim_start_matches("data:image/png;base64,"))
            .unwrap();
        let image = image::load_from_memory(&raw).unwrap();
        assert_eq!((image.width(), image.height()), (320, 160));

        let state = challenge_state(&cache, &view.challenge_id).await;
        assert!((60..=260).contains(&state.answer_x));
        assert_eq!(state.piece_y, 55);
    }

    #[tokio::test]
    async fn verify_accepts_tolerance_and_ticket_is_single_use() {
        let cache = memory_cache();
        let config = test_config(CaptchaTrigger::Risk);
        let service = CaptchaService::new(&cache, &config);

        let view = service.issue("127.0.0.1").await.unwrap();
        let state = challenge_state(&cache, &view.challenge_id).await;
        let ticket = service
            .verify("127.0.0.1", &view.challenge_id, state.answer_x + 6)
            .await
            .unwrap();

        assert!(
            service
                .consume_ticket(&ticket.captcha_ticket)
                .await
                .unwrap()
        );
        assert!(
            !service
                .consume_ticket(&ticket.captcha_ticket)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn verify_rejects_outside_tolerance() {
        let cache = memory_cache();
        let config = test_config(CaptchaTrigger::Risk);
        let service = CaptchaService::new(&cache, &config);

        let view = service.issue("127.0.0.1").await.unwrap();
        let state = challenge_state(&cache, &view.challenge_id).await;
        let error = service
            .verify("127.0.0.1", &view.challenge_id, state.answer_x + 7)
            .await
            .unwrap_err();

        assert!(matches!(error, AppError::BadRequest(message) if message.contains("未通过")));
    }

    #[tokio::test]
    async fn verify_rejects_malformed_challenge_id() {
        let cache = memory_cache();
        let config = test_config(CaptchaTrigger::Risk);
        let service = CaptchaService::new(&cache, &config);

        let error = service
            .verify("127.0.0.1", "not-a-token", 0)
            .await
            .unwrap_err();
        assert!(matches!(error, AppError::BadRequest(_)));
        assert!(!service.consume_ticket("not-a-token").await.unwrap());
    }

    #[tokio::test]
    async fn verify_limits_attempts_per_challenge() {
        let cache = memory_cache();
        let config = test_config(CaptchaTrigger::Risk);
        let service = CaptchaService::new(&cache, &config);

        let view = service.issue("127.0.0.1").await.unwrap();
        let state = challenge_state(&cache, &view.challenge_id).await;

        for _ in 0..3 {
            assert!(
                service
                    .verify("127.0.0.1", &view.challenge_id, state.answer_x + 50)
                    .await
                    .is_err()
            );
        }

        let error = service
            .verify("127.0.0.1", &view.challenge_id, state.answer_x)
            .await
            .unwrap_err();
        assert!(matches!(error, AppError::BadRequest(_)));
    }

    #[tokio::test]
    async fn risk_trigger_uses_account_and_ip_thresholds() {
        let cache = memory_cache();
        let config = test_config(CaptchaTrigger::Risk);
        let service = CaptchaService::new(&cache, &config);

        assert!(
            !service
                .requires_verification("admin", "10.0.0.1")
                .await
                .unwrap()
        );

        service.record_login_failure("admin", "10.0.0.1").await;
        assert!(
            !service
                .requires_verification("admin", "10.0.0.1")
                .await
                .unwrap()
        );

        service.record_login_failure("admin", "10.0.0.1").await;
        assert!(
            service
                .requires_verification("admin", "10.0.0.1")
                .await
                .unwrap()
        );
        assert!(
            service
                .requires_verification("other", "10.0.0.1")
                .await
                .unwrap()
        );

        service.clear_account_failures("admin").await;
        assert!(
            !service
                .requires_verification("other", "10.0.0.2")
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn successful_login_clears_account_counter_only() {
        let cache = memory_cache();
        let config = test_config(CaptchaTrigger::Risk);
        let service = CaptchaService::new(&cache, &config);

        service.record_login_failure("admin", "10.0.0.1").await;
        service.record_login_failure("admin", "10.0.0.2").await;
        assert!(
            service
                .requires_verification("admin", "10.0.0.3")
                .await
                .unwrap()
        );

        service.clear_account_failures("admin").await;
        assert!(
            !service
                .requires_verification("admin", "10.0.0.3")
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn always_and_off_modes() {
        let cache = memory_cache();
        let always = test_config(CaptchaTrigger::Always);
        let service = CaptchaService::new(&cache, &always);
        assert!(
            service
                .requires_verification("admin", "10.0.0.1")
                .await
                .unwrap()
        );

        let off = test_config(CaptchaTrigger::Off);
        let service = CaptchaService::new(&cache, &off);
        assert!(
            !service
                .requires_verification("admin", "10.0.0.1")
                .await
                .unwrap()
        );
        assert!(matches!(
            service.issue("10.0.0.1").await.unwrap_err(),
            AppError::BadRequest(message) if message.contains("未启用")
        ));
    }

    #[tokio::test]
    async fn issue_is_rate_limited_per_ip() {
        let cache = memory_cache();
        let mut config = test_config(CaptchaTrigger::Risk);
        config.issue_limit_per_minute = 1;
        let service = CaptchaService::new(&cache, &config);

        service.issue("10.0.0.1").await.unwrap();
        let error = service.issue("10.0.0.1").await.unwrap_err();
        assert!(matches!(error, AppError::BadRequest(message) if message.contains("频繁")));
    }

    #[tokio::test]
    async fn loads_and_uses_background_images() {
        let cache = memory_cache();
        let mut config = test_config(CaptchaTrigger::Risk);
        let dir = std::env::temp_dir().join(format!("lingo-captcha-bg-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        RgbaImage::from_pixel(640, 320, Rgba([200, 80, 40, 255]))
            .save(dir.join("landscape.png"))
            .unwrap();
        RgbaImage::from_pixel(320, 640, Rgba([40, 80, 200, 255]))
            .save(dir.join("portrait.png"))
            .unwrap();

        config.background_dir = dir.to_string_lossy().to_string();
        let backgrounds = CaptchaBackgrounds::load(&config);
        assert_eq!(backgrounds.images().len(), 2);

        let service = CaptchaService::with_backgrounds(&cache, &config, &backgrounds);
        let view = service.issue("127.0.0.1").await.unwrap();
        let raw = BASE64
            .decode(view.background.trim_start_matches("data:image/png;base64,"))
            .unwrap();
        let image = image::load_from_memory(&raw).unwrap();
        assert_eq!((image.width(), image.height()), (320, 160));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
