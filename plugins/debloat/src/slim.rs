//! The four switchable slimming groups behind Settings > System >
//! "Disable in one click": promoted/preinstalled content, telemetry and
//! personalised tracking, Windows AI (Copilot/Recall/Click to Do), and
//! Bing web search with Edge's built-in AI. Each group is applied and
//! undone on its own through the same journaled machinery as the base
//! group, so one click disables all four and one click restores them,
//! while every group also has its own switch. Removing already-installed
//! preinstalled apps stays in purge.exe: that part cannot be restored by
//! a click (only reinstalled from the Store), so it is never folded into
//! these reversible groups.

use crate::catalog::services;
use winrust_common::t;

pub(crate) type Reg = (&'static str, &'static str, u32, &'static str);

const CDM: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const ADV: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const CLOUD: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent";
const WINAI: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI";
const WINAI_USER: &str = r"HKCU\Software\Policies\Microsoft\Windows\WindowsAI";
const EDGE: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Edge";
const EDGE_USER: &str = r"HKCU\Software\Policies\Microsoft\Edge";

/// 1. Preinstalled and promoted content: nothing is silently installed,
/// suggested or advertised in Start, Settings, the lock screen or Explorer.
pub(crate) fn promo_regs() -> Vec<Reg> {
    vec![
        (CLOUD, "DisableWindowsConsumerFeatures", 1, t!("без навязанных приложений", "no promoted apps", zh: "没有推广应用", tw: "沒有推廣應用程式", uk: "без нав'язаних програм")),
        (CLOUD, "DisableCloudOptimizedContent", 1, t!("без контента из облака", "no cloud-driven content", zh: "没有云端推送内容", tw: "沒有雲端推送內容", uk: "без хмарного контенту")),
        (CLOUD, "DisableSoftLanding", 1, t!("без советов Windows", "no Windows tips", zh: "没有 Windows 提示推广", tw: "沒有 Windows 提示推廣", uk: "без порад Windows")),
        (CDM, "SilentInstalledAppsEnabled", 0, t!("без тихой установки приложений", "no silently installed apps", zh: "不静默安装应用", tw: "不靜默安裝應用程式", uk: "без тихої установки програм")),
        (CDM, "PreInstalledAppsEnabled", 0, t!("без предустановленных навязанных приложений", "no preinstalled promoted apps", zh: "不预装推广应用", tw: "不預裝推廣應用程式", uk: "без попередньо встановлених рекламних програм")),
        (CDM, "OemPreInstalledAppsEnabled", 0, t!("без навязанных приложений OEM", "no OEM promoted apps", zh: "不预装 OEM 推广应用", tw: "不預裝 OEM 推廣應用程式", uk: "без рекламних програм OEM")),
        (CDM, "SystemPaneSuggestionsEnabled", 0, t!("без рекламы в меню Пуск", "no ads in Start", zh: "开始菜单没有广告", tw: "開始功能表沒有廣告", uk: "без реклами в меню Пуск")),
        (CDM, "SubscribedContent-338388Enabled", 0, t!("без предложений в меню Пуск", "no suggestions in Start", zh: "开始菜单没有推荐", tw: "開始功能表沒有推薦", uk: "без пропозицій у меню Пуск")),
        (CDM, "SubscribedContent-338389Enabled", 0, t!("без советов и предложений", "no tips and suggestions", zh: "没有提示和推荐", tw: "沒有提示和推薦", uk: "без порад і пропозицій")),
        (CDM, "SubscribedContent-353694Enabled", 0, t!("без предложений в Параметрах", "no suggestions in Settings", zh: "设置里没有推荐", tw: "設定裡沒有推薦", uk: "без пропозицій у параметрах")),
        (CDM, "SubscribedContent-353696Enabled", 0, t!("без предложений в Параметрах", "no suggestions in Settings", zh: "设置里没有推荐", tw: "設定裡沒有推薦", uk: "без пропозицій у параметрах")),
        (CDM, "SubscribedContent-338393Enabled", 0, t!("без предложенного контента в Параметрах", "no suggested content in Settings", zh: "设置里没有推荐内容", tw: "設定裡沒有推薦內容", uk: "без запропонованого контенту в параметрах")),
        (CDM, "SubscribedContent-310093Enabled", 0, t!("без предложений после обновлений", "no suggestions after updates", zh: "更新后没有推荐", tw: "更新後沒有推薦", uk: "без пропозицій після оновлень")),
        (CDM, "RotatingLockScreenOverlayEnabled", 0, t!("без рекламы на экране блокировки", "no ads on the lock screen", zh: "锁屏没有广告", tw: "鎖定畫面沒有廣告", uk: "без реклами на екрані блокування")),
        (ADV, "Start_IrisRecommendations", 0, t!("без рекомендуемых приложений в Пуске", "no recommended apps in Start", zh: "开始菜单没有推荐应用", tw: "開始功能表沒有推薦應用程式", uk: "без рекомендованих програм у Пуску")),
        (ADV, "ShowSyncProviderNotifications", 0, t!("без рекламных баннеров в Проводнике", "no promotional banners in Explorer", zh: "资源管理器没有推广横幅", tw: "檔案總管沒有推廣橫幅", uk: "без рекламних банерів у Провіднику")),
        (ADV, "TaskbarDa", 0, t!("без виджетов новостей на панели задач", "no Widgets news on the taskbar", zh: "任务栏没有小组件新闻", tw: "工作列沒有小工具新聞", uk: "без новин віджетів на панелі завдань")),
        (ADV, "TaskbarMn", 0, t!("без значка чата Teams", "no Teams Chat icon", zh: "任务栏没有 Teams 聊天图标", tw: "工作列沒有 Teams 聊天圖示", uk: "без значка чату Teams")),
        (r"HKLM\SOFTWARE\Policies\Microsoft\Dsh", "AllowNewsAndInterests", 0, t!("новости виджетов выключены для всех", "Widgets news off for everyone", zh: "所有用户的小组件新闻关闭", tw: "所有使用者的小工具新聞關閉", uk: "новини віджетів вимкнено для всіх")),
        (r"HKCU\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement", "ScoobeSystemSettingEnabled", 0, t!("без предложений закончить настройку", "no finish-setting-up suggestions", zh: "没有完成设置推荐", tw: "沒有完成設定推薦", uk: "без пропозицій завершити налаштування")),
    ]
}

/// 2. Telemetry, the advertising ID and personalised tracking.
pub(crate) fn telemetry_services() -> Vec<(&'static str, &'static str)> {
    const NAMES: &[&str] = &["DiagTrack", "dmwappushservice", "WerSvc", "DPS", "WdiServiceHost", "WdiSystemHost", "whesvc"];
    services().into_iter().filter(|s| NAMES.contains(&s.0)).collect()
}

pub(crate) fn telemetry_regs() -> Vec<Reg> {
    vec![
        (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection", "AllowTelemetry", 0, t!("телеметрия на минимуме", "telemetry to the minimum", zh: "遥测降到最低", tw: "遙測降到最低", uk: "телеметрія до мінімуму")),
        (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection", "DoNotShowFeedbackNotifications", 1, t!("без запросов отзывов", "no feedback pop-ups", zh: "没有反馈弹窗", tw: "沒有意見反應彈窗", uk: "без запитів відгуків")),
        (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\AdvertisingInfo", "DisabledByGroupPolicy", 1, t!("без рекламного идентификатора", "no advertising ID", zh: "没有广告 ID", tw: "沒有廣告 ID", uk: "без рекламного ідентифікатора")),
        (r"HKCU\Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", 0, t!("приложения не используют рекламный ID", "apps cannot use the advertising ID", zh: "应用不能用广告 ID", tw: "應用程式不能用廣告 ID", uk: "програми не використовують рекламний ID")),
        (r"HKCU\Software\Microsoft\Windows\CurrentVersion\Privacy", "TailoredExperiencesWithDiagnosticDataEnabled", 0, t!("без персонализированных советов и рекламы", "no tailored tips and ads", zh: "没有个性化提示和广告", tw: "沒有個人化提示和廣告", uk: "без персоналізованих порад і реклами")),
        (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System", "EnableActivityFeed", 0, t!("без истории действий", "no activity history", zh: "没有活动历史", tw: "沒有活動歷程", uk: "без історії дій")),
        (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System", "PublishUserActivities", 0, t!("история действий остаётся локальной", "activity history stays local", zh: "活动历史只留本机", tw: "活動歷程只留本機", uk: "історія дій лишається локальною")),
        (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System", "UploadUserActivities", 0, t!("история действий не отправляется", "activity history is not uploaded", zh: "活动历史不上传", tw: "活動歷程不上傳", uk: "історія дій не надсилається")),
        (ADV, "Start_TrackProgs", 0, t!("запуски не отслеживаются для рекомендаций", "launches are not tracked for recommendations", zh: "不跟踪启动记录做推荐", tw: "不追蹤啟動記錄做推薦", uk: "запуски не відстежуються для рекомендацій")),
    ]
}

/// 3. Windows AI: Copilot, Recall and Click to Do, policy off everywhere
/// Microsoft documents a policy, plus the taskbar button and the AI
/// Fabric service. The Copilot app itself is removed by purge, not here.
pub(crate) fn ai_services() -> Vec<(&'static str, &'static str)> {
    services().into_iter().filter(|s| s.0 == "WSAIFabricSvc").collect()
}

pub(crate) fn ai_regs() -> Vec<Reg> {
    vec![
        (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot", "TurnOffWindowsCopilot", 1, t!("Copilot выключен", "Copilot off", zh: "关闭 Copilot", tw: "關閉 Copilot", uk: "Copilot вимкнено")),
        (r"HKCU\Software\Policies\Microsoft\Windows\WindowsCopilot", "TurnOffWindowsCopilot", 1, t!("Copilot выключен для пользователя", "Copilot off for this user", zh: "为当前用户关闭 Copilot", tw: "為目前使用者關閉 Copilot", uk: "Copilot вимкнено для користувача")),
        (WINAI, "DisableAIDataAnalysis", 1, t!("Recall без снимков экрана", "Recall takes no snapshots", zh: "Recall 不截屏", tw: "Recall 不截圖", uk: "Recall без знімків екрана")),
        (WINAI_USER, "DisableAIDataAnalysis", 1, t!("Recall без снимков для пользователя", "Recall snapshots off for this user", zh: "为当前用户关闭 Recall 截屏", tw: "為目前使用者關閉 Recall 截圖", uk: "знімки Recall вимкнено для користувача")),
        (WINAI, "AllowRecallEnablement", 0, t!("Recall нельзя включить", "Recall cannot be enabled", zh: "Recall 不能开启", tw: "Recall 不能開啟", uk: "Recall не можна ввімкнути")),
        (WINAI, "DisableClickToDo", 1, t!("Click to Do выключен", "Click to Do off", zh: "关闭 Click to Do", tw: "關閉 Click to Do", uk: "Click to Do вимкнено")),
        (WINAI_USER, "DisableClickToDo", 1, t!("Click to Do выключен для пользователя", "Click to Do off for this user", zh: "为当前用户关闭 Click to Do", tw: "為目前使用者關閉 Click to Do", uk: "Click to Do вимкнено для користувача")),
        (r"HKCU\Software\Microsoft\Windows\Shell\ClickToDo", "DisableClickToDo", 1, t!("Click to Do выключен в оболочке", "Click to Do off in the shell", zh: "关闭外壳里的 Click to Do", tw: "關閉殼層裡的 Click to Do", uk: "Click to Do вимкнено в оболонці")),
        (ADV, "ShowCopilotButton", 0, t!("без кнопки Copilot на панели задач", "no Copilot button on the taskbar", zh: "任务栏没有 Copilot 按钮", tw: "工作列沒有 Copilot 按鈕", uk: "без кнопки Copilot на панелі завдань")),
    ]
}

/// 4. Bing web results in Windows Search and Edge's built-in AI
/// (sidebar/Copilot entry points and page-context access).
pub(crate) fn bing_regs() -> Vec<Reg> {
    vec![
        (r"HKCU\Software\Policies\Microsoft\Windows\Explorer", "DisableSearchBoxSuggestions", 1, t!("без веб-результатов в поиске", "no web results in search", zh: "搜索没有网页结果", tw: "搜尋沒有網頁結果", uk: "без веб-результатів у пошуку")),
        (r"HKCU\Software\Microsoft\Windows\CurrentVersion\Search", "BingSearchEnabled", 0, t!("без Bing в поиске Windows", "no Bing in Windows Search", zh: "Windows 搜索没有 Bing", tw: "Windows 搜尋沒有 Bing", uk: "без Bing у пошуку Windows")),
        (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\Windows Search", "DisableWebSearch", 1, t!("веб-поиск отключён политикой", "web search off by policy", zh: "策略关闭网页搜索", tw: "原則關閉網頁搜尋", uk: "веб-пошук вимкнено політикою")),
        (EDGE, "HubsSidebarEnabled", 0, t!("без боковой панели Edge с Copilot", "no Edge sidebar with Copilot", zh: "关闭带 Copilot 的 Edge 侧栏", tw: "關閉帶 Copilot 的 Edge 側欄", uk: "без бічної панелі Edge з Copilot")),
        (EDGE_USER, "HubsSidebarEnabled", 0, t!("без боковой панели Edge для пользователя", "Edge sidebar off for this user", zh: "为当前用户关闭 Edge 侧栏", tw: "為目前使用者關閉 Edge 側欄", uk: "бічну панель Edge вимкнено для користувача")),
        (EDGE, "CopilotPageContext", 0, t!("Copilot не читает страницы Edge", "Copilot does not read Edge pages", zh: "Copilot 不读 Edge 页面", tw: "Copilot 不讀 Edge 頁面", uk: "Copilot не читає сторінки Edge")),
        (EDGE_USER, "CopilotPageContext", 0, t!("Copilot не читает страницы для пользователя", "Copilot page context off for this user", zh: "为当前用户关闭 Copilot 读页面", tw: "為目前使用者關閉 Copilot 讀頁面", uk: "контекст сторінок Copilot вимкнено для користувача")),
        (EDGE, "EdgeEntraCopilotPageContext", 0, t!("Copilot не читает страницы в рабочих профилях", "no Copilot page context in work profiles", zh: "工作配置里 Copilot 不读页面", tw: "工作設定檔裡 Copilot 不讀頁面", uk: "без контексту сторінок Copilot у робочих профілях")),
        (EDGE, "CopilotAddressBarSuggestionsEnabled", 0, t!("без подсказок Copilot в адресной строке", "no Copilot suggestions in the address bar", zh: "地址栏没有 Copilot 建议", tw: "網址列沒有 Copilot 建議", uk: "без підказок Copilot в адресному рядку")),
        (EDGE, "Microsoft365CopilotChatIconEnabled", 0, t!("без значка Copilot в Edge", "no Copilot icon in Edge", zh: "Edge 里没有 Copilot 图标", tw: "Edge 裡沒有 Copilot 圖示", uk: "без значка Copilot в Edge")),
        (EDGE, "ShowMicrosoftRewards", 0, t!("без Microsoft Rewards в Edge", "no Microsoft Rewards in Edge", zh: "Edge 里没有 Microsoft Rewards", tw: "Edge 裡沒有 Microsoft Rewards", uk: "без Microsoft Rewards в Edge")),
    ]
}

/// Every registry value the four groups write, for the undo allowlist.
pub(crate) fn slim_regs() -> Vec<Reg> {
    [promo_regs(), telemetry_regs(), ai_regs(), bing_regs()].concat()
}
