//! Tauri 命令：前端与引擎之间的唯一入口。
//!
//! 两条纪律，都是踩过坑换来的：
//!
//! 1. **会做 I/O 或可能阻塞的命令一律标 `async`**。不带 async 的 Tauri 命令跑在
//!    **主线程**上，而这里几乎每个命令都要采样网络或落盘；主线程一卡，整个 UI
//!    （连同正在展开的面板）就冻住。
//! 2. **命令不改引擎状态，也不直接碰网卡**。写配置只落盘 + 往引擎投消息；
//!    「立即应用 / 设为 DHCP / 立即探测」都投给引擎线程串行执行 —— 否则 IPC 工作线程、
//!    托盘回调和引擎会同时抢同一张网卡，出现「新环境的配置被旧环境的动作覆盖」。
//!    因此这些命令的 `Ok(())` 只表示「已受理」，结果由 `netsense://action` 播报。

use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::{Manager, State};

use crate::automation::{is_script_allowed, resolve_script, AllowedScripts};
use crate::config::{Config, FallbackConfig, Profile};
use crate::engine::{ActionKind, Msg};
use crate::i18n;
use crate::log;
// `list_known_ssids` 是 PAL trait 方法，需把 trait 引入作用域
use crate::platform::{platform_name, priv_channel, NetworkPlatform as _, AppEntry, EditorEnumerations, NicInfo, PrinterInfo};
use crate::state::{self, AppState};

/// 前端读取当前网络状态 + 引擎视图（Active / Conflict / 每个 Profile 的三态）+ 语言 + 提权通道。
///
/// `async` 是必需的，不是风格偏好：本命令要采样网络状态（macOS 15.6+ 的降级链里含一次
/// 1~4s 的 `system_profiler`）。
///
/// `needs_bssid` 做成 `Option` 而非必填：前端按 Tauri 默认的小驼峰约定传 `needsBssid`，
/// 但命令的 IPC key 解析依赖编译期 macro 对参数名的转换；一旦运行中的二进制与前端那一侧
/// 的约定对不上（旧构建 / 不同 Tauri 版本的默认大小写），必填参数就会让整条 `get_status`
/// 直接被拒（"missing required key"），进而把状态栏菜单与编辑器条件区一并拖垮成全 `-`。
/// 改成可选 + 默认值后，无论 key 是否精准对上，调用都不再被拒，最多只是跳过 BSSID/RSSI 采样。
/// `needs_bssid` is optional rather than required: the frontend sends `needsBssid` per Tauri's
/// default camelCase convention, but the exact IPC key depends on the build-time macro. If the
/// running binary and the frontend disagree on the casing, a required arg would get the whole
/// `get_status` call rejected and take the tray menu and the editor's condition panel down with
/// it. Making it optional means the call can never be rejected; at worst it skips BSSID/RSSI
/// sampling.
#[tauri::command(async)]
pub fn get_status(state: State<'_, std::sync::Arc<AppState>>, needs_bssid: Option<bool>) -> String {
    let needs_bssid = needs_bssid.unwrap_or(false);
    let st = state.plat.get_status(needs_bssid);
    let payload = state::status_payload(&state, &st);
    serde_json::to_string(&payload).unwrap_or_default()
}

/// 只读引擎视图。事件可能赶在窗口监听之前发生（例如编辑器刚被打开），
/// 前端用这条命令补齐；它**不**重新采样网络，所以很便宜。
#[tauri::command]
pub fn get_engine_status(state: State<'_, std::sync::Arc<AppState>>) -> String {
    let eng = state.engine.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
    serde_json::to_string(&eng.view(&cfg)).unwrap_or_else(|_| "{}".to_string())
}

/// 编辑器用：拿**引擎此刻的快照**给表单里正填着的条件算一遍三态。
///
/// 存在的理由是那几秒的等待：引擎一轮要走自己的采样节律与 `change_delay_secs` 去抖
/// （默认 5 秒，最坏 8 秒以上），而「我填的这条 SSID 现在对不对得上」本来不需要等它。
/// `payload` 是**表单当前内容**（含没保存的草稿）的 Profile 数组 —— 判据仍然只有
/// [`crate::conditions::eval_profile`] 那一份，前端不重写第二套匹配规则。
///
/// 这里用的是已经采到的那一份快照，不在这一问一答里再采一次：一次采样要拉若干子进程
/// （macOS 的降级链里含一次几秒的 `system_profiler`），那样「即时预览」反而成了最慢的一条。
/// 引擎还没跑完过第一轮时作答不了（快照是全空的默认值，拿它算出来的「都不匹配」只是没测过），
/// 于是返回空数组，让界面继续用引擎广播的那份徽标。
#[tauri::command(async)]
pub fn preview_match(
    state: State<'_, std::sync::Arc<AppState>>,
    payload: String,
) -> Result<String, String> {
    let profiles: Vec<Profile> = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
    let snap = {
        let eng = state.engine.lock().unwrap_or_else(|e| e.into_inner());
        if !eng.sampled() {
            return Ok("[]".to_string());
        }
        eng.snapshot.clone()
    };
    let evals: Vec<_> = profiles
        .iter()
        .map(|p| crate::conditions::eval_profile(p, &snap))
        .collect();
    serde_json::to_string(&evals).map_err(|e| e.to_string())
}

/// 前端读取全部在用网卡（有线 / 无线 / VPN），供面板与设置窗口的「网络硬件信息」列展示。
///
/// **返回列表的第一张一定是「在用的那张」**：判据只在 Rust 里有一份
/// （`automation::primary_nic` =
/// 走默认路由的非 VPN 网卡），这里把它转到首位，前端取 `nics[0]` 就行。让 JS 再实现一遍
/// 选主网卡的规则，会得到一份和「设为 DHCP」不一致的副本。
///
/// `async` 的理由同 `get_status`：枚举网卡要拉起子进程（平台层内有 TTL 缓存，
/// 但缓存缺失的那一次仍是 I/O），不能占住主线程。
#[tauri::command(async)]
pub fn get_interfaces(state: State<'_, std::sync::Arc<AppState>>) -> String {
    let mut nics = state.plat.list_interfaces();
    // 用户手动映射的隧道名优先级最高：盖过平台层的自动归属（"Clash" / "VPN"）。
    // 只在 IPC 边界套一次，平台枚举本身保持无状态。
    let tun = {
        let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        cfg.tunnel_names.clone()
    };
    if !tun.is_empty() {
        for n in nics.iter_mut() {
            if n.kind == crate::platform::NicKind::Vpn {
                if let Some(name) = tun.get(&n.name) {
                    n.app = Some(name.clone());
                }
            }
        }
    }
    let primary = crate::automation::primary_nic(&nics)
        .map(|p| p.name.clone())
        .and_then(|name| nics.iter().position(|n| n.name == name));
    if let Some(i) = primary {
        nics.rotate_left(i);
    }
    serde_json::to_string(&nics).unwrap_or_else(|_| "[]".to_string())
}

/// 前端触发「将当前网络设置成 DHCP」（与面板按钮同一入口）。
#[tauri::command(async)]
pub fn force_dhcp(state: State<'_, std::sync::Arc<AppState>>) -> Result<(), String> {
    state::post(&state, Msg::Action { kind: ActionKind::SetDhcp });
    Ok(())
}

/// 前端触发「强制探测当前网络」（与面板按钮同一入口）。
///
/// 结果不在这里返回：探测要几秒，完成后由 `netsense://action` 广播给前端做 toast。
#[tauri::command(async)]
pub fn probe_network(state: State<'_, std::sync::Arc<AppState>>) -> Result<(), String> {
    state::post(&state, Msg::Action { kind: ActionKind::Probe });
    Ok(())
}

/// 面板「恢复自动探测」：解除 DHCP 手动接管，立刻重新评估。
/// Resume automation: release the DHCP takeover and re-evaluate right away.
#[tauri::command(async)]
pub fn resume_automation(state: State<'_, std::sync::Arc<AppState>>) -> Result<(), String> {
    state::post(&state, Msg::Action { kind: ActionKind::Resume });
    Ok(())
}

/// 快速切换区「停用 / 启用」某条 Profile：只改 `enabled` 一个字段。
///
/// 不走 `save_profile`：面板手里的只是 `status_payload` 的视图，没有完整 Profile，
/// 整体覆盖会把编辑器草稿和别的字段冲掉。这里在配置副本上改单字段、整份校验后落盘，
/// 再 `Wake` 让引擎按新集合重新判定 —— 停用的那条不再命中，零命中时兜底照常接管。
/// Toggle a Profile's `enabled` flag without passing the whole Profile through IPC.
#[tauri::command(async)]
pub fn set_profile_enabled(
    state: State<'_, std::sync::Arc<AppState>>,
    id: String,
    enabled: bool,
) -> Result<(), String> {
    {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = cfg.clone();
        let slot = next
            .profile_by_id_mut(&id)
            .ok_or_else(|| i18n::tf("engine.unknown_profile", &[("name", &id)]))?;
        slot.enabled = enabled;
        next.validate()?;
        next.save(&state.config_path)?;
        *cfg = next;
        state.config_replaced();
    }
    state::post(&state, Msg::Wake);
    Ok(())
}

/// 前端读取完整配置（含 profile 全量字段），供编辑器加载与回填。
#[tauri::command]
pub fn get_config(state: State<'_, std::sync::Arc<AppState>>) -> String {
    let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
    let payload = json!({
        "schema": cfg.schema,
        "profiles": cfg.profiles,
        "fallback": cfg.fallback,
        "allowed_scripts": cfg.allowed_scripts,
        "tunnel_names": cfg.tunnel_names,
        "config_path": state.config_path.display().to_string(),
        // 代际号在这把锁内读（写者也在锁内自增，见 [`AppState::config_replaced`]）：
        // 编辑器拿到的「内容 + 号」是同一代，重读后不会把旧内容当成新的。
        "config_rev": state.config_rev.load(std::sync::atomic::Ordering::SeqCst),
    });
    serde_json::to_string(&payload).unwrap_or_default()
}

/// 保存/新增一个 Profile（按 `id` upsert）。payload = 一个完整的 Profile 对象。
///
/// 事务式更新：先在校验通过的副本上改，落盘成功后才替换内存态 —— 否则一次校验失败
/// 会把内存里的配置改脏，而磁盘上还是旧的，两边从此对不上。
/// 整体校验（而不是只校验这一条）是刻意的：rule id 在 Profile 内唯一、profile id 全局
/// 唯一，这些约束只有看整份配置才判得出来。
#[tauri::command(async)]
pub fn save_profile(
    state: State<'_, std::sync::Arc<AppState>>,
    payload: String,
) -> Result<(), String> {
    let profile: Profile = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
    if profile.id.trim().is_empty() {
        // 与校验器同一条文案：这里能报出 name，比校验器那条还具体一点。
        return Err(i18n::tf("cfg.no_id", &[("name", &profile.name)]));
    }
    let id = profile.id.clone();
    {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = cfg.clone();
        match next.profile_by_id_mut(&id) {
            Some(slot) => *slot = profile,
            None => next.profiles.push(profile),
        }
        next.validate()?;
        next.save(&state.config_path)?;
        *cfg = next;
        state.config_replaced();
    }
    // 落盘即唤醒引擎：由它统一做「重新评估 + 广播」，避免这里再广播一次
    //（两处广播会各采样一次网络状态，还会让前端看到两个先后顺序不确定的 status）。
    state::post(&state, Msg::Wake);
    Ok(())
}

/// 保存「Profile 之外」的全局项：零命中兜底（fallback）与脚本白名单。
///
/// 为什么单独一条命令：fallback 没有条件、不参与匹配也不参与冲突判定，把它塞进
/// Profile 就等于把「零命中时的处置」重新变成「一个可能命中的环境」，
/// 于是它不能跟着 `save_profile` 一起写。
/// payload = `{"fallback": FallbackConfig|null, "allowed_scripts": [abs path]}`。
#[tauri::command(async)]
pub fn save_global(
    state: State<'_, std::sync::Arc<AppState>>,
    payload: String,
) -> Result<(), String> {
    let patch: serde_json::Value = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
    // 缺字段即保留既有值：fallback 与 allowed_scripts 语义必须一致，绝不能因为一份
    // 不含某字段的保存就悄悄清掉用户之前的配置（否则保存全局项时会无声撤销零命中兜底
    // 或脚本白名单）。
    let (existing_fallback, existing_scripts, existing_tun) = {
        let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        (cfg.fallback.clone(), cfg.allowed_scripts.clone(), cfg.tunnel_names.clone())
    };
    let fallback: Option<FallbackConfig> = match patch.get("fallback") {
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| format!("fallback: {}", e))?,
        None => existing_fallback,
    };
    let scripts: Vec<String> = patch
        .get("allowed_scripts")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or(existing_scripts);
    let tun: HashMap<String, String> = patch
        .get("tunnel_names")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or(existing_tun);
    {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = cfg.clone();
        next.fallback = fallback;
        next.allowed_scripts = scripts;
        next.tunnel_names = tun;
        next.validate()?;
        next.save(&state.config_path)?;
        *cfg = next;
        state.config_replaced();
    }
    state::post(&state, Msg::Wake);
    Ok(())
}

/// 删除一个 Profile 并写回磁盘。
#[tauri::command(async)]
pub fn delete_profile(
    state: State<'_, std::sync::Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = cfg.clone();
        let before = next.profiles.len();
        next.profiles.retain(|p| p.id != id);
        if next.profiles.len() == before {
            return Err(i18n::tf("engine.unknown_profile", &[("name", &id)]));
        }
        next.save(&state.config_path)?;
        *cfg = next;
        state.config_replaced();
    }
    state::post(&state, Msg::Wake);
    Ok(())
}

/// 请求「立即应用」某个 Profile。
///
/// 这条命令**不**绕过条件判定：引擎仍会按该 Profile 自己的 Rules/Conditions 决定跑
/// THEN 还是 ELSE，并且当前存在冲突时直接拒绝（否则用户可以绕过「多命中不自动选择」
/// 这条核心约束）。详见 `engine::manual_apply`。
#[tauri::command(async)]
pub fn apply_profile(
    state: State<'_, std::sync::Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    state::post(&state, Msg::Apply { id });
    Ok(())
}

/// 显示主编辑器窗口。
#[tauri::command]
pub fn open_editor(state: State<'_, std::sync::Arc<AppState>>) {
    if let Some(app) = state.app.get() {
        crate::popup::show_main(app);
    }
}

/// 隐藏主编辑器窗口（收回菜单栏常驻，不退出应用）。
#[tauri::command]
pub fn close_editor(state: State<'_, std::sync::Arc<AppState>>) {
    if let Some(app) = state.app.get() {
        if let Some(w) = app.get_webview_window(crate::popup::MAIN_LABEL) {
            let _ = w.hide();
        }
    }
}

/// 显示软件配置窗口（面板的「设置」按钮调用）。
#[tauri::command]
pub fn open_settings(state: State<'_, std::sync::Arc<AppState>>) {
    if let Some(app) = state.app.get() {
        crate::popup::show_settings(app);
    }
}

/// 隐藏软件配置窗口（收回菜单栏常驻，不退出应用）。
///
/// 隐藏前先记一笔窗口几何：软件配置窗口是无边框的，关闭只走这个 IPC（没有原生标题栏可点），
/// 若不在这里记，原生 `CloseRequested` 那条 `remember_geometry` 永远触发不到 —— 用户拖好的
/// 大小与位置下次打开就全丢了。见 `popup::apply_geometry` / `popup::apply_spot`。
#[tauri::command]
pub fn close_settings(state: State<'_, std::sync::Arc<AppState>>) {
    if let Some(app) = state.app.get() {
        if let Some(w) = app.get_webview_window(crate::popup::SETTINGS_LABEL) {
            // 关掉（收回托盘）= 记下窗口几何，下次打开照原样恢复（见 crate::popup::apply_geometry）。
            crate::popup::remember_geometry(&w);
            let _ = w.hide();
        }
    }
}

/// 退出应用（同时停掉 SSID 监视线程与引擎线程）。
#[tauri::command]
pub fn quit_app(state: State<'_, std::sync::Arc<AppState>>) {
    if let Some(app) = state.app.get() {
        // 必须走 request_quit：它会置位 QUITTING，否则 run() 里的
        // ExitRequested 守卫会把这次退出也拦下（应用将无法退出）。
        state::request_quit(app, &state);
    }
}

/// 用系统默认程序打开日志目录（面板与软件配置窗口都有这个入口）。
#[tauri::command(async)]
pub fn open_logs() -> Result<(), String> {
    let dir = crate::log::log_dir();
    let text = dir.display().to_string();
    // 回给前端的是**已翻译**的一句：这条会被原样弹成 toast，界面并不会再替它套模板。
    crate::platform::open_path(&text)
        .map_err(|e| i18n::tf("notify.open_failed", &[("path", &text), ("error", &e)]))
}

/// 日志窗口：列出目录里的日志文件（新→旧）连同目录本身。
///
/// 目录一并返回，是因为它可能不是配置里写的那个：日志目录不可写时 `log::init` 会退到
/// 系统临时目录，界面若自己拼路径就会把人引到一个根本没有日志的地方。
#[tauri::command(async)]
pub fn get_log_files() -> serde_json::Value {
    json!({
        "log_dir": crate::log::log_dir().display().to_string(),
        "files": log::list_files(),
        "max_lines": log::MAX_TAIL_LINES,
    })
}

/// 读取某个日志文件的尾部若干行。
///
/// 界面只能给文件名，不能给路径 —— 名字的形状在 `log::read_tail` 里重新校验一次，
/// 所以这条命令没有「把任意文件内容读进界面」的入口。
#[tauri::command(async)]
pub fn read_log(name: String, lines: Option<usize>) -> Result<serde_json::Value, String> {
    let content = log::read_tail(&name, lines.unwrap_or(500).min(log::MAX_TAIL_LINES))?;
    serde_json::to_value(content).map_err(|e| e.to_string())
}

/// 显示日志窗口。
#[tauri::command]
pub fn open_log_viewer(state: State<'_, std::sync::Arc<AppState>>) {
    if let Some(app) = state.app.get() {
        crate::popup::show_logs(app);
    }
}

/// 隐藏日志窗口（收回菜单栏常驻，不退出应用）。
#[tauri::command]
pub fn close_log_viewer(state: State<'_, std::sync::Arc<AppState>>) {
    if let Some(app) = state.app.get() {
        if let Some(w) = app.get_webview_window(crate::popup::LOGS_LABEL) {
            let _ = w.hide();
        }
    }
}

/// 隐藏「配置已应用」结果弹窗窗口（用户点「关闭」时调用，不退出应用）。
///
/// 这扇窗独立于编辑器 / 托盘面板之外，常驻置顶、不抢焦点；点关闭只是把它收起来，
/// 下一轮应用会再次由 `emit_applied` 把它叫出来。
#[tauri::command]
pub fn close_applied(state: State<'_, std::sync::Arc<AppState>>) {
    if let Some(app) = state.app.get() {
        if let Some(w) = app.get_webview_window(crate::popup::APPLIED_LABEL) {
            let _ = w.hide();
        }
    }
}

/// 取最近一次「配置已应用」的结果载荷；还没有过任何一轮应用时为 `null`。
///
/// 结果弹窗窗口用它补上事件广播的时序洞：窗口启动即创建，但页面要过一会儿才加载完、
/// 才注册上监听，而引擎的第一轮 pass 就跑在它之前 —— 那一发广播送不到。页面加载完
/// 主动来取一份，就不必指望「广播那一刻页面恰好在线」（对应
/// `AppState::last_applied`，由 `engine::emit_applied` 写入）。
#[tauri::command]
pub fn get_last_applied(
    state: State<'_, std::sync::Arc<AppState>>,
) -> Option<serde_json::Value> {
    state
        .last_applied
        .lock()
        .ok()
        .and_then(|v| v.as_ref().cloned())
}

