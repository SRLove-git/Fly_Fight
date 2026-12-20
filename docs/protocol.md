# 仿真器发送协议 · PC → TC

本文介绍仿真联调时从 PC 发给 TC264、TC267 等单片机的状态帧。反方向的决策上传与实机监看见[板端回传协议](feedback.md)。TC v1 属于项目自定义协议，未经组委会认定，尚未在实物板卡上验证。这里的坐标、姿态和速度是模型输出。需要模拟 GPS 模组的 NMEA 语句或兼容已有固件时，应先核对接收端实际格式。

在 **仿真联调 → 串口调试 → TX 发送** 配置本页格式。实机监看仅接收板端上报。

## 首次联调

1. 先在 PC 运行文末的主机测试，确认编译器可正常解析样本。把 [ff_tc.c](../firmware/tc/ff_tc.c) 和 [ff_tc.h](../firmware/tc/ff_tc.h) 加入固件工程。`test_ff_tc.c` 带独立入口，只在主机编译。
2. 按开发板原理图选空闲 UART 和接收引脚，核对 USB 转串口与开发板的逻辑电平。单向测试只接转换器 TX 到开发板 RX，并共地。联调期间禁用执行器输出。
3. 两端先用 115200 baud、8 数据位、无校验、1 停止位、无流控。发送端选择 TC v1 二进制，建议从 50 Hz 开始。每字节含起始位和停止位共 10 bit，52 字节 × 50 Hz × 10 = 26000 bit/s，约占 115200 的 23%。
4. 在接收任务中从 UART 缓冲区依次取字节，调用下方函数。每个串口保留一个独立解析器实例，跨多次读取复用。在 ISR 中只入队，避免执行校验和控制逻辑。

```c
#include "ff_tc.h"

static ff_tc_rx_t parser = {0};
static ff_tc_sample_t latest;

/* 在同一接收任务中使用 latest，跨任务时通过队列复制完整快照。 */
bool bench_rx_byte(uint8_t byte)
{
    if (!ff_tc_push(&parser, byte, &latest)) {
        return false;
    }
    /* 到这里才有完整帧，例如 latest.speed_mm_s * 0.001f 得到 m/s。 */
    return true;
}
```

`ff_tc_push` 在帧头、版本、长度、枚举范围、标志、保留字节和 CRC 均通过时更新输出。遇到损坏的候选帧会保留可能属于下一帧的尾部，自动重新同步。`parser.rejected` 只统计完整候选帧被拒绝的次数，忽略帧头前的噪声。接收任务应另用板端时钟检测数据超时。暂停、重置和断开期间应停止消费旧数据。序号可能回绕，传输中断后应重新建立基准。

## TC264 接收示例 · iLLD ASCLIN

