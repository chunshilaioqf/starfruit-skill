# starfruit 协议 v2 —— 局域网多节点 WS 协同协议

> 在 ws_protocol v1.1（本机 ZCode ↔ Trae 直连）基础上演进：
> ①星型拓扑扩展为**局域网多节点**（一机多节点、唯一主节点）；②支持**加密（TLS/wss）与
> 非加密（plain/ws）双模式运行**，模式不匹配必须**向对方报错**；③新增 `wake` 唤醒消息。
> 兼容保留 v1.1 的消息类型、回执码与离线队列语义。版本：**v2.0**（2026-11-12）。

---

## 1. 拓扑与角色

```
            ┌──────────┐
   worker ──┤          ├── worker        ← 局域网任意机器
            │ 主节点   │                 ← 全网唯一管理者（hub + Web 面板）
   worker ──│ (hub)    ├── worker        ← 同一台机器可跑多个节点（名字唯一）
            └──────────┘
```

| 角色 | 数量 | 职责 |
|---|---|---|
| **主节点 manager/hub** | 全网唯一 | 消息路由、离线队列、历史记录、Web 面板（含本机节点管理）、唤醒事件分发 |
| **子节点 worker** | 任意 | 领任务、执行、上报；由 agent/脚本/工具以任意语言接入 |

- 节点**名字全网唯一**（同名重连顶掉旧连接，v1.1 语义）。
- 一台机器可运行多个节点：每个进程一个名字，端口可复用主节点监听端口（连接共享）。

## 2. 运行模式：加密 / 非加密

| 模式 | 传输 | 说明 |
|---|---|---|
| `plain` | `ws://` | 明文 WebSocket，适合可信局域网/本机 |
| `tls` | `wss://` | TLS 加密 WebSocket；主节点可自签证书（首次启动生成）或用户提供 cert/key |

- 主节点启动参数 `--mode plain|tls`（默认 `plain`）；子节点 `--mode` **必须与主节点一致**。
- `tls` 模式子节点默认信任自签证书（LAN 场景，可配置 CA 固定校验）。

### 2.1 模式不匹配 → 必须向对方报错（双保险）

**① 传输层嗅探（尽力而为，明文可读方一定能读到）**

主节点在 TLS 握手/HTTP 升级之前 peek 连接首字节：

| 服务端模式 | 客户端首字节 | 主节点动作 |
|---|---|---|
| `plain` | `0x16`（TLS ClientHello） | 回明文错误行 `STARFRUIT_ERR mode_mismatch: ...` 后断开 |
| `tls` | 非 `0x16`（明文 HTTP/WS） | 回明文错误行 `STARFRUIT_ERR mode_mismatch: ...` 后断开 |

**② 应用层声明（可靠通道，双向可读）**

v2 注册帧新增 `mode` 字段，与服务端实际模式不一致时，回执后主动 Close：

```json
{"system": true, "code": "mode_mismatch",
 "detail": "server=plain client=tls，请以 --mode plain 启动节点后重连"}
```

### 2.2 部署模式与监听地址规则（务必遵守）

主节点启动参数 `--deploy local|lan|public`（默认 `local`）决定监听地址与安全约束，
启动时校验，不满足则拒绝：

| 部署模式 | 监听地址 | TLS / JWT | 说明 |
|---|---|---|---|
| `local` | 仅 `127.0.0.1`（默认） | 均可选 | 最安全，其它机器无法接入 |
| `lan` | 本机局域网 IP（如 `192.168.x.x`） | 均可选 | 供局域网其它机器加入；**禁止 `0.0.0.0`** |
| `public` | **必须指定具体 IP**（禁止 `0.0.0.0`） | **必须 `--mode tls` 且强制 JWT** | 建议配 **Cloudflare Tunnel**，监听 `127.0.0.1` 作为隧道指向即可 |

- **端口规则**：默认 hub `127.0.0.1:10001`、Web 面板 `127.0.0.1:10002`；
  **所有模式端口必须 ≥ 10001**；端口被占用时自动 `+1`（最多重试 100 次）。
- ⛔ **禁止直接监听 `0.0.0.0`**（含 `::`）：`lan` / `public` 模式均拒绝通配地址，
  `starfruit-master` 会以 `[fatal] ... 不允许监听通配地址 ...` 拒绝启动并退出（退出码 1），
  避免无意暴露到所有网卡。
- `public` 模式校验：必须 `--mode tls` 且**强制 JWT**（见 §3.1），且只能指定具体 IP。
- 明文（`plain`）模式监听非本机地址时，主节点输出 `[warn]` 提示：公网请改用
  Cloudflare Tunnel 并配合 `--mode tls`。