/// 前端读取已保存无线网络列表（填充编辑器下拉）。
///
/// `async` 不是可选项：`list_known_ssids` 会拉起系统子进程（macOS 上
/// `networksetup -listpreferredwirelessnetworks`），而非 async 命令跑在主线程，
/// 编辑器一打开就会把主线程按住几百毫秒（见 DEVELOPMENT.md §9.6 第 5 条）。
#[tauri::command(async)]
pub fn get_networks(state: State<'_, std::sync::Arc<AppState>>) -> Vec<String> {
    // 走 TTL 缓存：这份清单只在用户连过新网络之后才会变，而枚举它要拉一次子进程。
    // 详见 `platform::cached_known_ssids`。
    crate::platform::cached_known_ssids(&state.plat)
}

/// 本机**装着**的网卡（含现在没插线、没连上的），填充编辑器的接口条件下拉。
///
/// 与 `get_interfaces` 的分工照 [`crate::platform::NetworkPlatform::list_adapters`]：
/// 那条回答「现在连着哪些网」（面板与硬件列），这条回答「有哪几口可以选」（下拉）。
/// 下拉用前者的话，拔了网线就只剩 `en0`，用户没法提前给另一个口配好网络。
///
/// 只填 `name` / `label` / `kind` / `up`，地址类字段一律 `None`。`async` 的理由同
/// `get_networks`：枚举要拉系统子进程，而且这里刻意不套 TTL 缓存 —— 刚插上扩展坞之后
/// 那一次刷新就该看到新口。
#[tauri::command(async)]
pub fn get_adapters(state: State<'_, std::sync::Arc<AppState>>) -> Vec<NicInfo> {
    state.plat.list_adapters()
}

/// 本机打印机清单（编辑器里「设为默认打印机」的候选，含现在哪台是默认）。
///
/// 空数组是合法答案：这台机器可能没有打印机，也可能打印子系统没在跑。界面因此把这一栏
/// 留成可手输，而不是转成「加载失败」。`async` 的理由同 `get_networks` —— 枚举要拉子进程。
#[tauri::command(async)]
pub fn get_printers(state: State<'_, std::sync::Arc<AppState>>) -> Vec<PrinterInfo> {
    // 走 TTL 缓存：接一台新打印机是分钟级的事，而枚举它（Windows 上是 CIM 查询）要
    // 一次完整的子进程冷启动。详见 `platform::cached_printers`。
    crate::platform::cached_printers(&state.plat)
}

/// 本机已装程序清单（编辑器里启动程序动作的候选）。
///
/// 空数组是合法答案：枚举范围是「有启动意图登记」的那些（macOS 的 `.app`、Windows
/// 开始菜单的快捷方式、Linux 的 `.desktop`），一台干净机器上一条都没有是可能的。
/// 界面因此把这栏留成可手输，另一个入口是 [`pick_app`]（磁盘上任意一个程序）。
/// `async` 的理由同 `get_networks` —— 枚举要拉子进程或遍历目录。
#[tauri::command(async)]
pub fn get_installed_apps(state: State<'_, std::sync::Arc<AppState>>) -> Vec<AppEntry> {
    // 走 TTL 缓存：这是开屏最贵的那一项（Windows 上要递归遍历两个开始菜单目录找 .lnk），
    // 而它的答案在装新程序之前不会变。详见 `platform::cached_apps`。
    crate::platform::cached_apps(&state.plat)
}

/// 编辑器开屏一次性枚举：已保存网络 / 在用网卡 / 本机网卡 / 打印机。
///
/// 把原本要发的四条 IPC（`get_networks` / `get_interfaces` / `get_adapters` /
/// `get_printers`）合成一条，省下四趟往返 —— 面板因此更早拿到候选。四条各自背后的
/// 子进程采样在内部**并发**跑（`std::thread::scope`），不比前端原本的 `Promise.all`
/// 慢。
///
/// ⚠️ 合并时**必须照旧走那两个 TTL 缓存**（`cached_known_ssids` / `cached_printers`，
/// 见 [`crate::platform::ENUM_CACHE_TTL`]）：原先 `get_networks` / `get_printers`
/// 两条命令是各自套着它们的，直接改调 `plat.list_known_ssids()` / `list_printers()`
/// 会把缓存绕过去 —— 于是第二次及以后开屏都要重起一遍子进程（Windows 上打印机那趟是
/// CIM 查询，最慢的一项），比合并之前更慢。合成的那一刻最容易丢的就是这类"命令层才
/// 有的包装"。
///
/// 并发**不等于**省下冷启动：这四条是四条各自独立的 PowerShell，同时起只是让它们的
/// 冷启动在时间上重叠，首屏等待由「最慢那条」决定，而不是「四条之和」。真正省掉它们
/// 的只有缓存命中，以及在首屏之外补拉。
///
/// 已装程序**不**在这里：它最慢（Windows 扫开始菜单 5–15 秒），编辑器仍在后台补拉
/// （见前端 `loadInstalledApps`），不进首屏关键路径 —— 这条合成命令因此只覆盖那四项。
#[tauri::command(async)]
pub fn get_editor_enumerations(state: State<'_, std::sync::Arc<AppState>>) -> String {
    let plat = &state.plat;
    let enums = std::thread::scope(|s| {
        // 四条枚举互相独立、各自只做只读采样，并发跑可以让 Windows 上多条 PowerShell
        // 冷启动在时间上重叠，首屏等待由「最慢那条」决定而不是「五条之和」。
        let h_net = s.spawn(|| crate::platform::cached_known_ssids(plat));
        let h_if = s.spawn(|| plat.list_interfaces());
        let h_ad = s.spawn(|| plat.list_adapters());
        let h_pr = s.spawn(|| crate::platform::cached_printers(plat));
        EditorEnumerations {
            networks: h_net.join().unwrap_or_default(),
            interfaces: h_if.join().unwrap_or_default(),
            adapters: h_ad.join().unwrap_or_default(),
            printers: h_pr.join().unwrap_or_default(),
        }
    });
    serde_json::to_string(&enums).unwrap_or_else(|_| "{}".to_string())
}

/// 弹系统自己的文件选择器挑一个程序，返回其路径；用户取消 → `None`。
///
/// `async` 不是可选项：这是**模态**对话框，会阻塞到用户做出选择（可能好几分钟），
/// 而非 async 命令跑在主线程，等待期间整个界面会失去响应。
#[tauri::command(async)]
pub fn pick_app(state: State<'_, std::sync::Arc<AppState>>) -> Result<Option<String>, String> {
    state.plat.pick_app()
}

/// 编辑器脚本路径那一行的「浏览…」：系统文件选择器挑一个脚本文件，把路径抄进输入框。
/// 取消 → `Ok(None)`，界面什么都不做；起不来 → 原样报错。
/// 与 `pick_app` 同一条纪律：这里只**填路径**，能不能执行由 `AllowedScripts` 在真正运行时判定。
#[tauri::command(async)]
pub fn pick_script(state: State<'_, std::sync::Arc<AppState>>) -> Result<Option<String>, String> {
    state.plat.pick_script()
}

/// Read-only trust probe used right after the editor's script picker: can this path run as-is?
/// 只读授信判定：编辑器选完脚本后立刻问一句「这条路径现在能跑吗」。
///
/// The engine's own resolver and allow-list must answer — a frontend reimplementation would
/// drift on canonical paths and path-component prefixes, turning the warning into a lie.
/// 判定必须复用引擎执行时的那套 resolve + is_script_allowed；前端另写一份会在 canonical
/// 路径、按路径分量前缀这些细节上分叉，提示就成了假话。
#[tauri::command(async)]
pub fn is_script_trusted(
    state: State<'_, std::sync::Arc<AppState>>,
    path: String,
) -> bool {
    let allowed = {
        let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        AllowedScripts {
            scripts_dir: state.scripts_dir.clone(),
            explicit: cfg.allowed_scripts.clone(),
        }
    };
    is_script_allowed(&resolve_script(&path, &allowed), &allowed)
}

/// Add one script path to the explicit allow-list after the user confirms the picker warning.
/// 用户在「此脚本当前不会被执行」的确认窗里点允许后，把这条路径单独登记进白名单。
///
/// Canonicalize first: the engine compares canonical paths, so storing the spelled path would
/// leave a rule that never matches (symlinks, `..`, trailing dots all break it).
/// 先 canonical 再登记：引擎按 canonical 路径比对，存拼写形式会留下一条永远命不中的规则
/// （符号链接、`..`、尾部句点都会踩到）。
///
/// Whole-config replacement, same as `save_script`: fallback and tunnel_names must survive,
/// otherwise a later "save global" in the editor would silently drop what was just added.
/// 与 `save_script` 同一套整体替换语义：fallback / tunnel_names 必须原样带上，
/// 否则编辑器随后「保存全局项」会把刚加的这条悄悄抹掉。
#[tauri::command(async)]
pub fn trust_script(
    state: State<'_, std::sync::Arc<AppState>>,
    path: String,
) -> Result<String, String> {
    let abs = std::path::Path::new(path.trim())
        .canonicalize()
        .map_err(|_| i18n::t("editor.script_trust_missing"))?;
    if !abs.is_file() {
        return Err(i18n::t("editor.script_trust_missing"));
    }
    let abs = abs.display().to_string();
    {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = cfg.clone();
        next.allowed_scripts = allowed_scripts_with(&next, &abs);
        next.validate()?;
        next.save(&state.config_path)?;
        *cfg = next;
        state.config_replaced();
    }
    state::post(&state, Msg::Wake);
    Ok(abs)
}

/// Return a copy of the allow-list with `path` present, without touching the input.
/// 返回加上 `path` 后的白名单副本，不改入参 —— 纯函数，单测可钉住「不重复 / 不误删」。
fn allowed_scripts_with(cfg: &Config, path: &str) -> Vec<String> {
    let mut scripts = cfg.allowed_scripts.clone();
    if !scripts.iter().any(|p| p == path) {
        scripts.push(path.to_string());
    }
    scripts
}

/// 设置里「默认脚本文件夹」的「选择文件夹」：系统目录选择器。取消 → `Ok(None)`。
#[tauri::command(async)]
pub fn pick_script_folder(
    state: State<'_, std::sync::Arc<AppState>>,
) -> Result<Option<String>, String> {
    state.plat.pick_script_folder()
}

/// Resolve the default script folder: the configured path wins, otherwise the
/// `<config>/scripts` directory next to the automation configuration.
///
/// 默认脚本文件夹只有这一处解析：读取、写入、建脚本、打开文件夹都走它。
/// 空串也按「没设置」处理，免得界面或手改配置留下一个指向当前目录的空路径。
fn script_folder_path(configured: Option<&str>, fallback: &Path) -> PathBuf {
    configured
        .filter(|p| !p.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| fallback.to_path_buf())
}

/// 新建脚本的**默认存储文件夹**。缺省 = 自动化配置旁的 `<config>/scripts` —— 那正是
/// 引擎已经授信的目录；返回值永远是绝对路径，界面照它回显。
#[tauri::command]
pub fn get_script_folder(state: State<'_, std::sync::Arc<AppState>>) -> String {
    let configured = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .script_dir
        .clone();
    script_folder_path(configured.as_deref(), &state.scripts_dir)
        .display()
        .to_string()
}

/// 设「默认脚本文件夹」：`path` 必须是绝对路径（`""` = 恢复缺省，走配置旁的 scripts）。
/// 落盘走 `AppConfig::save`（原子写 + fsync），并当场 `clamped()` —— 手填的坏值不会
/// 留到下一次启动才被收掉，界面按返回值回显的就是落盘后的真值。
#[tauri::command(async)]
pub fn set_script_folder(
    state: State<'_, std::sync::Arc<AppState>>,
    path: String,
) -> Result<String, String> {
    let next = if path.trim().is_empty() {
        None
    } else {
        let p = std::path::PathBuf::from(path.trim());
        if !p.is_absolute() {
            return Err(i18n::t("sett.script_folder_bad"));
        }
        Some(p.display().to_string())
    };
    {
        let mut s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut cfg = s.clone();
        cfg.script_dir = next.clone();
        cfg.save(&state.settings_path)?;
        *s = cfg;
    }
    Ok(script_folder_path(next.as_deref(), &state.scripts_dir)
        .display()
        .to_string())
}

/// Open the default script folder in the system file manager so the scripts
/// inside can be managed directly. The folder is resolved on the backend with
/// the same helper as `get_script_folder`; the frontend never builds the path.
///
/// 设置页「打开文件夹」：路径由后端按当前设置现算，前端不自己拼 —— 界面显示的
/// 和实际打开的必须是同一个目录。目录还不存在时先建好：新安装或刚改过设置也能
/// 直接点开，不必先新建一个脚本才有目录。创建失败同样按 `notify.open_failed` 报，
/// 用户看到的错误里带着目标路径，便于排查是权限还是路径写错。
#[tauri::command(async)]
pub fn open_script_folder(state: State<'_, std::sync::Arc<AppState>>) -> Result<(), String> {
    let configured = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .script_dir
        .clone();
    let dir = script_folder_path(configured.as_deref(), &state.scripts_dir);
    let text = dir.display().to_string();
    std::fs::create_dir_all(&dir)
        .map_err(|e| i18n::tf("notify.open_failed", &[("path", &text), ("error", &e.to_string())]))?;
    crate::platform::open_path(&text)
        .map_err(|e| i18n::tf("notify.open_failed", &[("path", &text), ("error", &e)]))
}

/// 纯文件名校验：只接受一段普通文件名，不接受任何能改变落盘位置的写法。
///
/// 路径分隔符与 `..` 必须挡住 —— 这是「新建脚本」变成任意路径写入的口子；
/// `.` / `..` / 空串挡住 —— 那些指向目录而不是文件。反向的 NUL 也要挡，
/// 免得 Rust 侧接受、Windows 侧在拼路径时截断出一个意料之外的文件。
fn valid_script_name(raw: &str) -> bool {
    let name = raw.trim();
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && !name.contains("..")
}

/// 在「默认脚本文件夹」里新建一个脚本文件，并把它登记进 `config.allowed_scripts`。
///
/// 两步必须都在、且顺序固定：**先写盘成功，再登记白名单** —— 反过来会在写失败时
/// 留下一条指向不存在文件的白名单项，用户照着它排查「脚本为什么没跑」。
/// 登记的是绝对路径：`resolve_script` 对绝对路径原样返回，`is_script_allowed` 按
/// canonical 路径比对，两者对同一份文件 —— 这正是那条安全边界要求的同源。
///
/// `name` 只接受**纯文件名**：无路径分隔符、无 `..`、非空。目录由后端决定（默认脚本
/// 文件夹），前端拼的路径一律不接受 —— 否则一次「新建脚本」就等于一次任意路径写入。
#[tauri::command(async)]
pub fn save_script(
    state: State<'_, std::sync::Arc<AppState>>,
    name: String,
    content: String,
) -> Result<String, String> {
    let name = name.trim();
    if !valid_script_name(name) {
        return Err(i18n::t("editor.script_bad_name"));
    }
    let configured = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .script_dir
        .clone();
    let dir = script_folder_path(configured.as_deref(), &state.scripts_dir);
    std::fs::create_dir_all(&dir)
        .map_err(|e| i18n::tf("upd.script_write", &[("prefix", "folder"), ("error", &e.to_string())]))?;
    let path = dir.join(name);
    std::fs::write(&path, content.as_bytes())
        .map_err(|e| i18n::tf("upd.script_write", &[("prefix", "script"), ("error", &e.to_string())]))?;
    // 可执行位：macOS / Linux 直接 exec 脚本，缺了这一位就是权限拒绝。
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path)
            .map_err(|e| e.to_string())?
            .permissions()
            .mode();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode | 0o111))
            .map_err(|e| e.to_string())?;
    }
    let abs = path.canonicalize().unwrap_or(path).display().to_string();

    // 白名单登记：整体替换语义，必须把 fallback / tunnel_names 一起带上（同 save_global）。
    {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = cfg.clone();
        if !next.allowed_scripts.iter().any(|p| p == &abs) {
            next.allowed_scripts.push(abs.clone());
        }
        next.validate()?;
        next.save(&state.config_path)?;
        *cfg = next;
        state.config_replaced();
    }
    state::post(&state, Msg::Wake);
    Ok(abs)
}

/// 切换 UI 语言并写回软件配置（`language` 字段）。
///
/// `code` 为 `"system"` 时是「跟随系统」：字段从 `settings.json` 里**删掉**（缺省就是
/// 跟随，配置里不留一个会被误当成硬编码的值），本次生效的语言现问操作系统。
///
/// 与自动化配置无关，所以它**不**经过 `Config`：换语言不该让热重载引擎、更不该让
/// 一次网络重评估被触发（那是「改菜单语言，结果 IP 被重新下发了一遍」的来源）。
/// 这里显式广播一次状态，是因为没有别的路径会替我们广播 —— 前端靠 `status_payload`
/// 里的 `language` 判断要不要重拉 `get_strings`。
#[tauri::command(async)]
pub fn set_language(
    state: State<'_, std::sync::Arc<AppState>>,
    code: String,
) -> Result<(), String> {
    let follow_system = code.eq_ignore_ascii_case("system");
    let lang = if follow_system {
        i18n::Language::from_code(&crate::platform::system_ui_language().unwrap_or_default())
    } else {
        i18n::Language::from_code(&code)
    };
    // 先落盘，再切字典。反过来的话，一次写失败（只读目录、权限）会在 `?` 处提前返回，
    // 而全局字典已经换好了：托盘不重设、广播不发、设置也没存住 —— 同一份界面停在两种
    // 语言里，且再点一次也修不回来（字典没法回退）。存不上就当这次没发生。
    {
        let mut s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = s.clone();
        next.language = if follow_system {
            None
        } else {
            Some(lang.code().to_string())
        };
        next.save(&state.settings_path)?;
        *s = next;
    }
    i18n::set_language(lang);
    log::info(&i18n::tf("notify.language_set", &[("lang", lang.code())]));
    // 托盘 tooltip 是 `build_tray` 当场求值出来的字符串，字典换了它不会自己换 ——
    // 面板文案走广播（下面那条），托盘只能在这里重设。
    if let Some(app) = state.app.get() {
        crate::tray::refresh_tooltip(app);
    }
    crate::state::publish_status(state.inner());
    Ok(())
}

/// 界面现在该用哪套配色：`"light"` 或 `"dark"`。
///
/// 给的是**算出来的那一套**，不是 `settings.json` 里存的那一档：`system` 这一档要说清
/// 「现在是浅色还是深色」必须问操作系统，而那一句问话属于后端 —— 决定在这里做一次，
/// 四座窗口才拿得到同一份答案，不必在 CSS 里让每座窗口各自解释一遍
/// `prefers-color-scheme`（见 [`crate::platform::NetworkPlatform::ui_prefers_dark`]）。
#[tauri::command(async)]
pub fn get_theme(state: State<'_, std::sync::Arc<AppState>>) -> String {
    let setting = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .theme
        .clone();
    crate::appconfig::theme_now(&setting).to_string()
}

