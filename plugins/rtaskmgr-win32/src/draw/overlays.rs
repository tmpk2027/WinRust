use crate::{app::*, data::*, ui::*};
use super::{SettingId, setting_on, setting_text};

impl App {
    pub fn draw_insights(&self, g: &G, ui: &Ui, d: &Data, lay: &Lay) {
        let th = g.th;
        let mut y = lay.body.t + g.px(16.0) - ui.scroll as i32;
        let w = (lay.body.w() - g.px(48.0)).min(g.px(900.0));
        g.clip(lay.body);
        for h in d.hints() {
            let th_h = g.wrap_h(&h, Font::Ui, w - g.px(32.0)) + g.px(24.0);
            let r = R::new(lay.body.l + g.px(24.0), y, lay.body.l + g.px(24.0) + w, y + th_h);
            g.round(r, g.px(6.0), Some(th.panel), Some(th.border));
            g.text_wrapped(R::new(r.l + g.px(16.0), r.t + g.px(12.0), r.r - g.px(16.0), r.b - g.px(12.0)), &h, Font::Ui, th.text);
            y += th_h + g.px(10.0);
        }
        g.unclip();
    }

    // ---------------- «Параметры» ----------------
    pub fn draw_settings(&self, g: &G, ui: &Ui, d: &Data, lay: &Lay) {
        let th = g.th;
        g.clip(lay.body);
        for (r, id) in &lay.setting_cards {
            g.round(*r, g.px(6.0), Some(th.panel), Some(th.border));
            let (title, mut desc) = setting_text(*id);
            let fixed = *id == SettingId::Theme && crate::ui::theme_fixed();
            if fixed { desc = crate::ui::theme_fixed_note().into(); }
            g.text(R::new(r.l + g.px(16.0), r.t + g.px(8.0), r.r - g.px(220.0), r.t + g.px(30.0)), title, Font::Semibold, th.text);
            g.text(R::new(r.l + g.px(16.0), r.t + g.px(30.0), r.r - g.px(220.0), r.b - g.px(6.0)), &desc, Font::Small, th.dim);
            let ctl = R::new(r.r - g.px(200.0), r.t, r.r - g.px(16.0), r.b);
            match id {
                SettingId::Theme => {
                    let seg = [t!("Светлая", "Light", ja: "ライト", pt: "Claro", zh: "浅色", es: "Claro", de: "Hell", fr: "Clair", tr: "Açık", tw: "淺色", uk: "Світла"), t!("Тёмная", "Dark", ja: "ダーク", pt: "Escuro", zh: "深色", es: "Oscuro", de: "Dunkel", fr: "Sombre", tr: "Koyu", tw: "深色", uk: "Темна"), t!("Системная", "System", ja: "システム", pt: "Sistema", zh: "系统", es: "Sistema", fr: "Système", tr: "Sistem", tw: "系統", uk: "Системна")];
                    let sw = ctl.w() / 3;
                    for (i, s) in seg.iter().enumerate() {
                        let sr = R::new(ctl.l + i as i32 * sw, r.t + g.px(14.0), ctl.l + (i as i32 + 1) * sw, r.b - g.px(14.0));
                        let on = !fixed && d.cfg.theme as usize == i;
                        g.round(sr, g.px(4.0), Some(if on { th.accent } else if fixed { th.panel } else { th.bg }), Some(th.border));
                        g.text_center(sr, s, Font::Small, if on { if th.dark { Rgb(0, 0, 0) } else { Rgb(255, 255, 255) } } else if fixed { th.dim } else { th.text });
                    }
                }
                _ => {
                    let on = setting_on(*id, d);
                    let enabled = !(*id == SettingId::Etw && !d.is_admin);
                    let t = R::new(ctl.r - g.px(44.0), r.t + r.h() / 2 - g.px(10.0), ctl.r, r.t + r.h() / 2 + g.px(10.0));
                    g.round(t, g.px(10.0), Some(if on { th.accent } else { th.bg }), Some(if on { th.accent } else { th.dim }));
                    let kn = g.px(7.0);
                    let cx = if on { t.r - g.px(11.0) } else { t.l + g.px(11.0) };
                    g.round(R::new(cx - kn, t.t + g.px(10.0) - kn, cx + kn, t.t + g.px(10.0) + kn), kn, Some(if on { if th.dark { Rgb(0, 0, 0) } else { Rgb(255, 255, 255) } } else { th.dim }), None);
                    if !enabled {
                        g.text_right(R::new(ctl.l, r.t, t.l - g.px(10.0), r.b), t!("нужен администратор", "administrator needed", ja: "管理者権限が必要です", pt: "requer administrador", zh: "需要管理员权限", es: "se necesita administrador", de: "Administrator erforderlich", fr: "droits d’administrateur requis", tr: "yönetici izni gerekiyor", tw: "需要系統管理員權限", uk: "потрібен адміністратор"), Font::Small, th.dim);
                    }
                }
            }
        }
        g.unclip();
        let _ = ui;
    }

