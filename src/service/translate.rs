use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use axum::{
    body::{Body, to_bytes},
    extract::{Request, State},
    http::header,
    middleware::Next,
    response::Response,
};
use serde_json::Value;

use crate::auth::CurrentUser;
use crate::cache::Cache;
use crate::domain::{
    DeptRepository, FileRef, FileRepository, ScopeCondition, Storage, StorageRepository, UserLabel,
    UserRepository,
};
use crate::service::access::AccessService;
use crate::service::file::{StoragePolicy, signed_url};
use crate::state::AppState;

/// 出口翻译缓存键前缀：用户展示信息。
const USER_KEY_PREFIX: &str = "translate:user:";
/// 出口翻译缓存键前缀：部门名称。
const DEPT_KEY_PREFIX: &str = "translate:dept:";
/// 出口翻译缓存键前缀：文件签名引用。
const FILE_KEY_PREFIX: &str = "translate:file:";

/// 用户展示信息缓存有效期：短 TTL 兼顾改名后的可见性。
const USER_TTL: Duration = Duration::from_secs(60);
/// 部门名称缓存有效期。
const DEPT_TTL: Duration = Duration::from_secs(300);
/// 文件签名引用缓存有效期；链接本身带时效，不进入缓存。
const FILE_TTL: Duration = Duration::from_secs(60);

/// 出口翻译响应体上限：超过上限直接透传，避免为翻译缓冲大响应。
const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;

/// 不参与翻译的键：审计入参快照按原样保留，避免改写历史记录。
const OPAQUE_KEYS: &[&str] = &["params"];

/// 出口翻译的 id 类型。
#[derive(Clone, Copy)]
enum IdKind {
    User,
    Dept,
    File,
}

/// 翻译后追加字段的取值方式。
#[derive(Clone, Copy)]
enum Output {
    UserName,
    Nickname,
    DeptName,
    FileUrl,
}

/// 一条出口翻译规则：识别一个 id 字段，追加若干展示字段。
struct Rule {
    /// 响应中的 id 字段名
    id_key: &'static str,
    /// id 所属类型
    kind: IdKind,
    /// 追加字段：字段名 + 取值
    outputs: &'static [(&'static str, Output)],
}

/// 出口翻译规则表：新增翻译对象时只在此处登记。
const RULES: &[Rule] = &[
    Rule {
        id_key: "userId",
        kind: IdKind::User,
        outputs: &[
            ("userName", Output::UserName),
            ("nickname", Output::Nickname),
        ],
    },
    Rule {
        id_key: "deptId",
        kind: IdKind::Dept,
        outputs: &[("deptName", Output::DeptName)],
    },
    Rule {
        id_key: "fileId",
        kind: IdKind::File,
        outputs: &[("fileUrl", Output::FileUrl)],
    },
    Rule {
        // 头像列存文件 id；外链形式的旧值不是数字，会被自动跳过
        id_key: "avatar",
        kind: IdKind::File,
        outputs: &[("avatarUrl", Output::FileUrl)],
    },
];

/// 一次响应中需要翻译的全部 id。
#[derive(Debug, Default)]
struct RequestedIds {
    users: BTreeSet<i64>,
    depts: BTreeSet<i64>,
    files: BTreeSet<i64>,
}

impl RequestedIds {
    fn is_empty(&self) -> bool {
        self.users.is_empty() && self.depts.is_empty() && self.files.is_empty()
    }
}

/// 已解析的展示值。
#[derive(Debug, Default)]
struct Labels {
    users: HashMap<i64, UserLabel>,
    depts: HashMap<i64, String>,
    files: HashMap<i64, String>,
}

/// 出口翻译中间件：扫描成功响应的 data，把 id 自动翻译为展示值。
///
/// 翻译是增强而非业务：查询或缓存失败只记录告警，响应仍按原样返回。
pub async fn translate_response(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let response = next.run(req).await;
    translate_body(&state, response).await
}

