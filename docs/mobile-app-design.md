# ASC Hub — 把 App Store Connect MCP 装进 iPhone（产品设计稿）

> 状态：**已实现并验证**（2026-11-29）。M0–M4 完成，M5 打磨完成，待上架。详见 §10。
> 一句话：**iPhone 变成局域网里的 App Store Connect MCP 服务器。密钥留在手机里，AI agent 在 Mac 上干活，每一次调用在手机上实时可见。**

---

## 0. 已核实的事实（设计建立在这些之上）

| 事实 | 来源 |
|---|---|
| Rust core 已是传输无关的：`Mcp::new(creds)` + `handle_message(&Value) -> Option<Value>`；`http.rs` 已实现 Streamable HTTP（`POST /mcp`、`mcp-session-id`、`DELETE /mcp`、通知 202） | `rust/src/mcp.rs`, `rust/src/http.rs` |
| 工具目录 1,342 个操作（`tools.json` 1.86 MB），21 个实测配方（`recipes.json` 66 KB），~25 条 Apple 隐藏规则 | 本仓库 |
| 本机：Xcode 27.2 / iOS 27.2 SDK；模拟器 iOS 26.5、27.0、27.1；iPhone 17e、iPad Pro 11"/13" 可用 | `xcodebuild -version`, `simctl` |
| Team `EGZFS7M525`（Junjun Zhang），25 个 app，主流 Bundle ID 前缀 `gg.ai.*`（15 个） | `GET /v1/apps` |
| npm 包：`@ggaiteam/appstore-connect-mcp` v1.2.1 | `package.json` |

iOS 工程内**不重写任何 ASC 逻辑**：Rust core 以静态库形式嵌入 app，Swift 只负责 UI、Bonjour、配对、Keychain。

---

## 1. 产品定义

- **用户**：用 AI agent（ggcode / Claude Desktop / Cursor / VS Code Copilot）管理 App Store Connect 的独立开发者与小团队，几乎都是 Mac 用户。
- **痛点**：(1) ASC API key 的 .p8 散落在各台电脑 dotfiles 里，没有"哪里在用、谁在用"的可视性；(2) agent 调了什么、哪条失败、为什么失败，看不到；(3) 想写进自己 app 的 ASC 调用代码，官方文档不给出可直接用的样子。
- **定位**：$1.99 买断、无账号、无云、无数据收集的"专业工具"。卖点是**安全感 + 可见性 + 代码**。
- **不做什么**：不做 ASC 的完整替代客户端（不是"另一个 ASC App"）；不做云端转发；不做团队协作（留给 Pro）。

---

## 2. 总体架构

```
┌──────────── Mac / PC（局域网） ────────────┐      ┌──────────────── iPhone · ASC Hub ────────────────┐
│  MCP 客户端                                 │      │  SwiftUI 外壳                                     │
│  ggcode / Claude Desktop / Cursor / VS Code │      │   Today · Activity · Reference · Settings        │
│        │ stdio (JSON-RPC)                   │      │        │ FFI (C ABI, JSON 字符串)                   │
│        ▼                                    │      │        ▼                                          │
│  appstore-connect-mcp --mobile  (bridge)    │      │  Rust core（静态库 libappstore_connect_mcp.a）    │
│   · mDNS 发现手机                           │      │   · axum HTTP 服务器  POST /mcp  DELETE /mcp      │
│   · 配对 + E2E 推送凭据                      │──────│   · Bearer 设备令牌校验 · 会话 · 限流             │
│   · stdio ⇄ HTTP 中继                       │ HTTP │   · POST /v1/pair/*  配对协议（P-256/AES-GCM）   │
│                                             │      │   · Mcp::handle_message  工具/提示/搜索/代码生成  │
│  （也支持直连：url + Authorization 头）      │      │   · reqwest → api.appstoreconnect.apple.com      │
└─────────────────────────────────────────────┘      │   · telemetry 环形缓冲 → Activity 实时刷新       │
                                                     │  Keychain（SE 包裹）· DNSServiceRegister(Bonjour)  │
                                                     └───────────────────────────────────────────────────┘
```

**决策与理由**

