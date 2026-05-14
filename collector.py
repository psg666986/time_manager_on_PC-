from aw_client import ActivityWatchClient
from datetime import datetime, timedelta, timezone
import time
import requests
import json

INTERVAL = 10 * 60  # 10 minutes in seconds
OLLAMA_URL = "http://localhost:11434/api/generate"
OLLAMA_MODEL = "llama3.1"

# 在这里填写你目前在推进的工作
CURRENT_WORK = "在这里填写你当前正在做的工作，例如：开发 focus 专注度监控应用"

client = ActivityWatchClient("focus-collector")

PROMPT_TEMPLATE = """\
你是一个专注度分析助手。请根据用户过去10分钟的电脑使用数据，评估其专注程度。

## 当前任务
{current_work}

## 过去10分钟的活动记录
{bucket_summary}

## 评分标准
- 10分：所有时间完全投入当前任务，无任何分心
- 7-9分：大部分时间专注，偶有短暂分心
- 4-6分：专注与分心各占一定比例
- 1-3分：大量时间花在与任务无关的事情上

请输出：
1. 专注度评分（1-10的整数）
2. 一句话分析原因

输出格式：
评分：<数字>
分析：<原因>
"""


def format_bucket_data(buckets_events: dict) -> str:
    lines = []
    for bucket_id, events in buckets_events.items():
        if not events:
            continue
        total_seconds = sum(e.duration.total_seconds() for e in events)
        # 统计各 app/title 的占用时长
        app_durations: dict[str, float] = {}
        for e in events:
            label = e.data.get("app") or e.data.get("title") or e.data.get("url") or str(e.data)
            app_durations[label] = app_durations.get(label, 0) + e.duration.total_seconds()

        top = sorted(app_durations.items(), key=lambda x: x[1], reverse=True)[:5]
        lines.append(f"[{bucket_id}] 共 {len(events)} 条事件，活跃 {total_seconds:.0f} 秒")
        for label, secs in top:
            lines.append(f"  - {label}: {secs:.0f}秒")
    return "\n".join(lines) if lines else "无活动数据"


def analyze_focus(bucket_summary: str) -> tuple[int, str]:
    prompt = PROMPT_TEMPLATE.format(
        current_work=CURRENT_WORK,
        bucket_summary=bucket_summary,
    )
    try:
        resp = requests.post(
            OLLAMA_URL,
            json={"model": OLLAMA_MODEL, "prompt": prompt, "stream": False},
            timeout=60,
        )
        resp.raise_for_status()
        text = resp.json().get("response", "")
        score = _parse_score(text)
        analysis = _parse_analysis(text)
        return score, analysis
    except requests.RequestException as e:
        print(f"  [Ollama 错误] {e}")
        return -1, ""


def _parse_score(text: str) -> int:
    for line in text.splitlines():
        if line.startswith("评分：") or line.startswith("评分:"):
            part = line.split("：", 1)[-1].split(":", 1)[-1].strip()
            try:
                return max(1, min(10, int(part)))
            except ValueError:
                pass
    return -1


def _parse_analysis(text: str) -> str:
    for line in text.splitlines():
        if line.startswith("分析：") or line.startswith("分析:"):
            return line.split("：", 1)[-1].split(":", 1)[-1].strip()
    return text.strip()


def fetch_and_analyze():
    now = datetime.now(timezone.utc)
    start_time = now - timedelta(seconds=INTERVAL)

    buckets = client.get_buckets()
    buckets_events = {}
    for bucket_id in buckets:
        events = client.get_events(bucket_id, start=start_time, end=now)
        if events:
            buckets_events[bucket_id] = events

    print(f"\n[{now.strftime('%H:%M:%S')}] 拉取到 {len(buckets_events)} 个活跃 bucket")
    bucket_summary = format_bucket_data(buckets_events)
    print(bucket_summary)

    print("  正在分析专注度...")
    score, analysis = analyze_focus(bucket_summary)
    if score > 0:
        bar = "█" * score + "░" * (10 - score)
        print(f"  专注度：{score}/10  [{bar}]")
        print(f"  分析：{analysis}")
    else:
        print("  专注度分析失败")


if __name__ == "__main__":
    print(f"当前任务：{CURRENT_WORK}")
    print("开始监控，每10分钟拉取并分析专注度...")
    while True:
        fetch_and_analyze()
        time.sleep(INTERVAL)
