//! 本机节点管理（v0.12.0）：面板弹窗的后端。
//!
//! 面板无鉴权但**仅限 127.0.0.1 访问**（web.rs 按对端地址拦截写操作）。
//! 管理对象 = 主节点维护的节点名册（team.json）+ 令牌表（tokens.json）：
//! 添加/修改/删除节点、签发/重签令牌；变更同步落盘并刷新团队提示词与节点文档。
//! 节点进程本身仍由各机器自行启动/保活，主节点不远程拉起进程。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use tokio::sync::Mutex;

use crate::auth::TokenAuth;
use crate::protocol::{now_ms, State};
use crate::team::{JoinCtx, Team, TeamView};

pub struct Admin {
    pub state: Arc<State>,
    pub data_dir: PathBuf,
    team_path: PathBuf,
    /// 与节点文档更新器共享的名册（改动即时可见）。
    pub team: Arc<Mutex<Option<Team>>>,
    tokens: Mutex<HashMap<String, String>>,
    auth: Arc<TokenAuth>,
    pub jctx: JoinCtx,
    pub jwt_enabled: bool,
    pub manager_name: String,
    pub deploy: String,
    pub mode: String,
    pub hub_addr: String,
    pub web_addr: String,
    tunnel_url: Option<String>,
}

/// 三种网络的节点接入地址（按部署模式给出实际可用项）。
#[derive(Default)]
struct Addresses {
    local: Option<String>,
    lan: Option<String>,
    public: Option<String>,
}