| 决策 | 理由 |
|---|---|
| Rust core 嵌入而非 Swift 重写 | 1,342 工具目录、21 配方、JWT、Apple 规则、MCP 协议全部复用；TS/Rust/App 三端行为一致 |
| HTTP 服务器放在 Rust（axum）而不是 Swift | `http.rs` 已存在且经 TS SDK 握手验证；Swift 零第三方依赖 |
| 桥接（bridge）复用现有 npm 包，加 `--mobile` | 用户配置只改一个参数；Claude Desktop/Cursor 这类只会跑 stdio 命令的客户端也能用 |
| 配对加密用 P-256 + HKDF + AES-256-GCM（NIST 标准算法） | 出口合规属于豁免范围；不引入 ChaCha20/X25519 的合规灰区 |
| 配对审批回调用"Swift 轮询待审批队列"而非 FFI 异步回调 | 服务期间 app 必须在前台，500ms 轮询足够；FFI 面保持纯同步 JSON，零生成代码 |
| 代码放本仓库 `apple/ASC_Hub/`（monorepo） | Rust 用 path 依赖；CLI 与 app 同版本标签发版；以后可拆 |

---

## 3. 协议设计

### 3.1 发现（Bonjour）

- 手机注册服务类型 **`_mcp._tcp`**（与 MCP 社区 LAN 发现约定一致），TXT：
  `vendor=asc-hub` · `deviceId=<稳定 UUID>` · `version=1.0.0` · `protocol=streamable-http` · `path=/mcp` · `pairing=p256-aesgcm` · `name=Junjun's iPhone`
- 用 `DNSServiceRegister` 直接注册（socket 由 Rust 持有，不能用 `NWListener.Service`）。
- `GET /v1/info`（无需鉴权，不含敏感信息）：`{name, version, protocol, path, pairing, pairedClients: n}`，bridge 用它确认"这是一台 ASC Hub"。
- mDNS 被禁的网络（公司/访客 Wi-Fi）：v1 支持手输 URL；v1.1 增加二维码（手机显示含 URL + 配对码的 QR，bridge `--pair-qr` 可读）。

### 3.2 配对握手（credential 通过握手协议传到手机）

```
bridge                                                iPhone (ASC Hub)
  │ 1. POST /v1/pair/start                               │
  │   {client:{name:"ggcode",version,platform},         │
  │    clientKey:<P-256 临时公钥 b64url>, nonce:<16B>}   │
  │─────────────────────────────────────────────────────▶│ 限流 5 次/分/IP
  │                                                      │ 弹出全屏审批：客户端名 + IP + 倒计时 90s
  │                                                      │ （默认需 Face ID / 密码确认）
  │ 2. 200 {pairId, phoneKey:<P-256 临时公钥>, confirm}  │
  │◀─────────────────────────────────────────────────────│ sessionKey = HKDF-SHA256(ECDH, salt=nonce, info="asc-hub-pair/v1")
  │                                                      │ confirm = HMAC(sessionKey, nonce‖clientKey‖phoneKey)
  │ 3. POST /v1/pair/credentials                         │
  │   {pairId, clientConfirm,                             │
  │    ciphertext: AES-256-GCM(sessionKey, AAD=pairId,   │
  │      {issuerId, keyId, p8, remember:bool})}           │
  │────────────────────────────────────────────────────────▶ 解密 → 用凭据调 GET /v1/apps?limit=1 验证
  │ 4. 200 {deviceToken, device:{id,name}, verified:{apps:25}}   → 显示"已验证 · 25 个 App"
  │                                                      │ deviceToken 的 SHA-256 入信任表；凭据入 Keychain（SE 包裹）
```

- **私钥永远不以明文经过局域网**；`nonce` 由 QR/发现保证攻击者无法离线爆破；`clientKey/phoneKey` 一次性；`pairId` 90 秒过期；拒绝 → `403 denied`，自动过期 → `410`。
- 设备令牌：32 字节随机，仅存哈希；用户可在 **Settings → Trusted clients** 随时吊销（吊销后该客户端 401，需重新配对）。
- 审批界面即"握手"的用户可见部分：看起来像 Apple Watch 配对——这是卖点，不是累赘。

### 3.3 凭据生命周期（"在一个 MCP session 中保持"）

