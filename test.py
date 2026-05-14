from aw_client import ActivityWatchClient
from datetime import datetime, timedelta, timezone

# 1. 初始化客户端 (client_id 可以随便起个名字)
client = ActivityWatchClient("my-data-analyzer")

# 2. 获取所有的 Buckets 列表，看看有哪些可用的数据
buckets = client.get_buckets()
for bucket_id in buckets:
    print(f"发现 Bucket: {bucket_id}")

now = datetime.now(timezone.utc)
start_time = now - timedelta(days=1)

# 请根据你实际的 bucket_id 替换下面的字符串
target_bucket = f"aw-watcher-window_{client.client_hostname}"

if target_bucket in buckets:
    events = client.get_events(target_bucket, start=start_time, end=now)
    
    print(f"\n在 {target_bucket} 中找到了 {len(events)} 条记录：")
    for event in events[:5]:  # 只打印前5条示例
        print(f"时间: {event.timestamp}, 时长: {event.duration.total_seconds()}秒, 数据: {event.data}")
else:
    print(f"找不到 Bucket: {target_bucket}")