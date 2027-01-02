//! Registry groups that debloat applies and the task manager's Speed page shows.
use crate::{reg, t};

/// Telemetry scheduled tasks (Tiny11 deletes the same ones). purge deletes them for good; debloat disables every task whose path starts
/// with one of these ("... Appraiser Exp" on newer builds).
pub const TELEMETRY_TASKS: &[&str] = &[
    r"\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser",
    r"\Microsoft\Windows\Application Experience\ProgramDataUpdater",
    r"\Microsoft\Windows\Application Experience\StartupAppTask",
    r"\Microsoft\Windows\Customer Experience Improvement Program\Consolidator",
    r"\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip",
    r"\Microsoft\Windows\Customer Experience Improvement Program\KernelCeipTask",
    r"\Microsoft\Windows\Feedback\Siuf\DmClient",
    r"\Microsoft\Windows\Feedback\Siuf\DmClientOnScenarioDownload",
    r"\Microsoft\Windows\Windows Error Reporting\QueueReporting",
];

// (key, value, DWORD data, what it does). A function, not a `const`: `t!` needs the language at run time.
pub fn ntfs_regs() -> Vec<(&'static str, &'static str, u32, &'static str)> {
    vec![
        (r"HKLM\SYSTEM\CurrentControlSet\Control\FileSystem", "NtfsDisableLastAccessUpdate", 0x8000_0001, t!("время последнего доступа не пишется при каждом чтении", "no last-access time written on every read", ja: "読み取りのたびに最終アクセス日時を書き込まない", pt: "o horário do último acesso não é gravado a cada leitura", zh: "每次读取时不写入最后访问时间", es: "no se escribe la hora del último acceso en cada lectura", de: "keine Zeitstempel des letzten Zugriffs bei jedem Lesevorgang", fr: "Aucune date de dernier accès écrite à chaque lecture", tr: "her okumada son erişim tarihi yazılmasın", tw: "每次讀取時不寫入最後存取時間", uk: "час останнього доступу не записується під час кожного читання")),
        (r"HKLM\SYSTEM\CurrentControlSet\Control\FileSystem", "NtfsDisable8dot3NameCreation", 1, t!("короткие имена 8.3 не создаются для новых файлов", "no 8.3 short name created with every new file", ja: "新しいファイルごとに 8.3 形式の短い名前を作成しない", pt: "nenhum nome curto 8.3 é criado para cada novo arquivo", zh: "不为每个新文件创建 8.3 短名称", es: "no se crea un nombre corto 8.3 con cada archivo nuevo", de: "kein 8.3-Kurzname für jede neue Datei", fr: "Aucun nom court 8.3 créé pour chaque nouveau fichier", tr: "her yeni dosyada 8.3 kısa ad oluşturulmasın", tw: "新增檔案時不建立 8.3 短檔名", uk: "короткі імена 8.3 не створюються для нових файлів")),
    ]
}