| 状态 | 说明 |
|---|---|
| 存储 | 每个**受信客户端**一份凭据；策略 `remember`（默认）→ Keychain，`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`，用 Secure Enclave 生成的 P-256 密钥做 ECDH 派生 AES-GCM 包裹；`session-only` → 仅内存 |
| 激活 | 客户端 `initialize` 建立 MCP 会话后，该客户端的凭据才会装入 Rust `Mcp`（`RwLock<Credentials>`）；`tools/list`、`prompts/*`、搜索不需要凭据 |
| 结束 | `DELETE /mcp`、空闲超时（默认 30 分钟，可配）、用户停止服务器 → 会话结束，签名材料 `zeroize`；`session-only` 策略下凭据彻底清除 |
| 可见 | Today 页实时显示"凭据正被 ggcode 使用 · 192.168.1.20 · 已 12 分钟"；一键 **Forget** |
| 验证 | 配对时用凭据真调一次 Apple API，失败则不保存并显示 Apple 的错误原文 |

### 3.4 MCP 传输（手机对外暴露的接口）

- `POST http://<ip>:47470/mcp`，`Authorization: Bearer <deviceToken>`，其余与 `http.rs` 完全一致：`initialize` → 返回 `mcp-session-id`；通知 → `202`；`GET /mcp` → `405`（规范允许）；`DELETE /mcp` → 结束会话。
- 兼容：接受任何 `MCP-Protocol-Version`（未带则按 2025-06-18 处理），响应 `application/json`（不使用 SSE，客户端 `Accept: application/json, text/event-stream` 即可）。
- 直连配置（支持远程 HTTP 的客户端）：`"url": "http://192.168.1.5:47470/mcp", "headers": {"Authorization": "Bearer <deviceToken>"}`。
- 未配对客户端 → `401 {"error":"pair this client in ASC Hub"}`；未 initialize → `400`；会话不存在 → `404`（bridge 收到后透明重连）。

### 3.5 遥测事件（Activity 的数据源）

Rust 在 `handle_single` 与 `client.rs::call_api` 两处埋点，写入 2000 条环形缓冲；Swift 在 Activity 可见时每 200ms `take_events()`。

```json
{
  "id": "7c1e…", "ts": "2026-11-28T15:04:05.123Z",
  "source": { "kind": "client|you|demo", "client": "ggcode", "clientVersion": "1.4.2", "ip": "192.168.1.20", "session": "a91f…" },
  "rpc": { "id": 7, "method": "tools/call", "tool": "call_api" },
  "request": { "operationId": "apps_getCollection", "http": "GET", "path": "/v1/apps", "query": {"limit":"200"}, "hasBody": false },
  "response": { "status": "success|error", "httpStatus": 200, "durationMs": 342, "bytes": 5123,
                "appleErrorCode": null, "appleErrorDetail": null, "truncated": false },
  "preview": "{…first 2KB…}"
}
```

脱敏：`Authorization` 永不记录；`_binary` 只记元数据；请求/响应体最多 2KB；分享导出时 IP 可选打码。

### 3.6 Demo 模式（审核、截图、试用共用）

- Rust `demo` 开关：`call_api` 不出网，返回 `rust/demo/fixtures.json`（由我们的 live 验证脚本采集并脱敏的真实响应，~60 个 GET），写操作返回合成成功并维护内存态，使多步配方可演示。
- 虚拟身份：Team "Orbit Labs"，App "Rocket Notes"（含处理中的 build、草稿版本、READY_TO_SUBMIT 的 IAP/订阅、未完成的隐私政策 URL）→ 让"智能推荐"有戏可演。
- 首次启动：**Try the demo** / **Pair my Mac**。App 审核员走 demo；用户买前可先看。

---

## 4. 桥接器：`appstore-connect-mcp --mobile`

- 零新依赖：mDNS 用 `bonjour-service`（纯 JS），P-256/HKDF/AES-GCM 全部 Node 内置 `crypto`。
- 流程：发现 → 无令牌或 401 则进入配对（读 env `APP_STORE_CONNECT_ISSUER_ID / KEY_ID / P8_FILE`，或 `~/.appstoreconnect/private_keys/AuthKey_<KID>.p8`）→ 保存 `{url, deviceToken, deviceId}` 到 `~/.config/appstore-connect-mcp/mobile.json`（0600）→ 中继 stdio ⇄ HTTP，处理会话、404 重连、401 重新配对。
- 手机 IP 变化：按 TXT `deviceId` 重新解析；找不到则明确提示"确认同一 Wi-Fi / 在 app 内查看地址"。
- 用户配置变化只有一处：

