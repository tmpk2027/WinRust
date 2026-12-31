//! Environment variables (batch 2), at the end of the System page: the
//! signed-in user's variables (`HKCU\Environment`) are listed and really
//! edited here — click one to change its value (clearing it deletes the
//! variable), or add a new one by name first. A value stored as
//! REG_EXPAND_SZ (the usual `Path`) keeps its type, a new value mentioning
//! `%OTHER%` is stored expandable like Windows' own dialog does, every
//! write is read back before it is shown as done, and `WM_SETTINGCHANGE`
//! "Environment" is broadcast so newly started programs pick the change up
//! (programs already running keep the environment they started with).
//! The machine variables (`HKLM\...\Session Manager\Environment`) are
//! edited the same way; saving one asks for administrator rights by
//! default (one UAC prompt, see admin_opts.rs) and is read back.

use super::*;

const USER_KEY: &str = "Environment";
const USER_PATH: &str = r"HKCU\Environment";
const SYSTEM_PATH: &str = r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment";

/// One environment variable as stored: `%VARS%` are not expanded.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Var {
    pub(crate) name: String,
    pub(crate) value: String,
    pub(crate) expand: bool,
}

/// The text values of an Environment key, sorted by name; values of other
/// types (none in practice) and the nameless default value are left out.
pub(crate) fn parse(values: Vec<(String, u32, Vec<u8>)>) -> Vec<Var> {
    let mut vars: Vec<Var> = values
        .into_iter()
        .filter(|(name, _, _)| !name.is_empty())
        .filter_map(|(name, ty, data)| winrust_common::reg::text(ty, &data).map(|value| Var { name, value, expand: ty == 2 }))
        .collect();
    vars.sort_by_cached_key(|v| v.name.to_lowercase());
    vars
}

pub(crate) fn user_vars() -> Vec<Var> {
    parse(winrust_common::reg::values(USER_PATH))
}

pub(crate) fn system_vars() -> Vec<Var> {
    parse(winrust_common::reg::values(SYSTEM_PATH))
}

fn vars(system: bool) -> Vec<Var> {
    if system { system_vars() } else { user_vars() }
}

/// A variable name Windows accepts: not empty, no `=` (the name/value
/// separator) and no control characters.
pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('=') && !name.chars().any(char::is_control)
}

/// Whether a saved value is stored expandable: an existing variable keeps
/// its type; a new one mentioning `%OTHER%` becomes REG_EXPAND_SZ.
pub(crate) fn expand_for(existing: Option<bool>, value: &str) -> bool {
    existing.unwrap_or_else(|| {
        let mut parts = value.split('%');
        parts.next();
        parts.next().is_some_and(|inner| !inner.is_empty()) && parts.next().is_some()
    })
}

/// The variable of this name (any case) among `vars`, with its stored name.
pub(crate) fn find<'a>(vars: &'a [Var], name: &str) -> Option<&'a Var> {
    vars.iter().find(|v| v.name.eq_ignore_ascii_case(name))
}

/// Saves one user variable; an empty value deletes it. The result is read
/// back and only then reported, and running programs are told.
pub(crate) fn save(name: &str, value: &str) -> Result<String, String> {
    let failed = || t!("Не удалось сохранить переменную", "Could not save the variable", zh: "变量保存失败，请重试", tw: "變數儲存失敗，請重試", uk: "Не вдалося зберегти змінну").into();
    if value.is_empty() {
        if !sys::delete_hkcu_value(USER_KEY, name) || find(&user_vars(), name).is_some() {
            return Err(failed());
        }
        sys::announce_environment();
        return Ok(tf!("Переменная «{}» удалена", "Variable \"{}\" deleted", zh: "变量“{}”已删除", tw: "變數「{}」已刪除", uk: "Змінну «{}» видалено", name));
    }
    let existing = find(&user_vars(), name).map(|v| v.expand);
    if !sys::set_hkcu_typed_string(USER_KEY, name, value, expand_for(existing, value)) {
        return Err(failed());
    }
    match find(&user_vars(), name) {
        Some(v) if v.value == value => {
            sys::announce_environment();
            Ok(tf!("Переменная «{}» сохранена; новые программы увидят её сразу", "Variable \"{}\" saved; newly started programs see it at once", zh: "变量“{}”已保存；新打开的程序立即能看到", tw: "變數「{}」已儲存；新開啟的程式立即能看到", uk: "Змінну «{}» збережено; нові програми побачать її одразу", name))
        }
        _ => Err(failed()),
    }
}

/// A click on a variable row (or the add row): the name prompt for a new
/// variable, the value prompt (prefilled, selected) for an existing one.
pub(crate) unsafe fn open(hwnd: HWND, system: bool, name: Option<String>) {
    unsafe {
        match name {
            None => open_prompt(hwnd, Prompt::EnvName(system)),
            Some(name) => match find(&vars(system), &name) {
                Some(v) => open_prompt_prefill(hwnd, Prompt::EnvValue(system, v.name.clone()), &v.value.clone()),
                None => note(tf!("Переменной «{}» больше нет", "Variable \"{}\" no longer exists", zh: "变量“{}”已不存在", tw: "變數「{}」已不存在", uk: "Змінної «{}» більше немає", name)),
            },
        }
    }
}

/// Enter on the name prompt: an existing variable (any case) opens its
/// value for editing, a new name asks for the value.
pub(crate) unsafe fn submit_name(hwnd: HWND, system: bool, typed: &str) {
    unsafe {
        let name = typed.trim().to_string();
        if !valid_name(&name) {
            APP.with_borrow_mut(|a| (a.prompt, a.msg) = (Some(Prompt::EnvName(system)), Some(t!("Имя переменной: без знака = и не пустое", "Variable name: not empty and no = sign", zh: "变量名不能为空，也不能带 = 号", tw: "變數名不能為空，也不能帶 = 號", uk: "Назва змінної: не порожня і без знака =").into())));
            return;
        }
        match find(&vars(system), &name) {
            Some(v) => open_prompt_prefill(hwnd, Prompt::EnvValue(system, v.name.clone()), &v.value.clone()),
            None => open_prompt(hwnd, Prompt::EnvValue(system, name)),
        }
    }
}

