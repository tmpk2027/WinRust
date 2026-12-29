use crate::{Item, parse, ps};
use std::path::PathBuf;
use winrust_common::t;

/// The listing script for this run's scope. Unelevated it asks only for the
/// current user's packages: no `-AllUsers`, no provisioned packages, so
/// nothing in the result needs administrator rights to remove.
pub(crate) fn listing_script(admin: bool) -> &'static str {
    if admin {
        r#"Get-AppxPackage -AllUsers | ForEach-Object { "appx|$($_.PackageFullName)|$($_.Name)|$($_.NonRemovable)" }; Get-AppxProvisionedPackage -Online | ForEach-Object { "prov|$($_.PackageName)|$($_.DisplayName)" }"#
    } else {
        r#"Get-AppxPackage | ForEach-Object { "appx|$($_.PackageFullName)|$($_.Name)|$($_.NonRemovable)" }"#
    }
}

pub(crate) fn found(admin: bool) -> Result<Vec<Item>, String> {
    let (ok, out) = ps(listing_script(admin), 120);
    if !ok && out.trim().is_empty() {
        return Err(t!("не удалось получить список приложений", "cannot list apps", ja: "アプリの一覧を取得できません", pt: "não foi possível listar os aplicativos", zh: "无法列出应用", es: "no se pueden listar las aplicaciones", de: "Apps können nicht aufgelistet werden", fr: "impossible de lister les applications", tr: "uygulamalar listelenemedi", tw: "無法列出應用程式", ko: "앱 목록을 가져올 수 없습니다", uk: "не вдалося отримати список програм").into());
    }
    Ok(parse(&out))
}

/// Said once per unelevated run, so a per-user purge never pretends to be
/// the whole-system one: the rest follows in the one-UAC elevated re-run.
pub(crate) fn note_unelevated() {
    println!("{}", t!("Обычные пункты не требуют администратора: сначала удаляются приложения текущего пользователя. Затем один раз появится запрос подтверждения администратора — только для системной части (подготовленные приложения и приложения всех пользователей, задачи телеметрии, системный Edge), как в оригинале.", "Per-user items need no administrator: the current user's apps are removed first. Then one administrator confirmation pops up, only for the system part (provisioned and all-users apps, telemetry tasks, system-level Edge), exactly as in the original.", ja: "ユーザー項目に管理者は不要です。まず現在のユーザーのアプリを削除します。その後、システム部分 (プロビジョニング済み/全ユーザーのアプリ、テレメトリ タスク、システム レベルの Edge) のためだけに管理者確認が一度表示されます。オリジナルと同じです。", pt: "Itens do usuário não precisam de administrador: os aplicativos do usuário atual são removidos primeiro. Depois uma confirmação de administrador aparece, só para a parte de sistema (aplicativos provisionados e de todos os usuários, tarefas de telemetria, Edge em nível de sistema), como no original.", zh: "普通项不需要管理员：先移除当前用户的应用。然后会弹出一次管理员确认，只用于系统部分（预置应用、所有用户的应用、遥测任务、系统级 Edge），和原版一样。", es: "Los elementos del usuario no necesitan administrador: primero se quitan las aplicaciones del usuario actual. Después aparece una confirmación de administrador, solo para la parte de sistema (aplicaciones provisionadas y de todos los usuarios, tareas de telemetría, Edge a nivel de sistema), como en el original.", de: "Benutzereinträge brauchen keinen Administrator: Zuerst werden die Apps des aktuellen Benutzers entfernt. Dann erscheint eine Administratorbestätigung, nur für den Systemteil (bereitgestellte Apps und Apps aller Benutzer, Telemetrie-Aufgaben, Edge auf Systemebene), wie im Original.", fr: "Les éléments utilisateur ne demandent pas d’administrateur : les applications de l’utilisateur actuel sont supprimées d’abord. Puis une confirmation d’administrateur apparaît, uniquement pour la partie système (applications préinstallées et de tous les utilisateurs, tâches de télémétrie, Edge au niveau système), comme dans l’original.", tr: "Kullanıcı öğeleri yönetici istemez: önce geçerli kullanıcının uygulamaları kaldırılır. Sonra yalnızca sistem kısmı için (ön yüklü ve tüm kullanıcıların uygulamaları, telemetri görevleri, sistem düzeyinde Edge) bir kez yönetici onayı çıkar, özgünündeki gibi.", tw: "普通項目不需系統管理員：先移除目前使用者的應用程式。然後會彈出一次系統管理員確認，只用於系統部分（預載應用程式、所有使用者的應用程式、遙測工作、系統層級 Edge），和原版一樣。", ko: "사용자 항목은 관리자가 필요 없습니다. 먼저 현재 사용자의 앱을 제거합니다. 그런 다음 시스템 부분(프로비저닝된 앱과 모든 사용자의 앱, 원격 측정 작업, 시스템 수준 Edge)만을 위해 관리자 확인이 한 번 나타납니다. 원래 버전과 같습니다.", uk: "Користувацькі пункти не потребують адміністратора: спочатку видаляються програми поточного користувача. Потім один раз з’явиться підтвердження адміністратора — лише для системної частини (підготовлені програми та програми всіх користувачів, завдання телеметрії, системний Edge), як в оригіналі."));
}

/// `%LOCALAPPDATA%\WinRust\purge`: the signed-in user's folder even in an
/// elevated re-run, so a standard user can always read the log (and
/// an elevated run never appends to a user-plantable ProgramData folder).
pub(crate) fn log_dir() -> PathBuf {
    winrust_common::install::local_data_dir().map(|d| d.join("purge")).unwrap_or_else(legacy_log_dir)
}

pub(crate) fn legacy_log_dir() -> PathBuf {
    PathBuf::from(winrust_common::launch::program_data_dir()).join("winrust-purge")
}

