# AIT SDK（`@ait/ait-sdk` 与 `ait-sdk-host`）

简体中文 · [English](README.md)

面向 [OpenAstronautics](https://github.com/OpenAstronautics) **AIT Software Collection** 的平台能力契约库（`@ait/ait-sdk`）与 Windows 原生宿主基础库（`ait-sdk-host`）。

## 当前状态

公开版本 **v0.1.1**（`Apache-2.0`），通过 [GitHub Releases](https://github.com/OpenAstronautics/ait-sdk/releases) 分发经过 SHA-256 校验的 `@ait/ait-sdk`（`.tgz`）与 `ait-sdk-host`（`.crate`）。

## TypeScript 平台适配库（`@ait/ait-sdk`）

`@ait/ait-sdk` 为零运行时依赖的 ESM 包，提供类型化能力适配器 `createPlatformAdapter`、窗口角色白名单、系统配色监听与时长解析。桌面窗口集成见 [DESKTOP.md](DESKTOP.md)。

```bash
npm ci --ignore-scripts
npm test
npm pack --ignore-scripts --pack-destination ./dist-pack
```

## Windows 原生宿主库（`ait-sdk-host`）

`ait-sdk-host` 提供以下原生能力：

- `SidecarLaunch`：挂起启动子进程并先纳入 Windows Job Object（关闭即清理），校验镜像路径并完成有界帧就绪握手。
- `ReadGrant` / `DirectoryGrant`：仅限本地固定磁盘、单次有效且句柄固定的原生文件与目录授权。
- `ait-sdk-preflight`：无界面 Evergreen WebView2 注册状态预检程序。

```bash
cargo test --manifest-path host/Cargo.toml --locked
cargo run --manifest-path host/Cargo.toml --locked --bin ait-sdk-preflight -- --help
cargo package --manifest-path host/Cargo.toml --locked
```

## 许可证

本仓库采用 [Apache License 2.0](LICENSE) 开源许可，详见 [NOTICE](NOTICE) 与 [PROVENANCE.md](PROVENANCE.md)。

## Assistant 0.3

`assistantProviders` 提供 DeepSeek 局域网、DeepSeek 官方 API、OpenAI Responses 及兼容接口预设。产品为 `createAssistantSession` 注入传输实现，发送前再次校验目的地址并禁止重定向。连接、密钥或模型切换以及取消上下文共享后，后续请求将隔离旧消息。关闭对话时清空会话。