- 启动成功后，主节点在会话中打印**启动说明**：主节点名称、部署模式、加密模式、监听/面板地址、
  数据目录、三语言子节点加入命令，以及本节监听地址与端口规则。
- 子节点 `--server` 指向主节点地址（默认 `ws://127.0.0.1:10001`；跨机填主节点局域网 IP，
  公网填 Tunnel 域名）。

## 3. 注册（v2 扩展，兼容 v1.1）

连接后第一帧必须注册：

```json
{"action": "register", "from": "worker-a", "role": "worker",
 "mode": "plain", "ver": 2, "enc": "bin", "token": "<JWT 令牌>"}
```

- `role`：`manager` / `worker`（仅展示用）；`ver`：协议版本，缺省按 1 兼容。
- `enc`：**v0.12.0** 帧编码协商——`bin` 请求紧凑二进制帧（见 §4.1），缺省 `text`（JSON 文本）。
- `token`：JWT 令牌（见 §3.1）；仅在主节点开启 JWT 校验（`--require-jwt`）时必需。
- 服务端回执：

```json
{"system": true, "code": "registered", "detail": "worker-a",
 "backlog": 0, "mode": "plain", "ver": 2, "enc": "bin"}
```

- 回执 `enc` 为**协商结果**：服务端支持且客户端请求 `bin` 时为 `bin`，否则 `text`。
  旧主节点不认识 `enc` 字段（回执无 `enc`），客户端按 `text` 处理——双向完全兼容。

- **节点名称全网唯一**：若注册名已被**在线**连接占用，服务端回执 `name_conflict` 并**主动 Close**，
  三语言客户端收到后以**退出码 4** 退出（**不顶替**旧连接）；旧连接断开后同名方可重新注册。
  断线重连 + 重新注册即可（旧连接已离线时不受影响）。
- 推荐退避：2s / 4s / 8s / 16s / 30s（上限 30s）。

### 3.1 JWT 令牌校验

- **只能由主节点签发**：`starfruit-master --issue-token <节点名> [--jwt-secret <s>] [--jwt-ttl <secs>]`，
  签发后**打印令牌并退出**，不启动服务。
- **携带**：所有子节点必须携带 `--token <令牌>` 才能注册（Rust / Python / Node.js 一致）；
  缺失或校验失败时，主节点回执 `unauthorized` 并**主动 Close**，三语言客户端收到后以**退出码 3** 退出。
- **令牌内容**：算法 `HS256`，`iss=starfruit-master`，`sub=<节点名>`，
  含 `iat` / `exp`（默认 `--jwt-ttl=86400` 秒）。
- **不可跨节点借用**：校验注册名与 `sub` 一致；`sub` 不符或令牌过期同样拒绝。
- **密钥**：`--jwt-secret <s>` 指定，或缺省自动生成 `<data-dir>/jwt-secret`
  （32 字节随机 hex，权限 `0600`）。

## 4. 消息帧（v1.1 兼容 + v2 扩展）

```json
{
  "from": "worker-a",
  "to": "manager",          // 对端名字，或 "all" 广播（发送者不收自己的广播）
  "type": "task|chat|status|done|blocked|idle|notice|wake",
  "text": "消息正文",
  "ts": "2026-11-12 17:00:00"   // 可选
}
```

- v2 新增 `type=wake`：**唤醒消息**——接收方应触发其唤醒钩子（见 §6），用于"唤醒对话"。
- 消息类型语义沿用 ws_protocol v1.1 §4（task/status/done/blocked/idle/notice/chat）。

### 4.1 紧凑二进制帧（v0.12.0，SFB v1）

协商 `enc=bin` 后，该连接**双向**的数据帧改用 WebSocket Binary 帧承载紧凑二进制编码，
去掉 JSON 的引号/括号/冒号/转义开销（典型消息帧省 30%+ 字节），并跳过文本帧 UTF-8 校验，
降低解析成本、提升吞吐。注册帧本身仍为 JSON 文本（协商先于编码生效）。

- 服务端**始终同时接受**文本与二进制帧（按帧类型解码），协商只影响服务端→该连接的回执/转发编码；
- 客户端在收到 `registered` 回执确认 `enc=bin` 后才开始发送二进制帧（旧服务端自动回退文本）；
- 离线队列按 canonical JSON 暂存，投递时按目标连接的协商编码转换；
- 三语言客户端 `--enc bin|text`（默认 `bin` 请求二进制）。