```json
"appstore-connect": {
  "command": "npx", "args": ["-y", "@ggaiteam/appstore-connect-mcp@latest", "--mobile"]
}
```

随 npm 包 **v1.3.0** 发布。

---

## 5. App 功能规格

### 5.1 Today（首页 = 服务器控制台）

- 大卡片：**Start / Stop** 服务器（带呼吸光效），运行中显示 `http://192.168.1.5:47470`（点按复制）、配对开关（Ask / Off）、当前连接的客户端头像行（名称 + IP + 会话时长）。
- 凭据卡：验证状态、所属 Team、App 数、"Forget"。
- **Smart suggestions**（见 5.4）：3 条以内，带理由，点进对应配方/操作。
- 今日统计：调用数、成功率、失败数、平均耗时；迷你 24h 柱状图。
- 服务器暂停提示：退到后台时 Local Notification "ASC Hub 已暂停，返回 app 以继续服务"（iOS 限制，见 §7）。

### 5.2 Activity（实时可见）

- 实时流：每行 = 时间 · 客户端 · 工具/操作 · 状态点（绿/琥珀/红）· HTTP 状态 · 耗时；新事件从顶部滑入，失败时红色边缘闪动 + 错误触感（可关）。
- 过滤：全部 / 成功 / 失败 / 仅 Apple API 调用 / 客户端；搜索 operationId。
- 详情 Sheet：请求参数（格式化 JSON）· Apple 请求（方法/路径/状态/耗时/字节）· 响应预览 · Apple 错误码与原文 · **"Known rule"**（命中我们实测出的 ~25 条规则时直接给原因与修法）· 操作：Copy as cURL / Share（脱敏）/ Open in Reference / Try it（预填参数）。
- iPad：双栏，左侧列表右侧详情；横屏可当"监控墙"。

### 5.3 Reference（API 参考 + 可用代码）

- 搜索：即时、模糊（容错拼写）、范围 All / Operations / Recipes / Rules / Tags；最近搜索；结果高亮命中片段。
- **Operation 页**：`operationId` + 摘要；HTTP 方法徽标 + 路径；参数表（必填/可选、类型、默认值；8 个"Apple 实际必填"的过滤器单独标注）；响应类型；"Known quirks"（来自实测）；Related recipes；**代码页签 Swift / TypeScript / cURL / Python**；Copy / Share（分享面板含 AirDrop，Mac 上直接得到 `.swift` 文件）/ Favorite / **Try it**。
- **Recipe / Skill 页**：先展示该配方对应的 Agent Skill 文档（与仓库导出的 `skills/<id>/SKILL.md` 逐字节一致，由 `Sources/Core/MarkdownDocument.swift` 从 Rust core 的配方数据拼出），原生 SwiftUI Markdown 渲染（标题、段落、行内 `code`、列表、带编号的步骤，`MarkdownText`），可切换到 Markdown 源码；Copy / AirDrop 得到 `<id>-SKILL.md`，可直接丢给别的 agent 当 skill 加载。其下是参数表单 → 渲染后的步骤、整段多步代码、Copy/Share、"在 MCP 里这样用：`appstore-connect:create-iap`"。
- **Rules 页**：Apple 隐藏规则卡片（错误码 → 原因 → 修法 → 关联操作/配方）。
- **Try it**：JSON 参数编辑器（可从"当前 App"自动填 ID），直接在手机上执行；破坏性操作（delete / submit / 价格变更）二次确认并标红；demo 模式下走 fixtures。
- "Insert my IDs" 开关：拷贝代码时把 `<APP_ID>` 等占位符替换为当前选中 App 的真实值（默认关，便于分享）。

### 5.4 智能推荐（规则引擎，可解释）

