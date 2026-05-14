#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

use std::sync::Mutex;
use tauri::{
    AppHandle, CustomMenuItem, Manager, State, SystemTray, SystemTrayEvent, SystemTrayMenu,
};
use serde::{Deserialize, Serialize};

// ── State ──────────────────────────────────────────────────────────────────────

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
struct FocusReport {
    score: i32,
    analysis: String,
    timestamp: String,
    bucket_summary: String,
}

#[derive(Default)]
struct AppState {
    current_task: Mutex<String>,
    last_report: Mutex<Option<FocusReport>>,
}

// ── Commands ───────────────────────────────────────────────────────────────────

#[tauri::command]
async fn set_task(
    task: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), String> {
    *state.current_task.lock().unwrap() = task;

    if let Some(w) = app.get_window("setup") {
        let _ = w.close();
    }

    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        monitoring_loop(app_clone).await;
    });

    Ok(())
}

#[tauri::command]
fn get_report(state: State<'_, AppState>) -> Option<FocusReport> {
    state.last_report.lock().unwrap().clone()
}

// ── ActivityWatch ──────────────────────────────────────────────────────────────

async fn fetch_aw_data() -> String {
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
    {
        Ok(c) => c,
        Err(_) => return "无法初始化 HTTP 客户端".into(),
    };

    let resp = match client
        .get("http://localhost:5600/api/0/buckets")
        .send()
        .await
    {
        Ok(r) => r,
        Err(_) => return "ActivityWatch 未运行，请先启动 (localhost:5600)".into(),
    };

    let buckets: serde_json::Value = match resp.json().await {
        Ok(v) => v,
        Err(_) => return "ActivityWatch 响应解析失败".into(),
    };

    let now = chrono::Utc::now();
    let start = now - chrono::Duration::minutes(10);
    let mut lines: Vec<String> = Vec::new();

    if let Some(map) = buckets.as_object() {
        for (bucket_id, _) in map {
            let url = format!(
                "http://localhost:5600/api/0/buckets/{}/events?start={}&end={}&limit=500",
                bucket_id,
                start.to_rfc3339(),
                now.to_rfc3339()
            );
            let events: Vec<serde_json::Value> = match client.get(&url).send().await {
                Ok(r) => r.json().await.unwrap_or_default(),
                Err(_) => continue,
            };
            if events.is_empty() {
                continue;
            }

            let total: f64 = events.iter().filter_map(|e| e["duration"].as_f64()).sum();
            let mut agg: std::collections::HashMap<String, f64> = Default::default();
            for e in &events {
                let label = e["data"]["app"]
                    .as_str()
                    .or_else(|| e["data"]["title"].as_str())
                    .or_else(|| e["data"]["url"].as_str())
                    .unwrap_or("unknown")
                    .to_string();
                *agg.entry(label).or_default() += e["duration"].as_f64().unwrap_or(0.0);
            }
            let mut top: Vec<(String, f64)> = agg.into_iter().collect();
            top.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            top.truncate(5);

            lines.push(format!(
                "[{}] {} 条事件，活跃 {:.0}s",
                bucket_id,
                events.len(),
                total
            ));
            for (label, secs) in top {
                lines.push(format!("  · {}: {:.0}s", label, secs));
            }
        }
    }

    if lines.is_empty() {
        "无活动数据".into()
    } else {
        lines.join("\n")
    }
}

// ── Ollama ─────────────────────────────────────────────────────────────────────

