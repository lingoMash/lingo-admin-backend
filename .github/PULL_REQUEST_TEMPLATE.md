## 变更说明

<!-- 这个 PR 解决什么问题？改了什么？ -->

## 关联 issue

<!-- Closes #123 / Refs #456 -->

## 变更类型

- [ ] 缺陷修复
- [ ] 新功能
- [ ] 重构（不改变行为）
- [ ] 文档 / 示例
- [ ] 构建 / CI / 依赖

## 验证方式

<!-- 列出实际执行过的命令与结果，不要只写“已测试” -->

```text
cargo fmt --check
cargo clippy --all-targets --features nats-bus,llm-genai -- -D warnings
cargo check --all-targets
cargo check --all-targets --features nats-bus,llm-genai
cargo test
pnpm lint
pnpm test
pnpm build
node script/check-menu-i18n.mjs
```

## 影响面与回滚

<!-- 是否涉及权限、数据范围、数据库迁移、接口契约、部署方式？如何回滚？ -->

## 检查清单

- [ ] 已通过上述与本次改动相关的门禁
- [ ] 涉及接口契约时已重新生成 OpenAPI 与前端类型，且无意外漂移
- [ ] 涉及用户可见行为时已同步 README 或 `docs/`
- [ ] 涉及架构或不可逆决策时已补充 ADR
- [ ] 未提交密钥、令牌、客户数据或内部地址
- [ ] 提交已签署 DCO（`git commit -s`）
- [ ] UI 改动已附截图或录屏