async fn translate_body(state: &AppState, response: Response) -> Response {
    if !is_json(&response) || exceeds_limit(&response) {
        return response;
    }

    let (mut parts, body) = response.into_parts();
    let bytes = match to_bytes(body, MAX_BODY_BYTES).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::error!(error = %error, "出口翻译读取响应体失败");
            parts.headers.remove(header::CONTENT_LENGTH);
            return Response::from_parts(parts, Body::empty());
        }
    };

    let Some(mut value) = serde_json::from_slice::<Value>(&bytes).ok() else {
        return Response::from_parts(parts, Body::from(bytes));
    };
    if value.get("code").and_then(Value::as_u64) != Some(200) {
        return Response::from_parts(parts, Body::from(bytes));
    }
    let Some(data) = value.get_mut("data") else {
        return Response::from_parts(parts, Body::from(bytes));
    };

    let mut ids = RequestedIds::default();
    collect_ids(data, &mut ids);
    if ids.is_empty() {
        return Response::from_parts(parts, Body::from(bytes));
    }

    // 文件链接必须按调用者范围签发；公共响应没有调用者时文件字段置空
    let scope = if ids.files.is_empty() {
        None
    } else {
        resolve_scope(&parts, state).await
    };
    let labels = Translator::from_state(state, scope.as_ref())
        .labels(&ids)
        .await;
    apply_labels(data, &labels);

    let payload = match serde_json::to_vec(&value) {
        Ok(payload) => payload,
        Err(error) => {
            tracing::error!(error = %error, "出口翻译序列化响应失败");
            return Response::from_parts(parts, Body::from(bytes));
        }
    };
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(payload))
}

/// 从响应扩展取调用者并解析范围条件；认证守卫会把 `CurrentUser` 同步写入响应。
async fn resolve_scope(
    parts: &axum::http::response::Parts,
    state: &AppState,
) -> Option<ScopeCondition> {
    let current = parts.extensions.get::<CurrentUser>()?;
    match AccessService::new(
        state.repos.users.as_ref(),
        state.repos.roles.as_ref(),
        state.repos.depts.as_ref(),
    )
    .resolve(current.id)
    .await
    {
        Ok(caller) => Some(caller.scope),
        Err(error) => {
            tracing::warn!(error = ?error, user_id = current.id, "出口翻译解析调用者范围失败");
            None
        }
    }
}

/// 对任意 JSON 值做出口翻译：WS 等不经过 HTTP 中间件的通道复用同一规则与缓存。
pub async fn translate_value(state: &AppState, scope: &ScopeCondition, value: &mut Value) {
    let mut ids = RequestedIds::default();
    collect_ids(value, &mut ids);
    if ids.is_empty() {
        return;
    }
    let labels = Translator::from_state(state, Some(scope))
        .labels(&ids)
        .await;
    apply_labels(value, &labels);
}

fn is_json(response: &Response) -> bool {
    response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("application/json"))
}

fn exceeds_limit(response: &Response) -> bool {
    response
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok())
        .is_some_and(|length| length > MAX_BODY_BYTES)
}

/// 递归收集 data 中的 id；审计入参快照不参与翻译。
fn collect_ids(value: &Value, ids: &mut RequestedIds) {
    match value {
        Value::Object(map) => {
            for rule in RULES {
                let Some(id) = map.get(rule.id_key).and_then(id_of) else {
                    continue;
                };
                // 展示字段已由联表查询补齐时无需再翻译
                if rule
                    .outputs
                    .iter()
                    .all(|(field, _)| map.get(*field).is_some_and(|value| !value.is_null()))
                {
                    continue;
                }
                match rule.kind {
                    IdKind::User => {
                        ids.users.insert(id);
                    }
                    IdKind::Dept => {
                        ids.depts.insert(id);
                    }
                    IdKind::File => {
                        ids.files.insert(id);
                    }
                }
            }
            for (key, child) in map {
                if is_opaque(key) {
                    continue;
                }
                collect_ids(child, ids);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_ids(item, ids);
            }
        }
        _ => {}
    }
}

