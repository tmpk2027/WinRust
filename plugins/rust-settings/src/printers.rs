//! Devices & printers page: the real printer list from the spooler (EnumPrintersW), the default printer
//! (Get/SetDefaultPrinterW), print queue / properties / preferences and the add-printer wizard through
//! printui.dll, plus the device tools that had no entry here (Device Manager, Disk Management, ...).
//! The WinRust tools open when wintools is installed, otherwise the Windows ones do.

use super::*;
use std::sync::Mutex;
use windows_sys::Win32::Graphics::Printing::*;

#[derive(Clone)]
pub(crate) struct Printer {
    pub(crate) name: String,
    pub(crate) driver: String,
    pub(crate) port: String,
    pub(crate) status: u32,
    pub(crate) jobs: u32,
    pub(crate) default: bool,
}

fn text(p: windows_sys::core::PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    unsafe {
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

fn default_name() -> String {
    let mut n = 0u32;
    unsafe { GetDefaultPrinterW(std::ptr::null_mut(), &mut n) };
    if n == 0 {
        return String::new();
    }
    let mut buf = vec![0u16; n as usize];
    if unsafe { GetDefaultPrinterW(buf.as_mut_ptr(), &mut n) } == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)])
}

fn read() -> Vec<Printer> {
    let (mut need, mut count) = (0u32, 0u32);
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    unsafe { EnumPrintersW(flags, std::ptr::null(), 2, std::ptr::null_mut(), 0, &mut need, &mut count) };
    if need == 0 {
        return vec![];
    }
    let mut buf = vec![0u8; need as usize];
    if unsafe { EnumPrintersW(flags, std::ptr::null(), 2, buf.as_mut_ptr(), need, &mut need, &mut count) } == 0 {
        return vec![];
    }
    let def = default_name();
    let infos = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<PRINTER_INFO_2W>(), count as usize) };
    let mut out: Vec<Printer> = infos
        .iter()
        .map(|i| {
            let name = text(i.pPrinterName);
            Printer { default: !def.is_empty() && name.eq_ignore_ascii_case(&def), driver: text(i.pDriverName), port: text(i.pPortName), status: i.Status, jobs: i.cJobs, name }
        })
        .filter(|p| !p.name.is_empty())
        .collect();
    out.sort_by(|a, b| b.default.cmp(&a.default).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

/// The printers, read again at most every few seconds (a network printer can make the spooler slow).
static CACHE: Mutex<Option<(std::time::Instant, Vec<Printer>)>> = Mutex::new(None);

pub(crate) fn list() -> Vec<Printer> {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, list)) = &*cache {
        if at.elapsed() < std::time::Duration::from_secs(5) {
            return list.clone();
        }
    }
    let list = read();
    *cache = Some((std::time::Instant::now(), list.clone()));
    list
}

/// The list is read again at once (after the default printer changed).
pub(crate) fn forget() {
    if let Ok(mut cache) = CACHE.lock() {
        *cache = None;
    }
}

pub(crate) fn set_default(name: &str) -> bool {
    unsafe { SetDefaultPrinterW(wide(name).as_ptr()) != 0 }
}

/// printui.dll entry points: "/il" add-printer wizard, "/o" queue, "/p" properties, "/e" preferences.
pub(crate) fn printui(switch: &str, name: Option<&str>) -> bool {
    let exe = winrust_common::launch::system_program("rundll32.exe");
    let mut args = vec!["printui.dll,PrintUIEntry", switch];
    if let Some(name) = name {
        args.extend(["/n", name]);
    }
    winrust_common::launch::executable_args(std::path::Path::new(&exe), &args)
}

/// A device tool: the WinRust one when wintools is installed, else the Windows one.
pub(crate) fn open_tool(key: &str) -> bool {
    let wintools = winrust_common::install::component_path(r"wintools\wintools.exe");
    let own = match key {
        "devices" => Some("devices"),
        "disks" => Some("disks"),
        "events" => Some("events"),
        _ => None,
    };
    if let Some(tool) = own {
        if wintools.is_file() && winrust_common::launch::executable_args(&wintools, &[tool]) {
            return true;
        }
    }
    let target = match key {
        "devices" => "devmgmt.msc",
        "disks" => "diskmgmt.msc",
        "events" => "eventvwr.msc",
        "services" => "services.msc",
        "tasks" => "taskschd.msc",
        "computer" => "compmgmt.msc",
        "control" => "control.exe",
        _ => return false,
    };
    winrust_common::launch::program(target)
}