Rust `suggest.rs`：输入 = 选中 App 的状态（3 个廉价 GET：最新 build 的 `processingState`、`appStoreVersions` 草稿、开放的 `reviewSubmissions`）+ 最近失败事件 + 历史；输出 = `Suggestion{recipeId, reason, priority}`，全部带理由文案。

| 触发 | 推荐 |
|---|---|
| build 处理中 | "Build 12 正在处理，约 5 分钟后可附加到版本" → `find-latest-build` |
| 版本无 build，且有已处理 build | "把 Build 12 附加到 v1.2" → `replace-build-on-version` |
| 版本可提审但无 submission | "创建审核提交" → `submit-for-review` |
| IAP `MISSING_METADATA` | "补齐 IAP 元数据" → `create-iap` |
| 缺隐私政策 URL | "提审前必须填写隐私政策 URL" → `update-store-listing` |
| 无 TestFlight 组 | "搭建 TestFlight 分发" → `testflight-distribute` |
| Activity 出现 `does not allow DELETE` | "设备无法通过 API 删除，请在 developer.apple.com 移除" → Rules |

### 5.5 Settings / Clients

- Trusted clients：列表（名称、首次配对、最近使用、IP）、吊销、重命名。
- 凭据策略：Remember（Keychain）/ Session-only；Forget now。
- 配对：Ask（默认）/ Off；审批需 Face ID（默认开）。
- 服务器：端口（默认 47470，占用则自动换）、空闲会话超时、仅 Wi-Fi。
- 外观：跟随系统 / 深 / 浅；触感；Demo 模式开关；导出诊断日志（脱敏）。
- About：版本、开源 core 链接、"Not affiliated with Apple"。

---

## 6. 代码生成器（"真实可用"的保证）

Rust `codegen.rs`，模板与 OpenAPI 一一对应，覆盖：路径参数、必填查询参数（含 8 个 Apple 实际必填）、JSON:API 请求体（attributes / relationships / 内联 id）、`_accept`（报表 gzip）、分页 `next` 游标、Apple 错误数组解码。

| 语言 | 形态 | 依赖 |
|---|---|---|
| Swift | 一个 `ASCClient.swift` 助手（CryptoKit ES256 JWT + URLSession + 分页 + 错误解码）+ 每操作一行 `try await ASC.shared.send(...)` | 0 |
| TypeScript | `asc.ts` 助手（Node 18 `fetch` + `crypto` ES256）+ 每操作一行 | 0 |
| cURL | `curl "$ASC_API/v1/…" -H "Authorization: Bearer $ASC_JWT"`，注释指向"签名 JWT"片段 | 0 |
| Python | `asc.py` 助手（`httpx` + PyJWT[cryptography]）+ 每操作一行 | 2（主流） |

- 配方 → 多步代码，ID 链式传递（`let app = …; let version = …(app.id)`）。
- **验证流水线（CI）**：全部 1,342 操作生成 → Swift `swiftc -typecheck`（分批）、TS `tsc --noEmit`、Python `py_compile`；21 个配方的代码对 `ASCMCP Test` 实跑第一步；生成结果含所有必填参数的断言测试。
- 模板改动必须通过上述检查才能合并——这是"真实可用"的定义。

---

## 7. iOS 约束与对策（必须诚实面对）

| 约束 | 对策 |
|---|---|
| **iOS 不允许后台跑服务器**（无合法后台模式） | 服务需 app 在前台：连接期间 `isIdleTimerDisabled`，断开 10 分钟后恢复自动锁屏；退后台时本地通知提示；商店文案与 onboarding 明说"agent 工作时让 ASC Hub 保持前台"；把"旧 iPhone/iPad 当常驻 ASC 面板"作为加分场景 |
| 本地网络权限（接收连接也需） | `NSLocalNetworkUsageDescription` + `NSBonjourServices=[_mcp._tcp]`；onboarding 解释后再触发；被拒时引导到系统设置 |
| 出口合规 | 只用 P-256 / HKDF / AES-GCM / ES256（豁免算法）；`ITSAppUsesNonExemptEncryption=NO` |
| 审核员无法配对真实 ASC | Demo 模式 + Review Notes 步骤；无登录；Local Network 单机可验 |
| 启动解析 1.86 MB 工具目录 | `include_str!` + 懒加载搜索索引；目标冷启动 < 400ms（A17 实测为准） |
| 大量 JSON 预览卡 UI | 预览截断 2KB，`AttributedString` 轻量高亮 |