/// 把已解析的展示值写入 data；已有非空字段保持原值（数据库联表结果优先）。
fn apply_labels(value: &mut Value, labels: &Labels) {
    match value {
        Value::Object(map) => {
            for rule in RULES {
                let Some(id) = map.get(rule.id_key).and_then(id_of) else {
                    continue;
                };
                for (field, output) in rule.outputs {
                    if map.get(*field).is_some_and(|existing| !existing.is_null()) {
                        continue;
                    }
                    map.insert((*field).to_string(), output_value(*output, id, labels));
                }
            }
            for (key, child) in map.iter_mut() {
                if is_opaque(key) {
                    continue;
                }
                apply_labels(child, labels);
            }
        }
        Value::Array(items) => {
            for item in items {
                apply_labels(item, labels);
            }
        }
        _ => {}
    }
}

/// id 兼容字符串（雪花 id 契约）与数字两种形态。
fn id_of(value: &Value) -> Option<i64> {
    match value {
        Value::String(text) => text.parse().ok(),
        Value::Number(number) => number.as_i64(),
        _ => None,
    }
}

fn output_value(output: Output, id: i64, labels: &Labels) -> Value {
    match output {
        Output::UserName => labels
            .users
            .get(&id)
            .map(|label| Value::String(label.user_name.clone()))
            .unwrap_or(Value::Null),
        Output::Nickname => labels
            .users
            .get(&id)
            .and_then(|label| label.nickname.clone())
            .map(Value::String)
            .unwrap_or(Value::Null),
        Output::DeptName => labels
            .depts
            .get(&id)
            .cloned()
            .map(Value::String)
            .unwrap_or(Value::Null),
        Output::FileUrl => labels
            .files
            .get(&id)
            .cloned()
            .map(Value::String)
            .unwrap_or(Value::Null),
    }
}

fn is_opaque(key: &str) -> bool {
    OPAQUE_KEYS.contains(&key)
}

fn cache_key(prefix: &str, id: i64) -> String {
    format!("{prefix}{id}")
}

/// 范围条件的稳定字符串键：文件引用缓存按范围隔离，避免跨范围命中。
fn scope_key(scope: &ScopeCondition) -> String {
    match scope {
        ScopeCondition::All => "all".to_string(),
        ScopeCondition::Empty => "empty".to_string(),
        ScopeCondition::SelfOnly { user_id } => format!("self:{user_id}"),
        ScopeCondition::Depts {
            include_descendants,
            ids,
        } => {
            let mut ids = ids.clone();
            ids.sort_unstable();
            ids.dedup();
            let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
            format!(
                "depts:{}:{}",
                if *include_descendants { 1 } else { 0 },
                ids.join(",")
            )
        }
        ScopeCondition::Union(items) => {
            let mut parts: Vec<String> = items.iter().map(scope_key).collect();
            parts.sort();
            format!("union:{}", parts.join("|"))
        }
    }
}

/// 出口翻译服务：批量解析 id，并按短 TTL 缓存展示信息。
struct Translator<'a> {
    users: &'a dyn UserRepository,
    depts: &'a dyn DeptRepository,
    files: &'a dyn FileRepository,
    storages: &'a dyn StorageRepository,
    cache: &'a Cache,
    policy: &'a StoragePolicy,
    /// 文件引用必须按调用者范围解析；为 `None` 时文件链接一律置空
    scope: Option<&'a ScopeCondition>,
}

impl<'a> Translator<'a> {
    fn from_state(state: &'a AppState, scope: Option<&'a ScopeCondition>) -> Self {
        Self {
            users: state.repos.users.as_ref(),
            depts: state.repos.depts.as_ref(),
            files: state.repos.files.as_ref(),
            storages: state.repos.storages.as_ref(),
            cache: state.cache.as_ref(),
            policy: state.storage_policy.as_ref(),
            scope,
        }
    }

    async fn labels(&self, ids: &RequestedIds) -> Labels {
        Labels {
            users: self.user_labels(&ids.users).await,
            depts: self.dept_names(&ids.depts).await,
            files: self.file_urls(&ids.files).await,
        }
    }