impl Admin {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        state: Arc<State>,
        data_dir: PathBuf,
        team_path: PathBuf,
        team: Arc<Mutex<Option<Team>>>,
        tokens: HashMap<String, String>,
        auth: Arc<TokenAuth>,
        jctx: JoinCtx,
        jwt_enabled: bool,
        manager_name: String,
        deploy: String,
        mode: String,
        hub_addr: String,
        web_addr: String,
        tunnel_url: Option<String>,
    ) -> Self {
        Self {
            state,
            data_dir,
            team_path,
            team,
            tokens: Mutex::new(tokens),
            auth,
            jctx,
            jwt_enabled,
            manager_name,
            deploy,
            mode,
            hub_addr,
            web_addr,
            tunnel_url,
        }
    }

    fn tunnel(&self) -> Option<String> {
        self.tunnel_url
            .clone()
            .filter(|s| !s.is_empty())
            .or_else(crate::paths::read_tunnel_url)
    }

    fn addresses(&self) -> Addresses {
        let scheme = if self.mode == "tls" { "wss" } else { "ws" };
        let hub = format!("{scheme}://{}", self.hub_addr);
        let mut a = Addresses::default();
        match self.deploy.as_str() {
            "local" => a.local = Some(hub),
            "lan" => a.lan = Some(hub),
            "public" => {
                // 公网模式监听 127.0.0.1 作为隧道指向：本机地址仍可用。
                a.local = Some(hub);
            }
            _ => a.local = Some(hub),
        }
        if let Some(url) = self.tunnel() {
            // Tunnel 地址是 http(s):// 形式；节点连接用 ws(s):// 同域名。
            let ws_url = url
                .replacen("https://", "wss://", 1)
                .replacen("http://", "ws://", 1);
            a.public = Some(ws_url);
        }
        a
    }

    /// 主界面地址栏 / 管理弹窗共用的运行信息。
    pub fn info_json(&self) -> Value {
        let a = self.addresses();
        let web_scheme = if self.mode == "tls" { "https" } else { "http" };
        serde_json::json!({
            "deploy": self.deploy,
            "mode": self.mode,
            "jwt": self.jwt_enabled,
            "manager": self.manager_name,
            "hub_addr": self.hub_addr,
            "web_addr": self.web_addr,
            "web": format!("{web_scheme}://{}", self.web_addr),
            "tunnel_url": self.tunnel(),
            "addresses": { "local": a.local, "lan": a.lan, "public": a.public },
        })
    }

    /// 动态构建团队视图（/team、/api/team、team-prompts.md 同源）。
    pub async fn view(&self) -> Option<TeamView> {
        let team = self.team.lock().await;
        let t = team.as_ref()?;
        let tokens = self.tokens.lock().await;
        Some(t.view_with_tokens(&self.jctx, &tokens))
    }

    /// 管理弹窗节点列表：名册成员 + 其它已注册节点（含令牌与在线状态）。
    pub async fn nodes_json(&self) -> Value {
        let team = self.team.lock().await;
        let tokens = self.tokens.lock().await;
        let reg = self.state.registry.lock().await;
        let mut nodes: Vec<Value> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        if let Some(t) = team.as_ref() {
            for m in &t.members {
                let meta = reg.get(&m.name);
                nodes.push(serde_json::json!({
                    "name": m.name,
                    "role": m.role,
                    "note": m.note,
                    "managed": true,
                    "online": meta.map(|x| x.online).unwrap_or(false),
                    "internal": false,
                    "enc": meta.map(|x| x.enc.clone()).unwrap_or_else(|| "text".into()),
                    "token": tokens.get(&m.name),
                }));
                seen.push(m.name.clone());
            }
        }
        let mut others: Vec<(&String, &crate::protocol::NodeMeta)> = reg
            .iter()
            .filter(|(name, m)| !m.internal && !seen.contains(name))
            .collect();
        others.sort_by_key(|(n, _)| n.to_string());
        for (name, m) in others {
            nodes.push(serde_json::json!({
                "name": name,
                "role": m.role,
                "note": "",
                "managed": false,
                "online": m.online,
                "internal": false,
                "enc": m.enc,
                "token": tokens.get(name),
            }));
        }
        let a = self.addresses();
        serde_json::json!({
            "nodes": nodes,
            "jwt": self.jwt_enabled,
            "deploy": self.deploy,
            "mode": self.mode,
            "manager": self.manager_name,
            "addresses": { "local": a.local, "lan": a.lan, "public": a.public },
        })
    }

    fn valid_name(&self, name: &str) -> Result<(), String> {
        if name.is_empty() || name.chars().count() > 64 {
            return Err("节点名须为 1~64 个字符".into());
        }
        if name.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("节点名不能含空白或控制字符".into());
        }
        if name == "all" {
            return Err("节点名不能为 all（广播保留名）".into());
        }
        if name == self.manager_name {
            return Err(format!("节点名与主节点管理者名 {name} 冲突"));
        }
        Ok(())
    }

    async fn name_taken(&self, name: &str) -> bool {
        {
            let team = self.team.lock().await;
            if let Some(t) = team.as_ref() {
                if t.members.iter().any(|m| m.name == name) {
                    return true;
                }
            }
        }
        let reg = self.state.registry.lock().await;
        reg.get(name).map(|m| m.online).unwrap_or(false)
    }

    /// 添加节点：入名册 + 签发令牌 + 落盘。
    /// 允许收编已在线的同名节点（名册只是登记，不新建连接）；仅名册内重名拒绝。
    pub async fn add(&self, name: &str, role: &str, note: &str) -> Result<Value, String> {
        let name = name.trim();
        self.valid_name(name)?;
        {
            let team = self.team.lock().await;
            if let Some(t) = team.as_ref() {
                if t.members.iter().any(|m| m.name == name) {
                    return Err(format!("节点名 {name} 已在名册中"));
                }
            }
        }
        let role = if role.trim().is_empty() { "worker" } else { role.trim() };
        let token = self.auth.issue(name);
        {
            let mut team = self.team.lock().await;
            let t = team.get_or_insert_with(|| Team {
                name: "managed".into(),
                members: Vec::new(),
            });
            t.members.push(crate::team::Member {
                name: name.to_string(),
                role: role.to_string(),
                note: note.trim().to_string(),
            });
        }
        self.tokens.lock().await.insert(name.to_string(), token.clone());
        self.persist().await?;
        Ok(serde_json::json!({ "name": name, "role": role, "token": token }))
    }

    /// 修改节点：角色/备注；改名需节点离线（令牌 sub 与名字绑定，改名即重签）。
    pub async fn update(
        &self,
        name: &str,
        new_name: &str,
        role: &str,
        note: &str,
    ) -> Result<Value, String> {
        let new_name = new_name.trim();
        let renamed = !new_name.is_empty() && new_name != name;
        {
            let team = self.team.lock().await;
            let t = team.as_ref().ok_or("名册为空，无可修改节点")?;
            if !t.members.iter().any(|m| m.name == name) {
                return Err(format!("节点 {name} 不在名册中（仅可修改已添加的节点）"));
            }
        }
        if renamed {
            self.valid_name(new_name)?;
            if self.name_taken(new_name).await {
                return Err(format!("节点名 {new_name} 已存在（名册中或在线）"));
            }
            let online = {
                let reg = self.state.registry.lock().await;
                reg.get(name).map(|m| m.online).unwrap_or(false)
            };
            if online {
                return Err(format!("节点 {name} 在线，不能改名：请先断开该节点"));
            }
        }
        let final_name;
        {
            let mut team = self.team.lock().await;
            let t = team.as_mut().ok_or("名册为空")?;
            let idx = t
                .members
                .iter()
                .position(|m| m.name == name)
                .ok_or("节点已被移除")?;
            if renamed {
                t.members[idx].name = new_name.to_string();
            }
            if !role.trim().is_empty() {
                t.members[idx].role = role.trim().to_string();
            }
            t.members[idx].note = note.trim().to_string();
            final_name = t.members[idx].name.clone();
        }
        if renamed {
            let token = self.auth.issue(&final_name);
            let mut tokens = self.tokens.lock().await;
            tokens.remove(name);
            tokens.insert(final_name.clone(), token);
            // 清理旧名字的离线注册残留。
            self.state.registry.lock().await.remove(name);
        }
        self.persist().await?;
        Ok(serde_json::json!({ "name": final_name }))
    }

    /// 删除节点：出名册 + 删令牌；在线则断开连接。
    pub async fn delete(&self, name: &str) -> Result<Value, String> {
        {
            let mut team = self.team.lock().await;
            if let Some(t) = team.as_mut() {
                let before = t.members.len();
                t.members.retain(|m| m.name != name);
                if t.members.len() == before {
                    return Err(format!("节点 {name} 不在名册中（仅可删除已添加的节点）"));
                }
                if t.members.is_empty() {
                    *team = None;
                    let _ = std::fs::remove_file(&self.team_path);
                }
            } else {
                return Err(format!("节点 {name} 不在名册中"));
            }
        }
        self.tokens.lock().await.remove(name);
        // 在线节点：断开连接并清理注册表。
        let was_online = {
            let mut peers = self.state.peers.lock().await;
            if let Some(peer) = peers.remove(name) {
                let _ = peer.tx.send(tokio_tungstenite::tungstenite::Message::Close(None));
                true
            } else {
                false
            }
        };
        self.state.registry.lock().await.remove(name);
        if was_online {
            self.state.emit(
                "node_leave",
                serde_json::json!({ "name": name, "ts_ms": now_ms() }),
            );
        }
        self.persist().await?;
        Ok(serde_json::json!({ "name": name, "disconnected": was_online }))
    }

    /// 重签令牌（过期刷新）。
    pub async fn reissue(&self, name: &str) -> Result<Value, String> {
        let known = {
            let team = self.team.lock().await;
            team.as_ref().map(|t| t.members.iter().any(|m| m.name == name)).unwrap_or(false)
        } || self.state.registry.lock().await.contains_key(name);
        if !known {
            return Err(format!("节点 {name} 不存在"));
        }
        let token = self.auth.issue(name);
        self.tokens.lock().await.insert(name.to_string(), token.clone());
        self.persist().await?;
        Ok(serde_json::json!({ "name": name, "token": token }))
    }

    /// 落盘：team.json + tokens.json（0600）+ team-prompts.md，并触发节点文档刷新。
    async fn persist(&self) -> Result<(), String> {
        {
            let team = self.team.lock().await;
            if let Some(t) = team.as_ref() {
                let v = serde_json::json!({
                    "team": t.name,
                    "members": t.members.iter().map(|m| serde_json::json!({
                        "name": m.name, "role": m.role, "note": m.note,
                    })).collect::<Vec<_>>(),
                });
                if let Some(parent) = self.team_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(&self.team_path, serde_json::to_string_pretty(&v).unwrap_or_default())
                    .map_err(|e| format!("写入 {} 失败: {e}", self.team_path.display()))?;
            }
        }
        {
            let tokens = self.tokens.lock().await;
            let path = self.data_dir.join("tokens.json");
            std::fs::write(&path, serde_json::to_string_pretty(&*tokens).unwrap_or_default())
                .map_err(|e| format!("写入 {} 失败: {e}", path.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            }
        }
        if let Some(view) = self.view().await {
            let _ = std::fs::write(crate::team::prompts_path(&self.data_dir), &view.markdown);
        } else {
            let _ = std::fs::remove_file(crate::team::prompts_path(&self.data_dir));
        }
        self.state.emit("team_changed", serde_json::json!({ "ts_ms": now_ms() }));
        Ok(())
    }
}