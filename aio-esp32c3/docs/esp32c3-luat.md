# 合宙 esp32c3-core 核心板

- https://wiki.luatos.com/chips/esp32c3/board.html#id10
- https://wiki.luatos.com/chips/esp32c3/hardware.html
- https://cdn.openluat-luatcommunity.openluat.com/attachment/20220609213416069_CORE-ESP32-A12.pdf
- https://gitee.com/miuser00/LuatOS_Esp32c3

## 产品描述

- CORE ESP32 核心板是基于乐鑫 ESP32-C3 进行设计的一款核心板，尺寸仅有 21mm\*51mm，板边采用邮票孔设计，方便开发者在不同场景下的使用。核心板支持 UART、GPIO、SPI、I2C、ADC、PWM 等接口，可根据实际需要选择。

## 硬件资源

- 尺寸长宽 21mm x 51mm
- 1 路 SPI FLASH，板载 4MB，支持最高 16MB
- 2 路 UART 接口，UART0~UART1,其中下载口为 UART0
- 5 路 12 比特 ADC，最高采样率 100KSPS
- 1 路低速 SPI 接口，支持主模式
- 1 路 IIC 控制器
- 4 路 PWM 接口,可使用任意 GPIO
- GPIO 外部管脚 15 路，可复用
- 2 路贴片 LED 指示灯
- 1 路复位按键+1 路 BOOT 按键
- 1 路 USB 转 TTL 下载调试口
- 2.4G PCB 板载天线

## 管脚定义

- 任意 GPIO 均可作为 PWM 脚, 编号与 GPIO 一致, 但同时只能开启 4 路 PWM,务必注意

| 编号 | 名称 | 复位后默认功能 | 复用功能 | 电源域 | 上下拉能力 |
| :- | :- | :- | :- | :- | :- |
| 32 | GND | 接地 | | | |
| 31 | 5V | 5V 电源接口，与 USB 的 VBUS 相连 | | | |
| 30 | BOOT | GPIO09,输入 | BOOTMODE | VDD3P3_CPU | UP/DOWN |
| 29 | IO08 | GPIO08,输入,输出,高阻 | | VDD3P3_CPU | UP/DOWN |
| 28 | IO04 | GPIO04,输入,输出,高阻 | I2C_SDA/ADC_4 | VDD3P3_RTC | UP/DOWN |
| 27 | IO05 | GPIO05,输入,输出,高阻 | I2C_SCL/ADC_5 | VDD3P3_RTC | UP/DOWN |
| 26 | 3.3V | 芯片电源，3.3V | | | |
| 25 | GND | 接地 | | | |
| 24 | PB_11 | GPIO11,输入,输出,高阻 | VDD_SPI | VDD3P3_CPU | UP/DOWN |
| 23 | IO07 | GPIO07,输入,输出,高阻 | SPI2_CS | VDD3P3_CPU | UP/DOWN |
| 22 | IO06 | GPIO06,输入,输出,高阻 | | VDD3P3_CPU | UP/DOWN |
| 21 | IO10 | GPIO10,输入,输出,高阻 | SPI2_MISO | VDD3P3_CPU | UP/DOWN |
| 20 | IO03 | GPIO03,输入,输出,高阻 | SPI2_MOSI/ADC_3 | VDD3P3_RTC | UP/DOWN |
| 19 | IO02 | GPIO02,输入,输出,高阻 | SPI2_CK/ADC_2 | VDD3P3_CPU | UP/DOWN |
| 18 | 3.3V | 芯片电源，3.3V | | | |
| 17 | GND | 接地 | | | |
| 16 | 5V | 5V 电源接口,与 USB 的 VBUS 相连 | | | |
| 15 | PWB | 芯片 3.3V 供电控制,高电平有效,可悬空 | | | |
| 14 | GND | 接地 | | | |
| 13 | 3.3V | 芯片电源，3.3V | | | |
| 12 | RESET | 芯片复位 | | VDD3P3_RTC | |
| 11 | NC | | | | |
| 10 | IO13 | GPIO13,输入,输出,高阻 | | VDD3P3_CPU | UP/DOWN |
| 9 | U0_TX | GPIO21,输入,输出,高阻 | UART0_TX | VDD3P3_CPU | UP/DOWN |
| 8 | U0_RX | GPIO20,输入,输出,高阻 | UART0_RX | VDD3P3_CPU | UP/DOWN |
| 7 | GND | 接地 | | | |
| 6 | IO19 | GPIO19,输入,输出,高阻 | USB_D+ | VDD3P3_CPU | UP/DOWN |
| 5 | IO18 | GPIO18,输入,输出,高阻 | USB_D- | VDD3P3_CPU | UP/DOWN |
| 4 | IO12 | GPIO12,输入,输出,高阻 | SPIHD | VDD3P3_CPU | UP/DOWN |
| 3 | IO01 | GPIO1,输入,输出,高阻 | UART1_RX/ADC_1 | VDD3P3_CPU | UP/DOWN |
| 2 | IO00 | GPIO0,输入,输出,高阻 | UART1_TX/ADC_0 | VDD3P3_CPU | UP/DOWN |
| 1 | GND | 接地 | | | |

## 供电电源

- CORE-ESP32-C3 核心板支持以下 3 种方式供电：
  - Type-C 接口供电（默认,调试过程中优先推荐）
  - 5V 和 GND 排针供电
  - 3V3 和 GND 排针供电

## LED 控制

板载 2 颗 LED，配置如下

| LED 编号 | 对应 GPIO | 描述 |
| :- | :- | :- |
| D4 | IO12 | 高电平有效 |
| D5 | IO13 | 高电平有效 |

## 按键介绍

板载两颗按键，如下

| 按键编号 | 管脚功能 | 描述 |
| :- | :- | :- |
| BOOT | GPIO9 | 按下时，芯片进入下载模式（低电平有效） |
| RST | RESET | 按下时，芯片复位（低电平有效） |

## 外置 SPI FLASH 控制

| 管脚标号 | 对应 GPIO | 功能 | 上下拉能力 |
| :- | :- | :- | :- |
| SPICS0 | GPIO14 | FLASH_CS，片选 | UP/DOWN |
| SPIQ | GPIO17 | FLASH_D1，数据脚 1 | UP/DOWN |
| SPID | GPIO16 | FLASH_D0，数据脚 0 | UP/DOWN |
| SPICLK | GPIO15 | FLASH_CK，时钟 | UP/DOWN |

## 使用注意事项

- BOOT (IO09)：上电前不能下拉，否则 ESP32 会进入下载模式。
- IO08：设计时不建议外部直接下拉，因下载烧录时该管脚为低电平，会导致无法串口下载。
- IO12/13：在 QIO 模式下为 SPI 信号复用。开发板采用 2 线 SPI 的 DIO 模式，IO12/13 并未连接 Flash，使用时需配置 Flash 为 DIO 模式。
- GPIO11：默认为 SPI Flash 的 VDD 引脚，需配置后才能作为 GPIO 使用。

## GPIO11 解锁说明

- 注意：此操作修改熔丝位（efuse），仅能执行一次，不可恢复。
- ESP32C3 的 GPIO11 (VDD_SPI) 默认功能是给 Flash 供电。本开发板 Flash 的 VDD 直接接 3.3V，故可解锁用作 GPIO。步骤如下

1. 使用 pip 安装 esptool: `pip install esptool`
2. 连接开发板，在设备管理器查看端口号（如 COM20）。
3. 执行命令: `espefuse.py -p COM20 burn_efuse VDD_SPI_AS_GPIO 1`
4. 根据提示输入 `BURN` 即可。