    async fn user_labels(&self, ids: &BTreeSet<i64>) -> HashMap<i64, UserLabel> {
        let mut labels = HashMap::new();
        let mut missing = Vec::new();
        for id in ids {
            match self
                .cache
                .get::<UserLabel>(&cache_key(USER_KEY_PREFIX, *id))
                .await
            {
                Ok(Some(label)) => {
                    labels.insert(*id, label);
                }
                Ok(None) => missing.push(*id),
                Err(error) => {
                    tracing::warn!(error = %error, user_id = *id, "读取用户翻译缓存失败");
                    missing.push(*id);
                }
            }
        }
        if missing.is_empty() {
            return labels;
        }
        match self.users.list_labels_by_ids(&missing).await {
            Ok(found) => {
                for label in found {
                    if let Err(error) = self
                        .cache
                        .set(&cache_key(USER_KEY_PREFIX, label.id), &label, USER_TTL)
                        .await
                    {
                        tracing::warn!(error = %error, user_id = label.id, "写入用户翻译缓存失败");
                    }
                    labels.insert(label.id, label);
                }
            }
            Err(error) => tracing::warn!(error = %error, "批量查询用户展示信息失败"),
        }
        labels
    }

    async fn dept_names(&self, ids: &BTreeSet<i64>) -> HashMap<i64, String> {
        let mut names = HashMap::new();
        let mut missing = Vec::new();
        for id in ids {
            match self
                .cache
                .get::<String>(&cache_key(DEPT_KEY_PREFIX, *id))
                .await
            {
                Ok(Some(name)) => {
                    names.insert(*id, name);
                }
                Ok(None) => missing.push(*id),
                Err(error) => {
                    tracing::warn!(error = %error, dept_id = *id, "读取部门翻译缓存失败");
                    missing.push(*id);
                }
            }
        }
        if missing.is_empty() {
            return names;
        }
        match self.depts.list_by_ids(&missing).await {
            Ok(found) => {
                for dept in found {
                    if let Err(error) = self
                        .cache
                        .set(&cache_key(DEPT_KEY_PREFIX, dept.id), &dept.name, DEPT_TTL)
                        .await
                    {
                        tracing::warn!(error = %error, dept_id = dept.id, "写入部门翻译缓存失败");
                    }
                    names.insert(dept.id, dept.name);
                }
            }
            Err(error) => tracing::warn!(error = %error, "批量查询部门名称失败"),
        }
        names
    }

