# Codex 状态红绿灯监控系统 - 详细设计文档

版本: v3.2  
状态: 设计定稿，可进入编码和硬件联调阶段  
适用范围: 固件、配置门户、Linux 监控服务、用户操作流程  
最后更新: 2026-06-04

## 1. 设计目标

本系统用于把远程 Linux 服务器上的 Codex 任务状态映射到一个实体红绿灯设备上，让用户不用盯着终端也能判断 Codex 当前是否存在运行中、已完成、停止/异常或空闲的 session。

核心目标如下：

| 目标 | 说明 |
| --- | --- |
| 状态直观 | 通过红、黄、绿、闪烁、熄灭表达 Codex 状态 |
| 配置简单 | 首次上电提供 10 分钟 SoftAP 配置窗口 |
| 低功耗 | 关闭长期不用的 AP、Web Server 和 LED |
| 可恢复 | 物理按键可重新进入配置窗口 |
| 协议稳定 | 设备端只依赖一个简单 HTTP 状态接口 |
| 易部署 | 服务器端使用轻量 daemon 暴露 `/status` |

## 2. 关键设计结论

1. 配置热点只在上电、重置或手动进入配置模式后开启，默认持续 10 分钟。
2. SoftAP 超时后关闭 AP、Web Server 和相关配置任务，STA 与业务轮询继续运行。
3. 服务端支持多 Codex session 检测，以当前打开的 session 为准，不扫描历史 session 作为当前状态。
4. 设备支持红、黄、绿多灯同时亮：运行中亮绿，停止/异常亮红，完成亮黄，互不冲突。
5. 服务器状态必须带时间戳。设备使用时间戳判断数据是否陈旧，陈旧状态不能继续误导 LED。
6. 硬件平台固定为 ESP32 WiFi+BLE 单芯片方案，ESP32 直接承载 WiFi、配置门户、HTTP 轮询、BLE 扩展、LED 控制和按键逻辑。

## 3. 术语和状态定义

| 名称 | 含义 |
| --- | --- |
| 监控设备 | 实体红绿灯硬件，运行固件并轮询服务器 |
| Monitor Daemon | Linux 服务器上的状态采集进程 |
| SoftAP | 设备发出的配置热点，例如 `Codex-Monitor-Config` |
| STA | 设备作为 WiFi 客户端连接用户路由器 |
| 配置窗口 | SoftAP 和 Web 配置页面可访问的时间段 |
| 静默省电模式 | 设备后台继续工作，但 LED 关闭 |
| 陈旧数据 | 服务器返回的状态时间戳超过允许阈值 |

兼容状态枚举如下。新固件应优先使用 `/status` 响应里的 `lights` 字段；`state` 仅作为旧固件兼容摘要。

| 枚举值 | 名称 | 含义 |
| --- | --- | --- |
| 0 | IDLE | 没有打开的 Codex session 或三灯全灭 |
| 1 | WORKING | 至少一个 session 正在运行 |
| 2 | WAITING_INPUT | 兼容字段；新协议中黄灯表示至少一个 session 已完成 |
| 3 | ERROR | 至少一个 session 停止/异常，或监控服务异常 |
| 4 | INIT | 设备启动或状态尚未确定 |

## 4. 总体架构

```text
+-----------------------------+
|      用户手机 / 电脑          |
|  浏览器访问配置门户           |
+--------------+--------------+
               |
               | HTTP over SoftAP
               v
+---------------------------------------------+
|                监控设备                      |
|                                             |
|  +-------------------+                      |
|  | 电源管理 PM        |                      |
|  | - AP 10min timer  |                      |
|  | - idle timer      |                      |
|  | - LED off policy  |                      |
|  +---------+---------+                      |
|            |                                |
|  +---------v---------+    +---------------+ |
|  | 网络管理 NetMgr    |<-->| 配置服务       | |
|  | - STA 常驻         |    | Web Server    | |
|  | - AP 限时          |    | NVS config    | |
|  +---------+---------+    +---------------+ |
|            |                                |
|  +---------v--------------------------------+|
|  | 主业务 Monitor                           ||
|  | - HTTP Client                            ||
|  | - 状态机                                 ||
|  | - LED Controller                         ||
|  +-------------------+----------------------++
|                      |
+----------------------|----------------------+
                       |
                       | LAN / WAN HTTP
                       v
+---------------------------------------------+
|              Linux 服务器                    |
|  Monitor Daemon                              |
|  GET /status                                 |
|  Port: 5005                                  |
+---------------------------------------------+
```

## 5. 硬件设计

### 5.1 推荐硬件组成

