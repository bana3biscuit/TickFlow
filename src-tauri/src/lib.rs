pub mod commands;
pub mod db;
pub mod domain;
pub mod system;

use std::sync::Mutex;
use std::time::Duration;

use chrono::Local;
use rusqlite::Connection;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WindowEvent};

use crate::commands::{apply_capture_protection, apply_widget_window_size, AppRuntime, AppState};
use crate::db::repo::Repository;
use crate::domain::calendar::Calendar;
use crate::domain::models::WorkState;
use crate::domain::state_machine::StateMachine;
use crate::system::fullscreen::is_foreground_fullscreen;
use crate::system::stealth::BossKeyGuard;

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // Portable local-first SQLite beside executable/workspace (keeps data off C: drive)
            let data_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("data")))
                .unwrap_or_else(|| std::path::PathBuf::from("data"));
            let _ = std::fs::create_dir_all(&data_dir);
            let db_path = data_dir.join("tickflow.db");
            let conn = Connection::open(&db_path).expect("failed to open SQLite database");
            let mut calendar = Calendar::new();
            {
                let repo = Repository::new(&conn).expect("failed to initialize database");
                if let Ok(overrides) = repo.list_calendar_overrides() {
                    for (ds, dt, _) in overrides {
                        if let Ok(d) = chrono::NaiveDate::parse_from_str(&ds, "%Y-%m-%d") {
                            calendar.set_override(d, dt);
                        }
                    }
                }
            }

            let runtime = AppRuntime {
                conn,
                calendar,
                machine: StateMachine::default(),
                scheduled_today: Vec::new(),
                settled_today_cents: 0.0,
                segment_start_ms: Local::now().timestamp_millis(),
                active_state: WorkState::OffDuty,
                active_ot_name: None,
                boss_key_guard: BossKeyGuard::new(400),
                hidden_by_fullscreen: false,
            };
            let stealth = runtime.load_stealth_settings();
            app.manage(AppState(Mutex::new(runtime)));

            // Apply initial widget display mode & screen-capture exclusion
            apply_widget_window_size(app.handle(), stealth.display_mode);
            apply_capture_protection(app.handle(), stealth.exclude_from_capture);

            // Build system tray with anti-accidental double-click restore
            let show_item =
                MenuItem::with_id(app, "show_widget", "显示/还原悬浮窗", true, None::<&str>)?;
            let dash_item =
                MenuItem::with_id(app, "open_dashboard", "打开主面板", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出 TickFlow", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &dash_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .tooltip(&stealth.tray_alias_name)
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show_widget" => {
                        if let Some(state) = app.try_state::<AppState>() {
                            if let Ok(mut rt) = state.0.lock() {
                                rt.boss_key_guard.mark_visible();
                            }
                        }
                        if let Some(win) = app.get_webview_window("widget") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "open_dashboard" => {
                        if let Some(win) = app.get_webview_window("dashboard") {
                            let _ = win.show();
                            let _ = win.unminimize();
                            let _ = win.set_focus();
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    // Anti-accidental restore: only DoubleClick brings widget back
                    if let TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(state) = app.try_state::<AppState>() {
                            if let Ok(mut rt) = state.0.lock() {
                                rt.boss_key_guard.mark_visible();
                            }
                        }
                        if let Some(win) = app.get_webview_window("widget") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _ = tray_builder.build(app)?;

            // Background lightweight loop: fullscreen auto-hide + periodic snapshot sync
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let mut tick_count: u64 = 0;
                loop {
                    std::thread::sleep(Duration::from_millis(800));
                    tick_count += 1;

                    if let Some(state) = handle.try_state::<AppState>() {
                        if let Ok(mut rt) = state.0.lock() {
                            let stealth = rt.load_stealth_settings();

                            if stealth.fullscreen_auto_hide && !rt.boss_key_guard.is_hidden() {
                                let fs = is_foreground_fullscreen();
                                if fs && !rt.hidden_by_fullscreen {
                                    rt.hidden_by_fullscreen = true;
                                    if let Some(win) = handle.get_webview_window("widget") {
                                        let _ = win.hide();
                                    }
                                } else if !fs && rt.hidden_by_fullscreen {
                                    rt.hidden_by_fullscreen = false;
                                    if let Some(win) = handle.get_webview_window("widget") {
                                        let _ = win.show();
                                    }
                                }
                            }

                            // Re-sync snapshot every ~15 seconds for schedule auto-transitions
                            if tick_count % 19 == 0 {
                                if let Ok(snap) = rt.compute_snapshot() {
                                    let _ = handle.emit("ticker:snapshot", &snap);
                                }
                            }
                        }
                    }
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "dashboard" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_ticker_snapshot,
            commands::switch_work_state,
            commands::start_overtime_with_template,
            commands::schedule_overtime_today,
            commands::get_salary_profiles,
            commands::save_salary_profile,
            commands::get_overtime_templates,
            commands::save_overtime_template,
            commands::get_pay_periods,
            commands::settle_pay_period,
            commands::get_ledger_entries,
            commands::add_ledger_entry,
            commands::delete_ledger_entry,
            commands::get_month_calendar,
            commands::set_calendar_override,
            commands::quick_log_overtime_for_date,
            commands::get_stealth_settings,
            commands::update_stealth_settings,
            commands::open_dashboard_window,
            commands::hide_widget_to_tray,
            commands::set_widget_display_mode,
            commands::check_for_updates,
            commands::open_release_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running TickFlow application");
}