    async fn file_urls(&self, ids: &BTreeSet<i64>) -> HashMap<i64, String> {
        // 无调用者范围时不签发任何文件链接：宁缺不越权
        let Some(scope) = self.scope else {
            return HashMap::new();
        };
        let prefix = format!("{FILE_KEY_PREFIX}{}:", scope_key(scope));
        let mut refs = HashMap::new();
        let mut missing = Vec::new();
        for id in ids {
            match self.cache.get::<FileRef>(&cache_key(&prefix, *id)).await {
                Ok(Some(reference)) => {
                    refs.insert(*id, reference);
                }
                Ok(None) => missing.push(*id),
                Err(error) => {
                    tracing::warn!(error = %error, file_id = *id, "读取文件翻译缓存失败");
                    missing.push(*id);
                }
            }
        }
        if !missing.is_empty() {
            match self.files.list_refs_by_ids_scoped(&missing, scope).await {
                Ok(found) => {
                    for reference in found {
                        if let Err(error) = self
                            .cache
                            .set(&cache_key(&prefix, reference.id), &reference, FILE_TTL)
                            .await
                        {
                            tracing::warn!(error = %error, file_id = reference.id, "写入文件翻译缓存失败");
                        }
                        refs.insert(reference.id, reference);
                    }
                }
                Err(error) => tracing::warn!(error = %error, "批量查询文件引用失败"),
            }
        }

        // 同一存储连接只读取一次；签名链接带时效，每次响应重新生成
        let mut storages: HashMap<i64, Option<Storage>> = HashMap::new();
        let mut urls = HashMap::new();
        for (id, reference) in refs {
            if let std::collections::hash_map::Entry::Vacant(entry) =
                storages.entry(reference.storage_id)
            {
                let storage = match self.storages.find(reference.storage_id).await {
                    Ok(storage) => storage,
                    Err(error) => {
                        tracing::warn!(
                            error = %error,
                            storage_id = reference.storage_id,
                            "读取文件存储连接失败"
                        );
                        None
                    }
                };
                entry.insert(storage);
            }
            let Some(Some(storage)) = storages.get(&reference.storage_id) else {
                continue;
            };
            match signed_url(
                self.policy,
                storage,
                reference.id,
                &reference.content_hash,
                reference.mime.as_deref(),
            )
            .await
            {
                Ok((url, _expires_at)) => {
                    urls.insert(id, url);
                }
                Err(error) => {
                    tracing::warn!(error = %error, file_id = id, "生成文件签名链接失败");
                }
            }
        }
        urls
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn labels() -> Labels {
        Labels {
            users: HashMap::from([(
                7,
                UserLabel {
                    id: 7,
                    user_name: "alice".into(),
                    nickname: Some("爱丽丝".into()),
                },
            )]),
            depts: HashMap::from([(3, "研发部".to_string())]),
            files: HashMap::from([(9, "https://example.com/signed".to_string())]),
        }
    }

    #[test]
    fn collects_ids_from_nested_data_once() {
        let data = json!({
            "total": 2,
            "list": [
                {"userId": "7", "deptId": "3", "fileId": "9"},
                {"userId": "7", "deptId": 4},
                {"nested": {"fileId": 9}}
            ]
        });
        let mut ids = RequestedIds::default();
        collect_ids(&data, &mut ids);
        assert_eq!(ids.users, BTreeSet::from([7]));
        assert_eq!(ids.depts, BTreeSet::from([3, 4]));
        assert_eq!(ids.files, BTreeSet::from([9]));
    }

    #[test]
    fn applies_labels_to_nested_items() {
        let mut data = json!({
            "list": [{"id": "1", "userId": "7", "deptId": "3", "fileId": "9", "avatar": "9"}]
        });
        apply_labels(&mut data, &labels());
        let item = &data["list"][0];
        assert_eq!(item["userName"], "alice");
        assert_eq!(item["nickname"], "爱丽丝");
        assert_eq!(item["deptName"], "研发部");
        assert_eq!(item["fileUrl"], "https://example.com/signed");
        assert_eq!(item["avatarUrl"], "https://example.com/signed");
    }

    #[test]
    fn keeps_existing_values_and_marks_missing_as_null() {
        let mut data = json!({
            "userId": "404",
            "userName": "existing",
            "deptId": "3",
            "deptName": null,
            "fileId": "9"
        });
        let mut labels = labels();
        labels.depts.clear();
        apply_labels(&mut data, &labels);
        assert_eq!(data["userName"], "existing", "已有非空字段不被覆盖");
        assert_eq!(data["nickname"], Value::Null, "未解析到的用户补空");
        assert_eq!(data["deptName"], Value::Null, "空字段按解析结果填充");
        assert_eq!(data["fileUrl"], "https://example.com/signed");
    }

    #[test]
    fn leaves_opaque_snapshots_untouched() {
        let mut data = json!({
            "userId": "7",
            "params": {"userId": "7", "deptId": "3"}
        });
        let mut ids = RequestedIds::default();
        collect_ids(&data, &mut ids);
        assert_eq!(ids.users, BTreeSet::from([7]));
        assert!(ids.depts.is_empty(), "审计入参快照不参与识别");

        apply_labels(&mut data, &labels());
        assert_eq!(data["userName"], "alice");
        assert_eq!(data["params"], json!({"userId": "7", "deptId": "3"}));
    }

    #[test]
    fn ignores_blank_and_non_numeric_ids() {
        let data = json!({"userId": "", "deptId": "abc", "fileId": null});
        let mut ids = RequestedIds::default();
        collect_ids(&data, &mut ids);
        assert!(ids.is_empty());
    }

    #[test]
    fn skips_ids_when_display_fields_are_already_present() {
        let data = json!({
            "list": [
                {"userId": "7", "userName": "alice", "nickname": "爱丽丝", "deptId": "3", "deptName": "研发部", "avatar": "9", "avatarUrl": "https://example.com/signed"},
                {"userId": "8", "userName": "bob"}
            ]
        });
        let mut ids = RequestedIds::default();
        collect_ids(&data, &mut ids);
        assert!(ids.depts.is_empty(), "deptName 已由查询层补齐");
        assert!(ids.files.is_empty(), "avatarUrl 已生成");
        assert_eq!(ids.users, BTreeSet::from([8]), "缺昵称的用户仍需翻译");
    }
}