/// The state of a printer as words: ready, paused, offline, paper out, ...
pub(crate) fn status_text(status: u32, jobs: u32) -> String {
    let mut parts: Vec<String> = vec![];
    for (bit, word) in [
        (PRINTER_STATUS_PAUSED, t!("пауза", "paused", zh: "已暂停", tw: "已暫停", uk: "пауза", es: "en pausa", de: "angehalten", fr: "en pause", tr: "duraklatıldı")),
        (PRINTER_STATUS_OFFLINE, t!("не в сети", "offline", zh: "脱机", tw: "離線", uk: "не в мережі", es: "sin conexión", de: "offline", fr: "hors ligne", tr: "çevrimdışı")),
        (PRINTER_STATUS_PAPER_OUT, t!("нет бумаги", "paper out", zh: "缺纸", tw: "缺紙", uk: "немає паперу", es: "sin papel", de: "kein Papier", fr: "plus de papier", tr: "kâğıt yok")),
        (PRINTER_STATUS_PAPER_JAM, t!("замятие бумаги", "paper jam", zh: "卡纸", tw: "卡紙", uk: "зім'яття паперу", es: "atasco de papel", de: "Papierstau", fr: "bourrage papier", tr: "kâğıt sıkışması")),
        (PRINTER_STATUS_ERROR, t!("ошибка", "error", zh: "错误", tw: "錯誤", uk: "помилка", es: "error", de: "Fehler", fr: "erreur", tr: "hata")),
        (PRINTER_STATUS_DOOR_OPEN, t!("открыта крышка", "door open", zh: "盖子已打开", tw: "蓋子已開啟", uk: "відкрита кришка", es: "tapa abierta", de: "Abdeckung offen", fr: "capot ouvert", tr: "kapak açık")),
        (PRINTER_STATUS_TONER_LOW, t!("мало тонера", "toner low", zh: "碳粉不足", tw: "碳粉不足", uk: "мало тонера", es: "poco tóner", de: "Toner niedrig", fr: "toner faible", tr: "toner az")),
        (PRINTER_STATUS_NO_TONER, t!("нет тонера", "no toner", zh: "没有碳粉", tw: "沒有碳粉", uk: "немає тонера", es: "sin tóner", de: "kein Toner", fr: "plus de toner", tr: "toner yok")),
        (PRINTER_STATUS_PRINTING, t!("печатает", "printing", zh: "正在打印", tw: "正在列印", uk: "друкує", es: "imprimiendo", de: "druckt", fr: "impression", tr: "yazdırıyor")),
    ] {
        if status & bit != 0 {
            parts.push(word.into());
        }
    }
    if parts.is_empty() {
        parts.push(t!("готов", "ready", zh: "就绪", tw: "就緒", uk: "готовий", es: "listo", de: "bereit", fr: "prêt", tr: "hazır").into());
    }
    if jobs > 0 {
        parts.push(tf!("заданий: {}", "{} job(s)", zh: "{} 个任务", tw: "{} 個工作", uk: "завдань: {}", es: "{} trabajo(s)", de: "{} Auftrag/Aufträge", fr: "{} tâche(s)", tr: "{} iş", jobs));
    }
    parts.join(" · ")
}