/// Enter on the value prompt: saves (or deletes, when cleared) and says so;
/// a refused write keeps the prompt open with the reason.
pub(crate) unsafe fn submit_value(hwnd: HWND, system: bool, name: String, value: &str) {
    unsafe {
        let done = if system { super::admin_opts::save_system_env(&name, value) } else { save(&name, value) };
        match done {
            Ok(m) => { close_prompt(hwnd); refresh_page(hwnd); note(m); }
            Err(m) => APP.with_borrow_mut(|a| (a.prompt, a.msg) = (Some(Prompt::EnvValue(system, name)), Some(m))),
        }
    }
}

pub(crate) fn rows() -> Vec<Row> {
    let mut rows = vec![
        Row::Header(t!("Переменные среды", "Environment variables", zh: "环境变量", tw: "環境變數", uk: "Змінні середовища").into()),
        Row::Hint(
            Box::new(Row::Item(
                t!("Новая переменная пользователя…", "New user variable…", zh: "新增用户变量…", tw: "新增使用者變數…", uk: "Нова змінна користувача…").into(),
                String::new(),
                Cmd::EnvVar(false, None),
            )),
            t!("Нажмите переменную ниже, чтобы изменить её значение; очистите значение и нажмите Enter, чтобы удалить. Уже запущенные программы увидят изменение после перезапуска.", "Click a variable below to change its value; clear the value and press Enter to delete it. Programs already running see the change after they restart.", zh: "点下面的变量改它的值；把值清空后按 Enter 就删除。已打开的程序重启后才看到新值。", tw: "點下面的變數改它的值；把值清空後按 Enter 就刪除。已開啟的程式重新啟動後才看到新值。", uk: "Клацніть змінну нижче, щоб змінити її значення; очистіть значення й натисніть Enter, щоб видалити. Запущені програми побачать зміну після перезапуску.").into(),
        ),
    ];
    let user = user_vars();
    if user.is_empty() {
        rows.push(Row::Info(
            t!("Переменные пользователя", "User variables", zh: "用户变量", tw: "使用者變數", uk: "Змінні користувача").into(),
            t!("нет", "none", zh: "无", tw: "無", uk: "немає").into(),
        ));
    }
    rows.extend(user.into_iter().map(|v| Row::Item(v.name.clone(), v.value, Cmd::EnvVar(false, Some(v.name)))));
    rows.push(Row::Header(t!("Системные переменные", "System variables", zh: "系统变量", tw: "系統變數", uk: "Системні змінні").into()));
    rows.push(Row::Hint(
        Box::new(Row::Item(
            t!("Новая системная переменная…", "New system variable…", zh: "新增系统变量…", tw: "新增系統變數…", uk: "Нова системна змінна…").into(),
            t!("нужны права администратора", "needs administrator rights", zh: "需要管理员权限", tw: "需要系統管理員權限", uk: "потрібні права адміністратора").into(),
            Cmd::EnvVar(true, None),
        )),
        t!("Нажмите системную переменную, чтобы изменить её; при сохранении появится один запрос прав администратора, дальше всё продолжится само.", "Click a system variable to change it; saving asks for administrator rights once and then continues on its own.", zh: "点系统变量就能改；保存时弹一次管理员确认，点「是」后自动继续。", tw: "點系統變數就能改；儲存時彈一次系統管理員確認，點「是」後自動繼續。", uk: "Клацніть системну змінну, щоб змінити її; збереження раз запитає права адміністратора й далі продовжиться саме.").into(),
    ));
    rows.extend(system_vars().into_iter().map(|v| Row::Item(v.name.clone(), v.value, Cmd::EnvVar(true, Some(v.name)))));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn parse_keeps_text_values_sorted_and_marks_expandable() {
        let vars = parse(vec![
            ("Path".into(), 2, utf16(r"%USERPROFILE%\bin")),
            ("".into(), 1, utf16("default")),
            ("TEMP".into(), 1, utf16(r"C:\Temp")),
            ("Count".into(), 4, vec![1, 0, 0, 0]),
        ]);
        assert_eq!(
            vars,
            [
                Var { name: "Path".into(), value: r"%USERPROFILE%\bin".into(), expand: true },
                Var { name: "TEMP".into(), value: r"C:\Temp".into(), expand: false },
            ]
        );
    }

    #[test]
    fn names_reject_empty_equals_and_controls() {
        assert!(valid_name("JAVA_HOME"));
        assert!(!valid_name(""));
        assert!(!valid_name("A=B"));
        assert!(!valid_name("A\nB"));
    }

    #[test]
    fn expandable_keeps_the_existing_type_and_detects_references() {
        assert!(expand_for(Some(true), "plain"));
        assert!(!expand_for(Some(false), "%HOME%\\bin"));
        assert!(expand_for(None, "%HOME%\\bin"));
        assert!(!expand_for(None, "100%"));
        assert!(!expand_for(None, "%%"));
        assert!(!expand_for(None, "plain"));
    }

    #[test]
    fn find_matches_any_case() {
        let vars = [Var { name: "Path".into(), value: "x".into(), expand: true }];
        assert_eq!(find(&vars, "PATH").map(|v| v.name.as_str()), Some("Path"));
        assert!(find(&vars, "TEMP").is_none());
    }
}