    // ---------------- «Производительность» ----------------

    pub fn draw_run_dialog(&self, g: &G, ui: &Ui, lay: &Lay) {
        if !ui.run {
            return;
        }
        let th = g.th;
        let p = lay.run_panel;
        // затемняем рабочую область: окно читается как модальное
        g.fill(lay.body, th.bg.lerp(Rgb(0, 0, 0), if th.dark { 0.45 } else { 0.10 }));
        g.round(p, g.px(8.0), Some(th.panel), Some(th.dim.lerp(th.bg, 0.25)));
        g.text(R::new(p.l + g.px(24.0), p.t + g.px(16.0), p.r - g.px(24.0), p.t + g.px(42.0)), t!("Запустить новую задачу", "Run new task", ja: "新しいタスクの実行", pt: "Executar nova tarefa", zh: "运行新任务", es: "Ejecutar nueva tarea", de: "Neuen Task ausführen", fr: "Exécuter une nouvelle tâche", tr: "Yeni görev çalıştır", tw: "執行新工作", uk: "Запустити нове завдання"), Font::Semibold, th.text);
        g.text_right(lay.run_label, t!("Открыть:", "Open:", ja: "開く:", pt: "Abrir:", zh: "打开:", es: "Abrir:", tw: "開啟：", uk: "Відкрити:", fr: "Ouvrir :", de: "Öffnen:", tr: "Aç:"), Font::Ui, th.text);
        // рамка поля ввода: сам контрол лежит поверх неё (place_run_input)
        g.round(lay.run_input, g.px(5.0), Some(th.bg), Some(th.border));
        let hint = R::new(lay.run_input.l, lay.run_input.b + g.px(6.0), p.r - g.px(24.0), lay.run_input.b + g.px(28.0));
        g.text(hint, t!("Имя программы, папки, документа или веб-адреса", "A program, folder, document or web address", ja: "プログラム、フォルダー、ドキュメント、または Web アドレス", pt: "Um programa, pasta, documento ou endereço web", zh: "程序、文件夹、文档或网址", es: "Un programa, carpeta, documento o dirección web", tw: "程式、資料夾、檔案或網址", uk: "Ім'я програми, теки, документа або вебадреси", fr: "Un programme, un dossier, un document ou une adresse web", de: "Ein Programm, Ordner, Dokument oder eine Webadresse", tr: "Program, klasör, belge veya web adresi"), Font::Small, th.dim);
        let buttons = [
            (lay.run_ok, t!("ОК", "OK", ja: "OK", pt: "OK", zh: "确定", es: "Aceptar", tw: "確定", uk: "ОК"), Hit::RunOk, true),
            (lay.run_cancel, t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消", es: "Cancelar", de: "Abbrechen", fr: "Annuler", tr: "İptal", tw: "取消", uk: "Скасувати"), Hit::RunCancel, false),
            (lay.run_browse, t!("Обзор…", "Browse…", ja: "参照…", pt: "Procurar…", zh: "浏览…", es: "Examinar…", tw: "瀏覽…", uk: "Огляд…", fr: "Parcourir…", de: "Durchsuchen…", tr: "Gözat…"), Hit::RunBrowse, false),
        ];
        for (r, label, hit, primary) in buttons {
            let hov = ui.hit == hit;
            if primary {
                g.round(r, g.px(5.0), Some(th.accent.lerp(if th.dark { Rgb(255, 255, 255) } else { Rgb(0, 0, 0) }, if hov { 0.18 } else { 0.0 })), None);
                g.text_center(r, label, Font::Ui, if th.dark { Rgb(0, 0, 0) } else { Rgb(255, 255, 255) });
            } else {
                g.round(r, g.px(5.0), Some(if hov { th.hover } else { th.panel }), Some(th.border));
                g.text_center(r, label, Font::Ui, th.text);
            }
        }
    }

    pub fn draw_overlay(&self, g: &G, ui: &Ui, client: R) {
        let th = g.th;
        if let Some((text, (mx, my))) = &ui.tip {
            let w = (g.text_w(text, Font::Small) + g.px(26.0)).min(g.px(430.0));
            let h = g.wrap_h(text, Font::Small, w - g.px(24.0)) + g.px(20.0);
            let mut x = mx + g.px(14.0);
            let mut y = my + g.px(20.0);
            if x + w > client.r {
                x = client.r - w - g.px(6.0);
            }
            if y + h > client.b {
                y = my - h - g.px(8.0);
            }
            let r = R::new(x, y, x + w, y + h);
            g.round(r, g.px(6.0), Some(th.panel), Some(th.dim.lerp(th.bg, 0.4)));
            g.text_wrapped(R::new(r.l + g.px(12.0), r.t + g.px(8.0), r.r - g.px(12.0), r.b - g.px(8.0)), text, Font::Small, th.text);
        }
        if let Some((msg, _)) = &ui.toast {
            let tw = g.text_w(msg, Font::Ui).min(client.w() - g.px(160.0)) + g.px(40.0);
            let r = R::new(client.l + (client.w() - tw) / 2 + g.px(20.0), client.b - g.px(60.0), client.l + (client.w() + tw) / 2 + g.px(20.0), client.b - g.px(20.0));
            g.round(r, g.px(6.0), Some(th.panel), Some(th.dim.lerp(th.bg, 0.5)));
            g.text_center(r.inset(g.px(8.0)), msg, Font::Ui, th.text);
        }
    }
}


impl App {
    /// "Who holds this file": the Restart Manager answer as a panel over the
    /// list — name, PID and path of every holder, the protected ones marked.
    pub fn draw_locate_dialog(&self, g: &G, ui: &Ui, lay: &Lay) {
        let Some(p) = &ui.locate else { return };
        let th = g.th;
        let panel = lay.locate_panel;
        g.fill(lay.body, th.bg.lerp(Rgb(0, 0, 0), if th.dark { 0.45 } else { 0.10 }));
        g.round(panel, g.px(8.0), Some(th.panel), Some(th.dim.lerp(th.bg, 0.25)));
        let title = R::new(panel.l + g.px(24.0), panel.t + g.px(16.0), panel.r - g.px(24.0), panel.t + g.px(42.0));
        g.text(title, t!("Кто держит файл", "Who is using this file", zh: "谁在占用这个文件", tw: "誰在使用這個檔案"), Font::Semibold, th.text);
        let first = p.paths.first().map(|f| f.display().to_string()).unwrap_or_default();
        let shown = if p.paths.len() > 1 {
            let n = p.paths.len() - 1;
            tf!("{first}  (+ ещё файлов: {n})", "{first}  (+ {n} more files)", zh: "{first}（另有 {n} 个文件）", tw: "{first}（另有 {n} 個檔案）")
        } else {
            first
        };
        g.text(R::new(title.l, title.b, title.r, title.b + g.px(24.0)), &shown, Font::Small, th.dim);
        let hint = R::new(title.l, title.b + g.px(24.0), title.r, title.b + g.px(46.0));
        g.text(hint, t!("Перетащите файл на окно, чтобы проверить другой. Двойной щелчок по строке — процесс в списке.", "Drop another file on the window to check it. Double-click a row to see the process in the list.", zh: "把另一个文件拖到窗口上即可检查它。双击一行可在列表中定位该进程。", tw: "把另一個檔案拖到視窗上即可檢查它。按兩下一列可在清單中定位該處理程序。"), Font::Small, th.dim);
        if p.loading || p.owners.is_empty() {
            let msg = if p.loading {
                t!("Спрашиваю Windows, кто держит файл…", "Asking Windows who holds the file…", zh: "正在向 Windows 查询谁占用了该文件…", tw: "正在向 Windows 查詢誰佔用了該檔案…").to_string()
            } else if let Some(e) = p.error {
                tf!("Не удалось проверить (ошибка Windows {e})", "The check failed (Windows error {e})", zh: "检查失败（Windows 错误 {e}）", tw: "檢查失敗（Windows 錯誤 {e}）")
            } else {
                t!("Никто не держит этот файл: его можно перемещать и удалять.", "Nobody holds this file: it can be moved or deleted.", zh: "没有程序占用这个文件，可以移动或删除它。", tw: "沒有程式佔用這個檔案，可以移動或刪除它。").to_string()
            };
            if let Some(r) = lay.locate_rows.first() {
                g.text_center(*r, &msg, Font::Ui, th.dim);
            }
        }
        for (i, r) in lay.locate_rows.iter().enumerate() {
            let Some(o) = p.owners.get(p.scroll + i) else { break };
            let idx = p.scroll + i;
            if idx == p.sel {
                g.round(*r, g.px(6.0), Some(th.sel), None);
            } else if ui.hit == Hit::LocateRow(idx) {
                g.round(*r, g.px(6.0), Some(th.hover), None);
            }
            let (name, pid) = (o.name.as_str(), o.pid);
            let head = tf!("{name} — PID {pid}", "{name} - PID {pid}", zh: "{name}——PID {pid}", tw: "{name}——PID {pid}");
            g.text(R::new(r.l + g.px(12.0), r.t + g.px(5.0), r.r - g.px(12.0), r.t + g.px(27.0)), &head, Font::Ui, th.text);
            let kind = match o.kind {
                crate::locate::Kind::Service => t!("служба", "service", zh: "服务", tw: "服務"),
                crate::locate::Kind::Explorer => t!("проводник Windows", "Windows Explorer", zh: "Windows 资源管理器", tw: "Windows 檔案總管"),
                crate::locate::Kind::Console => t!("консоль", "console", zh: "控制台", tw: "主控台"),
                crate::locate::Kind::Critical => t!("критичный процесс", "critical process", zh: "关键进程", tw: "關鍵處理程序"),
                crate::locate::Kind::App | crate::locate::Kind::Unknown => "",
            };
            let path = o.path.clone().unwrap_or_else(|| t!("путь недоступен", "path unavailable", zh: "路径不可用", tw: "路徑無法取得").to_string());
            let sub = match (kind.is_empty(), o.can_end) {
                (true, true) => path,
                (false, true) => format!("{kind} · {path}"),
                (true, false) => format!("{} · {path}", t!("защищён", "protected", zh: "受保护", tw: "受保護")),
                (false, false) => format!("{kind} · {} · {path}", t!("защищён", "protected", zh: "受保护", tw: "受保護")),
            };
            g.text(R::new(r.l + g.px(12.0), r.t + g.px(27.0), r.r - g.px(12.0), r.b - g.px(3.0)), &sub, Font::Small, th.dim);
        }
        if p.owners.len() > crate::app::LOCATE_ROWS {
            let (a, b) = (p.scroll + 1, (p.scroll + crate::app::LOCATE_ROWS).min(p.owners.len()));
            let total = p.owners.len();
            let note = tf!("{a}–{b} из {total} (колесо мыши или стрелки)", "{a}-{b} of {total} (mouse wheel or arrow keys)", zh: "第 {a}–{b} 个，共 {total} 个（滚轮或方向键）", tw: "第 {a}–{b} 個，共 {total} 個（滾輪或方向鍵）");
            g.text(R::new(panel.l + g.px(24.0), lay.locate_end.t, lay.locate_end.l - g.px(12.0), lay.locate_end.b), &note, Font::Small, th.dim);
        }
        let can_end = p.owners.get(p.sel).is_some_and(|o| o.can_end);
        let buttons = [
            (lay.locate_end, t!("Завершить выбранный", "End selected", zh: "结束所选进程", tw: "結束所選處理程序"), Hit::LocateEnd, can_end),
            (lay.locate_close, t!("Закрыть", "Close", zh: "关闭", tw: "關閉"), Hit::LocateClose, true),
        ];
        for (r, label, hit, enabled) in buttons {
            let hov = enabled && ui.hit == hit;
            g.round(r, g.px(5.0), Some(if hov { th.hover } else { th.panel }), Some(th.border));
            g.text_center(r, label, Font::Ui, if enabled { th.text } else { th.dim });
        }
    }
}