以下示例按 Infineon [TC26xB iLLD](https://infineon.github.io/illd_release_tc2x/TC26B_index.html) 的 ASC 接口编写，尚未在目标板编译或实测。把代码接在上面的 `bench_rx_byte` 之后。例子假设 CPU0 使用静态中断向量表，ASCLIN0 的 RXA 接在 P14.1。请先按开发板原理图和 [TC26xB 引脚映射](https://github.com/Infineon/illd_release_tc2x/blob/a37c851ac3e41eaf47df807dadd58acfb93d3bd6/src/TC26B/BaseSw/iLLD/TC26B/Tricore/_PinMap/IfxAsclin_PinMap.c) 选择空闲的模块、引脚和中断优先级。已有 BSP 接管该串口时，复用其接收队列即可，避免重复初始化或安装第二套中断。

```c
#include <Asclin/Asc/IfxAsclin_Asc.h>

#define BENCH_RX_PRIO 19
#define BENCH_ER_PRIO 20

static IfxAsclin_Asc uart;
static uint8 rx_mem[256 + sizeof(Ifx_Fifo) + 8];
static uint8 tx_mem[16 + sizeof(Ifx_Fifo) + 8];

IFX_INTERRUPT(bench_rx_isr, 0, BENCH_RX_PRIO)
{
    IfxAsclin_Asc_isrReceive(&uart);
}

IFX_INTERRUPT(bench_er_isr, 0, BENCH_ER_PRIO)
{
    IfxAsclin_Asc_isrError(&uart);
}

bool bench_uart_init(void)
{
    static IfxAsclin_Asc_Pins pins = {
        .rx = &IfxAsclin0_RXA_P14_1_IN,
        .rxMode = IfxPort_InputMode_pullUp,
        .pinDriver = IfxPort_PadDriver_cmosAutomotiveSpeed1
    };
    IfxAsclin_Asc_Config cfg;
    IfxAsclin_Asc_initModuleConfig(&cfg, &MODULE_ASCLIN0);
    cfg.baudrate.baudrate = 115200;
    cfg.pins = &pins;
    cfg.interrupt.typeOfService = IfxSrc_Tos_cpu0;
    cfg.interrupt.rxPriority = BENCH_RX_PRIO;
    cfg.interrupt.erPriority = BENCH_ER_PRIO;
    cfg.rxBuffer = rx_mem;
    cfg.rxBufferSize = 256;
    cfg.txBuffer = tx_mem;  /* iLLD 会同时初始化两个软件 FIFO */
    cfg.txBufferSize = 16;
    return IfxAsclin_Asc_initModule(&uart, &cfg) == IfxAsclin_Status_noError;
}

/* 单次最多消费 64 字节，返回本次收到的完整帧数。 */
unsigned bench_uart_poll(void)
{
    uint8 bytes[64];
    Ifx_SizeT count = (Ifx_SizeT)sizeof bytes;
    unsigned frames = 0;
    (void)IfxAsclin_Asc_read(&uart, bytes, &count, TIME_NULL);
    for (Ifx_SizeT i = 0; i < count; ++i) {
        if (bench_rx_byte(bytes[i])) {
            ++frames;
            /* 如果要逐帧处理，在这里复制 latest 到应用队列。 */
        }
    }
    return frames;
}
```

板端先完成时钟、系统定时器和向量表配置。仅在 `bench_uart_init()` 成功且 CPU0 中断已使能后，在同核主循环或接收任务中每 1 至 5 ms 调用一次 `bench_uart_poll()`。示例沿用 [iLLD 初始化默认值](https://github.com/Infineon/illd_release_tc2x/blob/a37c851ac3e41eaf47df807dadd58acfb93d3bd6/src/TC26B/BaseSw/iLLD/TC26B/Tricore/Asclin/Asc/IfxAsclin_Asc.c#L351-L402) 的 8N1 和普通字节缓冲模式。观察 `uart.rxSwFifoOverflow`、`uart.errorFlags` 与 `parser.rejected`，可分别检查软件队列溢出、外设错误和协议错误。

**短读也要处理。** [ASC 读取接口](https://github.com/Infineon/illd_release_tc2x/blob/a37c851ac3e41eaf47df807dadd58acfb93d3bd6/src/TC26B/BaseSw/iLLD/TC26B/Tricore/Asclin/Asc/IfxAsclin_Asc.h#L524-L535) 仅在读满请求长度时返回 `TRUE`。传入 `TIME_NULL` 时，[底层 FIFO](https://github.com/Infineon/illd_release_tc2x/blob/a37c851ac3e41eaf47df807dadd58acfb93d3bd6/src/TC26B/BaseSw/iLLD/TC26B/Tricore/_Lib/DataHandling/Ifx_Fifo.c#L208-L256) 取出当前可用字节，无需等待凑满一帧。[驱动实现](https://github.com/Infineon/illd_release_tc2x/blob/a37c851ac3e41eaf47df807dadd58acfb93d3bd6/src/TC26B/BaseSw/iLLD/TC26B/Tricore/Asclin/Asc/IfxAsclin_Asc.c#L566-L573) 会把实际读取长度写回 `count`。例如请求 64 字节，仅读到 52 字节时返回 `FALSE`，仍须将这 52 字节全部送入解析器。

## TC v1 二进制

一帧固定 52 字节，偏移从 0 开始。多字节数值均为小端，有符号整数采用补码。量化时按表中单位四舍五入，越界或非有限值返回错误。接收端按偏移解码，避免依赖 C 结构体填充和字节对齐。

| 偏移 | 类型 | C 字段或常量 | 含义 |
| ---: | --- | --- | --- |
| 0 | u8 × 2 | `A5 5A` | 同步字节 |
| 2 | u8 | `01` | 版本 |
| 3 | u8 | `34` | 总长度，十六进制 |
| 4 | u16 | seq | 帧序号，65535 后回绕 |
| 6 | u16 | index | 已到达的最近节点，从 0 开始 |
| 8 | u32 | time_ms | 本轮仿真时间，ms |
| 12 | i32 | x_mm | 场地东向坐标，mm |
| 16 | i32 | y_mm | 场地北向坐标，mm |
| 20 | i32 | z_mm | 相对基准面高度，mm |
| 24 | u32 | distance_mm | 沿路线累计里程，mm |
| 28 | i32 | speed_mm_s | 速度，mm/s |
| 32 | i32 | yaw_rate_cdeg_s | 航向角速度，0.01 °/s |
| 36 | i32 | accel_mm_s2 | 纵向加速度，mm/s² |
| 40 | i16 | yaw_cdeg | 航向角，东为 0°，逆时针为正，0.01 ° |
| 42 | i16 | pitch_cdeg | 俯仰角，0.01 ° |
| 44 | i16 | roll_cdeg | 横滚角，0.01 ° |
| 46 | u8 | kind | 当前路段元素 |
| 47 | u8 | phase | 运动状态 |
| 48 | u8 | gps_valid | 1 定位有效，0 模拟失锁。失锁时坐标仍为仿真真值，导航代码应检查本字段 |
| 49 | u8 | `00` | 保留 |
| 50 | u16 | CRC | 对字节 0 至 49 校验，低字节先发 |

`kind` 取值为 0 起点、1 普通路段或航点、2 锥桶、3 坡道、4 颠簸路、5 草坪、6 滑翔区、7 着陆区、8 绕行、9 终点。离开元素的作用范围后，`kind` 可能恢复为 1，`index` 保持到下个节点。

`phase` 取值为 0 就绪、1 地面行驶、2 起飞、3 滑翔、4 着陆、5 飞渡失败、6 已完赛。判断是否离地应检查运动状态，车辆进入滑翔区也可能起飞失败。

校验使用 CRC-16/CCITT-FALSE，初值 `0xFFFF`，多项式 `0x1021`，输入和输出均不反射，末尾异或 `0x0000`。ASCII 字节串 `123456789` 的校验值为 `0x29B1`。

### 可复现帧

[Rust 编码器](../src/protocol.rs)和 [C 接收测试](../firmware/tc/test_ff_tc.c)共用 [sample_v1.inc](../firmware/tc/sample_v1.inc)。帧序号为 4660，时间为 123456 ms，节点下标为 6。车在滑翔区滑翔，位置为 (−1.25, 3.75, 0.125) m，速度为 12.5 m/s，航向为 −100.25°。末尾 CRC 为 `0xD766`。

```text
A5 5A 01 34 34 12 06 00 40 E2 01 00 1E FB FF FF
A6 0E 00 00 7D 00 00 00 D6 00 01 00 D4 30 00 00
B9 8C 00 00 A1 FA FF FF D7 D8 5E 01 83 FF 06 03
01 00 66 D7
```

## ASCII 自定义模板

ASCII 模式适合调试文本协议，需在固件另配文本解析器。内置 C 接收器只处理上面的 TC v1 二进制帧。

默认模板如下，末尾的 `\r\n` 会变成字节 `0D 0A`。同一份测试样本的输出见第二行。

```text
$FF,{seq},{time_ms},{x},{y},{z},{speed},{yaw},{phase},{kind},{gps_valid}\r\n
$FF,4660,123456,-1.250,3.750,0.125,12.500,-100.250,3,6,1
```

| 占位符 | 输出 |
| --- | --- |
| `{seq}` `{time_ms}` `{index}` `{kind}` `{phase}` `{gps_valid}` | 十进制整数，定义同二进制表 |
| `{x}` `{y}` `{z}` `{distance}` | m |
| `{speed}` `{accel}` | m/s、m/s² |
| `{yaw}` `{pitch}` `{roll}` `{yaw_rate}` | °、°、°、°/s |
| `{crc16}` | 对本帧此前已经输出的字节计算同一 CRC，写 4 位大写十六进制文本 |

浮点字段默认保留 3 位小数，可以用 `{speed:.2}` 指定 0 到 6 位。支持 `\r`、`\n`、`\t`、`\\`，以及 `{{` 和 `}}` 输出单个花括号。不会自动添加行尾。帧长度上限为 512 字节，实际串口负载应按最长输出估算。例如 `V={speed:.2},A={yaw:.1}*{crc16}\r\n` 的校验范围包含星号。

## 主机测试

在仓库根目录运行。Windows PowerShell 下最后一行改为 `.\target\test_ff_tc.exe`。C 测试覆盖连续帧、杂字节、每个截断位置、每个丢字节位置和全部 416 种单比特翻转后的恢复。

```sh
cargo test protocol
gcc -std=c99 -Wall -Wextra -Werror -pedantic firmware/tc/ff_tc.c firmware/tc/test_ff_tc.c -o target/test_ff_tc
./target/test_ff_tc
```