---

## 8. UX / 视觉

- **语言**：深色优先的专业工具感。底色 `#0B0D12`，卡片 `#141821`，品牌渐变 `#5B7CFF → #8A5CFF`；语义色用系统绿/橙/红；SF Pro + SF Mono；16pt 圆角、1px 细边、柔和阴影；浅色模式 `#F5F6FA`。
- **动效**：spring 0.35/0.8；Activity 行从顶部滑入；成功绿闪、失败抖动 + 触感；配对审批的倒计时环。
- **结构**：4 个 Tab — Today `wave.3.right` / Activity `waveform.path.ecg` / Reference `books.vertical` / Settings `gearshape`。iPad 侧栏 + 双栏；Mac（Designed for iPad）顺带可运行。
- **Onboarding**（3 屏）：① "Your App Store Connect, on your LAN" ② "Pair in seconds — keys never travel in plaintext" ③ "See every call. Copy real code." → 本地网络权限说明 → Demo / Pair。
- **图标**：深色渐变圆角方块，中心实心核 + 三个环绕节点连线（局域网 hub），`scripts/make-icon.swift` 程序化生成 3 版供选。
- **零第三方 UI 依赖**（Network / CryptoKit / CoreImage QR 系统自带），审核快、包小。

---

## 9. App Store 元数据草案

**名称候选**（在 ASC 创建记录时以唯一性为准）：

| 候选 | 副标题（≤30） | 评价 |
|---|---|---|
| **ASC Hub** ★ | `App Store Connect MCP Server`(29) | 短、可搜、与现有 `gg.ai.*` 产品调性一致 |
| StoreOps | `ASC MCP server & code library` | 偏运维感 |
| ShipDeck | `App Store Connect MCP server` | 好听但搜索弱 |

- **Keywords（≤100）**：`MCP,App Store Connect,TestFlight,Certificate,Provisioning,Xcode,ASO,Claude,Cursor,AI agent,dev tools`（上线前按字符数精算）
- **Promotional text（≤170）**：`Your iPhone becomes a secure App Store Connect MCP server. Pair your Mac in seconds, watch every AI call live, copy production-ready Swift/TS code.`
- **Description**（要点，en 为主要语言，zh-Hans 本地化）：
  1. 钩子：你的 AI agent 在 Mac 上干活，ASC 密钥散在各处——ASC Hub 让 iPhone 成为密钥的"家"，也是唯一出口。
  2. 三大功能：Pair & serve（局域网、Bonjour、E2E 握手、Face ID 审批、随时吊销）· Live activity（每次调用成功/失败、Apple 错误原文、已知规则解释）· Reference（1,342 个 API 模糊搜索 + 智能推荐 + Swift/TS/cURL/Python 真实代码，一键拷贝/AirDrop）。
  3. 安全：无账号、无云、不收集数据；密钥 Keychain + Secure Enclave 包裹；凭据只在受信客户端会话期间使用。
  4. 要求：App Store Connect API key（Admin/App Manager）、与 Mac 同一 Wi-Fi、服务时 app 保持前台（iOS 限制）。
  5. 非苹果官方，与 Apple 无关。
- **Screenshots**（6.9" + 6.5" iPhone，13" iPad）：① Today：服务器运行 + 客户端在线 ② Activity：绿/红调用流 ③ Reference：Swift 代码 + Copy ④ 搜索：模糊命中 ⑤ 配对审批：Face ID 环 ⑥ iPad 监控墙。文案短句 + 渐变标题，`scripts/screenshots.swift` 从模拟器 Demo 态生成。
- **Review Notes**：Demo 入口路径、本地网络用途、无登录、无 IAP、不是 Apple 官方。
- **App Privacy**：Data Not Collected。**分类**：Developer Tools。**年龄**：4+。**价格**：$1.99（美区基准，全球自动换算）。

---

## 10. 技术计划与里程碑（每步有可验证结果）