pub(crate) fn rows() -> Vec<Row> {
    let head = |s: &str| Row::Header(s.into());
    let mut rows = vec![head(t!("Принтеры", "Printers", zh: "打印机", tw: "印表機", uk: "Принтери", es: "Impresoras", de: "Drucker", fr: "Imprimantes", tr: "Yazıcılar", ja: "プリンター", pt: "Impressoras", ko: "프린터"))];
    let printers = list();
    if printers.is_empty() {
        rows.push(Row::Info(t!("Принтеры", "Printers", zh: "打印机", tw: "印表機", uk: "Принтери", es: "Impresoras", de: "Drucker", fr: "Imprimantes", tr: "Yazıcılar").into(), t!("не установлены", "none installed", zh: "尚未安装", tw: "尚未安裝", uk: "не встановлено", es: "ninguna instalada", de: "keine installiert", fr: "aucune installée", tr: "yüklü değil").into()));
    }
    for p in &printers {
        let mut value = status_text(p.status, p.jobs);
        if p.default {
            value = format!("{} · {value}", t!("по умолчанию", "default", zh: "默认", tw: "預設", uk: "за замовчуванням", es: "predeterminada", de: "Standard", fr: "par défaut", tr: "varsayılan"));
        } else {
            value = format!("{value} · {}", t!("нажмите, чтобы сделать основным", "click to make default", zh: "点击设为默认", tw: "點選設為預設", uk: "натисніть, щоб зробити основним", es: "clic para predeterminada", de: "klicken für Standard", fr: "cliquer pour par défaut", tr: "varsayılan yapmak için tıkla"));
        }
        if !p.port.is_empty() {
            value = format!("{value} · {}", p.port);
        }
        rows.push(Row::Item(p.name.clone(), value, Cmd::Printer(p.name.clone())));
    }
    if let Some(p) = printers.iter().find(|p| p.default).or_else(|| printers.first()) {
        rows.push(Row::Item(t!("Очередь печати", "Print queue", zh: "打印队列", tw: "列印佇列", uk: "Черга друку", es: "Cola de impresión", de: "Druckwarteschlange", fr: "File d’attente d’impression", tr: "Yazdırma kuyruğu").into(), p.name.clone(), Cmd::PrinterQueue(p.name.clone())));
        rows.push(Row::Item(t!("Свойства принтера", "Printer properties", zh: "打印机属性", tw: "印表機內容", uk: "Властивості принтера", es: "Propiedades de la impresora", de: "Druckereigenschaften", fr: "Propriétés de l’imprimante", tr: "Yazıcı özellikleri").into(), p.driver.clone(), Cmd::PrinterProps(p.name.clone())));
        rows.push(Row::Item(t!("Настройки печати", "Printing preferences", zh: "打印首选项", tw: "列印喜好設定", uk: "Параметри друку", es: "Preferencias de impresión", de: "Druckeinstellungen", fr: "Préférences d’impression", tr: "Yazdırma tercihleri").into(), String::new(), Cmd::PrinterPrefs(p.name.clone())));
    }
    rows.push(Row::Item(t!("Добавить принтер…", "Add a printer…", zh: "添加打印机…", tw: "新增印表機…", uk: "Додати принтер…", es: "Agregar una impresora…", de: "Drucker hinzufügen …", fr: "Ajouter une imprimante…", tr: "Yazıcı ekle…").into(), String::new(), Cmd::AddPrinter));
    rows.push(head(t!("Управление устройствами", "Device management", zh: "设备管理", tw: "裝置管理", uk: "Керування пристроями", es: "Administración de dispositivos", de: "Geräteverwaltung", fr: "Gestion des appareils", tr: "Aygıt yönetimi")));
    for (label, key) in [
        (t!("Диспетчер устройств", "Device Manager", zh: "设备管理器", tw: "裝置管理員", uk: "Диспетчер пристроїв", es: "Administrador de dispositivos", de: "Geräte-Manager", fr: "Gestionnaire de périphériques", tr: "Aygıt Yöneticisi"), "devices"),
        (t!("Управление дисками", "Disk Management", zh: "磁盘管理", tw: "磁碟管理", uk: "Керування дисками", es: "Administración de discos", de: "Datenträgerverwaltung", fr: "Gestion des disques", tr: "Disk Yönetimi"), "disks"),
        (t!("Просмотр событий", "Event Viewer", zh: "事件查看器", tw: "事件檢視器", uk: "Перегляд подій", es: "Visor de eventos", de: "Ereignisanzeige", fr: "Observateur d’événements", tr: "Olay Görüntüleyicisi"), "events"),
        (t!("Службы", "Services", zh: "服务", tw: "服務", uk: "Служби", es: "Servicios", de: "Dienste", fr: "Services", tr: "Hizmetler"), "services"),
        (t!("Планировщик заданий", "Task Scheduler", zh: "任务计划程序", tw: "工作排程器", uk: "Планувальник завдань", es: "Programador de tareas", de: "Aufgabenplanung", fr: "Planificateur de tâches", tr: "Görev Zamanlayıcı"), "tasks"),
        (t!("Управление компьютером", "Computer Management", zh: "计算机管理", tw: "電腦管理", uk: "Керування комп'ютером", es: "Administración de equipos", de: "Computerverwaltung", fr: "Gestion de l’ordinateur", tr: "Bilgisayar Yönetimi"), "computer"),
        (t!("Панель управления", "Control Panel", zh: "控制面板", tw: "控制台", uk: "Панель керування", es: "Panel de control", de: "Systemsteuerung", fr: "Panneau de configuration", tr: "Denetim Masası"), "control"),
    ] {
        rows.push(Row::Item(label.into(), String::new(), Cmd::SysTool(key)));
    }
    rows.push(Row::Item(t!("Принтеры в параметрах Windows…", "Printers in Windows Settings…", zh: "在 Windows 设置中打开打印机…", tw: "在 Windows 設定中開啟印表機…", uk: "Принтери в параметрах Windows…", es: "Impresoras en Configuración de Windows…", de: "Drucker in den Windows-Einstellungen …", fr: "Imprimantes dans les paramètres Windows…", tr: "Windows Ayarları'nda Yazıcılar…").into(), String::new(), Cmd::NativeSettings("ms-settings:printers")));
    rows.push(head(t!("Устройства ввода", "Input devices", zh: "输入设备", tw: "輸入裝置", uk: "Пристрої вводу", es: "Dispositivos de entrada", de: "Eingabegeräte", fr: "Périphériques d’entrée", tr: "Giriş aygıtları")));
    for (label, uri) in [
        (t!("Мышь", "Mouse", zh: "鼠标", tw: "滑鼠", uk: "Миша", es: "Mouse", de: "Maus", fr: "Souris", tr: "Fare"), "ms-settings:mousetouchpad"),
        (t!("Сенсорная панель", "Touchpad", zh: "触控板", tw: "觸控板", uk: "Сенсорна панель", es: "Panel táctil", de: "Touchpad", fr: "Pavé tactile", tr: "Dokunmatik yüzey"), "ms-settings:devices-touchpad"),
        (t!("Клавиатура и ввод", "Keyboard & typing", zh: "键盘和输入", tw: "鍵盤與輸入", uk: "Клавіатура та ввід", es: "Teclado y escritura", de: "Tastatur und Eingabe", fr: "Clavier et saisie", tr: "Klavye ve yazma"), "ms-settings:typing"),
        (t!("Перо и Windows Ink", "Pen & Windows Ink", zh: "笔和 Windows Ink", tw: "手寫筆與 Windows Ink", uk: "Перо та Windows Ink", es: "Lápiz y Windows Ink", de: "Stift und Windows Ink", fr: "Stylet et Windows Ink", tr: "Kalem ve Windows Ink"), "ms-settings:pen"),
        (t!("Автозапуск", "AutoPlay", zh: "自动播放", tw: "自動播放", uk: "Автозапуск", es: "Reproducción automática", de: "Automatische Wiedergabe", fr: "Exécution automatique", tr: "Otomatik Kullanım"), "ms-settings:autoplay"),
        (t!("USB", "USB", zh: "USB", tw: "USB", uk: "USB", es: "USB", de: "USB", fr: "USB", tr: "USB"), "ms-settings:usb"),
        (t!("Камера", "Camera", zh: "相机", tw: "相機", uk: "Камера", es: "Cámara", de: "Kamera", fr: "Caméra", tr: "Kamera"), "ms-settings:privacy-webcam"),
    ] {
        rows.push(Row::Item(label.into(), t!("в параметрах Windows", "in Windows Settings", zh: "在 Windows 设置中", tw: "在 Windows 設定中", uk: "у параметрах Windows", es: "en Configuración de Windows", de: "in den Windows-Einstellungen", fr: "dans les paramètres Windows", tr: "Windows Ayarları'nda").into(), Cmd::NativeSettings(uri)));
    }
    rows
}