| 模块 | 推荐方案 | 说明 |
| --- | --- | --- |
| 主控 | ESP32 / ESP32-C3 / ESP32-S3 | 单芯片实现，负责网络、业务逻辑、LED 和按键 |
| WiFi | ESP32 内置 WiFi | 支持 STA+SoftAP 共存 |
| BLE | ESP32 内置 BLE | 可选配网或维护通道，第一版可暂不启用 |
| LED | RGB LED 或三色独立 LED | 需要支持红、黄、绿和关闭 |
| LED 驱动 | GPIO 直驱 / 三极管 / MOSFET / PWM | 按 LED 电流选择 |
| 按键 | Boot/Config 按键 | 长按 5 秒清配置并重启 |
| 存储 | NVS / Flash | 保存 WiFi、服务器地址、配置版本 |
| 电源 | USB 或电池 | 电池方案需要启用 WiFi 省电 |

### 5.2 引脚建议

| 信号 | 类型 | 说明 |
| --- | --- | --- |
| LED_R | 输出 | 红灯通道 |
| LED_G | 输出 | 绿灯通道 |
| LED_Y 或 LED_B | 输出 | 黄灯通道；若使用 RGB，可由红绿混色 |
| BTN_CONFIG | 输入 | 上拉输入，低电平触发 |
| STATUS_DBG | 输出，可选 | 调试用状态脚 |

### 5.3 LED 驱动约束

1. LED 必须支持完全关闭，不能只做低亮度。
2. 若使用 PWM，静默省电模式下应停止 PWM 或占空比设置为 0。
3. ERROR 闪烁建议周期为 500 ms 亮、500 ms 灭。
4. INIT 阶段建议红灯慢闪，表示状态未确定。

## 6. 固件模块设计

### 6.1 模块拆分

| 模块 | 职责 | 主要输入 | 主要输出 |
| --- | --- | --- | --- |
| BootMgr | 启动初始化、配置读取、模块拉起 | Flash 配置、复位原因 | 初始运行模式 |
| NetMgr | 管理 STA、SoftAP、DNS、网络事件 | WiFi 配置、AP timer | 网络连接状态 |
| BleProvisioning | 可选 BLE 配网和维护通道 | BLE GATT 请求 | 新配置、设备状态 |
| ConfigService | 提供 Web 配置页面和 API | HTTP 请求 | 新配置、重启指令 |
| MonitorClient | 轮询服务器 `/status` | server host、poll interval | 原始状态数据 |
| StateMachine | 转换设备状态和 LED 状态 | 服务器状态、超时事件 | 逻辑状态、告警 |
| PowerManager | 管理 AP 超时、LED 熄灭、轮询降频 | timer、状态变化 | 省电动作 |
| LedController | 控制红黄绿灯和闪烁 | LED 命令 | GPIO/PWM 输出 |
| ButtonManager | 检测长按复位 | 按键电平 | reset/config 事件 |
| Storage | 配置读写和清除 | NVS API | 结构化配置 |

### 6.2 固件任务建议

| 任务 | 周期/触发 | 优先级建议 | 说明 |
| --- | --- | --- | --- |
| network_task | WiFi 事件触发 | 高 | 连接、重连、AP 关闭 |
| monitor_task | 轮询周期触发 | 中 | HTTP GET `/status` |
| led_task | 状态变化或闪烁 tick | 中 | 避免业务任务直接操作 GPIO |
| button_task | 20-50 ms 扫描 | 中 | 去抖和长按检测 |
| timer_task | 软件定时器回调 | 中 | AP 超时、idle 超时 |

## 7. 配置数据设计

### 7.1 NVS 配置结构

```c
typedef struct {
    uint32_t magic;
    uint16_t version;
    char wifi_ssid[33];
    char wifi_password[65];
    char server_host[64];
    uint16_t server_port;
    uint16_t poll_interval_ms;
    uint16_t stale_timeout_sec;
    uint16_t idle_led_timeout_sec;
    uint8_t ap_enabled_on_boot;
    uint32_t checksum;
} codex_monitor_config_t;
```

### 7.2 默认配置

| 字段 | 默认值 | 说明 |
| --- | --- | --- |
| server_port | 5005 | Monitor Daemon 默认端口 |
| poll_interval_ms | 2000 | 正常轮询周期 |
| stale_timeout_sec | 600 | 10 分钟无更新视为陈旧 |
| idle_led_timeout_sec | 600 | 10 分钟 IDLE 后熄灯 |
| ap_enabled_on_boot | 1 | 首次启动开启 AP |

### 7.3 配置有效性校验

1. `magic` 和 `version` 必须匹配。
2. `wifi_ssid` 非空。
3. `server_host` 支持 IPv4、域名或局域网主机名。
4. `server_port` 范围为 1-65535。
5. `poll_interval_ms` 建议限制在 500-30000。
6. 校验失败时进入配置模式，并显示 INIT/ERROR LED。

## 8. 生命周期设计

### 8.1 启动流程

```text
上电 / 复位
  |
  v
初始化 GPIO、NVS、Timer、WiFi
  |
  v
读取配置
  |
  +-- 配置无效 --> 开启 SoftAP + Web Server --> 等待用户配置
  |
  +-- 配置有效 --> 启动 STA 连接
                    |
                    +-- 同时开启 SoftAP 10 分钟配置窗口
                    |
                    +-- 启动 MonitorClient
                    |
                    +-- 进入 RUNNING
```