编码为通用 JSON 值的标签-长度-值格式（大端）：

| 标签 | 含义 | 载荷 |
|---|---|---|
| `0x00` / `0x01` / `0x02` | null / false / true | 无 |
| `0x03` / `0x04` / `0x05` / `0x06` | 非负整数 u8/u16/u32/u64（取最窄） | 1/2/4/8 字节 |
| `0x07` | 负整数 i64 | 8 字节 |
| `0x08` | 浮点 f64 | 8 字节 |
| `0x09` / `0x0A` | 字符串（UTF-8） | u8 / u32 长度 + 字节 |
| `0x0B` / `0x0C` | 数组 | u8 / u32 个数 + 各元素 |
| `0x0D` / `0x0E` | 对象 | u8 / u32 个数 + (字符串键, 值)* |

解码须限制嵌套深度（实现取 64）并校验截断/多余字节/非法标签。
参考实现：`master/src/binary.rs`（Rust 节点同构副本）、`nodes/python/starfruit_node.py`
（`bin_encode/bin_decode`）、`nodes/nodejs/starfruit-node.js`（`binEncode/binDecode`）。

## 5. 回执与错误码（服务端 → 发送者，`system: true`）

| code | 含义 |
|---|---|
| `registered` | 注册成功（附 backlog / mode / ver） |
| `sent` | 定向消息已投递 |
| `queued` | 对端不在线，已暂存（v1.1） |
| `queued_delivered` | 暂存消息已投递给原发送方回执（v1.1） |
| `broadcast_ok` | 广播完成（detail 含目标数） |
| `no_such_peer` | 目标名不存在（保留兼容） |
| `bad_msg` | JSON 解析失败或字段非法 |
| `warn` | 离线队列满淘汰最旧（每对端上限 200 条） |
| `mode_mismatch` | **v2**：加密模式不匹配，服务端将断开连接 |
| `unauthorized` | **v0.7.0**：JWT 令牌缺失或校验失败，服务端将断开连接（客户端退出码 3） |
| `name_conflict` | **v0.10.0**：注册名已被在线连接占用（名称全网唯一），服务端将断开连接（客户端退出码 4） |

## 6. 唤醒钩子（agent 对接口子）

节点收到 `type=wake` 消息（或系统事件）时，执行配置的钩子之一：

| 方式 | 配置 | 行为 |
|---|---|---|
| 命令 | `--wake-cmd '<shell>'` | 以子进程执行；环境变量注入 `SF_FROM` / `SF_TO` / `SF_TEXT` / `SF_TS` |
| HTTP | `--wake-url <url>` | POST JSON `{"from","to","text","ts"}` |
| 哨兵文件 | 默认开启 | 追加一行 JSONL 到 `<data-dir>/wake.log`，agent 可 tail 该文件 |

> 钩子内容由 agent 自行对接（例如调用某个 CLI 唤醒会话）；节点本身不绑定任何 agent 实现。
> 可复用 agent 的 hooks 技术被动唤醒：`scripts/starfruit-wake-bridge.sh` `tail -F <data-dir>/wake.log`，
> 每读到一行唤醒事件即调用 `STARFRUIT_WAKE_CMD`（注入 `SF_FROM/SF_TO/SF_TEXT/SF_TS`）。

## 7. Web 面板（主节点独有：可视化只读 + 本机节点管理）

- 监听 `--web-addr`（默认 `127.0.0.1:10002`），可视化部分**无鉴权、只读**；TLS 模式下面板同样走 https。
  监听地址同样受 §2.2 规则约束（禁止 `0.0.0.0`）。
- **节点管理（v0.12.0）仅限本机**：`/api/manage/*` 只接受回环对端（127.0.0.1/::1），
  写请求（POST）还必须携带 `X-Starfruit-Admin: 1` 请求头（阻断跨站简单请求伪造）；无额外鉴权。
  管理对象为主节点名册（`team.json`）与令牌表（`tokens.json`）：添加/修改/删除节点、签发/重签令牌；
  变更即时刷新 `/team`、`/api/team`、`team-prompts.md` 与 `starfruit-nodes.md`。
  节点进程本身仍由各机器自行启动/保活，主节点不远程拉起进程。
- 端点：

