# Codex Monitor Linux Server

这是 ESP32 红绿灯监控设备对应的 Linux 服务端。它提供 `GET /status`，让 ESP32 轮询 Codex 当前状态。

代码只依赖 Python 标准库，不需要安装 Flask。

## 目录

```text
server/
  codex_monitor_server/
    state.py      # 状态枚举、状态文件读写
    daemon.py     # HTTP 服务
    cli.py        # 命令行工具和 wrapper
  systemd/
    codex-monitor.service
```

## 状态协议

ESP32 请求：

```text
GET http://<linux-ip>:5005/status
```

响应示例：

```json
{
  "version": 1,
  "state": 1,
  "state_name": "WORKING",
  "updated_at": 1700000000,
  "timestamp": 1700000000,
  "task_id": "019e8ca4-93b4-7bf3-a3b5-2b7fdaf5b58c",
  "message": "open_sessions=2 green=1 red=1 yellow=1",
  "stale_after": 600,
  "lights": {
    "green": true,
    "red": true,
    "yellow": true
  },
  "sessions": [
    {
      "thread_id": "019e8ca4-93b4-7bf3-a3b5-2b7fdaf5b58c",
      "state": "running",
      "pid": 123,
      "cwd": "/root/codex_moniter",
      "session_file": "/root/.codex/sessions/2026/06/03/rollout-xxx.jsonl",
      "updated_at": 1700000000,
      "last_event": "user_message",
      "message": "session active"
    }
  ],
  "session_count": 1
}
```

状态枚举：

| 值 | 名称 | 含义 |
| --- | --- | --- |
| 0 | IDLE | 空闲 |
| 1 | WORKING | Codex 工作中 |
| 2 | WAITING_INPUT | 兼容字段；新协议中黄灯表示至少一个打开 session 已完成 |
| 3 | ERROR | 异常 |
| 4 | INIT | 初始化 |

`state/state_name` 是兼容旧固件的单状态摘要；新固件和测试客户端应优先读取 `lights`。

多 session 灯色规则：

| 条件 | 灯 |
| --- | --- |
| 任一打开的 Codex session 正在运行 | 绿灯亮 |
| 任一打开的 Codex session 停止或异常 | 红灯亮 |
| 任一打开的 Codex session 已完成 | 黄灯亮 |
| 没有打开的 Codex session | 三灯全灭 |

红、黄、绿互不冲突，可以同时亮。

## 本地运行

在仓库根目录执行：

```bash
python3 -m server.codex_monitor_server serve --host 0.0.0.0 --port 5005
```

如果没有 wrapper 主动写状态，可以让服务端自动检测当前打开的 Codex session：

```bash
python3 -m server.codex_monitor_server serve --host 0.0.0.0 --port 5005 --process-detect
```

另一个终端检查：

```bash
curl http://127.0.0.1:5005/status
```

## 写入状态

直接设置状态：

```bash
python3 -m server.codex_monitor_server set working --task-id demo --message "codex started"
python3 -m server.codex_monitor_server set waiting_input --task-id demo --message "needs approval"
python3 -m server.codex_monitor_server set idle --task-id demo --message "codex completed"
python3 -m server.codex_monitor_server set error --task-id demo --message "codex failed"
```

按事件写入状态：

```bash
python3 -m server.codex_monitor_server event turn.started --task-id demo
python3 -m server.codex_monitor_server event input.required --task-id demo
python3 -m server.codex_monitor_server event turn.completed --task-id demo
python3 -m server.codex_monitor_server event turn.failed --task-id demo
```

查看当前状态：

```bash
python3 -m server.codex_monitor_server status --pretty
```

检测当前机器上的 Codex 进程状态：

```bash
python3 -m server.codex_monitor_server detect --pretty
```

自动检测会读取当前进程环境里的 `CODEX_THREAD_ID`，再匹配 `/root/.codex/sessions/**/*.jsonl` 推导每个打开 session 的状态。

## Wrapper 模式

可以用 `run` 包一层命令。命令开始时自动写入 WORKING，命令成功结束后写入 IDLE，失败后写入 ERROR。

```bash
python3 -m server.codex_monitor_server run --task-id codex-demo -- codex
```

也可以包任意命令：

```bash
python3 -m server.codex_monitor_server run --task-id build -- bash -lc "make test"
```

## 状态文件

默认状态文件：

```text
~/.local/state/codex-monitor/status.json
```

也可以通过环境变量或参数指定：

```bash
export CODEX_MONITOR_STATE_FILE=/var/lib/codex-monitor/status.json
python3 -m server.codex_monitor_server serve
```

## 写接口

HTTP 写接口可选，方便外部程序推送状态：

```bash
curl -X POST http://127.0.0.1:5005/event \
  -H 'Content-Type: application/json' \
  -d '{"event":"turn.started","task_id":"demo","message":"started"}'
```

为了避免局域网内其他设备随意写状态，可以启动服务时设置 token：

```bash
CODEX_MONITOR_TOKEN=change-me python3 -m server.codex_monitor_server serve
```

写入时带 header：

```bash
curl -X POST http://127.0.0.1:5005/state \
  -H 'Content-Type: application/json' \
  -H 'X-Codex-Monitor-Token: change-me' \
  -d '{"state":"working","task_id":"demo"}'
```

`GET /status` 不需要 token，方便 ESP32 读取。

## 简易客户端验证

仓库里提供了一个简易客户端，用来模拟 ESP32 读取服务端状态：

```bash
python3 client/codex_monitor_client.py --url http://127.0.0.1:5005/status --once
```

持续轮询：

```bash
python3 client/codex_monitor_client.py --url http://127.0.0.1:5005/status --interval 2
```

输出示例：

```text
2026-06-03 10:00:00 | state=ERROR(3) | lights=GREEN+RED+YELLOW | sessions=3 | age=0s | task_id=019e8ca4... | message=open_sessions=3 green=1 red=1 yellow=1 | Codex 或服务端异常
```

客户端灯色映射：

| 字段 | 含义 |
| --- | --- |
| `lights.green=true` | 有打开 session 正在运行 |
| `lights.red=true` | 有打开 session 停止或异常 |
| `lights.yellow=true` | 有打开 session 已完成 |

## systemd 部署

复制 service 文件：

```bash
sudo cp server/systemd/codex-monitor.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now codex-monitor
```

查看状态：

```bash
systemctl status codex-monitor
journalctl -u codex-monitor -f
```

部署前请按实际路径修改 `server/systemd/codex-monitor.service` 里的 `WorkingDirectory` 和 `ExecStart`。