### 8.2 SoftAP 关闭策略

| 事件 | 行为 |
| --- | --- |
| 上电 | 开启 SoftAP，启动 10 分钟倒计时 |
| 10 分钟无配置保存 | 关闭 SoftAP 和 Web Server |
| 用户保存配置 | 立即保存 NVS，优先重启设备 |
| 用户访问页面但未保存 | 不永久延长窗口；最多允许一次延长 |
| 长按按键 5 秒 | 清除配置并重启，重新开启 SoftAP |

推荐参数：

```c
#define CONFIG_AP_TIMEOUT_SEC          600
#define CONFIG_BUTTON_HOLD_SEC         5
#define CONFIG_AP_SSID                 "Codex-Monitor-Config"
#define CONFIG_AP_MAX_EXTENSION_SEC    600
```

### 8.3 运行态省电流程

```text
收到服务器状态
  |
  +-- lights.green / lights.red / lights.yellow 任一为 true
  |     |
  |     +-- 按 lights 同时点亮对应 LED
  |     +-- 清除 idle timer
  |     +-- 使用正常轮询周期
  |
  +-- 三灯全灭
        |
        +-- 启动 / 继续 idle timer
        |
        +-- idle timer >= 600 秒
              |
              +-- LED 全部关闭
              +-- 进入 SILENT_IDLE
              +-- 可降低轮询频率
```

### 8.4 唤醒条件

| 条件 | 动作 |
| --- | --- |
| `lights.green=true` | 绿灯常亮，退出静默 |
| `lights.red=true` | 红灯常亮或闪烁，退出静默 |
| `lights.yellow=true` | 黄灯常亮，退出静默 |
| 用户短按按键 | 可选：短暂显示当前状态 5 秒 |
| WiFi 断开 | 红灯闪烁，退出静默 |

## 9. 状态机设计

### 9.1 设备运行状态

| 设备状态 | 说明 | LED |
| --- | --- | --- |
| BOOT | 固件启动中 | 红灯慢闪 |
| CONFIG_PORTAL | 配置门户开启 | 黄灯慢闪或红黄交替 |
| CONNECTING | 正在连接 WiFi 或服务器 | 黄灯慢闪 |
| RUNNING_ACTIVE | 至少一个打开 session 运行中 | 绿灯常亮 |
| RUNNING_TERMINAL | 至少一个打开 session 已完成 | 黄灯常亮，可与绿/红同时亮 |
| RUNNING_ERROR | 至少一个打开 session 停止或异常 | 红灯常亮或闪烁，可与绿/黄同时亮 |
| RUNNING_IDLE | 没有打开 session 或三灯全灭 | 全灭，进入 idle 计时 |
| SILENT_IDLE | 空闲超时省电 | 全灭 |
| ERROR_NET | WiFi 或 HTTP 异常 | 红灯快闪 |
| ERROR_STALE | 数据陈旧 | 红灯双闪或黄灯闪烁 |
| RESET_PENDING | 按键长按计时中 | 保持当前 LED，可选闪烁提示 |

### 9.2 状态转换表

| 当前状态 | 事件 | 下一个状态 | 动作 |
| --- | --- | --- | --- |
| BOOT | 配置无效 | CONFIG_PORTAL | 开启 AP 和 Web Server |
| BOOT | 配置有效 | CONNECTING | 连接 STA |
| CONFIG_PORTAL | 配置保存 | BOOT | 写 NVS 后重启 |
| CONFIG_PORTAL | AP 超时且有有效配置 | CONNECTING | 关闭 AP，继续 STA |
| CONNECTING | STA 已连接且 HTTP 成功 | 根据服务器状态 | 更新 LED |
| CONNECTING | 连接失败超限 | ERROR_NET | 红灯快闪，继续重试 |
| RUNNING_IDLE | idle 超时 | SILENT_IDLE | 关闭 LED |
| SILENT_IDLE | `lights` 任一为 true | RUNNING_ACTIVE / RUNNING_TERMINAL / RUNNING_ERROR | 按 `lights` 点亮 |
| 任意 | 长按 5 秒 | BOOT | 清 NVS 并重启 |
| 任意 | HTTP 连续失败 | ERROR_NET | 红灯快闪 |
| 任意 | 状态时间戳陈旧 | ERROR_STALE 或 SILENT_IDLE | 按策略处理 |

### 9.3 LED 映射

| Codex session 聚合状态 | LED 行为 | 省电策略 |
| --- | --- | --- |
| 任一打开 session 运行中 | 绿灯常亮 | 不省电，重置 idle timer |
| 任一打开 session 停止/异常 | 红灯常亮或闪烁 | 不省电，重置 idle timer |
| 任一打开 session 已完成 | 黄灯常亮 | 不省电，重置 idle timer |
| 无打开 session | 全灭 | 连续 10 分钟无活动后保持静默 |
| INIT / UNKNOWN | 黄灯慢闪 | 等待下一次有效状态 |
| STALE | 黄灯闪烁或熄灭 | 若长期陈旧，降低轮询频率 |

