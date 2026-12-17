# starfruit（杨桃）—— 多节点 WS 协同 SKILL

![starfruit 概览](docs/assets/starfruit-promo.png)

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.75%2B-orange.svg)](master/)
[![Python](https://img.shields.io/badge/Python-3.8%2B-blue.svg)](nodes/python/)
[![Node.js](https://img.shields.io/badge/Node.js-%E2%89%A518-green.svg)](nodes/nodejs/)

⭐ **星型拓扑消息枢纽**：**唯一主节点（Rust）+ 多种子节点（Rust / Python / Node.js）**。
面向局域网多节点协同（一机可跑多节点）、加密/非加密双模式（模式不匹配**向对方报错**）、
Web 可视化面板（消息流动画 + 本机节点管理）、离线队列、消息历史、wake 唤醒钩子、二进制帧传输（省流量提速）。

- **安装即用**：Rust 组件由用户本地 `cargo build`（不提供二进制）；Python / Node.js 子节点**零第三方依赖**；
- **后台常驻**：所有节点为脱离 agent 会话的后台进程，wake 钩子留给 agent 对接；
- **开源**：采用 [MIT 许可证](LICENSE)，欢迎[贡献](CONTRIBUTING.md)。

---

## 目录

- [核心特性](#核心特性)
- [系统架构](#系统架构)
- [消息流转（流程图）](#消息流转流程图)
- [连接与模式校验](#连接与模式校验)
- [快速开始](#快速开始)
- [详细使用说明](#详细使用说明)
  - [主节点参数](#主节点参数starfruit-master)
  - [子节点参数](#子节点参数starfruit-node--starfruit_nodepy--starfruit-nodejs)
  - [运行模式（plain / tls）](#运行模式plain--tls)
  - [部署模式与监听地址规则](#部署模式与监听地址规则)
  - [JWT 令牌校验](#jwt-令牌校验)
  - [三种部署场景示例](#三种部署场景示例)
  - [唤醒钩子](#唤醒钩子agent-对接口子)
  - [后台运行与保活](#后台运行与保活脱离会话)
  - [工作团队（team）](#工作团队team)
  - [Web 面板](#web-面板)
- [协议摘要](#协议摘要)
- [目录结构](#目录结构)
- [开发与测试](#开发与测试)
- [文档地图](#文档地图)
- [开源与许可](#开源与许可)

---

## 核心特性

| 特性 | 说明 |
|---|---|
| **星型拓扑** | 全网唯一主节点（hub）路由消息，任意多个子节点接入；**一台机器可跑多个节点** |
| **多语言子节点** | Rust / Python 3 / Node.js ≥18 三套等价实现，协议完全相同，任选其一 |
| **双运行模式** | `plain`（`ws://` 明文）与 `tls`（`wss://` 加密）；模式不匹配时**向对方报错**并断开 |
| **部署模式** | `local`（本机）/ `lan`（局域网）/ `public`（公网）三种，安全约束不同（`public` 强制 `tls` + JWT） |
| **JWT 令牌** | 公网模式强制：主节点签发、子节点注册时携带校验，防未授权接入 |
| **离线队列** | 定向消息对端不在线时暂存（每对端 200 条 FIFO），对端重连注册后自动补投 |
| **消息历史** | 内存环形缓冲（默认 5000 条）+ JSONL 落盘（不限量），面板可分页回看 |
| **Web 面板** | 节点拓扑 + 消息流动画 + 历史与统计（可视化只读）；**本机节点管理**（添加/修改/删除、令牌与三种网络地址复制，仅限 127.0.0.1） |
| **wake 唤醒钩子** | 收到 `type=wake` 时触发：执行命令 / HTTP 回调 / 写哨兵文件，供 agent 对接 |
| **hooks 被动唤醒** | 复用 agent 的 hooks 机制被动接收主节点任务：`scripts/starfruit-wake-bridge.sh` 监听 `wake.log` 并唤醒会话继续工作 |
| **后台守护 + 保活** | `--daemon` 脱离终端，写 pidfile 与日志；`scripts/starfruit-keepalive.sh`（或 systemd）异常退出自动重启 |
| **工作团队 team** | 主节点按 `--team team.json` 为每位成员生成「加入团队」完整提示词；终端可复制 + 落盘 `team-prompts.md` + 面板 `/team` 一键复制 |
| **用户级数据目录** | 跨 OS 统一 `~/.starfruit`（主节点 `master/`、子节点 `nodes/<name>/`），`--data-dir` 可覆盖 |
| **首启向导 + 节点文档** | 首启交互选择部署/加密/JWT 有效期/团队；生成并动态更新 `starfruit-nodes.md`（地址/成员/令牌/连接提示词），自动加入 `.gitignore` |
| **名称全网唯一** | 创建与登录双重校验；在线重名回执 `name_conflict`（客户端退出码 4，不顶替旧连接） |
| **独立 Cloudflare Tunnel** | `scripts/starfruit-tunnel.sh` 后台独立运行；主节点重启不影响公网地址，仅显式 stop/restart 才变更 |
| **被动唤醒自动对接** | `scripts/starfruit-wake-setup.sh` 检测 agent（Claude Code hooks）并常驻唤醒桥（幂等） |
| **cucumber 可选集成** | `scripts/starfruit-cucumber.sh` 把节点注册进黄瓜进程管理（须用户同意；不装不影响功能） |
| **每周更新检查** | 主节点启动 + 子节点连接比对线上 CHANGELOG；新版本会话提醒 + 面板横幅；`scripts/starfruit-update.sh` 含数据迁移检查 |
| **双语面板** | 中/英切换（默认中文）；历史弹窗、拓扑齿轮/呼吸动画、单色/多彩、节点点击弹窗、GitHub 链接 |
| **零外部依赖** | 子节点仅用各语言标准库（裸实现 RFC6455）；主节点静态资源内嵌于二进制 |

---

## 系统架构

```mermaid
flowchart TB
    subgraph LAN["局域网 / 本机（一机可跑多节点）"]
        subgraph MASTER["主节点 starfruit-master（Rust，全网唯一）"]
            HUB["WS 消息枢纽 hub<br/>--hub-addr 127.0.0.1:10001"]
            TLSX["TLS 终端<br/>--mode tls（自签/自有证书）"]
            QUEUE["离线队列<br/>每对端 200 条 FIFO"]
            HIST["消息历史<br/>环形缓冲 + JSONL 落盘"]
            WAKE["wake 事件分发"]
            WEB["Web 面板<br/>--web-addr 127.0.0.1:10002<br/>HTTP + SSE"]
        end
        N1["子节点 worker-a<br/>Rust：starfruit-node"]
        N2["子节点 worker-b<br/>Python：starfruit_node.py"]
        N3["子节点 worker-c<br/>Node.js：starfruit-node.js"]
    end

    BROWSER["浏览器（观察 + 本机管理）"]

    N1 -- "ws:// / wss://" --> HUB
    N2 -- "ws:// / wss://" --> HUB
    N3 -- "ws:// / wss://" --> HUB
    HUB --- TLSX
    HUB --- QUEUE
    HUB --- HIST
    HUB --- WAKE
    HIST --- WEB
    BROWSER -- "HTTP / SSE" --> WEB
```

**职责划分**

| 角色 | 数量 | 职责 |
|---|---|---|
| **主节点 manager / hub** | 全网唯一 | 消息路由、离线队列、历史记录、TLS 终端、Web 面板（含本机节点管理）、wake 事件分发、内置管理者端点 |
| **子节点 worker** | 任意 | 连接主节点、注册、领任务/执行/上报；由 agent、脚本或工具以任意语言接入 |

> 节点**名字全网唯一**：同名重连会**顶掉旧连接**（旧连接收到 Close 帧）。

---

## 消息流转（流程图）

```mermaid
sequenceDiagram
    autonumber
    participant A as 子节点 worker-a
    participant M as 主节点 hub
    participant B as 子节点 worker-b

    A->>M: register {from, role, mode, ver}
    M-->>A: registered {backlog, mode, ver}
    B->>M: register {from, role, mode, ver}
    M-->>B: registered {backlog, mode, ver}

    A->>M: {to: "worker-b", type: "task", text: "..."}
    alt worker-b 在线
        M->>B: 投递消息
        M-->>A: sent
        B->>M: {to: "worker-a", type: "done", text: "..."}
        M->>A: 投递结果
        M-->>B: sent
    else worker-b 离线
        M-->>A: queued
        Note over M: 暂存消息（每对端 200 条 FIFO）
        B->>M: register
        M->>B: 补投暂存消息
        M-->>A: queued_delivered（原发送方收到回执）
    end

    A->>M: {to: "all", type: "notice", text: "广播"}
    M-->>A: broadcast_ok（detail 含目标数）
    M->>B: 广播投递（发送者不收自己的广播）

    A->>M: {to: "worker-b", type: "wake", text: "唤醒对话"}
    M->>B: 投递 wake 消息
    Note over B: 触发唤醒钩子<br/>--wake-cmd / --wake-url / wake.log
```

---

## 连接与模式校验

主节点采用**双保险**判定加密/非加密模式是否匹配（详见 [docs/protocol.md](docs/protocol.md) §2.1）：

```mermaid
flowchart TD
    C["子节点发起连接"] --> P{"主节点 peek 首字节"}
    P -->|"首字节 = 0x16<br/>（TLS ClientHello）"| S1{"主节点模式"}
    P -->|"首字节 ≠ 0x16<br/>（明文 HTTP/WS）"| S2{"主节点模式"}

    S1 -->|"plain"| E1["回明文错误行<br/>STARFRUIT_ERR mode_mismatch<br/>→ 断开"]
    S1 -->|"tls"| OK1["继续 TLS 握手"]

    S2 -->|"tls"| E2["回明文错误行<br/>STARFRUIT_ERR mode_mismatch<br/>→ 断开"]
    S2 -->|"plain"| OK2["继续 HTTP 升级"]

    OK1 --> R["读取注册帧<br/>register{mode, ver}"]
    OK2 --> R
    R --> M{"注册帧 mode == 服务端 mode ?"}
    M -->|"否"| E3["回执 mode_mismatch 后主动 Close"]
    M -->|"是"| DONE["registered，开始收发"]
```

---

## 快速开始

> 完整技能说明见 [SKILL.md](SKILL.md)；后台运行与唤醒见 [docs/daemon.md](docs/daemon.md)。

### 1）编译（Rust 组件，本地执行）

```bash
cd master      && cargo build --release     # 产出 master/target/release/starfruit-master
cd nodes/rust  && cargo build --release     # 产出 nodes/rust/target/release/starfruit-node
```

> Python / Node.js 子节点**无需编译**，直接用对应解释器运行即可。

### 2）启动主节点（唯一管理者）

```bash
# 默认仅本机（最安全，--deploy local）：hub 127.0.0.1:10001 + 面板 127.0.0.1:10002
./master/target/release/starfruit-master --mode plain --daemon

# 加密模式：首次启动自动生成自签证书（或用 --cert/--key 指定）
./master/target/release/starfruit-master --mode tls --daemon

# 局域网内其它机器需要加入：--deploy lan 并监听本机局域网 IP（不要用 0.0.0.0）
./master/target/release/starfruit-master --deploy lan --mode plain --hub-addr 192.168.1.10:10001 --daemon

# 公网暴露（强制 tls + JWT）：--deploy public --mode tls（配合 Tunnel 时监听 127.0.0.1）
./master/target/release/starfruit-master --deploy public --mode tls --daemon
```

启动成功后，会话中会打印**启动说明**：主节点名称、运行模式、消息枢纽与面板地址、数据目录、
三语言子节点加入命令，以及监听地址规则。

### 3）启动子节点（任选一种实现，功能等价）

```bash
# Rust
./nodes/rust/target/release/starfruit-node --name worker-a --mode plain \
  --wake-cmd 'echo "$SF_FROM: $SF_TEXT" >> /path/to/agent-inbox.log'

# Python（零第三方依赖）
python3 nodes/python/starfruit_node.py --name worker-b --mode plain

# Node.js（零第三方依赖）
node nodes/nodejs/starfruit-node.js --name worker-c --mode plain
```

> **客户端选哪种实现由 agent 按所在机器环境决定**：有 Rust 工具链用 Rust 版；只有 Python 用 Python 版；
> 只有 Node 用 Node.js 版。三者协议完全相同，任选其一。

### 4）打开面板

```bash
open http://127.0.0.1:10002     # tls 模式为 https://，自签证书需浏览器信任
```

---

## 详细使用说明

### 主节点参数（`starfruit-master`）

| 参数 | 默认值 | 说明 |
|---|---|---|
| `--deploy local\|lan\|public` | `local` | 部署模式：本机 / 局域网 / 公网（安全约束见下节） |
| `--mode plain\|tls` | `plain` | 运行模式：非加密 `ws://` / 加密 `wss://`（`public` 必须 `tls`） |
| `--hub-addr <addr>` | `127.0.0.1:10001` | WS 消息枢纽监听地址（**禁止 `0.0.0.0`**；端口须 ≥ 10001，占用则自动 +1） |
| `--web-addr <addr>` | `127.0.0.1:10002` | Web 面板监听地址（**禁止 `0.0.0.0`**；端口须 ≥ 10001，占用则自动 +1） |
| `--cert <path>` | 自动生成 | TLS 证书 PEM（缺省在 `--data-dir` 生成自签证书） |
| `--key <path>` | 自动生成 | TLS 私钥 PEM（与 `--cert` 成对提供） |
| `--data-dir <dir>` | `~/.starfruit/master` | 运行数据目录（日志 / pid / 历史 / wake / jwt-secret / setup.json / tokens.json） |
| `--manager-name <name>` | `manager` | 内置管理者端点的注册名 |
| `--jwt-secret <secret>` | 自动生成 | JWT 签名密钥；缺省自动生成 `<data-dir>/jwt-secret`（32 字节随机 hex，权限 0600） |
| `--jwt-ttl <secs>` | `86400` | 签发令牌默认有效期（秒） |
| `--require-jwt` | 关 | 强制所有子节点携带 JWT（`local` / `lan` 下可手动开启；`public` 强制开启） |
| `--issue-token <节点名>` | — | 签发指定节点名的 JWT 令牌后打印并退出（不启动服务） |
| `--team <team.json>` | 无 | 加载工作团队定义，为每位成员生成「加入团队」提示词（终端 + `team-prompts.md` + 面板 `/team`） |
| `--init-team <path>` | — | 写出工作团队配置模板到 `<path>` 并退出（用户填写后用 `--team` 加载） |
| `--setup` / `--no-setup` | 自动 | 首启向导（首启且 stdin 为终端时自动进入；`--setup` 强制、`--no-setup` 跳过） |
| `--nodes-doc <path>` | 自动 | `starfruit-nodes.md` 路径（显式 > `docs/` > `doc/` > 根目录） |
| `--tunnel-url <url>` | 读 `~/.starfruit/tunnel/url` | 显式公网 Tunnel 地址（用于 banner / 文档 / 面板展示） |
| `--wake-cmd <shell>` | 无 | wake 唤醒钩子：执行命令（注入 `SF_FROM/SF_TO/SF_TEXT/SF_TS`） |
| `--wake-url <url>` | 无 | wake 唤醒钩子：HTTP POST JSON |
| `--history-cap <n>` | `5000` | 面板内存历史条数（JSONL 落盘不限量） |
| `--daemon` | 关 | 后台运行（脱离终端，日志写入 `data-dir/starfruit-master.log`） |
| `-h, --help` | — | 显示帮助 |

### 子节点参数（`starfruit-node` / `starfruit_node.py` / `starfruit-node.js`）

三套实现参数一致：

| 参数 | 默认值 | 说明 |
|---|---|---|
| `--server <url>` | `ws://127.0.0.1:10001` | 主节点地址（`ws://` 或 `wss://`；跨机填主节点局域网 IP / Tunnel 域名） |
| `--token <令牌>` | 无 | JWT 令牌（主节点强制 JWT 时必填，由主节点 `--issue-token` 签发；校验失败退出码 3） |
| `--name <name>` | 必填 | 节点名，**全网唯一**（在线重名回执 `name_conflict`，退出码 4，不顶替旧连接） |
| `--role <role>` | `worker` | 角色标签（`manager` / `worker`，展示用） |
| `--mode plain\|tls` | `plain` | **必须与主节点一致**，否则连接时会被主节点报错断开 |
| `--data-dir <dir>` | `~/.starfruit/nodes/<name>` | 运行数据目录（日志 / pid / `wake.log`） |
| `--wake-cmd <sh>` | 无 | wake 唤醒钩子：shell 命令（注入 `SF_FROM/SF_TO/SF_TEXT/SF_TS`） |
| `--wake-url <url>` | 无 | wake 唤醒钩子：HTTP POST JSON `{"from","to","text","ts"}` |
| `--ca-cert <path>` | 无 | TLS CA 证书（缺省信任自签证书，适用于 LAN） |
| `--daemon` | 关 | 后台运行（脱离终端，pidfile + 日志） |
| `-h, --help` | — | 显示帮助 |

### 运行模式（plain / tls）

| 模式 | 传输 | 适用场景 |
|---|---|---|
| `plain` | `ws://` | 可信局域网 / 仅本机 |
| `tls` | `wss://` | 跨机、公网（Tunnel）或不信任的网络 |

- 主节点 `--mode` 决定服务模式；**子节点 `--mode` 必须一致**，否则主节点会**向该节点报错**
  （传输层错误行 + 应用层 `mode_mismatch` 回执，双保险，见 [协议 §2.1](docs/protocol.md)）。
- `tls` 模式首次启动自动生成自签证书，可用 `--cert` / `--key` 替换为自有证书；
  子节点默认信任自签证书，也可用 `--ca-cert` 固定校验。

### 部署模式与监听地址规则

主节点由 `--deploy` 指定部署模式（默认 `local`），三种模式的安全约束不同：

| 模式 | 监听地址 | tls | jwt | 说明 |
|---|---|---|---|---|
| `local`（本机） | 仅 `127.0.0.1`（**默认**，最安全） | 可选 | 可选 | 其它机器无法接入；`--require-jwt` 可手动开启 JWT |
| `lan`（局域网） | 本机局域网 IP（如 `192.168.1.10`） | 可选 | 可选 | 供局域网其它机器加入；`--require-jwt` 可手动开启 JWT |
| `public`（公网） | 具体 IP（可用 `127.0.0.1` 配合 Tunnel 指向） | **强制** | **强制** | 必须指定具体 IP，且必须 `--mode tls` + 启用 JWT |

**校验行为（启动时拒绝并退出，退出码 1）**

- `local` 拒绝非回环地址；
- `lan` 拒绝回环地址；
- `public` 未开启 `tls` 直接拒绝启动；且强制启用 JWT；
- 端口 `< 10001` 拒绝；所有模式被占用端口自动 `+1`（最多重试 100 次）。

> ⛔ **禁止直接监听 `0.0.0.0`**（含 `::`）：主节点启动时会**拒绝**通配地址并退出，
> 避免无意中把服务暴露到所有网卡。明文（`plain`）监听非本机地址时，主节点会额外输出 `[warn]` 提示。

### JWT 令牌校验

- **何时强制**：`public`（公网）模式**强制**所有子节点携带 JWT；`local` / `lan` 默认可选，
  可用 `--require-jwt` 手动开启强制校验。
- **如何签发**：令牌只能由**主节点**签发：

  ```bash
  starfruit-master --issue-token <节点名> [--jwt-secret <s>] [--jwt-ttl <secs>]
  ```

  签发后打印令牌并退出（**不启动服务**）。
- **如何携带**：所有子节点必须通过 `--token <令牌>` 携带，否则无法注册：

  ```bash
  python3 nodes/python/starfruit_node.py --name worker-b --mode tls \
    --server wss://example.com --token <令牌>
  ```

- **`unauthorized` 语义**：子节点未携带令牌或校验失败时，主节点回执 `unauthorized` 并断开连接，
  三语言客户端均以**退出码 3** 退出。
- **算法与载荷**：HS256；`iss=starfruit-master`、`sub=节点名`，含 `iat` / `exp`
  （默认有效期由 `--jwt-ttl` 决定，缺省 `86400` 秒）。令牌**不可跨节点借用**（校验 `sub`），过期同样被拒。
- **密钥**：由 `--jwt-secret` 指定；缺省自动生成 `<data-dir>/jwt-secret`
  （32 字节随机 hex，权限 `0600`）。

### 三种部署场景示例

**场景 A：仅本机多 agent（默认，最安全）**

```bash
# 主节点：--deploy local，只监听 127.0.0.1
./master/target/release/starfruit-master --deploy local --mode plain --daemon

# 子节点（同机多开，名字必须唯一）
python3 nodes/python/starfruit_node.py --name agent-1 --mode plain --daemon
node    nodes/nodejs/starfruit-node.js --name agent-2 --mode plain --daemon
```

**场景 B：局域网多机协同**

```bash
# 主节点：--deploy lan，监听本机局域网 IP（示例 192.168.1.10），端口 10001/10002
./master/target/release/starfruit-master --deploy lan --mode plain \
  --hub-addr 192.168.1.10:10001 --web-addr 192.168.1.10:10002 --daemon

# 其它机器上的子节点：--server 指向主节点局域网 IP
python3 nodes/python/starfruit_node.py --name worker-b --mode plain \
  --server ws://192.168.1.10:10001 --daemon
```

**场景 C：公网访问（Cloudflare Tunnel + 加密 + JWT）**

```bash
# 主节点：--deploy public 强制 tls + JWT，仍只监听本机地址（由 Tunnel 转发，不要监听 0.0.0.0）
./master/target/release/starfruit-master --deploy public --mode tls --hub-addr 127.0.0.1:10001 --daemon

# 先由主节点为各子节点签发 JWT 令牌（打印后退出）
./master/target/release/starfruit-master --issue-token worker-b

# 用 Cloudflare Tunnel 把本机 10001 暴露为公网域名（隧道指向 127.0.0.1:10001）
cloudflared tunnel --url http://127.0.0.1:10001

# 公网侧子节点连接 Tunnel 域名，使用 wss:// 且 --mode tls，并携带 --token
python3 nodes/python/starfruit_node.py --name worker-b --mode tls \
  --server wss://example.com --token <令牌> --daemon
```

> 公网必须使用 **tls 加密模式并启用 JWT**；明文 `plain` 仅建议用于可信局域网。

### 唤醒钩子（agent 对接口子）

节点收到 `type=wake` 消息时，按配置触发其一：

| 方式 | 配置 | 行为 |
|---|---|---|
| 命令 | `--wake-cmd '<shell>'` | 以子进程执行；环境变量注入 `SF_FROM` / `SF_TO` / `SF_TEXT` / `SF_TS` |
| HTTP | `--wake-url <url>` | `POST` JSON `{"from","to","text","ts"}` |
| 哨兵文件 | 默认开启 | 追加一行 JSONL 到 `<data-dir>/wake.log`，agent 可 `tail -f` 唤醒会话 |

**复用 agent 的 hooks 机制被动唤醒（推荐）**：把 `scripts/starfruit-wake-bridge.sh` 注册为 agent 的
「会话启动钩子 / 常驻后台钩子」，它 `tail -F <data-dir>/wake.log`，每读到一条主节点任务即调用
`STARFRUIT_WAKE_CMD`（你的唤醒入口，如拉起会话的 CLI/脚本），并把消息注入
`SF_FROM/SF_TO/SF_TEXT/SF_TS`：

```bash
STARFRUIT_WAKE_CMD='<你的 agent 唤醒命令>' \
  scripts/starfruit-wake-bridge.sh ./starfruit-data/wake.log
```

也可直接把 `--wake-cmd` 指向自己的唤醒入口；节点本身不绑定任何具体 agent 实现。

### 后台运行与保活（脱离会话）

> ⚠️ **agent 须知**：所有节点都**必须以脱离本 agent 会话的方式后台运行**（进程生命周期不得依赖会话），
> 并**自行建立保活机制**，避免会话结束或异常导致节点掉线。

```bash
# 主节点后台运行（写 data-dir/starfruit-master.pid 与 starfruit-master.log）
./master/target/release/starfruit-master --mode plain --daemon

# 子节点后台运行（写 data-dir/<name>.pid 与 <name>.log）
python3 nodes/python/starfruit_node.py --name worker-b --mode plain --daemon
```

保活的三种方式（任选其一）：

1. **内置 `--daemon`**：脱离终端（`setsid`），stdio 重定向到 `<data-dir>/<名字>.log`；
2. **保活脚本**（异常退出按 2s→30s 指数退避自动重启）：

   ```bash
   scripts/starfruit-keepalive.sh python3 nodes/python/starfruit_node.py \
     --name worker-b --mode plain --server ws://127.0.0.1:10001 --data-dir ./starfruit-data
   ```

3. **systemd**（`Restart=always` + `RestartSec`）或 nohup；unit 示例与细节见 [docs/daemon.md](docs/daemon.md)。

### 工作团队（team）

主节点启动后会在会话中**提醒是否需要配置工作团队**。配置后，主节点会为团队**每位成员**生成一段
**完整的「加入团队」提示词**（包含后台启动、保活、hooks 被动唤醒、就绪上报四步），便于直接复制给各 agent。

```bash
# 1) 生成团队配置模板（写出后退出）
./master/target/release/starfruit-master --init-team team.json

# 2) 编辑 team.json 填写成员（name / role / note）
#    { "team": "my-team",
#      "members": [ { "name": "worker-a", "role": "backend", "note": "Rust 后端" } ] }

# 3) 以团队启动主节点：启动说明后会打印每位成员的「加入团队」提示词
./master/target/release/starfruit-master --team team.json --daemon
```

提示词有三处可复制/查看（“代码区”）：

| 位置 | 说明 |
|---|---|
| **会话输出** | 启动后按成员逐个打印，```` ```text ```` 代码块包裹，直接复制 |
| **`<data-dir>/team-prompts.md`** | 落盘 Markdown，每位成员一段 ```` ```text ```` 代码块 |
| **面板 `/team`** | 只读页面，每段提示词为 `<pre><code>` 代码区并提供「复制提示词」按钮 |

配套接口：`GET /api/team`（JSON，含各成员提示词）、`GET /team-prompts.md`（Markdown 原文）。
模板亦可参考 `scripts/starfruit-team.example.json`。

### Web 面板

- 地址：`http://127.0.0.1:10002`（`tls` 模式下为 `https://`）；
- **可视化无鉴权、只读**：节点拓扑（canvas 动画）、消息流转、消息历史、统计；
- **接入地址栏**：按部署模式显示本机 / 局域网 / 公网（Tunnel）接入地址，各自一键复制；
- **节点管理弹窗**（仅限本机 127.0.0.1，写请求须带 `X-Starfruit-Admin: 1` 头）：
  添加 / 修改 / 删除节点（名册落盘 `team.json`）、签发与重签 JWT 令牌（一键复制）、
  三种网络接入地址复制；变更同步刷新 `/team`、`team-prompts.md` 与 `starfruit-nodes.md`；
- **中英双语**：默认中文，顶栏 `EN/中文` 切换（localStorage 持久化）；
- **消息历史弹窗**：顶栏实时连接 chip 之后的按钮打开，80vw×80vh（min 640×320），分页/筛选；
- **拓扑动画**：工作节点旋转齿轮、空闲呼吸灯、消息放大高亮 5s 缓慢回落；HUB 用 SVG logo
  （新消息快转 5s / 新节点上线闪烁 10s / 节点离线红色剧烈跳动 10s）；节点显示收/发计数，
  点击弹出实时流最近 5 条（无则「暂无」）；标题右端单色/多彩切换（多彩=名称哈希 HSL）；
  节点居中旋转首字符（背景反色+75% 白+白辉光）；20% 灰网格背景；
- **更新横幅 + GitHub 链接**：发现新版本时顶部横幅提醒；页脚含仓库链接与版本号；
- 主要端点：`GET /`、`GET /api/nodes`、`GET /api/messages?limit=&before=`、`GET /api/stats`、`GET /api/info`、`GET /events`（SSE）；
  本机管理：`GET /api/manage/nodes`、`POST /api/manage/{add,update,delete,token}`；
- 工作团队（配置 `--team` 后）：`GET /team`（提示词代码区 + 复制按钮）、`GET /api/team`、`GET /team-prompts.md`。

---

## 协议摘要

详见 [docs/protocol.md](docs/protocol.md)（starfruit 协议 v2）。

- **帧**：JSON 文本 `{"from","to","type","text","ts"}`；`to` 支持 `"all"` 广播（发送者不收自己的广播）；
  v0.12.0 起可协商**紧凑二进制帧**（注册帧 `enc:"bin"`，回执确认；旧端自动回退文本，完全兼容）；
- **类型**：`task / status / done / blocked / idle / notice / chat / wake`；
- **注册**：首帧 `{"action":"register","from":"<name>","role":"worker|manager","mode":"plain|tls","ver":2,"enc":"bin|text"}`；
- **回执**：`registered / sent / queued / queued_delivered / broadcast_ok / no_such_peer / bad_msg / warn / mode_mismatch / unauthorized / name_conflict`；
- **离线队列**：定向消息对端不在线时暂存（每对端 200 条 FIFO），注册后自动投递；广播不补发。

---

## 目录结构

```
starfruit/
├── SKILL.md / README.md / README.en.md
├── LICENSE / CHANGELOG.md / VERSION / TODO.md
├── CONTRIBUTING.md / CODE_OF_CONDUCT.md / SECURITY.md
├── docs/            # 协议、方法论、规划、命名、守护、工作流
│   └── assets/      # README 宣传图等静态资源
├── master/          # 主节点（Rust）：hub + TLS + 历史 + Web 面板 + daemon
├── nodes/
│   ├── rust/        # 子节点 Rust（cargo build）
│   ├── python/      # 子节点 Python（零第三方依赖）
│   └── nodejs/      # 子节点 Node.js（零第三方依赖，Node ≥ 18）
├── tests/           # 端到端脚本（tests/e2e.sh）与双模式校验脚本
└── reference/       # 历史归档（legacy ws-hub v0.2.0、原协议/经验文档）
```

---

## 开发与测试

```bash
# 主节点：构建 / 静态检查 / 单元测试
cd master      && cargo build --release && cargo clippy -- -D warnings && cargo test

# 子节点（Rust）
cd nodes/rust  && cargo build --release && cargo clippy -- -D warnings && cargo test

# 端到端测试（启动主节点 + 三语言子节点，校验注册/收发/离线队列/监听规则等）
bash tests/e2e.sh
```

开发规范（提交信息、文档语言、验证要求等）见 [docs/workflow-optimized.md](docs/workflow-optimized.md)。

---

## 文档地图

| 文档 | 内容 |
|---|---|
| [SKILL.md](SKILL.md) | 技能入口：组件、Quickstart、协议摘要、运维须知 |
| [docs/protocol.md](docs/protocol.md) | starfruit 协议 v2（拓扑 / 双模式 / 报错语义 / 回执码 / wake） |
| [docs/skill-plan.md](docs/skill-plan.md) | SKILL 规划书（功能清单 / 设计决策 / 验收标准） |
| [docs/naming.md](docs/naming.md) | 命名说明（starfruit = 杨桃横切面五角星 = 星型拓扑） |
| [docs/daemon.md](docs/daemon.md) | 后台运行（`--daemon` / systemd / nohup）与 wake 唤醒钩子 |
| [docs/workflow-optimized.md](docs/workflow-optimized.md) | AI 编码工具工作流约束 |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 贡献指南 |
| [SECURITY.md](SECURITY.md) | 安全策略与漏洞上报 |

---

## 开源与许可

本项目采用 [MIT 许可证](LICENSE)。欢迎提交 Issue 与 Pull Request，参与前请阅读
[CONTRIBUTING.md](CONTRIBUTING.md) 与 [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)。

安全相关问题请按 [SECURITY.md](SECURITY.md) 的方式私下上报。
