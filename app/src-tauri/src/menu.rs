
use tauri::menu::{AboutMetadata, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Runtime};
use crate::lang::tr;

pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let name = crate::lang::product_name();
    let item =
        |id: &str, text: &str, key: Option<&str>| MenuItem::with_id(app, id, text, true, key);
    let sep = || PredefinedMenuItem::separator(app);
    let about = AboutMetadata {
        name: Some(name.into()),
        copyright: Some("陕西云鑫实业有限公司".into()),
        ..Default::default()
    };
    let app_menu = Submenu::with_items(
        app,
        name,
        true,
        &[
            &PredefinedMenuItem::about(app, Some(&format!("{}{name}", tr("关于", "About "))), Some(about))?,
            &sep()?,
            &item("settings", tr("设置…", "Settings…"), Some("CmdOrCtrl+,"))?,
            &item("connect_ai", tr("连接 AI…", "Connect AI…"), None)?,
            &sep()?,
            &PredefinedMenuItem::services(app, Some(tr("服务", "Services")))?,
            &sep()?,
            &PredefinedMenuItem::hide(app, Some(&format!("{}{name}", tr("隐藏", "Hide "))))?,
            &PredefinedMenuItem::hide_others(app, Some(tr("隐藏其他", "Hide Others")))?,
            &PredefinedMenuItem::show_all(app, Some(tr("全部显示", "Show All")))?,
            &sep()?,
            &PredefinedMenuItem::quit(app, Some(&format!("{}{name}", tr("退出", "Quit "))))?,
        ],
    )?;
    let file = Submenu::with_items(
        app,
        tr("文件", "File"),
        true,
        &[
            &item("new_project", tr("新建草稿", "New Project"), Some("CmdOrCtrl+N"))?,
            &item("open_project_folder", tr("打开草稿文件夹…", "Open Project Folder…"), Some("CmdOrCtrl+O"))?,
            &item("open_home", tr("回到首页", "Go to Home"), Some("CmdOrCtrl+Shift+H"))?,
            &sep()?,
            &item("import_media", tr("导入素材…", "Import Media…"), Some("CmdOrCtrl+I"))?,
            &item("export", tr("导出…", "Export…"), Some("CmdOrCtrl+E"))?,
            &sep()?,
            &PredefinedMenuItem::close_window(app, Some(tr("关闭窗口", "Close Window")))?,
        ],
    )?;
    #[cfg(target_os = "macos")]
    let substitutions = Submenu::with_items(app, tr("替换", "Substitutions"), true, &[
        &item("substitutions", tr("显示替换", "Show Substitutions"), None)?,
        &item("smart_quotes", tr("智能引号", "Smart Quotes"), None)?,
        &item("smart_dashes", tr("智能破折号", "Smart Dashes"), None)?,
        &item("text_replacement", tr("文本替换", "Text Replacement"), None)?,
    ])?;
    #[cfg(target_os = "macos")]
    let speech = Submenu::with_items(app, tr("语音", "Speech"), true, &[
        &item("speak", tr("开始朗读", "Start Speaking"), None)?,
        &item("stop_speaking", tr("停止朗读", "Stop Speaking"), None)?,
    ])?;
    let edit = Submenu::with_items(
        app,
        tr("编辑", "Edit"),
        true,
        &[
            &PredefinedMenuItem::undo(app, Some(tr("撤销", "Undo")))?,
            &PredefinedMenuItem::redo(app, Some(tr("重做", "Redo")))?,
            &sep()?,
            &PredefinedMenuItem::cut(app, Some(tr("剪切", "Cut")))?,
            &PredefinedMenuItem::copy(app, Some(tr("拷贝", "Copy")))?,
            &PredefinedMenuItem::paste(app, Some(tr("粘贴", "Paste")))?,
            #[cfg(target_os = "macos")]
            &item("plain_paste", tr("粘贴并匹配样式", "Paste and Match Style"), Some("CmdOrCtrl+Alt+Shift+V"))?,
            &PredefinedMenuItem::select_all(app, Some(tr("全选", "Select All")))?,
            #[cfg(target_os = "macos")]
            &sep()?,
            #[cfg(target_os = "macos")]
            &substitutions,
            #[cfg(target_os = "macos")]
            &speech,
        ],
    )?;
    let clip = Submenu::with_items(
        app,
        tr("剪辑", "Clip"),
        true,
        &[
            &item("split", tr("分割", "Split"), Some("CmdOrCtrl+B"))?,
            &sep()?,
            &item("zoom_in", tr("放大时间线", "Zoom In Timeline"), Some("CmdOrCtrl+="))?,
            &item("zoom_out", tr("缩小时间线", "Zoom Out Timeline"), Some("CmdOrCtrl+-"))?,
            &item("zoom_fit", tr("时间线适应窗口", "Fit Timeline to Window"), Some("CmdOrCtrl+0"))?,
        ],
    )?;
    let view = Submenu::with_items(app, tr("显示", "View"), true, &[
        &item("search", tr("搜索草稿和功能…", "Search Projects and Actions…"), None)?,
        &sep()?,
        &item("ui_actual", tr("界面实际大小", "Actual Size"), None)?,
        &item("ui_larger", tr("放大界面", "Zoom In"), None)?,
        &item("ui_smaller", tr("缩小界面", "Zoom Out"), None)?,
    ])?;
    let window = Submenu::with_items(
        app,
        tr("窗口", "Window"),
        true,
        &[
            &PredefinedMenuItem::minimize(app, Some(tr("最小化", "Minimize")))?,
            &PredefinedMenuItem::maximize(app, Some(tr("缩放", "Zoom")))?,
            &PredefinedMenuItem::fullscreen(app, Some(tr("进入全屏", "Enter Full Screen")))?,
        ],
    )?;
    let help = Submenu::with_items(
        app,
        tr("帮助", "Help"),
        true,
        &[
            &item("help", tr("使用帮助", "User Guide"), None)?,
            &item("diagnose", tr("导出诊断包…", "Export Diagnostics…"), None)?,
        ],
    )?;
    Menu::with_items(app, &[&app_menu, &file, &edit, &clip, &view, &window, &help])
}

#[cfg(target_os = "macos")]
pub fn system_edit<R: Runtime>(app: &AppHandle<R>, id: &str) -> bool {
    use objc2::{class, msg_send, runtime::AnyObject, sel};
    let action = match id {
        "plain_paste" => sel!(pasteAsPlainText:),
        "substitutions" => sel!(orderFrontSubstitutionsPanel:),
        "smart_quotes" => sel!(toggleAutomaticQuoteSubstitution:),
        "smart_dashes" => sel!(toggleAutomaticDashSubstitution:),
        "text_replacement" => sel!(toggleAutomaticTextReplacement:),
        "speak" => sel!(startSpeaking:),
        "stop_speaking" => sel!(stopSpeaking:),
        _ => return false,
    };
    let _ = app.run_on_main_thread(move || unsafe {
        let ns: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let nil = std::ptr::null_mut::<AnyObject>();
        let _: bool = msg_send![ns, sendAction: action, to: nil, from: nil];
    });
    true
}