## 10. 配置门户设计

### 10.1 页面要求

配置门户运行在 SoftAP 下，默认地址建议为 `http://192.168.4.1/`。

页面必须包含：

1. 剩余配置时间倒计时。
2. WiFi SSID 输入或扫描列表。
3. WiFi 密码输入。
4. 服务器地址输入。
5. 服务器端口输入，默认 5005。
6. 测试连接按钮。
7. 保存并重启按钮。
8. 当前设备状态和 STA 连接状态。

倒计时示例：

```html
<div class="warning">
  配置热点将在 <span id="timer">10:00</span> 后关闭。
</div>
```

### 10.2 Web API

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/` | 配置页面 |
| GET | `/api/status` | 当前设备状态、倒计时、WiFi 状态 |
| GET | `/api/config` | 返回非敏感配置 |
| POST | `/api/config` | 保存 WiFi 和服务器配置 |
| POST | `/api/test` | 测试服务器连接 |
| POST | `/api/reboot` | 重启设备 |

`GET /api/status` 响应示例：

```json
{
  "device_state": "CONFIG_PORTAL",
  "ap_remaining_sec": 572,
  "sta_connected": false,
  "server_reachable": false,
  "firmware_version": "1.0.0"
}
```

`POST /api/config` 请求示例：

```json
{
  "wifi_ssid": "Home-WiFi",
  "wifi_password": "password",
  "server_host": "192.168.1.20",
  "server_port": 5005
}
```

### 10.3 配置安全

1. 配置页面不回显 WiFi 密码。
2. SoftAP 建议设置 WPA2 密码，默认密码印在外壳或说明书中。
3. 配置 API 只在 SoftAP 窗口开放。
4. 保存配置后关闭 SoftAP 或重启设备。
5. 如设备部署在不可信环境，增加一次性配置 token。

## 11. 服务器交互协议

### 11.1 状态端点

设备通过 HTTP GET 获取状态：

```text
GET http://<server_host>:5005/status
```

推荐响应：

```json
{
  "version": 1,
  "state": 1,
  "state_name": "WORKING",
  "updated_at": 1700000000,
  "timestamp": 1700000000,
  "task_id": "019e8ca4-93b4-7bf3-a3b5-2b7fdaf5b58c",
  "message": "open_sessions=3 green=1 red=1 yellow=1",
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

兼容最小响应：

```json
{
  "state": 1,
  "timestamp": 1700000000
}
```

### 11.2 字段说明

| 字段 | 必填 | 说明 |
| --- | --- | --- |
| version | 否 | 协议版本，推荐固定为 1 |
| state | 是 | 兼容旧固件的单状态摘要；新固件优先读取 `lights` |
| state_name | 否 | 兼容旧固件的人类可读状态 |
| updated_at | 推荐 | Unix 秒级时间戳 |
| timestamp | 兼容 | 旧字段，含义同 `updated_at` |
| task_id | 否 | 当前或最近一次任务 ID |
| message | 否 | 调试信息 |
| stale_after | 否 | 服务端建议的陈旧阈值 |
| lights | 推荐 | 多灯状态，包含 `green`、`red`、`yellow` 三个布尔值 |
| sessions | 推荐 | 当前打开的 Codex session 明细 |
| session_count | 推荐 | 当前打开的 Codex session 数量 |

`lights` 语义：

| 字段 | 含义 |
| --- | --- |
| `lights.green=true` | 至少一个打开 session 正在运行 |
| `lights.red=true` | 至少一个打开 session 停止或异常 |
| `lights.yellow=true` | 至少一个打开 session 已完成 |

三种灯色互不冲突，允许同时为 `true`。

### 11.3 设备端解析规则

1. 优先读取 `updated_at`，没有则读取 `timestamp`。
2. 若存在 `lights`，按 `lights` 同时控制红、黄、绿三路 LED。
3. 若不存在 `lights`，退化为读取 `state` 兼容旧协议。
4. `state` 不在合法范围内时视为 ERROR。
5. HTTP 200 且 JSON 合法才算成功。
6. 连续 HTTP 失败达到阈值后进入 ERROR_NET。
7. 当前时间与状态时间戳差值超过 600 秒时视为陈旧数据。
8. 如果设备无法获得 NTP 时间，则使用“本地最后成功接收时间”判断 idle 超时，不使用绝对时间判断陈旧。

### 11.4 轮询策略

| 场景 | 轮询周期 |
| --- | --- |
| 任一 `lights` 为 true | 1000-2000 ms |
| 三灯全灭 / IDLE | 3000-5000 ms |
| SILENT_IDLE | 10000-30000 ms |
| ERROR_NET | 指数退避，最大 30000 ms |
| CONFIG_PORTAL | 业务轮询可继续，建议 5000 ms |

## 12. Monitor Daemon 设计

### 12.1 职责

Monitor Daemon 运行在远程 Linux 服务器上，负责把 Codex 的实际状态转换成设备可读取的 HTTP JSON。

主要职责：

1. 采集 Codex 任务状态。
2. 识别当前机器正在打开的多个 Codex session。
3. 将多个 session 聚合为红、黄、绿三路独立灯态。
4. 维护最近状态、更新时间和兼容单状态摘要。
5. 暴露 `/status` 给监控设备和测试客户端。
6. 记录状态变化日志。
7. 在无法判断 Codex 状态时返回 ERROR 或 IDLE，避免长期卡在 WORKING。

### 12.2 推荐实现

| 组件 | 推荐 |
| --- | --- |
| 语言 | Python 3 |
| HTTP 服务 | Python 标准库 `ThreadingHTTPServer` |
| 监听地址 | `0.0.0.0` 或局域网 IP |
| 端口 | 5005 |
| 进程管理 | systemd |
| 日志 | journald + 文件日志 |
| 运行模式 | 默认读取状态文件；开启 `--process-detect` 后自动检测当前 Codex session |

### 12.3 服务端状态来源

服务端支持两类状态来源：

| 来源 | 说明 |
| --- | --- |
| 自动检测 | 扫描 `/proc/<pid>/environ`，读取 `CODEX_THREAD_ID`，再匹配 `~/.codex/sessions/**/*.jsonl` 推导 session 状态 |
| 状态文件 | wrapper 或外部脚本通过 CLI/HTTP 写入 JSON 状态文件，适合无法读取 `/proc` 或需要显式控制的环境 |
| HTTP 写入 | 外部系统 POST `/event` 或 `/state` 更新状态；可配置 `X-Codex-Monitor-Token` |

推荐优先级：

1. 本机运行 Codex 且 daemon 可读取 `/proc` 时，启用 `--process-detect`。
2. 需要跨用户、容器或远程写入时，使用 wrapper、CLI 或 HTTP 写状态文件。
3. 固件和测试客户端统一读取 `/status`，不关心状态来源。

### 12.4 多 session 自动检测机制

自动检测只统计“当前打开”的 Codex session，不把历史 JSONL 文件当作当前状态。核心流程如下：

```text
扫描 /proc/*
  |
  +-- 读取 /proc/<pid>/environ
  |
  +-- 提取 CODEX_THREAD_ID
  |
  +-- 按 thread_id 去重，避免一个 session 多进程重复计数
  |
  +-- 在 ~/.codex/sessions/**/*.jsonl 中查找匹配文件
  |
  +-- 解析 JSONL 最新事件，推导每个 session 状态
  |
  +-- 聚合 lights.green / lights.red / lights.yellow
  |
  +-- 返回 /status
```

进程筛选规则：

1. 优先以 `CODEX_THREAD_ID` 为准，只有带该环境变量的进程才计入当前打开 session。
2. 如果多个进程带有同一个 `CODEX_THREAD_ID`，按一个 session 计数。
3. daemon 自身、测试进程和不带 `CODEX_THREAD_ID` 的 codex-like 进程不参与聚合。
4. 如果进程存在但找不到 JSONL 文件，保守视为 `running`，并在 session 明细里标记 `session_file=""`。

JSONL 事件推导规则：

| JSONL payload type | session 状态 | 灯态 |
| --- | --- | --- |
| `task_started` | `running` | 绿灯 |
| `user_message` | `running` | 绿灯 |
| `function_call` | `running` | 绿灯 |
| `function_call_output` | `running` | 绿灯 |
| `agent_message` | `running` | 绿灯 |
| `task_complete` | `completed` | 黄灯 |
| `turn_aborted` | `stopped` | 红灯 |
| `error` / `turn_failed` / `task_failed` | `error` | 红灯 |

事件按文件顺序处理，后出现的活动事件可以覆盖之前的终止事件。例如一个 session 先 `task_complete`，随后出现新的 `user_message`，应重新视为 `running`。

聚合规则：

| 条件 | `/status.lights` |
| --- | --- |
| 任一 session 为 `running` | `green=true` |
| 任一 session 为 `completed` | `yellow=true` |
| 任一 session 为 `stopped` 或 `error` | `red=true` |
| 无打开 session | 三灯均为 `false` |

红、黄、绿互相独立，可以同时为 `true`。`state` 和 `state_name` 只作为旧固件摘要，聚合优先级为红灯、绿灯、黄灯、IDLE；新固件必须优先使用 `lights`。

### 12.5 Daemon `/status` 示例逻辑

```python
import json
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

status = {
    "version": 1,
    "state": 0,
    "state_name": "IDLE",
    "updated_at": int(time.time()),
    "timestamp": int(time.time()),
    "task_id": "",
    "message": "init",
    "stale_after": 600,
    "lights": {"green": False, "red": False, "yellow": False},
    "sessions": [],
    "session_count": 0,
}

class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != "/status":
            self.send_response(404)
            self.end_headers()
            return
        body = json.dumps(status).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

ThreadingHTTPServer(("0.0.0.0", 5005), Handler).serve_forever()
```

实际实现中，`/status` 在 `--process-detect` 开启时每次请求实时调用自动检测；未开启时读取状态文件缓存。

## 13. 时间同步设计

### 13.1 首选方案

设备 STA 连接成功后通过 NTP 同步时间。同步成功前，设备仍可以运行，但陈旧数据判断降级为本地计时。

### 13.2 降级方案

无 RTC 或 NTP 不可用时：

1. 每次收到有效 HTTP 状态，记录 `last_success_millis`。
2. 每次状态变化，记录 `last_state_change_millis`。
3. IDLE 省电只依赖本地 monotonic timer。
4. 不用服务器 `updated_at` 做绝对时间差判断。

### 13.3 时钟异常处理

| 异常 | 行为 |
| --- | --- |
| NTP 未同步 | 使用本地计时 |
| 服务器时间比设备时间大很多 | 忽略陈旧判断，记录告警 |
| 服务器时间比设备时间小超过阈值 | 视为可能陈旧，进入保守策略 |
| 时间戳缺失 | 使用收到状态的本地时间 |

## 14. 错误处理策略

| 错误 | 检测方式 | LED | 恢复 |
| --- | --- | --- | --- |
| WiFi 连接失败 | STA disconnect 超时 | 红灯快闪 | 自动重连 |
| DNS 失败 | HTTP client 错误 | 红灯快闪 | 重试和退避 |
| 服务器不可达 | TCP/HTTP 超时 | 红灯快闪 | 重试和退避 |
| JSON 非法 | 解析失败 | 红灯快闪 | 下一次轮询恢复 |
| 状态陈旧 | timestamp 超过阈值 | 黄灯闪烁或熄灭 | 新状态到达后恢复 |
| NVS 损坏 | checksum 失败 | 配置模式 LED | 重新配置 |
| 按键误触 | 短按不足 5 秒 | 无动作 | 自动忽略 |

## 15. 低功耗策略

### 15.1 功耗动作分级

| 等级 | 动作 | 触发条件 |
| --- | --- | --- |
| L0 正常 | STA 在线、LED 按状态显示 | 任一 `lights` 为 true 或 ERROR |
| L1 轻省电 | 关闭 SoftAP 和 Web Server | AP 10 分钟超时 |
| L2 静默 | LED 全灭，STA 保持，轮询降频 | IDLE 10 分钟无活动 |
| L3 深度省电，可选 | light sleep / modem sleep | 电池供电版本 |

### 15.2 不建议关闭的能力

1. 不建议在普通静默模式关闭 STA，否则无法及时唤醒显示 WORKING。
2. 不建议用 deep sleep 作为默认策略，除非服务器端支持主动唤醒或用户接受延迟。
3. 不建议长期保持 SoftAP，因为 AP 模式功耗高且暴露配置入口。

### 15.3 省电参数

```c
#define AP_WINDOW_SEC              600
#define IDLE_LED_OFF_SEC           600
#define HTTP_TIMEOUT_MS            3000
#define POLL_ACTIVE_MS             2000
#define POLL_IDLE_MS               5000
#define POLL_SILENT_IDLE_MS        15000
#define HTTP_FAIL_ERROR_COUNT      3
```

## 16. 物理按键设计

### 16.1 按键行为

| 操作 | 行为 |
| --- | --- |
| 短按 < 1 秒 | 可选：显示当前状态 5 秒 |
| 长按 >= 5 秒 | 清除配置并重启 |
| 上电时按住 >= 5 秒 | 强制进入配置模式 |

### 16.2 去抖和确认

1. 扫描周期 20-50 ms。
2. 稳定低电平超过 50 ms 才认为按下。
3. 长按达到 5 秒后立即触发，不等待释放。
4. 清配置前可以用红黄绿快速闪烁 3 次作为反馈。

## 17. 固件实现建议

### 17.1 ESP-IDF 组件

| 功能 | 组件 |
| --- | --- |
| WiFi STA/AP | `esp_wifi` |
| HTTP Client | `esp_http_client` |
| HTTP Server | `esp_http_server` |
| Timer | `esp_timer` 或 FreeRTOS Timer |
| NVS | `nvs_flash` |
| JSON | `cJSON` |
| GPIO/PWM | `gpio` / `ledc` |
| NTP | `esp_sntp` |

### 17.2 Arduino 组件

| 功能 | 库 |
| --- | --- |
| WiFi | `WiFi.h` |
| Web Server | `WebServer.h` 或 `ESPAsyncWebServer` |
| HTTP Client | `HTTPClient.h` |
| JSON | `ArduinoJson` |
| NVS | `Preferences` |
| Timer | `millis()` / Ticker |

### 17.3 ESP32 BLE 扩展设计

ESP32 自带 BLE，可作为 SoftAP 配网之外的可选维护通道。第一版建议优先实现 SoftAP 配置，因为浏览器配置不依赖专用 App；BLE 可在后续版本中加入。

BLE 推荐用途：

| 用途 | 说明 |
| --- | --- |
| BLE 配网 | 手机 App 写入 WiFi SSID、密码、服务器地址 |
| 状态查询 | 手机读取当前 LED 状态、网络状态、服务器状态 |
| 参数调整 | 修改轮询周期、idle 熄灯时间、AP 窗口时间 |
| 维护操作 | 触发重启、清配置、临时开启 SoftAP |

建议 GATT 服务：

| Characteristic | 方向 | 内容 |
| --- | --- | --- |
| `wifi_config` | Write | WiFi SSID 和密码 |
| `server_config` | Write | server host、port |
| `device_status` | Read / Notify | 当前设备状态 |
| `control` | Write | reboot、clear_config、start_ap |

BLE 与 WiFi 并发注意事项：

1. ESP32 支持 WiFi 和 BLE 共存，但会增加功耗。
2. 默认运行态不必长期广播 BLE。
3. BLE 广播建议只在配置窗口或按键触发后开启。
4. 使用 BLE 写配置后，应保存 NVS 并重启或重连 STA。
5. 若使用 ESP32-C3/S3，需要确认所选 SDK、芯片和板卡对 BLE 的支持细节。

## 18. 用户流程

### 18.1 首次上电

1. 设备启动，红灯慢闪。
2. 设备发出 `Codex-Monitor-Config` 热点。
3. 用户连接热点并打开 `http://192.168.4.1/`。
4. 页面显示配置倒计时。
5. 用户填写 WiFi、服务器地址和端口。
6. 用户点击测试连接。
7. 用户保存配置，设备写入 NVS 并重启。
8. 设备连接 WiFi，开始显示 Codex 状态。

### 18.2 日常运行

1. 没有打开的 Codex session 时，设备三灯全灭。
2. 任一打开 session 正在运行时，设备绿灯常亮。
3. 任一打开 session 已完成时，设备黄灯常亮。
4. 任一打开 session 停止或异常时，设备红灯常亮或闪烁。
5. 多个 session 状态不同步时，红、黄、绿可同时亮。
6. 连续 10 分钟无打开 session 或无活动后，设备保持静默省电。

### 18.3 重新配置

1. 用户长按 Boot/Config 键 5 秒。
2. 设备清除 Flash 配置。
3. 设备自动重启。
4. 设备重新开启 10 分钟配置热点。

## 19. 开发实施清单

### 19.1 固件

| 序号 | 任务 | 验收标准 |
| --- | --- | --- |
| F1 | 搭建工程和 GPIO 初始化 | 红黄绿 LED 可独立控制 |
| F2 | 实现 NVS 配置读写 | 配置断电后不丢失 |
| F3 | 实现 SoftAP 和配置 Web | 手机可访问配置页 |
| F4 | 实现 AP 10 分钟关闭 | 超时后热点不可见 |
| F5 | 实现 STA 连接和重连 | WiFi 断开后可恢复 |
| F6 | 实现 HTTP 状态轮询 | 可解析 `/status` JSON |
| F7 | 实现状态机 | 状态变化正确映射 LED |
| F8 | 实现 IDLE 10 分钟熄灯 | LED 熄灭但轮询继续 |
| F9 | 实现按键长按复位 | 长按 5 秒后重新配网 |
| F10 | 实现错误处理和退避 | 服务器断开时红灯闪烁 |

### 19.2 服务器

| 序号 | 任务 | 验收标准 |
| --- | --- | --- |
| S1 | 实现标准库 `ThreadingHTTPServer` `/status` | 浏览器访问返回 JSON，无第三方 Web 框架依赖 |
| S2 | 实现状态缓存和手动写入 | 状态、时间戳、token 校验正确 |
| S3 | 实现 `/proc` 中 `CODEX_THREAD_ID` 读取 | 当前打开 session 可识别 |
| S4 | 实现 Codex JSONL 匹配和事件解析 | running、completed、stopped、error 可推导 |
| S5 | 实现多 session 去重和 `lights` 聚合 | session_count 准确，三灯可同时为 true |
| S6 | 增加测试客户端 | 可打印 state、lights、session_count 和 session 明细 |
| S7 | 增加日志 | 状态变化有记录 |
| S8 | systemd 部署 | 重启服务器后 daemon 自动启动 |

### 19.3 联调

| 序号 | 场景 | 预期 |
| --- | --- | --- |
| T1 | 首次上电 | AP 出现，页面可配置 |
| T2 | 保存配置 | 设备重启并连接 STA |
| T3 | 任一 session 运行中 | 绿灯亮 |
| T4 | 任一 session 已完成 | 黄灯亮 |
| T5 | 任一 session 停止或异常 | 红灯亮 |
| T6 | 同时存在运行、完成、停止 session | 绿、黄、红同时亮 |
| T7 | 无打开 session 10 分钟 | LED 保持熄灭 |
| T8 | 服务器断开 | 红灯闪烁 |
| T9 | 长按复位 | 配置清除，AP 重新出现 |

## 20. 验收标准

系统进入可发布状态需要满足：

1. SoftAP 配置窗口默认 10 分钟后关闭。
2. Web Server 随 SoftAP 关闭，不再占用配置入口。
3. 设备连接 STA 后能稳定轮询服务器。
4. `lights.green`、`lights.red`、`lights.yellow` 的 LED 映射正确。
5. 多个灯色可同时亮，互不覆盖。
6. 多个 Codex 进程属于同一个 `CODEX_THREAD_ID` 时只计为一个 session。
7. 无打开 session 持续 10 分钟后 LED 保持熄灭。
8. 服务器状态时间戳陈旧时不会继续显示错误的正常状态。
9. 长按按键 5 秒可以清除配置并重新进入配置窗口。
10. WiFi 或服务器异常时有明确 LED 提示，并能自动恢复。
11. 断电重启后配置不丢失。

## 21. 风险和待确认事项

| 风险 | 影响 | 建议 |
| --- | --- | --- |
| ESP32 型号差异 | BLE、GPIO、PWM、功耗能力不同 | 编码前确认具体板卡型号和可用引脚 |
| `/proc/<pid>/environ` 权限不足 | daemon 无法读取 `CODEX_THREAD_ID`，漏判打开 session | daemon 与 Codex 使用同一用户运行，或改用 wrapper/HTTP 写入 |
| 容器或命名空间隔离 | 只能看到同 namespace 内的 Codex 进程 | 把 daemon 部署在 Codex 进程同一宿主和 namespace |
| Codex JSONL schema 变化 | 事件解析失效，状态误判 | 解析器保留未知事件，增加测试样本并支持配置映射 |
| 一个 session 多进程 | session_count 偏大 | 按 `CODEX_THREAD_ID` 去重 |
| Codex 状态来源不稳定 | 服务器状态误判 | 优先使用 `CODEX_THREAD_ID` + JSONL，必要时用 wrapper 显式写状态 |
| 无 NTP/RTC | 陈旧判断不准确 | 使用本地 monotonic timer 降级 |
| WiFi 断线频繁 | LED 长期异常闪烁 | 增加重连退避和错误阈值 |
| AP 无密码 | 配置泄漏 | 默认使用 WPA2 密码 |
| 电池容量不足 | 续航不达标 | 开启 modem sleep，降低静默轮询频率 |

## 22. 推荐第一版 MVP 范围

第一版建议只实现必要闭环：

1. 使用 ESP32 WiFi+BLE 单芯片。
2. SoftAP + Web 配置。
3. NVS 保存 WiFi 和服务器地址。
4. HTTP GET `/status`。
5. Linux daemon 支持 `--process-detect` 自动识别当前 Codex session。
6. `/status` 返回 `lights`、`sessions` 和 `session_count`。
7. 简易测试客户端可验证当前机器状态。
8. 红、黄、绿三路 LED 可独立且同时点亮。
9. AP 10 分钟超时关闭。
10. IDLE 10 分钟后 LED 熄灭。
11. 长按 5 秒清配置。

第二阶段功能：

1. BLE 配网和 BLE 状态查询。
2. 深度睡眠。
3. 复杂认证。
4. OTA。
5. 多服务器冗余。

## 23. 附录：最小协议测试数据

IDLE：

```json
{
  "state": 0,
  "timestamp": 1700000000,
  "lights": {
    "green": false,
    "red": false,
    "yellow": false
  },
  "sessions": [],
  "session_count": 0
}
```

WORKING / 有运行中 session：

```json
{
  "state": 1,
  "timestamp": 1700000100,
  "lights": {
    "green": true,
    "red": false,
    "yellow": false
  }
}
```

COMPLETED / 有已完成 session：

```json
{
  "state": 2,
  "timestamp": 1700000200,
  "lights": {
    "green": false,
    "red": false,
    "yellow": true
  }
}
```

ERROR / 有停止或异常 session：

```json
{
  "state": 3,
  "timestamp": 1700000300,
  "lights": {
    "green": false,
    "red": true,
    "yellow": false
  }
}
```

混合状态 / 同时存在运行、完成、停止 session：

```json
{
  "state": 3,
  "state_name": "ERROR",
  "timestamp": 1700000400,
  "message": "open_sessions=3 green=1 red=1 yellow=1",
  "lights": {
    "green": true,
    "red": true,
    "yellow": true
  },
  "sessions": [
    {"thread_id": "thread-running", "state": "running"},
    {"thread_id": "thread-completed", "state": "completed"},
    {"thread_id": "thread-stopped", "state": "stopped"}
  ],
  "session_count": 3
}
```