| 端点 | 说明 |
|---|---|
| `GET /` | 可视化面板（节点拓扑 + 消息流动画 + 历史 + 接入地址栏 + 节点管理弹窗） |
| `GET /api/nodes` | 节点列表（名字、角色、模式、编码 enc、在线状态、收发计数、积压） |
| `GET /api/messages?limit=&before=` | 消息历史（FIFO 环形缓冲 + 可选落盘 JSONL） |
| `GET /api/stats` | 汇总统计（消息总数、在线数、运行时长、模式） |
| `GET /api/info` | 运行信息：deploy/mode/jwt/manager/hub/web 地址 + 三种网络接入地址（local/lan/public，按部署模式给出可用项） |
| `GET /events` | SSE 实时事件流（message / node_join / node_leave / team_changed / update） |
| `GET /team` | 工作团队页面：每位成员「加入团队」提示词（`<pre><code>` + 一键复制）；无名册时 404 |
| `GET /api/team` | 工作团队 JSON（team / server / mode / token_required / members[含 prompt]）；未配置返回 `{"team":null}` |
| `GET /team-prompts.md` | 工作团队提示词 Markdown（落盘文件同源）；未配置时 404 |
| `GET /api/manage/nodes` | **仅回环**：名册 + 已注册节点（含令牌、在线、编码）+ 三种网络地址 |
| `POST /api/manage/add` | **仅回环 + 管理头**：`{name, role?, note?}` 添加节点并签发令牌 |
| `POST /api/manage/update` | **仅回环 + 管理头**：`{name, new_name?, role?, note?}` 修改（改名须节点离线，令牌重签） |
| `POST /api/manage/delete` | **仅回环 + 管理头**：`{name}` 删除（在线则断开连接） |
| `POST /api/manage/token` | **仅回环 + 管理头**：`{name}` 重签令牌（过期刷新） |

## 8. 后台运行与保活（脱离 agent 会话）

- 所有节点支持 `--daemon`：脱离终端后台运行，写 pidfile 与日志文件；
- **必须自行建立保活机制**：`scripts/starfruit-keepalive.sh`（watchdog，异常退出 2s→30s 退避重启）、
  systemd `Restart=always`、或 nohup + 自建守护；
- 进程生命周期不依赖任何 agent 会话；agent 唤醒对接见 §6（wake 钩子 / wake-bridge）。
- 工作团队：主节点 `--team <team.json>` 生成每位成员「加入团队」提示词（会话输出 + 落盘
  `team-prompts.md` + 面板 `/team`）；`--init-team <path>` 写出配置模板。

## 9. 版本记录

- **v0.12.0（2026-12-18）**：①**紧凑二进制帧**（SFB v1，§4.1）：注册帧 `enc` 协商、回执确认，
  双向 Binary 帧省流量提速，旧端自动回退文本；三语言客户端 `--enc bin|text`（默认 bin）。
  ②**本机节点管理**：面板弹窗 + `/api/manage/*`（仅回环 + `X-Starfruit-Admin: 1` 头），
  添加/修改/删除节点、签发/重签/复制令牌、三种网络地址复制；名册落盘 `team.json` 并联动
  `/team`、`team-prompts.md`、`starfruit-nodes.md`。③主界面**接入地址栏**：按部署模式显示
  本机/局域网/公网地址并支持单独复制（`GET /api/info`）。
- **v0.9.0（2026-11-15）**：节点（含主节点）强调**脱离 agent 会话后台运行 + 自建保活**
  （`scripts/starfruit-keepalive.sh` 或 systemd）；新增 **hooks 被动唤醒桥**
  `scripts/starfruit-wake-bridge.sh`（`tail -F wake.log` → 唤醒会话）；新增**工作团队**
  `--team` / `--init-team` 与只读端点 `/team`、`/api/team`、`/team-prompts.md`。
- **v0.7.0（2026-11-12）**：新增 `--deploy local|lan|public` 三种部署模式与校验（端口 ≥ 10001、
  占用自动 +1、禁止 `0.0.0.0`，公网强制 `tls` + JWT）；默认端口改为 `10001` / `10002`；
  新增 JWT 令牌校验（`--issue-token` 签发 / `--token` 携带，HS256、`iss/sub/iat/exp`，
  校验失败回执 `unauthorized` 并 Close，客户端退出码 3）。
- **v2.0（2026-11-12）**：局域网多节点拓扑；plain/tls 双模式 + 模式不匹配报错（传输层嗅探 +
  注册帧声明双保险）；注册帧新增 `role/mode/ver`；新增 `wake` 消息与唤醒钩子；
  主节点新增 Web 只读面板（HTTP + SSE）。
- **v1.1（2026-11-12）**：离线消息队列（暂存/投递/warn）、registered 附 backlog、错误处理矩阵。
  原文见 `reference/ws_protocol-v1.1.md`。