/// 切换界面配色并写回软件配置（`theme` 字段）。
///
/// 存的是用户选的**那一档**（`system` / `light` / `dark`），返回值才是当下生效的那套：
/// 系统把深色换成浅色时，配置文件里那句 `system` 不该跟着改口。
///
/// 与语言同一条判据：它不碰 `config.json`，因此不触发热重载与网络重评估；改完只广播一次
/// `netsense://status`，前端比着载荷里的 `theme` 换掉 `<html data-theme>`。
///
/// 认不出的 `code` 一律拒绝，而不是退回默认档：这一句改的是用户刚刚点中的那个选项，
/// 界面发出一个后端不认的值说明前端有 bug，静默收下只会把它藏起来。
#[tauri::command(async)]
pub fn set_theme(
    state: State<'_, std::sync::Arc<AppState>>,
    code: String,
) -> Result<String, String> {
    if !crate::appconfig::THEMES.contains(&code.as_str()) {
        return Err(i18n::t("sett.theme_rejected"));
    }
    let next = code.clone();
    {
        let mut s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut cfg = s.clone();
        cfg.theme = next;
        cfg.save(&state.settings_path)?;
        *s = cfg;
    }
    let now = crate::appconfig::theme_now(&code);
    log::info(&i18n::tf("notify.theme_set", &[("theme", now)]));
    crate::state::publish_status(state.inner());
    Ok(now.to_string())
}

/// 当前安装的版本号（编译期写死进二进制的 `CARGO_PKG_VERSION`）。
///
/// 单独成一个命令，是有意的：托盘面板标题上的版本号**不该**依赖 [`get_app_settings`]
/// —— 那个命令要读很多路径（配置 / 日志 / 备份 / 脚本目录），任一平台相关的文件操作
/// 失败都会被前端 `.catch` 静默吞掉，结果就是标题版本号整段空白（v1.8.8 在 Windows 上
/// 就是这么没显示出来的）。版本号是该「永远能说出口」的那句话，所以走一条最轻、几乎不会
/// 失败的路径。
#[tauri::command(async)]
pub fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// 软件配置窗口的一次性快照：能改的、只能看的、以及它们在各平台上的真实位置。
///
/// `autostart` 是**问操作系统**问出来的，不是读配置文件读出来的（见 `appconfig` 模块头）；
/// 问不出来时 `autostart` 给 `false`、原因放进 `autostart_error`，界面因此不会显示一个
/// 假的关闭态而不给解释。
#[tauri::command(async)]
pub fn get_app_settings(state: State<'_, std::sync::Arc<AppState>>) -> String {
    let (
        language,
        language_auto,
        theme,
        log_retention_days,
        // Same defensive normalization as theme: the stored value is already clamped
        // on load, but the read boundary guarantees the dropdown only ever sees one
        // of the four legal values.
        // 与 theme 同样的边界归一：落盘时已夹过，但读取边界再保证一次，
        // 下拉永远只会拿到四个合法值之一。
        log_level,
        silent_execution,
        update_mirror,
        dns_fallback,
        show_applied_popup,
        public_ip_lookup,
    ) = {
        let s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        (
            i18n::current().code().to_string(),
            s.language.is_none(),
            crate::appconfig::normalize_theme(&s.theme).to_string(),
            s.log_retention_days,
            crate::appconfig::normalize_log_level(&s.log_level).to_string(),
            s.silent_execution,
            s.update_mirror.clone(),
            s.dns_fallback.clone(),
            s.show_applied_popup,
            s.public_ip_lookup,
        )
    };
    let (autostart_on, autostart_error) = match crate::appconfig::autostart_enabled() {
        Ok(on) => (on, None),
        Err(e) => (false, Some(e)),
    };
    let config_dir = state
        .config_path
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    // 备份目录只做「报路径」，不做创建：这个命令每次窗口获得焦点都会跑一遍。
    let backup_dir = crate::backup::dir(&backup_sources(&state)).display().to_string();
    // 代理只报存下来的那一态，不在这里探测系统：这个命令每次窗口获得焦点都会跑一遍，
    // 而「读一次系统代理」在 Linux 上是好几条 `gsettings` 进程。实况走 `get_proxy_state`。
    let (proxy_mode, proxy_url, mirror_presets, mirror_hidden_count, mirror_presets_all) = {
        let s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let (mode, url) = match &s.proxy {
            crate::netproxy::ProxySetting::Direct => ("direct", None),
            crate::netproxy::ProxySetting::System => ("system", None),
            crate::netproxy::ProxySetting::Manual { url } => ("manual", Some(url.clone())),
        };
        (
            mode,
            url,
            s.mirror_presets(),
            s.mirror_hidden.len(),
            crate::appconfig::AppConfig::mirror_presets_all(),
        )
    };
    let payload = json!({
        "language": language,
        "language_auto": language_auto,
        // 存下来的那一档（system / light / dark），不是当下渲染的那套：后者要问操作系统，
        // 而这个命令每次窗口获得焦点都会跑一遍（同下面 proxy 那句理由）。界面渲染用的
        // 具体值走 `get_theme`，这里只负责把下拉放回用户选过的位置。
        "theme": theme,
        "autostart": autostart_on,
        "autostart_error": autostart_error,
        "config_path": state.config_path.display().to_string(),
        "config_dir": config_dir,
        // 受信的脚本目录：`run_script` 的白名单规则里有一项是「这个目录之下的都放行」，
        // 而它跟着自动化配置文件走，界面自己拼出来的分隔语不一定对（Windows 是反斜杠）。
        "scripts_dir": state.scripts_dir.display().to_string(),
        "backup_dir": backup_dir,
        "proxy_mode": proxy_mode,
        "proxy_url": proxy_url,
        "settings_path": state.settings_path.display().to_string(),
        "log_dir": crate::log::log_dir().display().to_string(),
        "log_retention_days": log_retention_days,
        // The stored level, so the dropdown returns to where the user left it:
        // without this field the window would always open on "info" even after a
        // debug session was saved.
        // 存下来的那一档：设置窗口每次获得焦点都会重跑这个命令，下拉按它回显 ——
        // 少了这个字段，存过 debug 之后再开窗口也会永远停在「标准」。
        "log_level": log_level,
        "min_retention_days": crate::appconfig::MIN_LOG_RETENTION_DAYS,
        "max_retention_days": crate::appconfig::MAX_LOG_RETENTION_DAYS,
        "priv": priv_channel().code(),
        "platform": platform_name(),
        "version": env!("CARGO_PKG_VERSION"),
        // 最近一次检查更新的时刻（进程内存，可能为 None）：About 的「上次检查」。
        // Time of the last update check (in-memory, may be None): About's "last checked".
        "checked_at": state.last_update_check.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        "silent_execution": silent_execution,
        // 镜像给前端的是「前缀字符串」或空串：下拉要按这个值回显，而 `UpdateMirror`
        // 自己的序列化形状（一个带标签的对象）对界面没有意义。
        "update_mirror": mirror_string(&update_mirror),
        // 预置镜像给界面的是**可见的那一份**（代码常量减去用户删掉的）：删过一个之后
        // 这份列表就与代码常量不同，而窗口聚焦会再跑一次这个命令 —— 界面每次按它重建
        // 下拉，而不是进页面时填一次。`mirror_hidden_count` 只为「恢复」链接的显隐。
        "mirror_presets": mirror_presets,
        "mirror_hidden_count": mirror_hidden_count,
        // 完整的预置清单（不受删除影响）：界面据此区分「预置」与「用户自定义」，
        // 非大陆时把预置行收起、自定义行仍显示。
        "mirror_presets_all": mirror_presets_all,
        // DNS 兜底给界面的是「开关 + 逗号分隔的一串」：`DnsFallback` 自己的序列化形状
        // 带 `skip_serializing_if`，空列表会被整个省略，界面就得处理第三种状态。
        "dns_fallback_enabled": dns_fallback.enabled,
        "dns_fallback_servers": dns_fallback.servers.join(","),
        // 应用后是否弹结果弹窗：默认开启；前端把它做成一个开关，关掉后自动与手动
        // 两条应用路径都不再弹 `netsense://applied` 弹窗（仍走 toast）。
        "show_applied_popup": show_applied_popup,
        // 出口 IP 是否允许查询（默认开）。关掉时前端不再发 probe_public_ip，
        // 这既省掉一次对外披露公网 IP，也让「—」有明确解释。
        "public_ip_lookup": public_ip_lookup,
    });
    serde_json::to_string(&payload).unwrap_or_default()
}

/// 打开 / 关闭「登录时启动」。返回系统里**实际**的状态，界面按它回显。
///
/// 不要 `State`：这项设置的真相在操作系统那边，本进程的内存态里没有它的位置。
#[tauri::command(async)]
pub fn set_autostart(enable: bool) -> Result<bool, String> {
    let now = crate::appconfig::set_autostart(enable)?;
    // 两条 key 而不是一条带 `{state}` 的：占位符里塞 "on"/"off" 会让日志在
    // 中文界面下变成「开机启动已设置为 on」这种半截翻译。
    log::info(&i18n::t(if now {
        "notify.autostart_on"
    } else {
        "notify.autostart_off"
    }));
    Ok(now)
}

/// 撤销 macOS 的免密通道：删掉白名单包装脚本与 `/etc/sudoers.d/netsense`，需要一次授权。
///
/// 这条命令只负责「撤」。重新装上不需要单独入口 —— 通道不在的时候，下一次应用配置会
/// 在那个本来就要弹的授权框里顺手装好（见 `platform::macos::exec_ops_bootstrap`），
/// 所以撤销之后不会「再也装不上」，而重新安装始终需要用户当场输一次密码。
#[tauri::command(async)]
pub fn uninstall_priv_channel() -> Result<(), String> {
    crate::platform::uninstall_priv_channel()?;
    log::info(&i18n::t("notify.priv_removed"));
    Ok(())
}

/// 切换「静默执行」：开启时尽量建立免密通道（Windows 常驻 helper / macOS sudoers /
/// Linux sudo），之后应用网络配置不再逐次弹 UAC / 授权框；关闭时只改偏好，不撤销已建立的通道。
///
/// 开启后若通道建立失败（用户取消那次授权、或平台不支持），设置仍然保存，但 `priv` 会回落成
/// `prompt` 让界面如实反映 —— 下一次应用仍会走原生授权，而不是静默失败。返回当前的
/// `priv` 通道状态，界面据此刷新「提权通道」那一行。
#[tauri::command(async)]
pub fn set_silent_execution(
    state: State<'_, std::sync::Arc<AppState>>,
    enable: bool,
) -> Result<String, String> {
    {
        let mut s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = s.clone();
        next.silent_execution = enable;
        next.save(&state.settings_path)?;
        *s = next;
    }
    if enable {
        // 日志文案复用既有 key（与 macos.rs 的通道安装同源）：这三条本就是同一件事的
        // 结果，各写一份新 key 只会让同一个语义在字典里出现两次。
        if let Err(e) = crate::platform::install_priv_channel() {
            // 保存照常成功：通道没建起来只是退回逐次授权，不该让这次切换看起来像失败。
            log::warn(&crate::i18n::tf("notify.priv_unverified", &[("error", &e)]));
        } else {
            log::info(&crate::i18n::t("notify.priv_installed"));
        }
    }
    crate::state::publish_status(state.inner());
    Ok(crate::platform::priv_channel().code().to_string())
}

/// 切换「应用配置后是否弹结果弹窗」。默认开启；关掉后自动与手动两条应用路径都不再弹
/// `netsense://applied` 弹窗（仍走 toast）。它只改偏好，不触及任何网络的匹配与下发内容。
#[tauri::command(async)]
pub fn set_show_applied_popup(
    state: State<'_, std::sync::Arc<AppState>>,
    enable: bool,
) -> Result<(), String> {
    {
        let mut s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = s.clone();
        next.show_applied_popup = enable;
        next.save(&state.settings_path)?;
        *s = next;
    }
    crate::state::publish_status(state.inner());
    Ok(())
}

/// 设置是否允许查询出口公网 IP。存盘后返回落盘真值，界面按它回显。
///
/// 与 `show_applied_popup` 同一套「偏好而非配置」的存法：只控制一次展示性查询，
/// 不改变升级请求走哪条路。关掉后前端不再发 `probe_public_ip`，公网 IP 不再外泄。
#[tauri::command(async)]
pub fn set_public_ip_lookup(
    state: State<'_, std::sync::Arc<AppState>>,
    enable: bool,
) -> Result<(), String> {
    {
        let mut s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = s.clone();
        next.public_ip_lookup = enable;
        next.save(&state.settings_path)?;
        *s = next;
    }
    Ok(())
}

/// 设「安装包从哪儿下」：空串 = 直连 GitHub，其余 = 前缀式镜像地址。
///
/// 与 `set_update_proxy` 正交：一个换**出口**、一个换**地址**，两者可以同时生效。
/// 它不改「谁说了这个安装包是什么」—— 那一层由内置 root 公钥验签，见
/// [`crate::appconfig::UpdateMirror`]。
///
/// 形状不合法的前缀在保存时就退回直连（见 `AppConfig::clamped`），返回值是**落盘后的真值**
/// （直连为 `""`），界面按它回显 —— 否则会显示成「填了个错的却已保存」。退回直连不算错误：
/// 一个拼不出 URL 的前缀只该让这一次下载失败，不该让整个设置窗口报错。
#[tauri::command(async)]
pub fn set_update_mirror(
    state: State<'_, std::sync::Arc<AppState>>,
    prefix: String,
) -> Result<String, String> {
    use crate::appconfig::UpdateMirror;
    let want = match prefix.trim() {
        "" => UpdateMirror::Direct,
        p => UpdateMirror::Prefix(p.to_string()),
    };
    let saved = {
        let mut s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut cfg = s.clone();
        cfg.update_mirror = want;
        let cfg = cfg.clamped(); // 认不出的前缀在这一步退回直连
        cfg.save(&state.settings_path)?;
        let m = cfg.update_mirror.clone();
        *s = cfg;
        m
    };
    match &saved {
        UpdateMirror::Direct => log::info(&i18n::t("notify.mirror_direct")),
        UpdateMirror::Prefix(p) => log::info(&i18n::tf("notify.mirror_set", &[("mirror", p)])),
    }
    Ok(mirror_string(&saved))
}

/// 删掉一个预置镜像（见 [`crate::appconfig::MIRROR_PRESETS`]）。
///
/// 记进软件配置的 `mirror_hidden`，而不是把用户自选列表整个存下来 —— 预设跟着版本走，
/// 存一份清单就多一个会说谎的来源。**正戴着它的那一个会同时退回直连**，否则下拉会停在
/// 一个已经不存在的选项上。
///
/// 返回给界面的是**新的预设列表 + 当前生效的镜像**：删完下拉要按这份重建，而「正好删掉了
/// 正在用的那个」时选中值变成了直连 —— 前端不重取就会显示成「选着一个已被删掉的镜像」。
#[tauri::command(async)]
pub fn hide_update_mirror(
    state: State<'_, std::sync::Arc<AppState>>,
    prefix: String,
) -> Result<String, String> {
    let prefix = prefix.trim().to_string();
    if !crate::appconfig::MIRROR_PRESETS.contains(&prefix.as_str()) {
        return Err(i18n::t("sett.mirror_not_preset"));
    }
    let (presets, mirror, hidden_count) = {
        let mut s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut cfg = s.clone();
        cfg.hide_mirror_preset(&prefix);
        let out = (
            cfg.mirror_presets(),
            mirror_string(&cfg.update_mirror),
            cfg.mirror_hidden.len(),
        );
        cfg.save(&state.settings_path)?;
        *s = cfg;
        out
    };
    log::info(&i18n::tf("notify.mirror_removed", &[("mirror", &prefix)]));
    Ok(serde_json::to_string(&json!({
        "presets": presets,
        "mirror": mirror,
        "hidden_count": hidden_count,
    }))
    .unwrap_or_default())
}

/// 恢复全部被删的预置镜像（重新摆出来）。不动当前选中的那个 —— 用户没有要求换它。
#[tauri::command(async)]
pub fn restore_update_mirror_presets(
    state: State<'_, std::sync::Arc<AppState>>,
) -> Result<String, String> {
    let (presets, mirror) = {
        let mut s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut cfg = s.clone();
        cfg.restore_mirror_presets();
        let out = (cfg.mirror_presets(), mirror_string(&cfg.update_mirror));
        cfg.save(&state.settings_path)?;
        *s = cfg;
        out
    };
    log::info(&i18n::t("notify.mirror_restored"));
    Ok(serde_json::to_string(&json!({
        "presets": presets,
        "mirror": mirror,
        "hidden_count": 0,
    }))
    .unwrap_or_default())
}

