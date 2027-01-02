//! System apps under their other names. A Start Menu shortcut is a file, so its name is the
//! English file stem ("Calculator.lnk") even on a Chinese Windows, while the Apps folder
//! lists the same app as 计算器: searching one name missed the other, and both rows showed.
//! This table ties the names together for display, search and de-duplication. It only ever
//! renames a known Windows component; a user's own program that happens to share a name
//! keeps its path and identity, only its search keys grow.

use crate::i18n::Lang;

/// (English, simplified, traditional) names of one Windows component.
const SYSTEM: &[(&str, &str, &str)] = &[
    ("Calculator", "计算器", "小算盤"),
    ("Settings", "设置", "設定"),
    ("System", "系统", "系統"),
    ("System Settings", "系统设置", "系統設定"),
    ("Task Manager", "任务管理器", "工作管理員"),
    ("Device Manager", "设备管理器", "裝置管理員"),
    ("Disk Management", "磁盘管理", "磁碟管理"),
    ("Registry Editor", "注册表编辑器", "登錄編輯程式"),
    ("Event Viewer", "事件查看器", "事件檢視器"),
    ("Control Panel", "控制面板", "控制台"),
    ("File Explorer", "文件资源管理器", "檔案總管"),
    ("Windows Explorer", "文件资源管理器", "檔案總管"),
    ("Notepad", "记事本", "記事本"),
    ("Paint", "画图", "小畫家"),
    ("Snipping Tool", "截图工具", "剪取工具"),
    ("Command Prompt", "命令提示符", "命令提示字元"),
    ("Windows PowerShell", "Windows PowerShell", "Windows PowerShell"),
    ("Terminal", "终端", "終端機"),
    ("Windows Terminal", "Windows 终端", "Windows 終端機"),
    ("Services", "服务", "服務"),
    ("Computer Management", "计算机管理", "電腦管理"),
    ("System Information", "系统信息", "系統資訊"),
    ("System Configuration", "系统配置", "系統設定"),
    ("Resource Monitor", "资源监视器", "資源監視器"),
    ("Performance Monitor", "性能监视器", "效能監視器"),
    ("Character Map", "字符映射表", "字元對應表"),
    ("Disk Cleanup", "磁盘清理", "磁碟清理"),
    ("Defragment and Optimize Drives", "碎片整理和优化驱动器", "重組並最佳化磁碟機"),
    ("Windows Media Player", "媒体播放器", "媒體播放器"),
    ("Media Player", "媒体播放器", "媒體播放器"),
    ("Photos", "照片", "相片"),
    ("Camera", "相机", "相機"),
    ("Clock", "时钟", "時鐘"),
    ("Calendar", "日历", "行事曆"),
    ("Mail", "邮件", "郵件"),
    ("Maps", "地图", "地圖"),
    ("Weather", "天气", "天氣"),
    ("News", "新闻", "新聞"),
    ("Microsoft Store", "应用商店", "市集"),
    ("WordPad", "写字板", "WordPad"),
    ("Remote Desktop Connection", "远程桌面连接", "遠端桌面連線"),
    ("Steps Recorder", "步骤记录器", "步驟收錄器"),
    ("Windows Fax and Scan", "传真和扫描", "Windows 傳真和掃描"),
    ("Magnifier", "放大镜", "放大鏡"),
    ("Narrator", "讲述人", "朗讀程式"),
    ("On-Screen Keyboard", "屏幕键盘", "螢幕小鍵盤"),
    ("Voice Recorder", "录音机", "錄音機"),
    ("Sound Recorder", "录音机", "錄音機"),
    ("Windows Security", "Windows 安全中心", "Windows 安全性"),
    ("Run", "运行", "執行"),
    ("Search", "搜索", "搜尋"),
    ("Recycle Bin", "回收站", "資源回收筒"),
    ("This PC", "此电脑", "本機"),
    ("Network", "网络", "網路"),
    ("Network Connections", "网络连接", "網路連線"),
    ("Programs and Features", "程序和功能", "程式和功能"),
    ("System Properties", "系统属性", "系統內容"),
    ("Print Management", "打印管理", "列印管理"),
    ("Task Scheduler", "任务计划程序", "工作排程器"),
    ("Windows Memory Diagnostic", "Windows 内存诊断", "Windows 記憶體診斷"),
    ("Component Services", "组件服务", "元件服務"),
    ("Data Sources (ODBC)", "数据源 (ODBC)", "資料來源 (ODBC)"),
    ("iSCSI Initiator", "iSCSI 发起程序", "iSCSI 啟動器"),
    ("Windows Defender Firewall with Advanced Security", "高级安全 Windows Defender 防火墙", "具有進階安全性的 Windows Defender 防火牆"),
    ("Local Security Policy", "本地安全策略", "本機安全性原則"),
    ("Group Policy Editor", "组策略编辑器", "群組原則編輯器"),
    ("Administrative Tools", "管理工具", "系統管理工具"),
    ("Windows Tools", "Windows 工具", "Windows 工具"),
    ("Windows Accessories", "附件", "附屬應用程式"),
    ("Accessories", "附件", "附屬應用程式"),
    ("System Tools", "系统工具", "系統工具"),
    ("Windows System", "Windows 系统", "Windows 系統"),
    ("Ease of Access", "轻松使用", "輕鬆存取"),
    ("Startup", "启动", "啟動"),
    ("Maintenance", "维护", "維護"),
    ("Entertainment", "娱乐", "娛樂"),
    ("Games", "游戏", "遊戲"),
];