| 里程碑 | 内容 | 验收 | 状态 |
|---|---|---|---|
| **M0 可行性** | Rust core 出 `staticlib`（device + sim） | `cargo build --target aarch64-apple-ios` 与 `-sim` 成功；`.a` < 20 MB | ✅ `rust/build-ios.sh` → `ASCConnectCore.xcframework` |
| **M1 core 扩展** | `ffi.rs`（C ABI）、Bearer 鉴权、`/v1/pair/*`、`telemetry.rs`、`codegen.rs`、`suggest.rs`、`demo.rs` | TS SDK 客户端完成握手；单测覆盖配对/遥测/代码生成/推荐 | ✅ Rust 59 测试，clippy -D warnings 干净 |
| **M2 app 外壳** | XcodeGen 工程、xcframework、启动服务器、Bonjour、Today/Activity/Reference/Settings | `dns-sd -B _mcp._tcp` 可见；Activity 实时出现事件 | ✅ 专用模拟器 `ASC-Hub-Test` 上验证 |
| **M3 配对闭环** | bridge `--mobile`、E2E、吊销、重连、Secure Enclave 存储 | 真实 Apple 数据端到端；重启后免重新配对；401 自动忘记 token | ✅ Mac ⇄ 模拟器真实闭环（25 apps），9 个 bridge 测试对独立 fake phone |
| **M4 Reference** | 搜索、操作/配方页、代码页签（Swift/TS/cURL/Python）、Try it、推荐规则 | 1,342 操作搜索 < 50ms；生成代码通过 `swiftc -typecheck` / `tsc --strict` / `py_compile`；推荐规则对真实账号验证 | ✅ |
| **M5 打磨 + 上架** | Onboarding、图标、截图、元数据、隐私页 | TestFlight 构建上传；元数据经 API 写入；提交审核 | 🟡 图标/截图/元数据稿就绪（`apple/ASC_Hub/store/`、`screenshots/`）；Bundle ID `gg.ai.aschub` 已注册；**待你在 ASC 网页端建 app 记录**（API 不允许创建 app） |

**风险表**

| 风险 | 等级 | 缓解 |
|---|---|---|
| `aws-lc-sys` 无法交叉编译到 iOS | 高 | M0 立即验证；回退到 `ring`/`p256` 后端（功能等价） |
| 后台运行限制影响体验 | 中 | 前台 UX + 文案诚实；iPad 常驻场景；后续 Live Activity |
| 企业网 mDNS 被禁 | 中 | 手输 URL；v1.1 二维码 |
| 审核对"服务器类" app 的疑虑 | 中 | Demo + Review Notes；无登录无 IAP |
| 代码生成"看起来对但跑不通" | 中 | §6 验证流水线作为合并门槛 |

---

## 11. 你需要做的事

**A. 决策（回复即可，括号内为我的默认）**
1. 名称（`ASC Hub`）与副标题
2. Bundle ID（`gg.ai.aschub`）—— 确认后我通过 API 注册，你在建 app 记录时选它
3. 最低 iOS（17）；是否同时上架 iPad + Mac（是）
4. 凭据默认策略（Remember + Face ID 审批 + 一键 Forget）

**B. App Store Connect 网页端（~10 分钟，只有你能做）**
1. Agreements, Tax, and Banking → **Paid Apps** 必须是 Active（否则无法设 $1.99；或改免费）
2. My Apps → ＋ → New App：名称 `ASC Hub`、Primary Language `English (U.S.)`、Bundle ID 选 `gg.ai.aschub`（已注册，id `D59J99PHP6`）、SKU `aschub` —— **app 记录无法经 API 创建**
3. Pricing and Availability → `$1.99` → 应用到所有地区
4. App Privacy → `Data Not Collected`
5. 填 Privacy Policy URL 与 Support URL（需要你给地址；可复用 ggcode 的页面）
6. iPhone 装 TestFlight，接受内部测试（你是 Admin，自动可见）
7. 把 app 的 Apple ID（数字）或 bundle id 发我，我接着做 C

**C. 之后由我完成**
- 注册 Bundle ID、类别/年龄/元数据/截图/Review Notes 全部经 API 写入；上传 TestFlight 构建；用 API `appStoreVersionSubmissions` 提交审核；发布 npm v1.3.0（含 `--mobile`）
- 你只需在 TestFlight 上真机试一次，然后等待审核