/// 给若干个下载镜像候选各测一次「取校验值」的真实请求。
///
/// 探的是 `releases/latest/download/SHA256SUMS`：更新时经镜像取回来的正是这一类 URL
/// （`mirrored_url` 拼出来的形状）。不探 api.github.com —— 那一批加速镜像只代理
/// github.com，拿 API 域名测镜像，测到的其实是镜像方自己的反代站点快不快。
/// 空串 = 直连 GitHub。
///
/// 出口用**存着的那个代理设置**：镜像换地址、代理换出口，两个正交，测出来要同时算上两者
/// 才等于用户真下载时会走的那条路。候选并行探测 —— 最慢的一个决定总时长，而不是四个加起来。
#[tauri::command(async)]
pub fn mirror_speed_test(
    state: State<'_, std::sync::Arc<AppState>>,
    prefixes: Vec<String>,
) -> Result<String, String> {
    // 界面摆得出来的候选是个位数；超出的一律拒，别让这个命令变成一个并发扫描器。
    if prefixes.len() > 8 {
        return Err(i18n::t("sett.mirror_too_many"));
    }
    let choice = proxy_choice_of(&state);
    let proxy = crate::netproxy::curl_proxy_args(&choice);
    const PROBE: &str = "https://github.com/imonior/netsense/releases/latest/download/SHA256SUMS";
    let out: Vec<serde_json::Value> = std::thread::scope(|s| {
        let handles: Vec<_> = prefixes
            .iter()
            .map(|raw| {
                let proxy = &proxy;
                s.spawn(move || {
                    let prefix = raw.trim();
                    let url = if prefix.is_empty() {
                        PROBE.to_string()
                    } else {
                        crate::update::mirrored_url(
                            PROBE,
                            &crate::appconfig::UpdateMirror::Prefix(prefix.to_string()),
                        )
                    };
                    json!({ "prefix": prefix, "ms": timed_get(&url, proxy).ms })
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    Ok(serde_json::to_string(&out).unwrap_or_else(|_| "[]".to_string()))
}

/// DNS 兜底给界面看的形状。
///
/// 不直接返回 [`crate::appconfig::DnsFallback`]：它带 `skip_serializing_if`，
/// 空列表会被整个省略，界面就得处理「字段不存在」这第三种状态。
#[derive(serde::Serialize)]
pub struct DnsFallbackView {
    pub enabled: bool,
    pub servers: Vec<String>,
}

/// 设 DNS 兜底：3A 下发之后系统里**一个 nameserver 都没有**时，改下这几台。
///
/// 默认关闭，且本应用**不预置任何公共解析器** —— 服务器由用户自己填。理由见
/// [`crate::appconfig::DnsFallback`]：开着却往企业内网塞一台公共 DNS 会打断内网域名解析，
/// 而把查询静默导向用户没指定的第三方解析器，本就不该由本应用替他决定。
///
/// 返回**落盘后的真值**：认不出的地址在 `clamped()` 里被剔除，而「开着却没有一台合法
/// 服务器」会被收成关着 —— 界面按返回值回显，才不会显示成「填了个错的却已保存」。
#[tauri::command(async)]
pub fn set_dns_fallback(
    state: State<'_, std::sync::Arc<AppState>>,
    enable: bool,
    servers: Vec<String>,
) -> Result<DnsFallbackView, String> {
    let saved = {
        let mut s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut cfg = s.clone();
        cfg.dns_fallback = crate::appconfig::DnsFallback {
            enabled: enable,
            servers,
        };
        let cfg = cfg.clamped();
        cfg.save(&state.settings_path)?;
        let v = cfg.dns_fallback.clone();
        *s = cfg;
        v
    };
    if saved.enabled {
        log::info(&i18n::tf(
            "notify.dns_fallback_on",
            &[("servers", &saved.servers.join(", "))],
        ));
    } else {
        log::info(&i18n::t("notify.dns_fallback_off"));
    }
    Ok(DnsFallbackView {
        enabled: saved.enabled,
        servers: saved.servers,
    })
}

/// 设置日志保留天数：写软件配置 + 立刻按新值清一次。
#[tauri::command(async)]
pub fn set_log_retention(
    state: State<'_, std::sync::Arc<AppState>>,
    days: u32,
) -> Result<u32, String> {
    let days = crate::appconfig::clamp_retention(days);
    {
        let mut s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = s.clone();
        next.log_retention_days = days;
        next.save(&state.settings_path)?;
        *s = next;
    }
    crate::log::set_retention_days(days);
    log::info(&i18n::tf("notify.retention_set", &[("days", &days.to_string())]));
    Ok(days)
}

/// 日志级别（`sett.log_level_*` 四档）。与保留天数分成两条命令，但这一条**当场生效**：
/// 闸门只是个原子（见 `log::set_min_level`），没有「下次启动才清理」那种时机问题 ——
/// 用户在设置里调到 Debug，下一条采样就落盘。
///
/// 认不出的值按 Info（默认档）收：见 [`crate::appconfig::normalize_log_level`]。
#[tauri::command(async)]
pub fn set_log_level(
    state: State<'_, std::sync::Arc<AppState>>,
    level: String,
) -> Result<String, String> {
    let normalized = crate::appconfig::normalize_log_level(&level).to_string();
    {
        let mut s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = s.clone();
        next.log_level = normalized.clone();
        next.save(&state.settings_path)?;
        *s = next;
    }
    crate::log::set_min_level(crate::log::Level::from_setting(&normalized));
    log::info(&i18n::tf("notify.log_level_set", &[("level", &normalized)]));
    Ok(normalized)
}

/// 代理这一栏的实况：存下来的选择，加上「跟随系统」此刻**实际**会用到的地址。
///
/// 只在真的选了跟随系统时才去问操作系统。这个命令由设置窗口在打开与保存之后各调一次 ——
/// 探测一次要跑一条系统命令（Linux 上是好几条 `gsettings`），不该塞进每次窗口聚焦都要跑
/// 的 `get_app_settings` 里。
#[tauri::command(async)]
pub fn get_proxy_state(state: State<'_, std::sync::Arc<AppState>>) -> String {
    use crate::netproxy::ProxySetting;
    let setting = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .proxy
        .clone();
    let (mode, url, system) = match &setting {
        ProxySetting::Direct => ("direct", None, None),
        ProxySetting::System => ("system", None, crate::netproxy::system_proxy()),
        ProxySetting::Manual { url } => ("manual", Some(url.clone()), None),
    };
    serde_json::to_string(&json!({
        "mode": mode,
        "url": url,
        "system_proxy": system,
    }))
    .unwrap_or_default()
}

/// 给若干个代理地址各测一次真实请求的时间。
///
/// 界面要回答的是「这几个预设现在哪个最快」，而这件事只能真的发一次请求才量得出来：
/// `127.0.0.1:7890` 这种地址连不上时也可能被别的东西占着端口 —— 本地握手成功并不等于它
/// 真的能把你代理出去。所以这里发的是一次完完整整的升级检查请求，取 curl 自己量的
/// `time_total`（不是 TCP 握手时间），目标与 [`check_update`] 是同一个。
#[tauri::command(async)]
pub fn proxy_speed_test(urls: Vec<String>) -> Result<String, String> {
    const PROBE: &str = "https://api.github.com/repos/imonior/netsense/releases/latest";
    let mut out = Vec::with_capacity(urls.len());
    for raw in urls {
        // 认不出的地址直接给 null：它们在界面上是「这个候选无效」，而不是「这个候选很慢」。
        let Some(url) = crate::netproxy::normalize_proxy_url(&raw) else {
            out.push(json!({ "url": raw, "ms": serde_json::Value::Null }));
            continue;
        };
        // 每个候选各带自己的代理参数：测的就是「走这个候选」要多久。
        let proxy = ["--proxy".to_string(), url.clone()];
        out.push(json!({ "url": url, "ms": timed_get(PROBE, &proxy).ms }));
    }
    Ok(serde_json::to_string(&out).unwrap_or_else(|_| "[]".to_string()))
}

/// 升级通路列表里一行的完整描述：出口选择 + 镜像前缀（空串 = 直连 GitHub）。
///
/// 与界面上那张「每行一条」的列表一一对应。出口与地址是**互斥的分类**（直连 / 跟随系统 /
/// 某个代理 / 某个镜像），不是叠加 —— 选定一行时另一维一律退回直连。
#[derive(serde::Deserialize)]
pub struct PathSpec {
    pub proxy_mode: String,
    pub proxy_url: String,
    pub mirror: String,
}

/// 给升级通路列表里的每一项各测一次**真实下载连接**的耗时。
///
/// 与 [`mirror_speed_test`] / [`proxy_speed_test`] 不同，这里每一项自带完整的「出口 + 地址」
/// 组合，而不是把存着的代理硬套到镜像测试上。测的是更新时真会用的那条 URL
/// （`releases/latest/download/SHA256SUMS`，经镜像时拼前缀），出口用该项自己的选择 ——
/// 这样每一行显示的数字就是「选这条路去升级实际要多久」。各项并行探测，总时长取最慢的那个。
///
/// 返回 JSON 数组，顺序与入参 `paths` 一一对应；每项是 `{"ms": i64|null, "ok": bool, "error": string|null}`：
/// `ok = true` 时 `ms` 为耗时毫秒、`error` 为 `null`；`ok = false` 时 `ms` 为 `null`、`error`
/// 为不通的原因（curl 退出信息或防御性的「量不到」）。界面据此把每行画成绿字成功 / 红字失败，
/// 而不是把「没测」和「测了但不通」都画成一条 `—`。
#[tauri::command(async)]
pub fn update_path_speed_test(paths: Vec<PathSpec>) -> Result<String, String> {
    if paths.len() > 16 {
        return Err(i18n::t("sett.mirror_too_many"));
    }
    const PROBE: &str =
        "https://github.com/imonior/netsense/releases/latest/download/SHA256SUMS";
    let out: Vec<serde_json::Value> = std::thread::scope(|s| {
        let handles: Vec<_> = paths
            .iter()
            .map(|p| {
                s.spawn(|| {
                    let choice =
                        crate::netproxy::choice_from_ui(&p.proxy_mode, &p.proxy_url);
                    let proxy = choice
                        .as_ref()
                        .map(crate::netproxy::curl_proxy_args)
                        .unwrap_or_default();
                    let url = if p.mirror.trim().is_empty() {
                        PROBE.to_string()
                    } else {
                        crate::update::mirrored_url(
                            PROBE,
                            &crate::appconfig::UpdateMirror::Prefix(
                                p.mirror.trim().to_string(),
                            ),
                        )
                    };
                    let probe = timed_get(&url, &proxy);
                    json!({ "ms": probe.ms, "ok": probe.ok, "error": probe.error })
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    Ok(serde_json::to_string(&out).unwrap_or_else(|_| "[]".to_string()))
}

/// 探测序号：并行探测（`mirror_speed_test`）时每个候选要写自己的临时文件，
/// 只共用进程号会互相覆盖，量到的就不是自己那一次的时间了。
static PROBE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// 一次 GET 的总耗时（curl 的 `time_total`，不是 TCP 握手时间）外加成败与可读错误。
///
/// 旧的 `mirror_speed_test` / `proxy_speed_test` 只用 `ms`（`None` = 没量到）；新的
/// `update_path_speed_test` 额外用 `ok` / `error`，让界面能区分「没测」和「测了但不通」，
/// 并把不通的原因说出来（而不是把这两种都画成一条 `—`）。
pub struct ProbeOutcome {
    /// 成功时为耗时毫秒；失败时为 `None`。
    pub ms: Option<i64>,
    /// 这条通路真实走通了没有。
    pub ok: bool,
    /// 失败时的可读原因（curl 退出信息，或防御性的「量不到」）；成功时为 `None`。
    pub error: Option<String>,
}

/// 发一次 GET，量完整个请求的总耗时（curl 的 `time_total`，不是 TCP 握手时间）。
///
/// `-L` 跟随重定向、且 `--proto =https` 保证跳转落点也必须是 https：一次「只是慢了一点」
/// 的跳转不该把明文请求送出去。应答落到临时文件而不是 `/dev/null` —— 那个路径名 Windows
/// 上叫 NUL，而这里不该为了丢字节去分叉；body 写走之后 stdout 只剩 `-w` 那一个数，
/// 读回来不用解析两掺。
///
/// 返回 [`ProbeOutcome`]：连不上 / 超时 / curl 不在 → `ok = false`、附 `error`
/// （界面上是「这个候选现在不通，原因见 error」）。
fn timed_get(url: &str, proxy_args: &[String]) -> ProbeOutcome {
    let seq = PROBE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dest = std::env::temp_dir().join(format!("netsense-probe-{}-{seq}.out", std::process::id()));
    let dest_arg = dest.to_string_lossy().into_owned();
    let base: [&str; 10] = [
        "-s",
        "-o",
        &dest_arg,
        "-w",
        "%{time_total}",
        "--max-time",
        "8",
        "-L",
        "--proto",
        "=https",
    ];
    let mut args: Vec<&str> = base.to_vec();
    args.extend(proxy_args.iter().map(String::as_str));
    args.push(url);
    let outcome = match crate::platform::run("curl", &args) {
        Ok(out) => match out.trim().parse::<f64>().ok().filter(|s| *s > 0.0) {
            Some(s) => ProbeOutcome { ms: Some((s * 1000.0).round() as i64), ok: true, error: None },
            // curl 退出 0 却读不到正数耗时：理论上不会发生（`-w` 总会打印一个数），
            // 但留一句可读的失败原因，界面就不必为「error 为空」单独兜底。
            None => ProbeOutcome { ms: None, ok: false, error: Some(i18n::t("sett.proxy_test_unreachable")) },
        },
        Err(e) => ProbeOutcome { ms: None, ok: false, error: Some(e) },
    };
    let _ = std::fs::remove_file(&dest);
    outcome
}

/// 设「升级请求走哪条出口」：`direct` / `system` / `manual` + 一个地址。
///
/// 认不出的 `mode` 一律拒绝，而不是退回默认值：这一句改的是这台机器的对外流量走哪条路，
/// 猜错的代价远大于界面上多一条错误。三态判定与地址形状由
/// [`crate::netproxy::choice_from_ui`] 一处给出（探测候选出口的 `probe_public_ip` 用的是
/// 同一句），拒绝时给同一句文案 —— 用户要的是「这个填法不行」，不是背一套错误码。
///
/// 保存后**不**惊动引擎：这份设置不参与任何条件求值或下发（判据见 `appconfig.rs`）。
#[tauri::command(async)]
pub fn set_update_proxy(
    state: State<'_, std::sync::Arc<AppState>>,
    mode: String,
    url: String,
) -> Result<String, String> {
    use crate::netproxy::ProxySetting;
    let rejected = || i18n::t("sett.proxy_rejected");
    let next = match crate::netproxy::choice_from_ui(&mode, &url) {
        Some(crate::netproxy::ProxyChoice::Direct) => ProxySetting::Direct,
        Some(crate::netproxy::ProxyChoice::Follow) => ProxySetting::System,
        Some(crate::netproxy::ProxyChoice::Use(url)) => ProxySetting::Manual { url },
        None => return Err(rejected()),
    };
    {
        let mut s = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut cfg = s.clone();
        cfg.proxy = next.clone();
        cfg.save(&state.settings_path)?;
        *s = cfg;
    }
    let via = match &next {
        ProxySetting::Direct => i18n::t("sett.proxy_direct"),
        ProxySetting::System => i18n::t("sett.proxy_system"),
        ProxySetting::Manual { url } => url.clone(),
    };
    let msg = i18n::tf("notify.proxy_set", &[("via", &via)]);
    log::info(&msg);
    Ok(msg)
}

/// 在系统文件管理器里打开自动化配置所在的那个目录。
///
/// 目录由 `config_path` 的父目录现算，界面不自己拼 —— 用户看到的和真正打开的必须是同一个位置。
#[tauri::command(async)]
pub fn open_config_folder(state: State<'_, std::sync::Arc<AppState>>) -> Result<(), String> {
    let text = match state.config_path.parent() {
        Some(p) => p.display().to_string(),
        None => return Err(i18n::t("notify.no_config_dir")),
    };
    crate::platform::open_path(&text)
        .map_err(|e| i18n::tf("notify.open_failed", &[("path", &text), ("error", &e)]))
}

/// 在系统文件管理器里打开软件配置（`settings.json`）所在的那个目录。
///
/// 与 [`open_config_folder`] 是**两条**命令而不是一条：两份文件通常同目录，但自动化配置允许
/// 来自可执行文件同级（开发期或便携运行），那时按 `config_path` 打开的目录里根本没有
/// `settings.json`。界面在这张卡片下列的是 `settings_path`，按钮就必须开这一个。
/// 名字跟着 `get_app_settings` 走，因为「软件设置窗口」在这个进程里就叫 app settings ——
/// 旁边那条 `open_settings` 开的是**窗口**，差一个词，指的却是两回事。
#[tauri::command(async)]
pub fn open_app_settings_folder(state: State<'_, std::sync::Arc<AppState>>) -> Result<(), String> {
    let text = match state.settings_path.parent() {
        Some(p) => p.display().to_string(),
        None => return Err(i18n::t("notify.no_settings_dir")),
    };
    crate::platform::open_path(&text)
        .map_err(|e| i18n::tf("notify.open_failed", &[("path", &text), ("error", &e)]))
}

/// 前端一次性拉取当前语言的全部文案，避免逐 key 往返 invoke。
#[tauri::command]
pub fn get_strings() -> std::collections::HashMap<String, String> {
    i18n::all_strings()
}

/// 备份要认的三处位置，一律取自 `AppState`。
///
/// 不在 `backup` 里按配置路径自己推：脚本目录必须是引擎执行脚本、`AllowedScripts`
/// 判定受信的**那一个**，软件配置也没有「同目录兜底」那一档（见 [`crate::paths`]）。
/// 两处各推一遍，迟早会分岔，而分岔的表现是「备份成功了」——恢复的却是别处的文件。
fn backup_sources(state: &AppState) -> crate::backup::Sources<'_> {
    crate::backup::Sources {
        config: &state.config_path,
        settings: &state.settings_path,
        scripts: &state.scripts_dir,
    }
}

/// 导出一份备份：自动化配置、软件配置与受信脚本目录收进备份目录里的一个新文件。
///
/// 返回给用户看的那句话由后端拼（`notify.backup_exported`）：日志里的是同一句，界面上
/// 看到的就不会和日志对不上。`async`：整份备份的读写是磁盘 I/O。
#[tauri::command(async)]
pub fn export_backup(state: State<'_, std::sync::Arc<AppState>>) -> Result<String, String> {
    let src = backup_sources(&state);
    let name = crate::backup::export(&src)?;
    let msg = i18n::tf("notify.backup_exported", &[("name", &name)]);
    log::info(&msg);
    Ok(msg)
}

/// 列出已有的备份，新→旧。目录还不存在时是空数组 —— 那是「从没导出过」，不是错误。
#[tauri::command(async)]
pub fn get_backups(state: State<'_, std::sync::Arc<AppState>>) -> String {
    let src = backup_sources(&state);
    serde_json::to_string(&crate::backup::list(&src)).unwrap_or_else(|_| "[]".to_string())
}

/// 恢复一个备份。
///
/// 磁盘写回去之后，内存里那两份配置也必须追上，否则这次恢复只完成了一半：
/// · `config` 不替换，引擎下一轮评估用的还是旧配置（而下文那次 `Wake` 会立刻按它动作）；
/// · `settings` 不重放，界面文案与日志保留窗口就还按旧的那份走。
///
/// 收尾两条都发：`Msg::Wake` 让引擎按新配置重新评估（该下发的下发），再显式播报一次
/// 状态 —— 后者是编辑器比对代际号（`config_rev`）的入口：引擎那趟播不播报取决于有
/// 没有到期的东西，安静的系统里它收工就走，光靠它编辑器就可能一直停在旧那一份。
/// 导入是用户点出来的稀罕事，多付一次采样可以接受；若引擎那趟也播了，编辑器按号
/// 比较后不会重读第二遍。
#[tauri::command(async)]
pub fn import_backup(
    state: State<'_, std::sync::Arc<AppState>>,
    name: String,
) -> Result<String, String> {
    let src = backup_sources(&state);
    let r = crate::backup::import(&src, &name)?;
    let msg = crate::backup::restore_summary(&r);
    if let Some(c) = r.config {
        {
            let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
            *cfg = c;
            state.config_replaced();
        }
        // 配置文件刚被写过，mtime 变了；引擎的热重载会在下一轮把同一份内容再读一遍，
        // 日志里凭空多出一条「配置已重载」。内存已经是它了，就把观察值对齐到写盘之后。
        if let Ok(m) = std::fs::metadata(&state.config_path) {
            *state.config_mtime.lock().unwrap_or_else(|e| e.into_inner()) = m.modified().ok();
        }
    }
    if let Some(s) = r.settings {
        let lang = match &s.language {
            Some(code) => i18n::Language::from_code(code),
            None => i18n::Language::from_code(
                &crate::platform::system_ui_language().unwrap_or_default(),
            ),
        };
        i18n::set_language(lang);
        log::set_retention_days(s.log_retention_days);
        *state.settings.lock().unwrap_or_else(|e| e.into_inner()) = s;
        // 托盘 tooltip 是当场求值出来的字符串，字典换了它不会自己换（同 `set_language`）。
        if let Some(app) = state.app.get() {
            crate::tray::refresh_tooltip(app);
        }
        log::info(&i18n::tf("notify.language_set", &[("lang", lang.code())]));
    }
    log::info(&msg);
    state::post(&state, Msg::Wake);
    crate::state::publish_status(state.inner());
    // 同 `export_backup`：界面上那句提示就是日志里那句，由后端一次拼好。
    Ok(msg)
}

/// 在系统文件管理器里打开备份目录。
///
/// 目录还没有时先建出来再打开：用户点这颗按钮时想知道的正是「导出以后会落在哪儿」。
#[tauri::command(async)]
pub fn open_backups_folder(state: State<'_, std::sync::Arc<AppState>>) -> Result<(), String> {
    let src = backup_sources(&state);
    let text = crate::backup::ensure(&src)?.display().to_string();
    crate::platform::open_path(&text)
        .map_err(|e| i18n::tf("notify.open_failed", &[("path", &text), ("error", &e)]))
}

/// 当前界面语言的代码（`en` / `zh` / `zh-TW` / `ja` / `ko`）。前端拿它写
/// `<html lang>`：那是给读屏软件和字形选择的，不是给文案查表用的。
#[tauri::command]
pub fn get_language() -> String {
    i18n::current().code().to_string()
}

/// 用系统默认程序打开一个 URL（Release 页 / 下载链接 / 文档）。
/// 直接复用平台层的 `open_path`，与「查看日志」走同一套系统打开器。
#[tauri::command(async)]
pub fn open_url(url: String) -> Result<(), String> {
    crate::platform::open_path(&url)
}

/// 前端页面加载完成的心跳：每扇窗口的 init 流程跑通后调一次，后端原样写一条日志。
///
/// 「界面全白」这类纯 WebView 层故障在文件日志里是隐形的 —— 引擎照常跑、进程照常在，
/// 日志里却一个字都没有（v1.8.9 应用内升级后全白那次，只能靠用户肉眼描述）。有了这条
/// 心跳，下一次白屏时看日志就能一步二分：**各窗口的 ready 一条不缺 = JS 全跑了，
/// 白在渲染层；一条都没有 = WebView 根本没执行脚本（白在加载层）**。
/// A readiness heartbeat from the frontend: each window calls this once its init flow
/// completes, and the backend logs it verbatim. A blank-WebView failure is invisible in
/// the file log today (engine keeps running, process alive, not a single clue), so on
/// the next occurrence the presence/absence of these lines splits the fault in one step:
/// all lines present = JS ran, blank at the render layer; none = the WebView never ran
/// the scripts at all.
#[tauri::command]
pub fn frontend_ready(win: String) {
    // i18n-exempt: 技术诊断行（给日志读的，不是给界面读的），任何语言下都写作英文。
    // i18n-exempt: a technical diagnostic line for the log, intentionally not localized.
    crate::log::info(&format!("frontend ready: {}", win));
}

/// 检查 GitHub 上的最新发布版本，与本地版本比较，挑出当前平台最佳安装包，并判断渠道。
///
/// 后端用系统自带的 `curl`（macOS / Linux）或 PowerShell（Windows）拉取
/// `releases/latest`，零额外依赖。走哪条网络出口由软件设置里的代理三态决定（见
/// [`crate::netproxy`]）；这一条命令与随后的 `run_update` 用同一个值，检查与下载不会
/// 一个走代理一个直连。返回的 `download_url` / `asset_name` /
/// `checksum_url` / `size` 直接喂给 `run_update` 走「下载 + 安装」全流程；
/// `homebrew` 为 true 时 `run_update` 改走 `brew upgrade --cask netsense`。
/// `installable` / `install_note` 是同一个问题在检查阶段的答案：这次更新到底能不能
/// 就地装上了（见 [`install_verdict`]），界面据此决定给不给「立即更新」按钮。
/// GitHub API 未认证限速 60 次/小时/IP，对本应用（仅手动点击或启动后静默查一次）足够。
#[tauri::command(async)]
pub fn check_update(state: State<'_, std::sync::Arc<AppState>>) -> Result<serde_json::Value, String> {
    let url = "https://api.github.com/repos/imonior/netsense/releases/latest";
    let choice = proxy_choice_of(&state);
    let mirror = mirror_of(&state);
    // 镜像对这次请求同样生效（版本清单与安装包字节是大件，也是最常取不动的两样）。
    // SHA256SUMS 预检先直连、失败再走镜像（见 `fetch_sums`）：它只回答「列没列我们这个
    // 资产」，真正带签名的校验在 `run_update` 下载阶段完成（验签锚在内置公钥，镜像换不掉）。
    let body = fetch_url(&crate::update::mirrored_url(url, &mirror), &choice)?;
    let v: serde_json::Value = serde_json::from_str(&body)
        .map_err(|e| i18n::tf("upd.bad_json", &[("error", &e.to_string())]))?;
    let latest = v["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
    let current = env!("CARGO_PKG_VERSION");
    let html_url = v["html_url"].as_str().unwrap_or("").to_string();
    let notes = v["body"].as_str().unwrap_or("").to_string();
    let homebrew = is_homebrew_install();
    let update_available = is_newer(&latest, current);

    let assets: Vec<serde_json::Value> = v["assets"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let name = a["name"].as_str()?;
                    let dl = a["browser_download_url"].as_str()?;
                    let size = a["size"].as_i64();
                    Some(json!({
                        "name": name,
                        "url": dl,
                        "platform": platform_of(name),
                        "size": size,
                    }))
                })
                .collect()
        })
        .unwrap_or_default();

    // SHA256SUMS 只取一次：既喂「校验感知」挑包（见 pick_verified_asset），也喂随后的
    // 可安装性判定（install_verdict）。已是最新时一次都不发 —— 没人会点安装。
    let sums = if update_available {
        fetch_sums(&v, &choice, &mirror)
    } else {
        Sums::Absent
    };
    // 挑出当前平台的最佳安装包（含 SHA256SUMS 链接，供 run_update 校验）。挑包是「校验
    // 感知」的：装得上的候选里优先挑 SHA256SUMS 列得上的那一个，见 pick_verified_asset。
    let (download_url, asset_name, checksum_url, size) =
        pick_install_asset(&v, &assets, sums.text());

    // 「能不能装、验不验得了」在这里就判完：`run_update` 是 fail-closed 的，校验值拿不到
    // 就拒绝安装，所以让用户点下去才发现，等于把他的一次下载白白花掉。
    let note = if update_available {
        install_verdict(
            homebrew,
            download_url.as_ref(),
            asset_name.as_ref(),
            checksum_url.as_ref(),
            &sums,
        )
    } else {
        // 已是最新：不会有人点安装，不必为一次用不上的判定多发请求。
        None
    };

    // 记下检查时刻（进程内存）：About 界面的「上次检查」显示它。开机静默检查与
    // 手动检查都走这里，所以 About 打开时总能看到最近一次的时间。
    // Record when the check completed (in-memory): shown as "last checked" in the
    // About tab. The silent startup check and manual checks both go through here, so
    // the About tab always sees the most recent time.
    let checked_at = chrono::Local::now().to_rfc3339();
    *state
        .last_update_check
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(checked_at.clone());

    Ok(json!({
        "current": current,
        "latest": latest,
        "update_available": update_available,
        "html_url": html_url,
        "notes": notes,
        "homebrew": homebrew,
        "assets": assets,
        "download_url": download_url,
        "asset_name": asset_name,
        "checksum_url": checksum_url,
        "size": size,
        "installable": note.is_none(),
        "install_note": note,
        "checked_at": checked_at,
    }))
}

/// 这次发布的 SHA256SUMS 正文，按「取没取到」分成三种状态。
///
/// 存在的理由：挑包与可安装性判定都要用它，而「没有校验链接」「有链接没取到」「取到了」
/// 三件事在界面上是**不同**的话（没有发布清单 / 下载不了清单 / 清单里没有这个安装包）。
/// 合成一个 `Option` 就把后两种压成同一种，日志与提示都会指错方向。
enum Sums {
    /// 这次发布没有（可用的）SHA256SUMS 资产。
    Absent,
    /// 链接在，但没取到正文（重试之后的最终失败；原因已经在获取处记过日志）。
    Unreachable,
    /// 正文。
    Text(String),
}

impl Sums {
    /// 给挑包用的正文视图：取到才有。
    fn text(&self) -> Option<&str> {
        match self {
            Sums::Text(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

/// 取这次发布的 SHA256SUMS 正文（带重试）。链接缺失 / 形状不对 / 取不到都归成非
/// `Text` 状态，**不**在这里返回 Err：调用方（检查更新）按状态决定提示，而一次
/// `check_update` 不该因为取不到校验清单就整体失败 —— 「已是最新」这个答案仍然有效。
fn fetch_sums(
    release: &serde_json::Value,
    choice: &crate::netproxy::ProxyChoice,
    mirror: &crate::appconfig::UpdateMirror,
) -> Sums {
    let cu = release["assets"].as_array().and_then(|arr| {
        arr.iter()
            .find(|a| {
                let n = a["name"].as_str().unwrap_or("").to_ascii_lowercase();
                matches!(n.as_str(), "sha256sums" | "sha256sums.txt" | "checksums.txt" | "checksums" | "sha256.txt" | "shasums")
            })
            .and_then(|a| a["browser_download_url"].as_str())
    });
    let Some(cu) = cu.filter(|u| !u.trim().is_empty()) else {
        return Sums::Absent;
    };
    // 非 https 等同没有：这一道必须在拨号之前判掉（同 install_verdict 的原判据）。
    if crate::update::require_https(cu).is_err() {
        return Sums::Absent;
    }
    match fetch_url(cu, choice) {
        Ok(body) => Sums::Text(body),
        Err(e) => {
            // 重试的 warn 只覆盖中间的尝试（见 [`fetch_url`]），最后一次的失败原因要在
            // 这里落一条 —— 否则用户报「SHA256SUMS 无法下载」时，日志里只有前两次的。
            log::warn(&i18n::tf("upd.sums_fetch", &[("error", &e)]));
            // 直连失败后走一趟镜像。正式路径（`update::native_update`）取 SHA256SUMS 本来
            // 就镜像化（见那里的 `mirrored_url` 调用），预检却只走直连 —— 国内网络下这几乎
            // 必然失败，而失败曾被 `pick_verified_asset` 误报成「本平台没有可安装的包」。
            // 安全性不受影响：预检这一份只决定「给不给装」，真正的闸门是下载后的 Ed25519
            // 验签（锚在内置 root 公钥），镜像喂一份假清单过不了那一关。
            let via_mirror = crate::update::mirrored_url(cu, mirror);
            if via_mirror != cu {
                match fetch_url(&via_mirror, choice) {
                    Ok(body) => {
                        log::info(&i18n::tf("upd.sums_via_mirror", &[("url", &via_mirror)]));
                        return Sums::Text(body);
                    }
                    Err(e2) => {
                        log::warn(&i18n::tf("upd.sums_fetch", &[("error", &e2)]));
                    }
                }
            }
            Sums::Unreachable
        }
    }
}

/// 这次更新能不能就地完成。`None` = 能；`Some(码)` = 不能，码是给界面看的
/// （`popup.no_installable` / `popup.cannot_verify`），不参与任何判定逻辑。
///
/// `sums` 是 check_update 已经取好的 SHA256SUMS 状态：这里不再自己拨号 —— 同一份正文
/// 挑包时也用过了，再取一次只是多一次可能不一致的请求。
fn install_verdict(
    homebrew: bool,
    download_url: Option<&String>,
    asset_name: Option<&String>,
    checksum_url: Option<&String>,
    sums: &Sums,
) -> Option<&'static str> {
    // Homebrew 渠道什么都不下载，来源校验由 brew 自己负责。
    if homebrew {
        return None;
    }
    let name = match (download_url, asset_name) {
        (Some(_), Some(n)) => n,
        _ => return Some("no_asset"),
    };
    let cu = match checksum_url.filter(|u| !u.trim().is_empty()) {
        Some(u) => u,
        None => return Some("no_sums"),
    };
    if crate::update::require_https(cu).is_err() {
        return Some("no_sums");
    }
    match sums {
        // 清单压根没有 / 链接不可用：能说的只有「没有可校验的发布清单」。
        Sums::Absent => Some("no_sums"),
        // 取不到：与「没有」是两回事，界面提示「下载不了校验清单」。
        Sums::Unreachable => Some("sums_unreachable"),
        // 取到了：这一份同时回答「拿不拿得到」与「列没列我们这个资产」。
        Sums::Text(s) if crate::update::parse_hash(s, name).is_some() => None,
        Sums::Text(_) => Some("no_sums"),
    }
}

/// 从 release JSON 里挑当前 OS+arch 的安装包，同时取 SHA256SUMS 的下载链接。
/// 平台判定拆出去做纯函数（[`pick_asset_for`]），这样三个平台的挑法在任何一台机器上
/// 都能被同一次 `cargo test` 覆盖到 —— 否则「mac 挑不到包」这类只在某个平台成立的错，
/// 在其余两个平台的 runner 上是测不出来的。
///
/// `sums` 是取回的 SHA256SUMS 正文（若有）：挑包改为**校验感知**，见
/// [`pick_verified_asset`]。
fn pick_install_asset(
    release: &serde_json::Value,
    assets: &[serde_json::Value],
    sums: Option<&str>,
) -> (Option<String>, Option<String>, Option<String>, Option<u64>) {
    let goos = if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    };
    let goarch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "x86") {
        // 32 位 x86：CI 一直在发 `_x86-setup.exe` / `_x86_en-US.msi`，必须认得出这两个
        // 名字。曾经这里没有分支，32 位落进 "other"，token_anchored(n, "other") 哪个
        // 资产都不含 —— x86 用户于是永远收到「本平台没有可安装的包」，而包明明在发。
        "x86"
    } else {
        "other"
    };
    pick_install_asset_for(release, assets, sums, goos, goarch)
}

/// [`pick_install_asset`] 的平台无关版本：平台由调用方给定。
///
/// 为什么要抽出来：上面那个函数用 `cfg!(target_arch)` 推导平台，于是**它挑什么包
/// 取决于测试跑在哪台机器上**。一条想验证「清单不可达不该让安装包消失」的用例，
/// 若直接调它，就得在 ARM64 Linux 上准备 arm64 资产、在 x86_64 上准备 x64 资产 ——
/// 用例于是只在一种架构上成立，换条 CI 腿就红（v1.8.4 的 linux-arm64 腿就是这么红的：
/// 243 passed / 1 failed，挂在「取不到校验清单不该让安装包消失」上）。
///
/// 把平台提成参数后，**任何一条 CI 腿上跑的都是同一份输入**，用例断言的才是
/// 「逻辑对不对」，而不是「这台机器的架构是什么」。
///
/// 生产路径的行为一字未变：上面那个函数仍然按 `cfg!` 推导平台后转调这里。
fn pick_install_asset_for(
    release: &serde_json::Value,
    assets: &[serde_json::Value],
    sums: Option<&str>,
    goos: &str,
    goarch: &str,
) -> (Option<String>, Option<String>, Option<String>, Option<u64>) {
    let best = pick_verified_asset(assets, goos, goarch, sums);

    let checksum_url = release["assets"]
        .as_array()
        .and_then(|arr| {
            arr.iter().find(|a| {
                let n = a["name"].as_str().unwrap_or("").to_ascii_lowercase();
                matches!(n.as_str(), "sha256sums" | "sha256sums.txt" | "checksums.txt" | "checksums" | "sha256.txt" | "shasums")
            })
        })
        .and_then(|a| a["browser_download_url"].as_str().map(|s| s.to_string()));

    match best {
        Some(a) => (
            a["url"].as_str().map(|s| s.to_string()),
            a["name"].as_str().map(|s| s.to_string()),
            checksum_url,
            a["size"].as_i64().map(|s| s as u64),
        ),
        None => (None, None, checksum_url, None),
    }
}

/// [`pick_asset_for`] 的校验感知外壳：偏好不变（先本平台扩展名、后 OS token），只在
/// 「偏好项不在 SHA256SUMS 里、而另一个**同样装得上**的候选在」时改挑后者。
///
/// 它把一类发布事故从「每个用户的更新都卡在下载后的校验上」降级为「换个包照样更新」：
/// Windows 上恒有两个装得上的候选（nsis 的 setup.exe 与 WiX 的 msi），任一个改名 /
/// 清单漏一行都不再阻断升级。
///
/// 替代候选只认**装得上**的（`installable_ext`），而「装得上」按平台而异：
/// Windows 只认 .exe/.msi、Linux 只认 .deb/.rpm —— 便携 zip 在这两个平台上永远选不中；
/// macOS 认 .dmg **和** .zip：`install_macos` 的 `extract_mac_app` 本来就会用 `ditto`
/// 解 zip、找出 NetSense.app 再走安装脚本，所以 mac 上便携 zip 是合法备胎 —— dmg 万一
/// 没进 SHA256SUMS，照样能更新成功（zip 与 dmg 是同一次构建的产物，SHA256SUMS 里各有
/// 各自一行，验的仍是下载到手的那一份）。
///
/// 清单的**存亡**只影响偏好，不影响「有没有找到包」：拿不到（`sums` 为 `None`）或一个都没
/// 列上，都返回偏好项，「能不能装」交给 [`install_verdict`] 据实判。v1.8.4 之前这里拿不到
/// 清单就返回 `None`，于是「SHA256SUMS 下载失败」被界面说成「本平台没有可安装的安装包」
/// —— 而包就在发布页上，64 位机器 + x64 构建的用户全中（与架构无关）。
fn pick_verified_asset<'a>(
    assets: &'a [serde_json::Value],
    goos: &str,
    goarch: &str,
    sums: Option<&str>,
) -> Option<&'a serde_json::Value> {
    let preferred = pick_asset_for(assets, goos, goarch)?;
    // 拿不到清单：原样返回偏好项。这里曾经是 `let sums = sums?` —— 把「取不到校验清单」
    // 误报成「本平台没有可安装的包」，而 `install_verdict` 为此准备的
    // `sums_unreachable`（「SHA256SUMS 无法下载」）反倒从未被走到。
    let Some(sums) = sums else {
        return Some(preferred);
    };
    if crate::update::parse_hash(sums, asset_name(preferred)).is_some() {
        return Some(preferred);
    }
    assets
        .iter()
        .filter(|a| {
            asset_matches(asset_name(a), goos, goarch) && installable_ext(asset_name(a), goos)
        })
        .find(|a| crate::update::parse_hash(sums, asset_name(a)).is_some())
        // 一个都没列上：仍然返回偏好项。「清单里没有这个包」与「没有这个包」是两件事，
        // 前者由 `install_verdict` 报 `no_sums`，界面说「无法校验这个更新」。
        .or(Some(preferred))
}

/// 在 `assets` 里为 `goos`+`goarch` 挑一个装得上的包：先要架构与平台都对得上，在同为
/// 「装得上」的候选里先取带本平台扩展名的，只靠 OS token 认出来的次之。
/// 没有任何候选就返回 `None`，由 `install_verdict` 如实报「本平台没有可安装的包」；
/// 不再退回「不分架构、只要有 OS token 就算」的那一轮 —— 那一轮会在 arm64 机器上挑走
/// x86_64 的包，装不上不说，还显得像是成功找到了。
fn pick_asset_for<'a>(
    assets: &'a [serde_json::Value],
    goos: &str,
    goarch: &str,
) -> Option<&'a serde_json::Value> {
    let candidates: Vec<&serde_json::Value> = assets
        .iter()
        .filter(|a| asset_matches(asset_name(a), goos, goarch))
        .collect();
    candidates
        .iter()
        .find(|a| installable_ext(asset_name(a), goos))
        .or_else(|| candidates.first())
        .copied()
}

fn asset_name(a: &serde_json::Value) -> &str {
    a["name"].as_str().unwrap_or("")
}

fn platform_of(name: &str) -> &'static str {
    let n = name.to_ascii_lowercase();
    if n.contains("mac") || n.contains("darwin") || n.ends_with(".dmg") || n.ends_with(".zip") {
        "macos"
    } else if n.contains("windows") || n.ends_with(".exe") || n.ends_with(".msi") {
        "windows"
    } else if n.ends_with(".deb") || n.ends_with(".rpm") || n.contains("linux") {
        "linux"
    } else {
        "other"
    }
}

/// 文件名是否说明这是当前平台**装得上**的包：先认扩展名，扩展名说不出所以然时才退到
/// OS token。顺序不能反 —— Tauri 的默认产物名（`NetSense_1.0.3_aarch64.dmg`、
/// `..._amd64.deb`）里根本没有 OS token，只按 token 判会让 mac 与 linux 永远挑不到包，
/// 而这两种包正是我们的安装器按扩展名分派处理的（见 `update::install_macos` /
/// `update::install_linux`）。
fn asset_matches(name: &str, goos: &str, goarch: &str) -> bool {
    let n = name.to_ascii_lowercase();
    if !arch_token_present(&n, goarch) {
        return false;
    }
    installable_ext(&n, goos) || os_token_present(&n, goos)
}

/// 各平台「有对应安装代码」的扩展名。未知平台返回 false：宁可挑不到包并如实说
/// 「本平台没有可安装的包」，也不要拿着一个没人能装的文件名往下走。
fn installable_ext(name: &str, goos: &str) -> bool {
    let n = name.to_ascii_lowercase();
    let n = n.as_str();
    match goos {
        "macos" => n.ends_with(".dmg") || n.ends_with(".zip"),
        "windows" => n.ends_with(".exe") || n.ends_with(".msi"),
        "linux" => n.ends_with(".deb") || n.ends_with(".rpm"),
        _ => false,
    }
}

fn arch_token_present(n: &str, goarch: &str) -> bool {
    match goarch {
        "arm64" => token_anchored(n, "arm64") || token_anchored(n, "aarch64"),
        "x86_64" => token_anchored(n, "x86_64") || token_anchored(n, "amd64") || token_anchored(n, "x64"),
        // 32 位 x86：认 `_x86-setup.exe` / `_x86_en-US.msi` 这一套命名。`x86_64` 与
        // `amd64` 显式排除 —— 64 位包装不进 32 位系统，宁可挑不到也不能挑错。
        "x86" => token_anchored(n, "x86") && !n.contains("x86_64") && !n.contains("amd64"),
        _ => token_anchored(n, goarch),
    }
}

fn os_token_present(n: &str, goos: &str) -> bool {
    match goos {
        "macos" => token_anchored(n, "macos") || token_anchored(n, "mac") || token_anchored(n, "darwin") || token_anchored(n, "osx"),
        "windows" => token_anchored(n, "windows") || token_anchored(n, "win"),
        "linux" => token_anchored(n, "linux"),
        _ => false,
    }
}

/// token 必须出现在 -/_/. 或字符串边界处，防止 `arm` 误命中 `arm64`。
fn token_anchored(n: &str, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let mut idx = 0;
    while let Some(pos) = n[idx..].find(token) {
        let start = idx + pos;
        let end = start + token.len();
        let left_ok = start == 0 || matches!(n.as_bytes()[start - 1], b'-' | b'_' | b'.');
        let right_ok = end == n.len() || matches!(n.as_bytes()[end], b'-' | b'_' | b'.');
        if left_ok && right_ok {
            return true;
        }
        idx = start + 1;
    }
    false
}

/// 前端点击「立即更新」后调用：下载并安装最新版（Homebrew 渠道则 brew upgrade），
/// 过程通过 `netsense://update_progress` 事件广播阶段/进度，失败时返回 Err 供前端
/// 回退到「打开发布页」。
#[tauri::command(async)]
pub fn run_update(
    app: tauri::AppHandle,
    state: State<'_, std::sync::Arc<AppState>>,
    target: String,
) -> Result<(), String> {
    let t: crate::update::UpdateTarget = serde_json::from_str(&target)
        .map_err(|e| i18n::tf("upd.bad_target", &[("error", &e.to_string())]))?;
    let choice = proxy_choice_of(&state);
    let mirror = mirror_of(&state);
    crate::update::run_update(&app, &t, &choice, &mirror)
}

/// 装好新包后重启软件：macOS 与 Windows 都把「杀旧实例 + 拉起新包」交给独立进程组的
/// helper（见 [`crate::update::relaunch`]），本命令立即返回，随后本进程会被杀掉 —— 前端在
/// resolve 之后不要再做重要的事。Windows 在重启前会核对磁盘 exe 是否已是新版本；若仍是旧版
/// （升级时文件被占用、安装器没能覆盖），返回 `Err` 交由前端如实提示「请重启电脑」，而不是
/// 静默重启进旧程序。Linux 走包管理器自重启，本命令为无操作。
/// Relaunch after a successful install: on macOS and Windows the "kill the old instance and
/// launch the new build" work is handed to a helper in its own process group (see
/// [`crate::update::relaunch`]); this command returns immediately and the process is killed
/// shortly after — the frontend must not do anything important after it resolves. On Windows
/// the on-disk exe is checked before relaunch: if it is still the old build (the file was in
/// use during the upgrade and the installer could not overwrite it), an `Err` is returned so
/// the frontend can tell the user to reboot instead of silently relaunching the old build.
/// Linux self-relaunches via the package manager, so this command is a no-op there.
#[tauri::command(async)]
pub fn relaunch_app() -> Result<(), String> {
    crate::update::relaunch()
}

/// [`fetch_url`] 的总尝试次数。三次覆盖的是秒级抖动；真断网就是三次都失败。
const FETCH_ATTEMPTS: u32 = 3;

/// 拉一个 URL 的正文；失败会重试（见 [`FETCH_ATTEMPTS`]）。
///
/// 重试只能放在这里：现场（macOS，LibreSSL）release-assets 的 TLS 握手会偶发
/// `SSL_ERROR_SYSCALL`（三次里两次），而 `curl --retry` 不覆盖 SSL 错误（退出码 35 不在
/// 它的重试列表里），Windows 10 自带的 curl 7.60.1 又不认 `--retry-all-errors`。
///
/// `pub(crate)`：`update.rs` 取 SHA256SUMS 走的是同一个函数，两次对外请求因此
/// 用同一个出口，不会出现「检查更新走了代理、下载没走」。
pub(crate) fn fetch_url(url: &str, choice: &crate::netproxy::ProxyChoice) -> Result<String, String> {
    // 文本便利层：底层取的是**原始字节**，`fetch_url` 才做 lossy UTF-8 解码。
    // 二进制内容（如 Ed25519 签名 `.sig`）必须走 [`fetch_bytes`]，否则 `from_utf8_lossy`
    // 会把非 UTF-8 字节替换成 U+FFFD，签名必然验不过。
    fetch_bytes(url, choice).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// 取回 URL 的**原始字节**（不做任何文本解码）。
///
/// 更新链路的 `.sig` 是 64 字节裸 Ed25519 签名，几乎必然含非 UTF-8 字节——若经
/// `fetch_url` 的 `from_utf8_lossy` 取回，字节数与内容全毁，`verify_ed25519` 会因
/// 长度 ≠ 64 直接判 `bad`，导致**所有应用内更新验签失败、被拒**。所以二进制一律走这里。
pub(crate) fn fetch_bytes(url: &str, choice: &crate::netproxy::ProxyChoice) -> Result<Vec<u8>, String> {
    let mut last_err = String::new();
    for attempt in 1..=FETCH_ATTEMPTS {
        if attempt > 1 {
            std::thread::sleep(std::time::Duration::from_millis(400 * u64::from(attempt - 1)));
        }
        match fetch_bytes_once(url, choice) {
            Ok(body) => return Ok(body),
            Err(e) => {
                // 中间的失败不吞掉：现场报告只有「SHA256SUMS 无法下载」一句，没有任何可查
                // 的线索 —— 失败原因（TLS？超时？404？）至少要落到日志里。
                if attempt < FETCH_ATTEMPTS {
                    log::warn(&i18n::tf("upd.fetch_retry", &[
                        ("url", url),
                        ("attempt", &attempt.to_string()),
                        ("error", &e),
                    ]));
                }
                last_err = e;
            }
        }
    }
    Err(last_err)
}

/// 一次拉取尝试（不含重试），返回**原始字节**。两条实现（Windows 的 PowerShell 与其余平台的
/// curl）都在这里，因为它们对代理的态度不同 —— 见 [`crate::netproxy`] 与下面那条分支上的注释。
fn fetch_bytes_once(url: &str, choice: &crate::netproxy::ProxyChoice) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        // 「跟随系统」继续交给 PowerShell：它按 WinINET 的系统设置走，正是这个选择的意思。
        // 另外两态要求**明确表态**（直连 / 只用这一个地址），而 PowerShell 的 `-Proxy` 不认
        // socks，于是那两态交给 curl.exe —— 下载安装包用的本来就是它。
        if matches!(*choice, crate::netproxy::ProxyChoice::Follow) {
            return fetch_url_powershell(url);
        }
        fetch_url_curl(url, &crate::netproxy::proxy_args(choice, None))
    }
    #[cfg(not(windows))]
    {
        fetch_url_curl(url, &crate::netproxy::curl_proxy_args(choice))
    }
}

#[cfg(windows)]
fn fetch_url_powershell(url: &str) -> Result<Vec<u8>, String> {
    use std::os::windows::process::CommandExt;
    // URL 用单引号包住，并把里面的 `'` 按 PowerShell 的规则翻倍：传进来的不总是我们自己拼的
    // 常量（`run_update` 的 `checksum_url` 是前端回传的），不转义就能闭合字符串再拼命令。
    // `@{...}` 在 Rust format! 里用 `{{`/`}}` 转义为字面大括号。
    // 首句把 TLS 1.2 **并入**当前协议集：GitHub 只接受 TLS 1.2 及以上，而 Windows PowerShell 5.1
    // 在老 .NET Framework 上默认不协商它。用 `-bor` 而不是直接赋值，是为了只在现状之上补齐、
    // 绝不让某个本来能用的配置变差。
    //
    // 取正文时不写 `.Content` 就完事，原因有两个，都够让整条更新链路说谎：
    // 1. `.Content` 的类型跟着响应走。GitHub 的 release 资产（`SHA256SUMS`）是
    //    `application/octet-stream`，PowerShell 于是返回 **byte[]**；byte[] 被当字符串打印到
    //    stdout 时会被逐元素展开成一行一个十进制数，而我们随后把这些数字当成清单去解析 ——
    //    解析的结果是「这个资产没在 SHA256SUMS 里」，其实是「我读到的根本不是正文」。
    // 2. 就算正文是字符串，PowerShell 写 stdout 用的仍是控制台代码页（简体中文 Windows 是
    //    cp936），我们这边按 UTF-8 读：发行说明里的中文先被编成 GBK、再被当成 UTF-8 解码，
    //    于是弹窗里出现乱码。
    // 解决办法是让 PowerShell 别做文本转换：把响应**原始字节**直接写进 stdout，代码页就不再
    // 参与这条链路。RawContentStream 是响应体的字节流，不经任何解码；Content 是字符串时
    // 退化成它的 UTF-8 编码。
    let ps = format!(
        "[Net.ServicePointManager]::SecurityProtocol=[Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12;$r=Invoke-WebRequest -Uri '{}' -Headers @{{Accept='application/vnd.github+json'; UserAgent='netsense'}} -TimeoutSec 15 -UseBasicParsing;$b=$null;$s=$r.RawContentStream;if($s){{$b=$s.ToArray()}};if(-not $b){{if($r.Content -is [byte[]]){{$b=$r.Content}}else{{$b=[Text.Encoding]::UTF8.GetBytes([string]$r.Content)}}}};$o=[Console]::OpenStandardOutput();$o.Write($b,0,$b.Length);$o.Flush()",
        url.replace('\'', "''")
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &ps])
        .creation_flags(0x08000000) // CREATE_NO_WINDOW：避免偶发检查更新时闪出控制台
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        // 返回原始字节：`.sig` 等二进制必须原样取回；文本调用方（`fetch_url`）再做 lossy 解码。
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

/// 用 curl 拉一个 URL。`proxy_args` 是代理那一小段参数（见
/// [`crate::netproxy::proxy_args`]），由调用方决定内容，这里只负责拼进去。
fn fetch_url_curl(url: &str, proxy_args: &[String]) -> Result<Vec<u8>, String> {
    use std::process::Command;
    // `--proto =https`：`-L` 跟随时，重定向落点也必须是 https。只校验我们传进来的那个 URL
    // 是不够的 —— 一个 https→http 的跳转会把明文请求送出去。这条筛选不会被重定向放宽
    // （curl 对跳转目标用的是同一份协议集，实测报 `Protocol "http" disabled (in redirect)`）。
    // `--max-time 15`：现场成功拉取的那一次总耗时 8.66s，10s 的旧值把一个只是慢了一点的
    // 连接直接记成失败。与 PowerShell 腿的 `-TimeoutSec` 取同一个数。
    let mut cmd = Command::new("curl");
    cmd.args([
        "-fsSL",
        "--proto",
        "=https",
        "--max-time",
        "15",
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        "User-Agent: netsense",
    ])
    .args(proxy_args)
    .arg(url);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // 同 PowerShell 那条分支：不闪控制台
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        // 返回原始字节：`.sig` 等二进制必须原样取回；文本调用方（`fetch_url`）再做 lossy 解码。
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

/// 短超时纯文本 GET：公网 IP 探测专用，不复用 [`fetch_url_curl`] 的 GitHub 专用头与 15s 上限。
///
/// 3s：探测端点有五个、顺序回退，最坏总耗时 15s，与旧三个端点 @5s 持平 —— 加 geo 端点
/// 不劣化「全挂」时的等待。结果只用于展示，不值得为它多等。
/// Short-timeout plain-text GET for the public-IP probe (no GitHub headers, 3s cap).
fn fetch_text(url: &str, proxy_args: &[String]) -> Result<String, String> {
    use std::process::Command;
    let mut cmd = Command::new("curl");
    cmd.args(["-fsSL", "--proto", "=https", "--max-time", "3", "-H", "User-Agent: netsense"])
        .args(proxy_args)
        .arg(url);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // 不闪控制台 / no console flash
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

/// 出口的 IP 与归属地：面板与设置页上「我现在从哪个地址出去」的那一行。
///
/// 归属地是**可选**的：给出位置的服务（ipip.net / ip.sb / ipapi.co / ipwho.is）都被挡时，
/// 退到只回 IP 的服务（ipify）仍然回答得了「出口是哪」这个更重要的问题。
#[derive(serde::Serialize)]
struct IpInfo {
    ip: String,
    location: Option<String>,
    /// ISO 3166-1 alpha-2 国家码（JSON 端点给；ipip.net 的纯文本没有）。
    /// 大陆判定以它为准：`CN` 精确，且天然排除 HK / 澳门 / 台湾。
    country_code: Option<String>,
    /// 归属地是否在中国大陆（HK / 澳门 / 台湾是独立国名，不算）。用于设置界面「仅在大陆摆出预置镜像」。
    is_mainland: bool,
}

/// 由归属地推导是否中国大陆：优先认 ISO 国家码 `CN`（JSON 端点给的值，精确，且天然排除
/// HK / 澳门 / 台湾）；没有国家码的端点（ipip.net 纯文本）退回 location 前缀判据。
/// 源码不出现中文字面量 —— 前缀比较用转义写。
///
/// 已知边界：ipip.net 的中文文案不带国家码，若把 HK / 澳门 / 台湾 拼成「中国 香港」式
/// 前缀，前缀判据会把它算成大陆 —— 纯文本端点区分不到更细，保持既有判据、不猜。
fn mark_mainland(mut info: IpInfo) -> IpInfo {
    let by_code = info.country_code.as_deref() == Some("CN");
    let by_prefix = info
        .location
        .as_deref()
        .map(|l| l.starts_with("\u{4e2d}\u{56fd}"))
        .unwrap_or(false);
    info.is_mainland = by_code || by_prefix;
    info
}

/// 出口公网 IP 是否像样（架构上的 Egress / Public IP 层）。
///
/// 比「字符集干净」更严一格：`999.999.999.999` 字符集也干净，但不是地址 —— 外部服务被
/// 劫持或返回一段错误页时，摆出一个假 IP 比摆出「—」糟得多。
fn is_plausible_ip(s: &str) -> bool {
    s.parse::<std::net::IpAddr>().is_ok()
}

/// 探测端点表：五个服务各带自己的解析器（返回形状不同，见各自的解析函数）。
///
/// 顺序有讲究 —— `myip.ipip.net` 一条就同时给出 IP 和中文归属地（国内可达性最好），
/// `api.ip.sb` / `ipapi.co` / `ipwho.is` 给结构化归属地（都带 ISO 国家码，大陆判定靠它），
/// `api.ipify` 只给 IP：越往后信息越少，但越不容易被挡。
/// 单一第三方端点可能在部分网络下被墙 / 限流 / 超时，链起来更稳；任一端点返回不像 IP
/// 的内容都会被挡掉、继续下一个。geo 端点有四个，「只显示 IP 没有归属地」只剩四条腿
/// 全挂这一种可能；探测专用 [`fetch_text`] 3s 上限，五个全挂的最坏总耗时与旧版持平。
type IpEndpoint = (&'static str, fn(&str) -> Option<IpInfo>);

const IP_ENDPOINTS: [IpEndpoint; 5] = [
    ("https://myip.ipip.net", parse_ipip),
    ("https://api.ip.sb/geoip", parse_ipsb),
    ("https://ipapi.co/json/", parse_ipapi),
    ("https://ipwho.is/", parse_ipwho),
    ("https://api.ipify.org?format=json", parse_ipify),
];

/// 按界面语言给端点排序：各服务的归属地是**固定语言**的（ipip.net 回中文，
/// 其余 geo 端点回英文），谁先命中谁就决定了读数用的语言。界面是中文时把
/// ipip.net 排第一，其余语言把它挪到只给 IP 的 ipify 之前 —— 这样既让读数
/// 跟界面一致，又保留中文端点在西方端点全被挡时的兜底位置。
///
/// 只要判据是「前缀 = zh」：zh / zh-TW / zh-CN 都走中文优先，en/ja/ko 不走。
/// 纯函数，任何架构都能单测 —— 探测结果不该取决于跑在哪台机器上。
fn ordered_endpoints(lang: &str) -> Vec<IpEndpoint> {
    let mut endpoints = IP_ENDPOINTS.to_vec();
    if lang.trim().to_ascii_lowercase().starts_with("zh") {
        return endpoints;
    }
    // 非中文界面：把中文端点移到最后（ipify 之前，仍作兜底）。
    if let Some(pos) = endpoints.iter().position(|(url, _)| *url == "https://myip.ipip.net") {
        let zh = endpoints.remove(pos);
        let insert_at = endpoints
            .iter()
            .position(|(url, _)| *url == "https://api.ipify.org?format=json")
            .unwrap_or(endpoints.len());
        endpoints.insert(insert_at, zh);
    }
    endpoints
}

/// 探测当前出口的 IP 与归属地。走**给定的那个出口**（与更新下载同一套代理判定），
/// 短超时；结果只用于展示，不落盘、不参与条件匹配。`lang` 是界面语言，用来挑
/// 归属地用哪种语言呈现（见 [`ordered_endpoints`]）。
fn probe_ip(choice: &crate::netproxy::ProxyChoice, lang: &str) -> Option<IpInfo> {
    let endpoints = ordered_endpoints(lang);
    // Windows 上「跟随系统」继续交给 PowerShell：它按 WinINET 的系统设置走，正是这个
    // 选择的意思（curl 在 Windows 上不读系统代理）。另外两态要求明确表态，走 curl。
    #[cfg(windows)]
    if matches!(*choice, crate::netproxy::ProxyChoice::Follow) {
        for (url, parse) in &endpoints {
            if let Ok(bytes) = fetch_url_powershell(url) {
                if let Some(info) = parse(&String::from_utf8_lossy(&bytes)) {
                    return Some(mark_mainland(info));
                }
            }
        }
        return None;
    }
    let proxy = crate::netproxy::curl_proxy_args(choice);
    for (url, parse) in &endpoints {
        if let Ok(body) = fetch_text(url, &proxy) {
            if let Some(info) = parse(&body) {
                return Some(mark_mainland(info));
            }
        }
    }
    None
}

/// The service returns plain text like "当前 IP：1.2.3.4  来自于：中国 湖北 武汉  电信".
/// `myip.ipip.net` 的纯文本：「当前 IP：1.2.3.4  来自于：中国 湖北 武汉  电信」。
///
/// 锚「IP」后面那个全角冒号，取其后第一个空白分隔的词：那句话的前缀（「当前」）与归属地
/// 都是会变的文案，锚错一次就会把「来自于」当成 IP。IPv6 含冒号，所以按空白切词。
/// 归属地锚点两种写法都认：服务实际回的是「来自于」（来/自/于），旧代码只认「自来于」
/// （自/来/于），于是 IP 解析成功、location 却是 None，界面只剩一个裸 IP。两种都收，
/// 兼容服务改版前后；单测钉住这两种与真实响应。
/// Both word orders are accepted: the live service says "来自于", while older code only
/// matched "自来于" — the IP parsed but the location stayed empty, leaving a bare IP in the UI.
/// （服务返回的是中文文案，而源码里不写中文字面量 —— 锚点用转义写。）
fn parse_ipip(text: &str) -> Option<IpInfo> {
    let rest = text.split("IP\u{ff1a}").nth(1)?;
    let ip = rest.split_whitespace().next()?;
    if !is_plausible_ip(ip) {
        return None;
    }
    // 先认现行「来自于」，再退回旧「自来于」；取到第一个非空结果即止。
    // Try the current "来自于" first, then fall back to the old "自来于".
    let anchors = ["\u{6765}\u{81ea}\u{4e8e}\u{ff1a}", "\u{81ea}\u{6765}\u{4e8e}\u{ff1a}"];
    let location = anchors.iter().find_map(|a| {
        rest.split(a)
            .nth(1)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    });
    Some(IpInfo {
        ip: ip.to_string(),
        location,
        country_code: None, // 纯文本文案不带 ISO 国家码，大陆判定退回 location 前缀
        is_mainland: false,
    })
}

/// `api.ip.sb/geoip` 的 JSON：`{"ip":..,"country":..,"country_code":..,"region":..,"city":..}`。
///
/// 归属地由不空的几段拼出来 —— 少任何一段都少点信息，但 IP 本身已经回答得了主要问题。
/// `country` 是**国名**（对中国返回 `China` 而非「中国」），大陆判定因此认 `country_code`；
/// `location` 仍拼 `country`（给人看的）。
fn parse_ipsb(text: &str) -> Option<IpInfo> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let ip = v.get("ip")?.as_str()?;
    if !is_plausible_ip(ip) {
        return None;
    }
    let parts: Vec<&str> = ["country", "region", "city"]
        .iter()
        .filter_map(|k| v.get(*k).and_then(|x| x.as_str()))
        .filter(|s| !s.is_empty())
        .collect();
    Some(IpInfo {
        ip: ip.to_string(),
        location: (!parts.is_empty()).then(|| parts.join(", ")),
        country_code: v
            .get("country_code")
            .and_then(|x| x.as_str())
            .map(str::to_string),
        is_mainland: false,
    })
}

/// `ipapi.co/json/` 的 JSON。它的 `country` 是 **ISO 码**（`US`），国名在 `country_name`
/// —— 拼给人看的 `location` 用后者，大陆判定取 `country_code`（与 `country` 同值，二者
/// 取不到时互为兜底）。免费端点限流时回 `{"error":{...}}`，整个打回。
fn parse_ipapi(text: &str) -> Option<IpInfo> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    if v.get("error").is_some() {
        return None;
    }
    let ip = v.get("ip")?.as_str()?;
    if !is_plausible_ip(ip) {
        return None;
    }
    let parts: Vec<&str> = ["country_name", "region", "city"]
        .iter()
        .filter_map(|k| v.get(*k).and_then(|x| x.as_str()))
        .filter(|s| !s.is_empty())
        .collect();
    let code = v
        .get("country_code")
        .or_else(|| v.get("country"))
        .and_then(|x| x.as_str())
        .map(str::to_string);
    Some(IpInfo {
        ip: ip.to_string(),
        location: (!parts.is_empty()).then(|| parts.join(", ")),
        country_code: code,
        is_mainland: false,
    })
}

/// `ipwho.is/` 的 JSON：`{"success":true,"ip":..,"country":..,"country_code":..,...}`。
///
/// `success` 不为 true 即错误响应（带 `message`），整个打回；`country` 是国名，
/// 大陆判定认 `country_code`（与 ip.sb 同一套）。
fn parse_ipwho(text: &str) -> Option<IpInfo> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    if v.get("success").and_then(|x| x.as_bool()) != Some(true) {
        return None;
    }
    let ip = v.get("ip")?.as_str()?;
    if !is_plausible_ip(ip) {
        return None;
    }
    let parts: Vec<&str> = ["country", "region", "city"]
        .iter()
        .filter_map(|k| v.get(*k).and_then(|x| x.as_str()))
        .filter(|s| !s.is_empty())
        .collect();
    Some(IpInfo {
        ip: ip.to_string(),
        location: (!parts.is_empty()).then(|| parts.join(", ")),
        country_code: v
            .get("country_code")
            .and_then(|x| x.as_str())
            .map(str::to_string),
        is_mainland: false,
    })
}

/// `api.ipify.org?format=json`：只有 `{"ip":..}`，没有归属地。
fn parse_ipify(text: &str) -> Option<IpInfo> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let ip = v.get("ip")?.as_str()?;
    is_plausible_ip(ip).then(|| IpInfo {
        ip: ip.to_string(),
        location: None,
        country_code: None,
        is_mainland: false,
    })
}

/// 探测当前出口公网 IP（架构上的 Egress / Public IP 层，独立于任何网卡）。
///
/// 走**软件设置里存着的那一个出口**（与更新下载同一套），短超时，结果只用于展示，
/// 不落盘、不参与条件匹配。面板（`popup.html`）用它：那一行回答「我现在从哪出去」。
/// 返回 JSON `{"ip":..,"location":..}`；取不到时 `null`，前端那一行显示「—」。
#[tauri::command(async)]
pub fn get_public_ip(state: State<'_, std::sync::Arc<AppState>>) -> Option<String> {
    let lang = i18n::current().code().to_string();
    probe_ip(&proxy_choice_of(&state), &lang)
        .and_then(|i| serde_json::to_string(&i).ok())
}

/// 探测一个**还没存下来的**候选出口：设置界面换代理选项时立刻能看见「选这个会从哪出去」。
///
/// 与 [`get_public_ip`] 的区别只在出口从哪来：那个用存好的设置，这个用界面上正选着的
/// 三态 + 地址。判定抽成了 [`crate::netproxy::choice_from_ui`]，与保存（`set_update_proxy`）
/// 共用一句 —— 探测走的必须是保存后将会走的那条路，否则这行数字本身就是错的。
#[tauri::command(async)]
pub fn probe_public_ip(mode: String, url: String, lang: Option<String>) -> Result<String, String> {
    let choice = crate::netproxy::choice_from_ui(&mode, &url)
        .ok_or_else(|| i18n::t("sett.proxy_rejected"))?;
    probe_ip(&choice, lang.as_deref().unwrap_or("en"))
        .and_then(|i| serde_json::to_string(&i).ok())
        .ok_or_else(|| i18n::t("sett.ip_unreachable"))
}

/// 这一次对外请求走哪个出口（软件设置里的那三态）。
///
/// 「跟随系统」不缓存：每次发请求现问一次操作系统，代理客户端开关与换网络因此立刻生效，
/// 不会留下一个昨天读到的地址。
pub(crate) fn proxy_choice_of(state: &AppState) -> crate::netproxy::ProxyChoice {
    state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .proxy
        .choice()
}

/// 软件设置里选的下载镜像。与 [`proxy_choice_of`] 同一处取出、同一份锁：
/// `check_update` 与 `run_update` 必须读到同一个值，否则「检查一下载得动、真下载时却换了条路」。
pub(crate) fn mirror_of(state: &AppState) -> crate::appconfig::UpdateMirror {
    state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .update_mirror
        .clone()
}

/// `UpdateMirror` → 界面的那一份（前缀字符串或空串）。
///
/// 它自己的序列化形状（一个带标签的对象）对界面没有意义，而「下拉要按这个值回显」——
/// 同一个换算在四个地方用（回显、保存返回、删预设返回、恢复返回），各写一遍就会漂。
fn mirror_string(m: &crate::appconfig::UpdateMirror) -> String {
    match m {
        crate::appconfig::UpdateMirror::Direct => String::new(),
        crate::appconfig::UpdateMirror::Prefix(p) => p.clone(),
    }
}

/// 是否通过 Homebrew 安装（用于给出 `brew upgrade` 而非下载链接）。
///
/// 复用 `update::is_brew_install`，使 `check_update` 回报的渠道与 `run_update` 的实际
/// 路由判定完全同源 —— 否则前端可能显示「下载安装」而实际走了 brew（或反之）。
fn is_homebrew_install() -> bool {
    crate::update::is_brew_install()
}

fn parse_ver(v: &str) -> Vec<u32> {
    v.split('.')
        .filter_map(|p| p.trim().parse::<u32>().ok())
        .collect()
}

/// 语义化版本比较：latest 是否比 current 新（仅比前三个数字段）。
fn is_newer(latest: &str, current: &str) -> bool {
    let a = parse_ver(latest);
    let b = parse_ver(current);
    for i in 0..3 {
        let x = *a.get(i).unwrap_or(&0);
        let y = *b.get(i).unwrap_or(&0);
        if x != y {
            return x > y;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{
        allowed_scripts_with, asset_matches, install_verdict, installable_ext, is_plausible_ip,
        mark_mainland, ordered_endpoints, parse_ipapi, parse_ipify, parse_ipip, parse_ipsb,
        parse_ipwho, pick_asset_for, pick_install_asset, pick_install_asset_for,
        pick_verified_asset, platform_of, script_folder_path, token_anchored, valid_script_name,
        IP_ENDPOINTS, Sums,
    };
    use crate::config::Config;
    use serde_json::json;

    fn url(s: &str) -> Option<String> {
        Some(s.to_string())
    }

    /// 三个探测端点的返回形状各不一样，而「摆出一个假 IP 比摆出『—』糟得多」——
    /// 所以每个解析器都要被不像 IP 的内容打回来。归属地缺失不是失败（IPify 那条路）。
    #[test]
    fn ip_probe_parsers_accept_real_shapes_and_reject_junk() {
        // ipip.net：IP 与中文归属地在一行里，锚点是「IP：」之后第一个词。
        // 服务实际回「来自于」（来/自/于）—— 这是线上真实形状；旧「自来于」（自/来/于）
        // 也要兼容。两者都解析出 IP 与归属地，不能只认一个而让界面只剩裸 IP。
        let live = parse_ipip("当前 IP：171.83.76.212  来自于：中国 湖北 武汉  电信").unwrap();
        assert_eq!(live.ip, "171.83.76.212");
        assert_eq!(live.location.as_deref(), Some("中国 湖北 武汉  电信"));
        let info = parse_ipip("当前 IP：171.83.70.248  自来于：中国 湖北 武汉  电信").unwrap();
        assert_eq!(info.ip, "171.83.70.248");
        assert_eq!(info.location.as_deref(), Some("中国 湖北 武汉  电信"));
        // IPv6 含冒号：按空白切词才切得对。
        let v6 = parse_ipip("当前 IP：2001:db8::1  来自于：美国 加州").unwrap();
        assert_eq!(v6.ip, "2001:db8::1");
        assert_eq!(v6.location.as_deref(), Some("美国 加州"));
        // 没有归属地段（服务只回了 IP）→ 位置为空，不算失败。
        let no_loc = parse_ipip("当前 IP：10.0.0.9").unwrap();
        assert_eq!(no_loc.location, None);
        // 劫持/错误页：不是这个形状就整个打回，让下一个端点接手。
        assert!(parse_ipip("<html>502 Bad Gateway</html>").is_none());
        assert!(parse_ipip("当前 IP：999.999.999.999").is_none());

        // ip.sb：JSON，归属地由不空的几段拼出。country 是英文国名（中国 → "China"），
        // 大陆判定认 country_code —— 实测形状：{"country":"United States","country_code":"US",...}。
        let sb = parse_ipsb(
            r#"{"ip":"8.8.8.8","country":"美国","country_code":"US","region":"","city":"山景城"}"#,
        )
        .unwrap();
        assert_eq!(sb.ip, "8.8.8.8");
        assert_eq!(sb.location.as_deref(), Some("美国, 山景城"));
        assert_eq!(sb.country_code.as_deref(), Some("US"));
        assert!(parse_ipsb(r#"{"country":"x"}"#).is_none());

        // ipapi.co：country 是 ISO 码、country_name 才是国名；限流回 error 体。
        let co = parse_ipapi(
            r#"{"ip":"1.2.3.4","country":"CN","country_name":"China","region":"Hubei","city":"Wuhan"}"#,
        )
        .unwrap();
        assert_eq!(co.ip, "1.2.3.4");
        assert_eq!(co.location.as_deref(), Some("China, Hubei, Wuhan"));
        assert_eq!(co.country_code.as_deref(), Some("CN"));
        let co_nocode = parse_ipapi(r#"{"ip":"1.2.3.4","country":"US","country_name":"United States"}"#)
            .unwrap();
        assert_eq!(co_nocode.country_code.as_deref(), Some("US")); // country 兜底
        assert!(parse_ipapi(r#"{"error":{"message":"rate limited"}}"#).is_none());

        // ipwho.is：success 不为 true 即错误响应，整个打回。
        let who = parse_ipwho(
            r#"{"success":true,"ip":"5.6.7.8","country":"China","country_code":"CN","region":"Hubei","city":"Wuhan"}"#,
        )
        .unwrap();
        assert_eq!(who.ip, "5.6.7.8");
        assert_eq!(who.location.as_deref(), Some("China, Hubei, Wuhan"));
        assert_eq!(who.country_code.as_deref(), Some("CN"));
        assert!(parse_ipwho(r#"{"success":false,"message":"boycott"}"#).is_none());

        // ipify：只有 IP。
        let ify = parse_ipify(r#"{"ip":"1.1.1.1"}"#).unwrap();
        assert_eq!(ify.ip, "1.1.1.1");
        assert_eq!(ify.location, None);
        assert_eq!(ify.country_code, None);
        assert!(parse_ipify("1.1.1.1").is_none()); // 不是 JSON

        // 字符集干净但不是地址 → 不像样。
        assert!(!is_plausible_ip("999.999.999.999"));
        assert!(is_plausible_ip("171.83.70.248"));
        assert!(is_plausible_ip("2001:db8::1"));
    }

    /// 大陆判据：ISO 国家码 `CN` 精确命中；JSON 端点给英文国名（"China"）时前缀判据本来
    /// 会漏，码判据补上；HK / 澳门 / 台湾 的码不是 `CN`，天然排除。无国家码的纯文本端点
    /// （ipip.net）退回中文前缀判据。
    #[test]
    fn mainland_judgement_prefers_iso_country_code() {
        // 英文国名 + CN 码：location 是 "China, ..."，不以「中国」开头，只有码判据救得回来。
        let cn = mark_mainland(super::IpInfo {
            ip: "1.2.3.4".into(),
            location: Some("China, Hubei, Wuhan".into()),
            country_code: Some("CN".into()),
            is_mainland: false,
        });
        assert!(cn.is_mainland);

        // 境外：码与前缀都不命中。
        let us = mark_mainland(super::IpInfo {
            ip: "8.8.8.8".into(),
            location: Some("United States, Delaware".into()),
            country_code: Some("US".into()),
            is_mainland: false,
        });
        assert!(!us.is_mainland);

        // HK / 澳门 / 台湾：地区码独立，不算大陆。
        for code in ["HK", "MO", "TW"] {
            let r = mark_mainland(super::IpInfo {
                ip: "1.1.1.1".into(),
                location: Some("Hong Kong".into()),
                country_code: Some(code.into()),
                is_mainland: false,
            });
            assert!(!r.is_mainland, "{code} must not count as mainland");
        }

        // ipip.net 纯文本：无国家码，退回中文前缀判据。
        let text = mark_mainland(super::IpInfo {
            ip: "171.83.70.248".into(),
            location: Some("中国 湖北 武汉".into()),
            country_code: None,
            is_mainland: false,
        });
        assert!(text.is_mainland);

        // 两个判据都没有（ipify 只给 IP）：不算大陆。
        let bare = mark_mainland(super::IpInfo {
            ip: "1.1.1.1".into(),
            location: None,
            country_code: None,
            is_mainland: false,
        });
        assert!(!bare.is_mainland);
    }

    #[test]
    fn a_homebrew_install_is_always_installable() {
        // brew 渠道不下载任何东西，也就没有「拿不到校验值」这一说。
        // 这条同时钉住：判定不会为 Homebrew 多发一次请求。
        assert_eq!(install_verdict(true, None, None, None, &Sums::Absent), None);
    }

    #[test]
    fn a_missing_asset_is_reported_before_checksums_are_considered() {
        assert_eq!(
            install_verdict(
                false,
                None,
                None,
                url("https://example.invalid/SHA256SUMS").as_ref(),
                &Sums::Absent,
            ),
            Some("no_asset")
        );
    }

    #[test]
    fn a_release_without_checksums_is_not_installable() {
        assert_eq!(
            install_verdict(
                false,
                url("https://example.invalid/NetSense.dmg").as_ref(),
                url("NetSense.dmg").as_ref(),
                None,
                &Sums::Absent,
            ),
            Some("no_sums")
        );
    }

    #[test]
    fn an_unusable_checksum_link_is_rejected_before_leaving_the_process() {
        // 非 https 的校验链接等同于没有校验链接 —— 而且必须在拨号之前判掉，
        // 否则这个测试就要真的去下载了。
        assert_eq!(
            install_verdict(
                false,
                url("https://example.invalid/NetSense.dmg").as_ref(),
                url("NetSense.dmg").as_ref(),
                url("http://example.invalid/SHA256SUMS").as_ref(),
                &Sums::Absent,
            ),
            Some("no_sums")
        );
        assert_eq!(
            install_verdict(
                false,
                url("https://example.invalid/NetSense.dmg").as_ref(),
                url("NetSense.dmg").as_ref(),
                url("   ").as_ref(),
                &Sums::Absent,
            ),
            Some("no_sums")
        );
    }

    /// 平台无关版本（[`pick_install_asset_for`]）与按 `cfg!` 推导平台的那个
    /// （[`pick_install_asset`]）必须给出**同一个答案** —— 抽参数那一步最容易出的错
    /// 就是「测试里走新函数、生产里走旧函数」，两边的行为悄悄分叉。
    ///
    /// 这条用例因此**故意**用两个入口跑同一份资产：断言两者挑中的名字一致。
    /// 它跑在哪台机器上都成立（两边的平台推导规则相同），不依赖架构。
    #[test]
    fn the_platform_agnostic_picker_agrees_with_the_cfg_derived_one() {
        let assets = shipped_assets();
        let release = json!({
            "assets": [{ "name": "SHA256SUMS", "browser_download_url": "https://example.invalid/SHA256SUMS" }]
        });
        let (_dl, via_cfg, _cu, _s) = pick_install_asset(&release, &assets, None);
        // 显式侧的平台必须和 `pick_install_asset` 内部按 `cfg!` 推出的**逐字一致**，
        // 否则在 32 位 x86 或 ARM64 Windows 这类「非 x86_64」的构建腿上，cfg 侧推出
        // `x86` / `arm64`，而这里若写死 `x86_64`，两边挑中的名字就不同 —— 这条用例
        // 本来要在任意架构的 CI 腿上都成立，却反过来依赖了架构（v1.8.5 的 windows-x86
        // 腿就栽在这）。所以这里照搬上面的推导规则。
        let goos = if cfg!(target_os = "macos") {
            "macos"
        } else if cfg!(target_os = "windows") {
            "windows"
        } else {
            "linux"
        };
        let goarch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else if cfg!(target_arch = "x86_64") {
            "x86_64"
        } else if cfg!(target_arch = "x86") {
            "x86"
        } else {
            "other"
        };
        let (_dl2, via_explicit, _cu2, _s2) =
            pick_install_asset_for(&release, &assets, None, goos, goarch);
        assert_eq!(
            via_cfg, via_explicit,
            "{goos}/{goarch}: 两个入口必须给出同一个答案"
        );
    }

    /// 用户现场回归（v1.7.1，64 位 Windows + x64 构建）：直连取 SHA256SUMS 失败曾被界面
    /// 说成「当前平台没有可安装的安装包」—— x64 安装包其实已经挑中，坏的只是校验清单那一跳。
    /// Field report (v1.7.1, 64-bit Windows, x64 build): an unreachable SHA256SUMS used to
    /// surface as "no installable package for this platform" although the installer itself
    /// had been picked all along.
    ///
    /// ⚠️ 平台是**写死**的（windows / x86_64），不是「按跑测试的这台机器算」。
    /// 这条用例一开始调的是那个按 `cfg!(target_arch)` 推导平台的函数，于是它在 x86_64 上
    /// 过、在 ARM64 Linux 上红（v1.8.4 的 linux-arm64 腿：243 passed / 1 failed）——
    /// 那条腿的资产表里只有 `amd64.deb`，而 ARM64 上要找的是 arm64 包，于是「安装包消失」
    /// 成了架构的产物，而不是逻辑的产物。平台提成参数后，每条 CI 腿跑的输入都一样。
    #[test]
    fn an_unreachable_checksum_manifest_does_not_hide_the_installer() {
        let assets = shipped_assets();
        let release = json!({
            "assets": [{ "name": "SHA256SUMS", "browser_download_url": "https://example.invalid/SHA256SUMS" }]
        });
        // 预检没拿到正文（线上：直连与镜像都失败 → `Sums::Unreachable` → `text()` 为 None）。
        let (dl, name, cu, _size) =
            pick_install_asset_for(&release, &assets, None, "windows", "x86_64");
        // 资产在、清单下不到：安装包必须照样挑得到。
        assert!(name.is_some(), "取不到校验清单不该让安装包消失: {name:?}");
        assert!(dl.is_some() && cu.is_some(), "链接该在: {:?}", (dl, cu));
        // 判定必须说「校验清单下不到」，而不是「没有可安装的包」。
        assert_eq!(
            install_verdict(false, dl.as_ref(), name.as_ref(), cu.as_ref(), &Sums::Unreachable),
            Some("sums_unreachable")
        );
    }

    /// 同一件事的**架构无关**版本：Windows 上有 nsis/msi 两个候选，Linux 上只有 deb。
    /// 这条用例把「清单下不到」在几个平台上各跑一遍，确认**没有任何一个平台**会因此
    /// 把安装包报成「不存在」。
    ///
    /// 之前只有 windows+x86_64 一条，于是 ARM64 Linux 这条腿上没有覆盖 ——
    /// 而恰恰是它（第一个真正跑起来的 arm64 腿）暴露了那条平台依赖。
    #[test]
    fn an_unreachable_manifest_never_hides_an_installer_on_any_platform() {
        let release = json!({
            "assets": [{ "name": "SHA256SUMS", "browser_download_url": "https://example.invalid/SHA256SUMS" }]
        });
        // 每个平台一份「那个平台真会发的资产」，形状取自发布页上真实存在的名字。
        let cases: &[(&str, &str, &[&str])] = &[
            ("windows", "x86_64", &["NetSense_1.0.3_x64-setup.exe"]),
            ("windows", "arm64", &["NetSense_1.0.3_arm64-setup.exe"]),
            ("windows", "x86", &["NetSense_1.0.3_x86-setup.exe"]),
            ("macos", "arm64", &["NetSense_1.0.3_aarch64.dmg"]),
            ("macos", "x86_64", &["NetSense_1.0.3_x64.dmg"]),
            ("linux", "x86_64", &["NetSense_1.0.3_amd64.deb"]),
            ("linux", "arm64", &["NetSense_1.0.3_arm64.deb"]),
        ];
        for (goos, goarch, names) in cases {
            let assets: Vec<serde_json::Value> = names
                .iter()
                .map(|n| json!({ "name": n, "url": format!("https://example.invalid/{n}") }))
                .collect();
            let (dl, name, cu, _) =
                pick_install_asset_for(&release, &assets, None, goos, goarch);
            assert!(
                name.is_some(),
                "{goos}/{goarch}: 取不到校验清单不该让安装包消失: {name:?}"
            );
            assert!(dl.is_some() && cu.is_some(), "{goos}/{goarch}: 链接该在");
            assert_eq!(
                install_verdict(false, dl.as_ref(), name.as_ref(), cu.as_ref(), &Sums::Unreachable),
                Some("sums_unreachable"),
                "{goos}/{goarch}: 判定必须说「清单下不到」"
            );
        }
    }

    /// 用户现场的精确形状：windows + x86_64。`pick_asset_for` 是纯函数，所以这条在
    /// macOS / Linux 的 runner 上跑的也是 windows+x86_64 这一支。
    #[test]
    fn the_x64_windows_installer_survives_an_unreachable_manifest() {
        let assets = shipped_assets();
        let picked = pick_asset_for(&assets, "windows", "x86_64").unwrap();
        assert_eq!(picked["name"], "NetSense_1.0.3_x64-setup.exe");
        let name = picked["name"].as_str().unwrap().to_string();
        let dl = picked["url"].as_str().unwrap().to_string();
        let cu = "https://example.invalid/SHA256SUMS".to_string();
        assert_eq!(
            install_verdict(false, Some(&dl), Some(&name), Some(&cu), &Sums::Unreachable),
            Some("sums_unreachable")
        );
    }

    /// 清单只影响「挑哪个」，不影响「有没有」。v1.8.4 之前拿不到清单就返回 `None`，
    /// 把「SHA256SUMS 下载失败」误报成「本平台没有可安装的包」。
    /// The manifest only steers which installer is picked; it must never make the
    /// installer disappear.
    #[test]
    fn the_manifest_only_steers_the_choice_it_never_erases_the_installer() {
        let assets = shipped_assets();
        let hash = "0af7f0e1c2b3a4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c8d9";
        // 清单只列了 msi：偏好项（setup.exe）没列上 → 改挑列上了的 msi（既有行为不变）。
        let sums = format!("{hash}  NetSense_1.0.3_x64_en-US.msi\n");
        assert_eq!(
            pick_verified_asset(&assets, "windows", "x86_64", Some(&sums)).unwrap()["name"],
            "NetSense_1.0.3_x64_en-US.msi"
        );
        // 一个都没列上：返回偏好项而不是 None —— 「清单里没有这个包」由 `install_verdict`
        // 报 `no_sums`（界面说「无法校验」），不该被说成「没有可安装的包」。
        let unrelated = format!("{hash}  some-other-file.bin\n");
        assert_eq!(
            pick_verified_asset(&assets, "windows", "x86_64", Some(&unrelated)).unwrap()["name"],
            "NetSense_1.0.3_x64-setup.exe"
        );
        // 压根没拿到清单：同样返回偏好项（线上：SHA256SUMS 直连与镜像都取不到）。
        assert_eq!(
            pick_verified_asset(&assets, "windows", "x86_64", None).unwrap()["name"],
            "NetSense_1.0.3_x64-setup.exe"
        );
        // 真正没有候选时仍然是 None —— 上面几条放宽的不是这一条。
        assert_eq!(pick_verified_asset(&assets, "windows", "arm64", None), None);
    }

    /// 回归防护：CI 的 7 条腿分属 3 个 OS × 4 个架构。**任何一条断言「挑到了某个包」
    /// 的用例，若它的平台是按 `cfg!` 推导的，就只在那一条腿上成立** ——
    /// v1.8.4 的 linux-arm64 腿就是这样红的（243 passed / 1 failed，挂在
    /// 「取不到校验清单不该让安装包消失」上：ARM64 上要找 arm64 包，
    /// 而那份资产表里只有 `amd64.deb`）。
    ///
    /// 这条用例把「平台由谁决定」这件事变成可断言的：挑选逻辑的入口分成两层 ——
    /// `pick_install_asset`（按 `cfg!` 推导，生产用）与 `pick_install_asset_for`
    /// （平台由调用方给定，测试用）。断言这个分层**存在且两边一致**，
    /// 于是「有人又把测试改回依赖 `cfg!`」会在本机就被看见。
    #[test]
    fn the_platform_is_a_parameter_not_a_property_of_the_test_machine() {
        let assets = shipped_assets();
        let release = json!({
            "assets": [{ "name": "SHA256SUMS", "browser_download_url": "https://example.invalid/SHA256SUMS" }]
        });
        // 每个平台都必须能用自己的资产挑到包 —— 不论这条用例跑在哪台机器上。
        for (goos, goarch, expected) in [
            ("windows", "x86_64", "NetSense_1.0.3_x64-setup.exe"),
            ("macos", "arm64", "NetSense_1.0.3_aarch64.dmg"),
            ("macos", "x86_64", "NetSense_1.0.3_x64.dmg"),
            ("linux", "x86_64", "NetSense_1.0.3_amd64.deb"),
        ] {
            let (_, name, _, _) =
                pick_install_asset_for(&release, &assets, None, goos, goarch);
            assert_eq!(
                name.as_deref(),
                Some(expected),
                "{goos}/{goarch}: 平台是参数，挑选结果不该随跑测试的机器变"
            );
        }
        // 平台写死成 arm64 时，arm64 的包挑不到就是挑不到（资产表里确实没有）——
        // 这与「跑在 ARM64 机器上」是两件不同的事，不该混为一谈。
        assert_eq!(
            pick_install_asset_for(&release, &assets, None, "linux", "arm64").1,
            None,
            "资产表里没有 arm64 的包，挑不到是对的"
        );
    }

    /// 1.0.3 那次发布里真实存在的资产。名字里**没有** OS token：只按 token 认平台
    /// 的话，mac 与 linux 会一个都挑不出来。
    fn shipped_assets() -> Vec<serde_json::Value> {
        [
            "NetSense_1.0.3_aarch64.dmg",
            "NetSense_1.0.3_amd64.deb",
            "NetSense_1.0.3_x64.dmg",
            "NetSense_1.0.3_x64-setup.exe",
            "NetSense_1.0.3_x64_en-US.msi",
            "NetSense_1.0.3_x86-setup.exe",
            "NetSense_1.0.3_x86_en-US.msi",
        ]
        .into_iter()
        .map(|n| json!({ "name": n, "url": format!("https://example.invalid/{n}") }))
        .collect()
    }

    #[test]
    fn an_asset_is_matched_by_extension_before_os_token() {
        let assets = shipped_assets();
        // 这三条是 1.0.3 弹窗上那句 "No installable package for this platform" 的正面：
        // mac 的两个架构和 linux 都要能挑到自己那个包。
        assert_eq!(
            pick_asset_for(&assets, "macos", "arm64").unwrap()["name"],
            "NetSense_1.0.3_aarch64.dmg"
        );
        assert_eq!(
            pick_asset_for(&assets, "macos", "x86_64").unwrap()["name"],
            "NetSense_1.0.3_x64.dmg"
        );
        assert_eq!(
            pick_asset_for(&assets, "linux", "x86_64").unwrap()["name"],
            "NetSense_1.0.3_amd64.deb"
        );
        // Windows 的 .exe 与 .msi 都有安装实现（NSIS / msiexec），取清单里先出现的那个。
        assert_eq!(
            pick_asset_for(&assets, "windows", "x86_64").unwrap()["name"],
            "NetSense_1.0.3_x64-setup.exe"
        );
    }

    #[test]
    fn a_wrong_architecture_is_declined_rather_than_downgraded_to() {
        // 钉住被删掉的那轮退让：本架构挑不到就是挑不到，不能拿别的架构的包凑数 ——
        // 凑来的包装不上，却会显得「找到了」。
        let assets = shipped_assets();
        assert_eq!(pick_asset_for(&assets, "windows", "arm64"), None);
        assert_eq!(pick_asset_for(&assets, "macos", "other"), None);
        assert!(!asset_matches("NetSense_1.0.3_x64.dmg", "macos", "arm64"));
    }

    /// 32 位 x86 Windows：CI 每个版本都发 `_x86-setup.exe` / `_x86_en-US.msi`，挑包必须
    /// 认得出。这条曾经是坏的 —— goarch 判定没有 x86 分支，32 位落进 "other"，
    /// token_anchored(n, "other") 哪个资产都不含，x86 用户于是永远收到
    /// 「本平台没有可安装的包」（包一直在发）。两个方向都要钉：32 位不拿 64 位包，
    /// 64 位也不拿 32 位包。
    #[test]
    fn a_32bit_x86_windows_installer_is_matched() {
        let assets = shipped_assets();
        assert_eq!(
            pick_asset_for(&assets, "windows", "x86").unwrap()["name"],
            "NetSense_1.0.3_x86-setup.exe"
        );
        assert!(asset_matches("NetSense_1.0.3_x86_en-US.msi", "windows", "x86"));
        assert!(!asset_matches("NetSense_1.0.3_x86-setup.exe", "windows", "x86_64"));
        assert!(!asset_matches("NetSense_1.0.3_x64-setup.exe", "windows", "x86"));
        // 未来若出现 `x86_64` 式命名，32 位也不能把它当自己的包（64 位装不进 32 位）。
        assert!(!asset_matches("NetSense_1.0.3_x86_64-setup.exe", "windows", "x86"));
        assert!(!asset_matches("NetSense_1.0.3_amd64.deb", "linux", "x86"));
    }

    #[test]
    fn a_token_only_name_still_qualifies_but_only_for_its_platform() {
        // 非标准命名（带 darwin 而没有我们的扩展名）走 os token 兜底，架构仍须对得上；
        // 而一个平台都不认的扩展名不该被当成「装得上」。
        let loose = json!({ "name": "netsense-1.0.3-darwin-arm64", "url": "https://example.invalid/a" });
        let assets = vec![loose];
        assert!(asset_matches("netsense-1.0.3-darwin-arm64", "macos", "arm64"));
        assert!(!asset_matches("netsense-1.0.3-darwin-arm64", "macos", "x86_64"));
        assert_eq!(
            pick_asset_for(&assets, "macos", "arm64").unwrap()["name"],
            "netsense-1.0.3-darwin-arm64"
        );
        assert!(!installable_ext("NetSense.zip", "plan9"));
    }

    #[test]
    fn a_token_has_to_sit_on_a_separator_boundary() {
        // 防的是半个词冒充整个词：`arm` 命中 `arm64`、`mac` 命中 `macos`。
        assert!(token_anchored("netsense_x64.dmg", "x64"));
        assert!(token_anchored("netsense_mac.dmg", "mac"));
        assert!(token_anchored("netsense_macos.dmg", "macos"));
        assert!(!token_anchored("netsense_arm64.dmg", "arm"));
        assert!(!token_anchored("netsense_macos.dmg", "mac"));
        assert!(!token_anchored("", "x64"));
        assert!(!token_anchored("netsense_x64.dmg", ""));
    }

    #[test]
    fn the_asset_list_labels_platforms_by_their_installer_kind() {
        // popup 的资产清单用这个标签分组；SHA256SUMS 自己也混在资产里，不能被打成某个平台。
        assert_eq!(platform_of("NetSense_1.0.3_aarch64.dmg"), "macos");
        assert_eq!(platform_of("NetSense_1.0.3_x64-setup.exe"), "windows");
        assert_eq!(platform_of("NetSense_1.0.3_amd64.deb"), "linux");
        assert_eq!(platform_of("SHA256SUMS"), "other");
    }

    #[test]
    fn the_egress_lookup_orders_providers_by_the_ui_language() {
        // 中文界面先问中文端点（归属地与界面同语言）；其他语言把它挪到 ipify 之前，
        // 既不让它抢答英文界面，又保留它在西方端点全挂时的兜底位置。
        // The egress lookup prefers a provider whose answer language matches the UI.
        let zh = ordered_endpoints("zh");
        assert!(zh[0].0.contains("ipip.net"));
        for lang in ["zh-TW", "zh-CN", "ZH ", "zh-TW-x"] {
            assert!(
                ordered_endpoints(lang)[0].0.contains("ipip.net"),
                "lang={lang} should prefer the Chinese-language provider"
            );
        }
        for lang in ["en", "ja", "ko"] {
            let list = ordered_endpoints(lang);
            assert!(list[0].0.contains("ip.sb"), "lang={lang}");
            let last = &list[list.len() - 2];
            assert!(last.0.contains("ipip.net"), "lang={lang}");
            assert!(list[list.len() - 1].0.contains("ipify"), "lang={lang}");
        }
        // 空的/异常语言按非中文处理，端点数恒定 —— 排序不能把服务丢掉。
        for lang in ["", "  ", "EN"] {
            assert_eq!(ordered_endpoints(lang).len(), IP_ENDPOINTS.len());
        }
    }

    #[test]
    fn a_new_script_name_cannot_escape_the_folder() {
        // 普通文件名全部放行：脚本可以是无扩展名的可执行文件，也可以是各种后缀。
        for name in ["on-connect.sh", "keepalive", "my script.py", ".hidden.ps1", "a-b_c.bat"] {
            assert!(valid_script_name(name), "should be allowed: {name}");
        }
        // 任何能改变落盘位置的写法都要挡住 —— 这是「新建脚本」变任意写入的口子。
        for name in [
            "", "   ", ".", "..", "../escape.sh", "sub/dir.sh", "sub\\dir.sh",
            "a..b", "..hidden", "x\0.sh",
        ] {
            assert!(!valid_script_name(name), "must be rejected: {name:?}");
        }
    }

    #[test]
    fn the_script_folder_used_for_opening_is_the_one_that_was_configured() {
        // The browse, create and open buttons must resolve to the same directory.
        // 「选择 / 新建 / 打开」三条路必须解析到同一个目录：设置优先，空值回缺省。
        let fallback = Path::new("/Users/me/.config/netsense/scripts");
        assert_eq!(
            script_folder_path(None, fallback),
            PathBuf::from("/Users/me/.config/netsense/scripts")
        );
        assert_eq!(
            script_folder_path(Some("  "), fallback),
            PathBuf::from("/Users/me/.config/netsense/scripts")
        );
        assert_eq!(
            script_folder_path(Some("/Volumes/Scripts/office"), fallback),
            PathBuf::from("/Volumes/Scripts/office")
        );
    }

    #[test]
    fn trusting_a_script_adds_it_once_and_leaves_the_rest_of_the_config_alone() {
        // Registration only appends: confirming the same script twice must not pile up duplicates.
        // 登记只追加一条：重复确认同一份脚本不能把白名单撑成一串重复项。
        let mut cfg = Config {
            allowed_scripts: vec!["/opt/ops/old.sh".into()],
            ..Default::default()
        };
        cfg.tunnel_names.insert("home".into(), "Home".into());
        assert_eq!(
            allowed_scripts_with(&cfg, "/opt/ops/new.sh"),
            vec!["/opt/ops/old.sh", "/opt/ops/new.sh"]
        );
        assert_eq!(
            allowed_scripts_with(&cfg, "/opt/ops/old.sh"),
            vec!["/opt/ops/old.sh"]
        );
        // Pure: the input config (fallback / tunnel names / allow-list) is untouched; the
        // caller gets a fresh copy, which is what makes a whole-config swap under lock safe.
        // 纯函数：入参里那份配置（兜底 / 隧道名 / 白名单）原样不动，
        // 调用方拿到的是新副本，才敢在持锁时整体替换。
        assert_eq!(cfg.allowed_scripts, vec!["/opt/ops/old.sh"]);
        assert_eq!(cfg.tunnel_names.get("home").map(String::as_str), Some("Home"));
        assert!(cfg.fallback.is_none());
    }
}