fn entry(name: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    SYSTEM.iter().find(|(en, zh, tw)| {
        name.eq_ignore_ascii_case(en) || name == *zh || name == *tw
    })
}

/// The name `name` is shown under in the current language, when it is a known system app
/// named in another one. None: show it as it stands.
pub fn localized(name: &str) -> Option<&'static str> {
    let (en, zh, tw) = entry(name)?;
    Some(match crate::i18n::lang() {
        Lang::Zh => zh,
        Lang::ZhTw => tw,
        _ => en,
    })
}

/// Every name this app answers to, lower case, its own included once. Empty for an app
/// the table does not know: its own name is the only key, as before.
pub fn alias_lowers(name: &str) -> Vec<String> {
    match entry(name) {
        Some((en, zh, tw)) => {
            let mut v: Vec<String> = [en, zh, tw].iter().map(|n| n.to_lowercase()).collect();
            v.sort();
            v.dedup();
            v
        }
        None => Vec::new(),
    }
}

/// One key per app however it is named: "Calculator", 计算器 and 小算盤 are one row,
/// not three. An unknown name is its own lower-case key.
pub fn canonical_key(name: &str) -> String {
    match entry(name) {
        Some((en, _, _)) => en.to_lowercase(),
        None => name.to_lowercase(),
    }
}

/// The Start menu folder a shortcut sits in, shown in the current language when it is one
/// of Windows' own folders. A folder the user made keeps its name. Grouping must use the
/// same string for the folder row and its children, so callers localize once, at entry
/// creation, and group by that.
pub fn group_localized(folder: &str) -> String {
    localized(folder).map_or_else(|| folder.to_string(), str::to_string)
}

/// Pinyin search keys of a name with Han characters: (full pinyin, initials) per reading
/// of every polyphonic character, so 微信 answers to weixin and wx, 计算器 to jisuanqi
/// and jsq. Empty without Han characters, and empty in builds without the `apps`
/// feature (the pinyin table rides with it; Start and the launcher both enable it).
#[cfg(feature = "apps")]
pub fn pinyin_keys(name: &str) -> Vec<(String, String)> {
    use pinyin::ToPinyinMulti;
    const MAX: usize = 32; // readings multiply: a sane ceiling for names with many polyphonic characters
    let mut han = false;
    let mut keys: Vec<(String, String)> = vec![(String::new(), String::new())];
    for c in name.chars() {
        let parts: Vec<(String, String)> = if let Some(multi) = c.to_pinyin_multi() {
            han = true;
            let mut v: Vec<(String, String)> = Vec::new();
            for p in multi {
                let plain = p.plain();
                let full = plain.to_string();
                let first = plain.chars().next().map(String::from).unwrap_or_default();
                if !v.iter().any(|x| x.0 == full) {
                    v.push((full, first));
                }
            }
            v
        } else if c.is_ascii_alphanumeric() {
            let lower = c.to_ascii_lowercase().to_string();
            vec![(lower.clone(), lower)]
        } else {
            continue;
        };
        let mut next = Vec::with_capacity((keys.len() * parts.len()).min(MAX));
        'outer: for (full, ini) in &keys {
            for (f, i) in &parts {
                if next.len() >= MAX {
                    break 'outer;
                }
                next.push((format!("{full}{f}"), format!("{ini}{i}")));
            }
        }
        keys = next;
    }
    if han { keys } else { Vec::new() }
}

#[cfg(not(feature = "apps"))]
pub fn pinyin_keys(_name: &str) -> Vec<(String, String)> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_system_app_one_key_in_every_name() {
        assert_eq!(canonical_key("Calculator"), canonical_key("计算器"));
        assert_eq!(canonical_key("Calculator"), canonical_key("小算盤"));
        assert_eq!(canonical_key("系统"), canonical_key("System"));
        assert_eq!(canonical_key("Visual Studio Code"), "visual studio code");
        let keys = alias_lowers("计算器");
        assert!(keys.contains(&"calculator".to_string()) && keys.contains(&"计算器".to_string()));
        assert!(alias_lowers("Visual Studio Code").is_empty());
        assert_eq!(group_localized("My Tools"), "My Tools", "a user's own folder keeps its name");
    }

    #[cfg(feature = "apps")]
    #[test]
    fn han_names_get_full_pinyin_and_initials() {
        let keys = pinyin_keys("微信");
        assert!(keys.iter().any(|(f, i)| f == "weixin" && i == "wx"), "{keys:?}");
        let keys = pinyin_keys("计算器");
        assert!(keys.iter().any(|(f, i)| f == "jisuanqi" && i == "jsq"), "{keys:?}");
        assert!(pinyin_keys("Visual Studio Code").is_empty());
    }
}