async fn call_ollama(task: &str, bucket_summary: &str) -> FocusReport {
    let prompt = format!(
        "你是一个专注度分析助手。根据用户过去10分钟的电脑使用数据，评估其专注程度。\n\n\
        ## 当前任务\n{task}\n\n\
        ## 过去10分钟的活动记录\n{bucket_summary}\n\n\
        ## 评分标准\n\
        - 10分：所有时间完全投入当前任务\n\
        - 7-9分：大部分时间专注，偶有分心\n\
        - 4-6分：专注与分心各占一定比例\n\
        - 1-3分：大量时间花在无关事情上\n\n\
        严格按以下格式输出，不要多余内容：\n\
        评分：<1到10的整数>\n\
        分析：<一句话原因>"
    );

    let timestamp = chrono::Local::now().format("%H:%M").to_string();
    let client = reqwest::Client::new();

    match client
        .post("http://localhost:11434/api/generate")
        .json(&serde_json::json!({
            "model": "llama3.1",
            "prompt": prompt,
            "stream": false
        }))
        .timeout(std::time::Duration::from_secs(60))
        .send()
        .await
    {
        Ok(resp) => match resp.json::<serde_json::Value>().await {
            Ok(body) => {
                let text = body["response"].as_str().unwrap_or("").to_string();
                FocusReport {
                    score: parse_score(&text),
                    analysis: parse_analysis(&text),
                    timestamp,
                    bucket_summary: bucket_summary.to_string(),
                }
            }
            Err(e) => FocusReport {
                score: -1,
                analysis: format!("解析 Ollama 响应失败: {e}"),
                timestamp,
                bucket_summary: bucket_summary.to_string(),
            },
        },
        Err(e) => FocusReport {
            score: -1,
            analysis: format!("Ollama 连接失败 (localhost:11434): {e}"),
            timestamp,
            bucket_summary: bucket_summary.to_string(),
        },
    }
}

fn parse_score(text: &str) -> i32 {
    for line in text.lines() {
        let s = line.trim();
        if s.starts_with("评分：") || s.starts_with("评分:") {
            let n: String = s
                .trim_start_matches("评分：")
                .trim_start_matches("评分:")
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(v) = n.parse::<i32>() {
                return v.max(1).min(10);
            }
        }
    }
    -1
}

fn parse_analysis(text: &str) -> String {
    for line in text.lines() {
        let s = line.trim();
        if s.starts_with("分析：") || s.starts_with("分析:") {
            return s
                .trim_start_matches("分析：")
                .trim_start_matches("分析:")
                .trim()
                .to_string();
        }
    }
    text.trim().to_string()
}

// ── Monitoring loop ────────────────────────────────────────────────────────────

async fn monitoring_loop(app: AppHandle) {
    loop {
        tokio::time::sleep(tokio::time::Duration::from_secs(10 * 60)).await;

        let task = app
            .state::<AppState>()
            .current_task
            .lock()
            .unwrap()
            .clone();

        let bucket_summary = fetch_aw_data().await;
        let report = call_ollama(&task, &bucket_summary).await;

        *app.state::<AppState>().last_report.lock().unwrap() = Some(report);

        show_report_window(&app);
    }
}

fn show_report_window(app: &AppHandle) {
    match app.get_window("report") {
        Some(w) => {
            let _ = w.emit("refresh", ());
            let _ = w.show();
            let _ = w.set_focus();
        }
        None => {
            let _ = tauri::WindowBuilder::new(
                app,
                "report",
                tauri::WindowUrl::App("report.html".into()),
            )
            .inner_size(420.0, 400.0)
            .resizable(false)
            .always_on_top(true)
            .center()
            .decorations(false)
            .build();
        }
    }
}

// ── Main ───────────────────────────────────────────────────────────────────────

fn main() {
    let tray_menu = SystemTrayMenu::new()
        .add_item(CustomMenuItem::new("show", "查看最新报告"))
        .add_item(CustomMenuItem::new("quit", "退出"));

    tauri::Builder::default()
        .manage(AppState::default())
        .system_tray(SystemTray::new().with_menu(tray_menu))
        .on_system_tray_event(|app, event| {
            if let SystemTrayEvent::MenuItemClick { id, .. } = event {
                match id.as_str() {
                    "quit" => std::process::exit(0),
                    "show" => {
                        let has = app
                            .state::<AppState>()
                            .last_report
                            .lock()
                            .unwrap()
                            .is_some();
                        if has {
                            show_report_window(app);
                        }
                    }
                    _ => {}
                }
            }
        })
        .invoke_handler(tauri::generate_handler![set_task, get_report])
        .build(tauri::generate_context!())
        .expect("error building focus-pet")
        .run(|_app, event| {
            // 阻止关闭最后一个窗口时自动退出，保持进程和托盘常驻
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                api.prevent_exit();
            }
        });
}