/// The system pages this app does not implement itself, as true entries into Windows Settings (About page).
pub(crate) fn system_rows() -> Vec<Row> {
    let mut rows = vec![Row::Header(t!("Другие параметры системы", "More system settings", zh: "更多系统设置", tw: "更多系統設定", uk: "Інші параметри системи", es: "Más ajustes del sistema", de: "Weitere Systemeinstellungen", fr: "Autres paramètres système", tr: "Diğer sistem ayarları").into())];
    for (label, uri) in [
        (t!("Уведомления", "Notifications", zh: "通知", tw: "通知", uk: "Сповіщення", es: "Notificaciones", de: "Benachrichtigungen", fr: "Notifications", tr: "Bildirimler"), "ms-settings:notifications"),
        (t!("Дата и время", "Date & time", zh: "日期和时间", tw: "日期與時間", uk: "Дата та час", es: "Fecha y hora", de: "Datum und Uhrzeit", fr: "Date et heure", tr: "Tarih ve saat"), "ms-settings:dateandtime"),
        (t!("Учётные записи", "Accounts", zh: "账户", tw: "帳戶", uk: "Облікові записи", es: "Cuentas", de: "Konten", fr: "Comptes", tr: "Hesaplar"), "ms-settings:yourinfo"),
        (t!("Другие пользователи", "Other users", zh: "其他用户", tw: "其他使用者", uk: "Інші користувачі", es: "Otros usuarios", de: "Andere Benutzer", fr: "Autres utilisateurs", tr: "Diğer kullanıcılar"), "ms-settings:otherusers"),
        (t!("Специальные возможности", "Accessibility", zh: "辅助功能", tw: "協助工具", uk: "Спеціальні можливості", es: "Accesibilidad", de: "Barrierefreiheit", fr: "Accessibilité", tr: "Erişilebilirlik"), "ms-settings:easeofaccess"),
        (t!("Конфиденциальность", "Privacy", zh: "隐私", tw: "隱私權", uk: "Конфіденційність", es: "Privacidad", de: "Datenschutz", fr: "Confidentialité", tr: "Gizlilik"), "ms-settings:privacy"),
        (t!("Буфер обмена", "Clipboard", zh: "剪贴板", tw: "剪貼簿", uk: "Буфер обміну", es: "Portapapeles", de: "Zwischenablage", fr: "Presse-papiers", tr: "Pano"), "ms-settings:clipboard"),
        (t!("Многозадачность", "Multitasking", zh: "多任务处理", tw: "多工", uk: "Багатозадачність", es: "Multitarea", de: "Multitasking", fr: "Multitâche", tr: "Çoklu görev"), "ms-settings:multitasking"),
        (t!("Автозагрузка приложений", "Startup apps", zh: "启动应用", tw: "啟動應用程式", uk: "Автозавантаження програм", es: "Aplicaciones de inicio", de: "Autostart-Apps", fr: "Applications de démarrage", tr: "Başlangıç uygulamaları"), "ms-settings:startupapps"),
        (t!("Игры", "Gaming", zh: "游戏", tw: "遊戲", uk: "Ігри", es: "Juegos", de: "Gaming", fr: "Jeux", tr: "Oyun"), "ms-settings:gaming-gamebar"),
        (t!("Восстановление", "Recovery", zh: "恢复", tw: "復原", uk: "Відновлення", es: "Recuperación", de: "Wiederherstellung", fr: "Récupération", tr: "Kurtarma"), "ms-settings:recovery"),
        (t!("Активация", "Activation", zh: "激活", tw: "啟用", uk: "Активація", es: "Activación", de: "Aktivierung", fr: "Activation", tr: "Etkinleştirme"), "ms-settings:activation"),
    ] {
        rows.push(Row::Item(label.into(), t!("в параметрах Windows", "in Windows Settings", zh: "在 Windows 设置中", tw: "在 Windows 設定中", uk: "у параметрах Windows", es: "en Configuración de Windows", de: "in den Windows-Einstellungen", fr: "dans les paramètres Windows", tr: "Windows Ayarları'nda").into(), Cmd::NativeSettings(uri)));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::status_text;
    use windows_sys::Win32::Graphics::Printing::{PRINTER_STATUS_OFFLINE, PRINTER_STATUS_PAPER_OUT, PRINTER_STATUS_PAUSED};

    #[test]
    fn status_words_and_jobs() {
        assert_eq!(status_text(0, 0), "готов");
        assert_eq!(status_text(PRINTER_STATUS_PAUSED | PRINTER_STATUS_OFFLINE, 2), "пауза · не в сети · заданий: 2");
        assert_eq!(status_text(PRINTER_STATUS_PAPER_OUT, 0), "нет бумаги");
    }
}