pub fn bg_regs() -> Vec<(&'static str, &'static str, u32, &'static str)> {
    vec![
        (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\AppPrivacy", "LetAppsRunInBackground", 2, t!("приложения Store не работают в фоне (уведомления закрытых приложений не приходят)", "Store apps do not run in the background (closed apps send no notifications)", ja: "ストア アプリをバックグラウンドで実行しない (閉じたアプリの通知は届きません)", pt: "apps da Store não rodam em segundo plano (apps fechados não enviam notificações)", zh: "商店应用不在后台运行（已关闭的应用不会发送通知）", es: "las apps de la Store no se ejecutan en segundo plano (las apps cerradas no envían notificaciones)", de: "Store-Apps laufen nicht im Hintergrund (geschlossene Apps senden keine Benachrichtigungen)", fr: "Les applications du Store ne s’exécutent pas en arrière-plan (les applications fermées n’envoient aucune notification)", tr: "Store uygulamaları arka planda çalışmasın (kapalı uygulamalar bildirim göndermez)", tw: "Microsoft Store 應用程式不在背景執行（關閉後不傳送通知）", uk: "програми Store не працюють у фоні (сповіщення закритих програм не надходять)")),
        (r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization", "DODownloadMode", 0, t!("обновления не раздаются другим компьютерам через ваш интернет", "updates are not shared with other PCs over your connection", ja: "更新プログラムを回線経由で他の PC と共有しない", pt: "atualizações não são compartilhadas com outros PCs pela sua conexão", zh: "不通过你的网络向其他电脑分享更新", es: "las actualizaciones no se comparten con otros PC a través de tu conexión", de: "Updates werden nicht über Ihre Verbindung an andere PCs weitergegeben", fr: "Les mises à jour ne sont pas partagées avec d’autres PC via votre connexion", tr: "güncellemeler bağlantın üzerinden diğer bilgisayarlarla paylaşılmasın", tw: "不透過您的網路向其他電腦分享更新", uk: "оновлення не роздаються іншим комп'ютерам через ваш інтернет")),
        (r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize", "StartupDelayInMSec", 0, t!("автозагрузка без задержки ~10 с после входа", "startup apps without the ~10 s delay after sign-in", ja: "サインイン後のスタートアップ アプリの約 10 秒の遅延をなくす", pt: "apps de inicialização sem o atraso de ~10 s após entrar", zh: "登录后启动应用不再延迟约 10 秒", es: "apps de inicio sin la espera de ~10 s tras iniciar sesión", de: "Autostart-Apps ohne die Verzögerung von ca. 10 s nach der Anmeldung", fr: "Applications au démarrage sans le délai d’environ 10 s après la connexion", tr: "oturum açılışındaki yaklaşık 10 sn gecikme olmadan başlangıç uygulamaları", tw: "登入後開機啟動應用程式不再延遲約 10 秒", uk: "автозапуск без затримки ~10 с після входу")),
        (r"HKLM\SOFTWARE\Policies\Microsoft\Windows Defender\Scan", "LowCpuPriority", 1, t!("плановые проверки Defender с низким приоритетом процессора", "Defender's scheduled scans at low CPU priority", ja: "Defender の定期スキャンを低い CPU 優先度で実行", pt: "verificações agendadas do Defender com baixa prioridade de CPU", zh: "Defender 计划扫描使用低 CPU 优先级", es: "análisis programados de Defender con prioridad baja de CPU", de: "geplante Defender-Scans mit niedriger CPU-Priorität", fr: "Analyses planifiées de Defender avec une priorité processeur basse", tr: "Defender'ın zamanlanmış taramaları düşük CPU önceliğiyle", tw: "Defender 排程掃描使用低 CPU 優先順序", uk: "планові перевірки Defender з низьким пріоритетом процесора")),
    ]
}

/// CPU / memory / GPU one-click performance group: foreground scheduling, no
/// power throttling, svchost consolidation sized to RAM, Store apps out of
/// the background, hardware GPU scheduling, Game Mode on, capture/MPO off.
/// Shared: debloat applies/undoes it journaled, Settings reads it back.
pub fn perf_regs() -> Vec<Reg> {
    const PROFILE: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile";
    const GAMEBAR: &str = r"HKCU\Software\Microsoft\GameBar";
    // svchost split threshold matching the installed RAM (KB)
    let threshold = (crate::mem::total_ram() / 1024).clamp(1, u32::MAX as u64) as u32;
    vec![
        (r"HKLM\SYSTEM\CurrentControlSet\Control\Power\PowerThrottling", "PowerThrottlingOff", 1, t!("后台任务不被电源节流压慢", "background work is not slowed by power throttling", zh: "后台任务不被电源节流压慢", tw: "背景工作不被電源節流壓慢", uk: "фонову роботу не сповільнює енергообмеження")),
        (r"HKLM\SYSTEM\CurrentControlSet\Control\PriorityControl", "Win32PrioritySeparation", 38, t!("前台应用优先拿到 CPU 时间", "the foreground app gets CPU time first", zh: "前台应用优先拿到 CPU 时间", tw: "前景應用程式優先拿到 CPU 時間", uk: "активна програма першою отримує час CPU")),
        (PROFILE, "SystemResponsiveness", 10, t!("只给后台多媒体留 10% CPU", "only 10% of CPU reserved for background multimedia", zh: "只给后台多媒体留 10% CPU", tw: "只給背景多媒體留 10% CPU", uk: "лише 10% CPU резервуються для фонової мультимедії")),
        (PROFILE, "NetworkThrottlingIndex", u32::MAX, t!("多媒体运行时网络不被限速", "network is not throttled while multimedia runs", zh: "多媒体运行时网络不被限速", tw: "多媒體執行時網路不被限速", uk: "мережа не обмежується під час мультимедії")),
        (r"HKLM\SYSTEM\CurrentControlSet\Control", "SvcHostSplitThresholdInKB", threshold, t!("系统服务合并进程，少占内存", "system services share processes and use less memory", zh: "系统服务合并进程，少占内存", tw: "系統服務合併處理程序，少佔記憶體", uk: "системні служби ділять процеси й беруть менше пам'яті")),
        (r"HKCU\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications", "GlobalUserDisabled", 1, t!("商店应用不在后台占内存（关闭后不发通知）", "Store apps stay out of the background (closed apps send no notifications)", zh: "商店应用不在后台占内存（关闭后不发通知）", tw: "Store 應用程式不在背景佔記憶體（關閉後不發通知）", uk: "програми Store не сидять у фоні (закриті не надсилають сповіщень)")),
        (r"HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode", 2, t!("硬件加速 GPU 调度开（重启生效，不支持的显卡自动忽略）", "hardware-accelerated GPU scheduling on (after a restart; unsupported GPUs ignore it)", zh: "硬件加速 GPU 调度开（重启生效，不支持的显卡自动忽略）", tw: "硬體加速 GPU 排程開（重新啟動生效，不支援的顯示卡自動忽略）", uk: "апаратне планування GPU увімкнено (після перезапуску; непідтримувані GPU ігнорують)")),
        (GAMEBAR, "AllowAutoGameMode", 1, t!("游戏模式开", "Game Mode on", zh: "游戏模式开", tw: "遊戲模式開", uk: "ігровий режим увімкнено")),
        (GAMEBAR, "AutoGameModeEnabled", 1, t!("游戏模式自动生效", "Game Mode applies automatically", zh: "游戏模式自动生效", tw: "遊戲模式自動生效", uk: "ігровий режим діє автоматично")),
        (r"HKCU\System\GameConfigStore", "GameDVR_Enabled", 0, t!("游戏后台录制关，不占 GPU", "background game recording off, no GPU time spent", zh: "游戏后台录制关，不占 GPU", tw: "遊戲背景錄製關，不佔 GPU", uk: "фоновий запис ігор вимкнено, GPU не витрачається")),
        (r"HKCU\Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled", 0, t!("应用捕获关", "app capture off", zh: "应用捕获关", tw: "應用程式擷取關", uk: "захоплення програм вимкнено")),
        (r"HKLM\SOFTWARE\Microsoft\Windows\Dwm", "OverlayTestMode", 5, t!("多平面叠加关，治闪烁卡顿（异常时一键恢复）", "multi-plane overlay off against flicker and stutter (restore in one click if anything looks wrong)", zh: "多平面叠加关，治闪烁卡顿（异常时一键恢复）", tw: "多平面疊加關，治閃爍卡頓（異常時一鍵還原）", uk: "багатоплощинне накладання вимкнено проти мерехтіння й ривків (відновлення в один клік)")),
    ]
}

pub fn vbs_regs() -> Vec<(&'static str, &'static str, u32, &'static str)> {
    vec![
        (r"HKLM\SYSTEM\CurrentControlSet\Control\DeviceGuard", "EnableVirtualizationBasedSecurity", 0, t!("безопасность на основе виртуализации выключена", "virtualization-based security off", ja: "仮想化ベースのセキュリティをオフ", pt: "segurança baseada em virtualização desligada", zh: "关闭基于虚拟化的安全性", es: "seguridad basada en virtualización desactivada", de: "virtualisierungsbasierte Sicherheit aus", fr: "Sécurité basée sur la virtualisation désactivée", tr: "sanallaştırma tabanlı güvenlik kapalı", tw: "關閉虛擬化型安全性", uk: "безпеку на основі віртуалізації вимкнено")),
        (r"HKLM\SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity", "Enabled", 0, t!("целостность памяти (HVCI) выключена", "memory integrity (HVCI) off", ja: "メモリ整合性 (HVCI) をオフ", pt: "integridade de memória (HVCI) desligada", zh: "关闭内存完整性 (HVCI)", es: "integridad de memoria (HVCI) desactivada", de: "Speicherintegrität (HVCI) aus", fr: "Intégrité de la mémoire (HVCI) désactivée", tr: "bellek bütünlüğü (HVCI) kapalı", tw: "關閉記憶體完整性（HVCI）", uk: "цілісність пам'яті (HVCI) вимкнено")),
    ]
}


// ---- the four switchable slimming groups (Settings > System) ----
// Promoted/preinstalled content, telemetry and tracking, Windows AI
// (Copilot/Recall/Click to Do), Bing web search with Edge AI. debloat
// applies/undoes them journaled; Settings reads them back per item.
// Removing already-installed apps stays in purge.exe (not restorable
// by a click), never folded into these reversible groups.
pub type Reg = (&'static str, &'static str, u32, &'static str);

const CDM: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const ADV: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const CLOUD: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent";
const WINAI: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI";
const WINAI_USER: &str = r"HKCU\Software\Policies\Microsoft\Windows\WindowsAI";
const EDGE: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Edge";
const EDGE_USER: &str = r"HKCU\Software\Policies\Microsoft\Edge";

/// 1. Preinstalled and promoted content: nothing is silently installed,
/// suggested or advertised in Start, Settings, the lock screen or Explorer.
pub fn promo_regs() -> Vec<Reg> {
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
pub fn telemetry_regs() -> Vec<Reg> {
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

/// 3. Windows AI: Copilot, Recall and Click to Do.
pub fn ai_regs() -> Vec<Reg> {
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
pub fn bing_regs() -> Vec<Reg> {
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
pub fn all_slim_regs() -> Vec<Reg> {
    [promo_regs(), telemetry_regs(), ai_regs(), bing_regs()].concat()
}

/// One slimming group by name: its registry values and the services it disables.
/// Settings reads the same lists back item by item, so a switch never rests on
/// one sentinel value while the rest of the group is in another state.
pub fn slim_regs(group: &str) -> Vec<Reg> {
    match group { "promo" => promo_regs(), "telemetry" => telemetry_regs(), "ai" => ai_regs(), "bing" => bing_regs(), _ => Vec::new() }
}
pub fn slim_services(group: &str) -> &'static [&'static str] {
    match group {
        "telemetry" => &["DiagTrack", "dmwappushservice", "WerSvc", "DPS", "WdiServiceHost", "WdiSystemHost", "whesvc"],
        "ai" => &["WSAIFabricSvc"],
        _ => &[],
    }
}

/// Every value of the group already has the wanted data, whoever set it. False for groups that are not plain registry values.
pub fn already_set(group: &str) -> bool {
    let regs = match group {
        "ntfs" => ntfs_regs(),
        "background" => bg_regs(),
        "vbs" => vbs_regs(),
        _ => return false,
    };
    regs.iter().all(|(key, value, data, _)| reg::get_dword(&reg::user_path(key), value) == Some(*data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slim_groups_are_one_shared_list_for_apply_and_read_back() {
        for g in ["promo", "telemetry", "ai", "bing"] {
            assert!(!slim_regs(g).is_empty(), "{g}");
        }
        assert!(slim_regs("no-such-group").is_empty());
        assert_eq!(slim_services("telemetry").len(), 7);
        assert_eq!(slim_services("ai"), ["WSAIFabricSvc"]);
        assert!(slim_services("promo").is_empty() && slim_services("bing").is_empty());
        assert_eq!(all_slim_regs().len(), ["promo", "telemetry", "ai", "bing"].iter().map(|g| slim_regs(g).len()).sum::<usize>());
    }

    #[test]
    fn perf_group_covers_cpu_memory_gpu_once_each() {
        let regs = perf_regs();
        let mut seen = std::collections::HashSet::new();
        for (key, value, _, _) in &regs {
            assert!(key.starts_with("HKCU\\") || key.starts_with("HKLM\\"), "{key}");
            assert!(seen.insert((key.to_lowercase(), value.to_lowercase())), "duplicate {key} {value}");
        }
        for want in ["PowerThrottlingOff", "Win32PrioritySeparation", "SvcHostSplitThresholdInKB", "HwSchMode", "OverlayTestMode"] {
            assert!(regs.iter().any(|r| r.1 == want), "missing {want}");
        }
    }

    #[test]
    fn groups_without_registry_values_are_never_already_set() {
        for g in ["updaters", "defender", "dns", "", "no-such-group"] {
            assert!(!already_set(g), "{g}");
        }
    }
}
