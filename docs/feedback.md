# 单片机回传、决策定位与实机监看

这里定义 **TC → PC** 的上报格式和固件发送示例。**PC → TC** 仍使用 [TC v1 输入协议](protocol.md)。两者都属于 Fly Fight 自定义调试协议。接收模板告诉 PC 怎样解析固件已经发出的内容，软件不会替固件推断控制策略或决策原因。

## 选一种格式接入

| 用途 | 电脑上的 RX 格式 | 板端函数 | 输出缓冲区 |
| --- | --- | --- | --- |
| 正常联调、实车采集 | 回传 v1 | `ff_feedback_binary` | `FF_REPORT_LEN`，58 字节 |
| 需要可读文本 | ASCII 模板 → 默认 | `ff_feedback_text` | `FF_TEXT_CAPACITY`，至少 256 字节 |
| 先看决策和控制量 | ASCII 模板 → 简版 | `ff_feedback_minimal` | `FF_SIMPLE_CAPACITY`，至少 64 字节 |

首次使用可先打开 **实机监看 → 示例回放**，或断开串口，打开 **串口调试 → ASCII 模板 → 简版 → 粘贴一帧测试模板**。输入下面的第二行，正常时显示帧 12、滑翔区、起飞、起飞。

```text
$D,{seq},{time_ms},{index},{kind},{phase},{decision},{speed},{steer},{throttle}\r\n
$D,12,240,4,6,2,5,10.2,-3.5,75
```

[简版模板](../templates/feedback-minimal.txt) 中的数值按十进制写入，依次为板端帧序号、板端时间 ms、节点下标、元素、阶段、决策、速度 m/s、转向角 ° 和油门百分数。`index=4` 对应界面的第 05 个节点。简版没有 CRC、位置或输入回显。轨迹与关联调试建议使用完整格式。

### 让板端决策和仿真输入对齐

1. 在仿真联调中，PC 发出 `seq=4660`、`time_ms=123456` 的状态。TC 使用 `ff_tc_push` 逐字节解码，给本轮控制计算保存一份输入快照。
2. 控制计算结束后，从**实际参与本次计算的快照**复制 `seq` 和 `time_ms` 到 `echo_seq` 和 `echo_ms`，置 `has_ref=1`。发送自己的 `seq`、`time_ms`、识别的节点、运动阶段、决策和原因。若只在稍后发送时读取最新输入序号，可能把决策关联到错误的节点。
3. PC 从当前轮最近 2,048 次成功写入中同时匹配序号与仿真时间。匹配后显示对应输入、板端判断和主机测得的往返毫秒数。往返值包含串口传输、缓冲、板端运算和轮询时间，不能单独用来衡量算法耗时。
4. **决策记录** 优先按匹配的输入节点筛选。未匹配或没有引用时使用板端节点，绝不按当前仿真车位置补配。两边的判断有差异时保留双方原值。点击记录锁定快照，后台继续接收。
5. 同一输入可产生多次上报。每次上报应递增板端 `seq`，每次使用同一输入时回显相同的 `echo_seq` 与 `echo_ms`。复位仿真或重新连接会清空待匹配的输入。

**真实赛道** 使用 `has_ref=0`。建议由固件在状态切换时立即上报一次，其他时间按固定周期发送，以免短暂决策落在两次采样之间。若已使用其他串口格式，直接在 PC 导入自定义接收模板并让板端字段及单位与之对应。

## 固件发送示例

把 [ff_tc.h](../firmware/tc/ff_tc.h)、[ff_tc.c](../firmware/tc/ff_tc.c)、[ff_feedback.h](../firmware/tc/ff_feedback.h)、[ff_feedback.c](../firmware/tc/ff_feedback.c) 加入工程。两个方向共用 `ff_tc_crc16`。只上传实车数据也要链接 `ff_tc.c`。编码器使用 C99、整数运算和调用方提供的缓冲区。不要直接发送 C 结构体，避免填充、对齐或字节序差异。

下面代码在一个发送任务中执行。`snapshot` 由固件在同一控制周期内填好，初始化为 `{0}` 后再写入真实观测、决策和控制值。`used` 是用于当前计算的仿真输入，实车传 `NULL`。`now_ms` 为快照对应的板端时钟。提供的示例只向串口队列写入，不操作电机或舵机。

```c
#include "ff_feedback.h"

/* 由 BSP 实现。在返回前把整帧复制到发送队列，空间不足时返回 false。 */
static bool uart_try_enqueue(const uint8_t *bytes, size_t len);

bool report_cycle(ff_report_t snapshot, const ff_tc_sample_t *used, uint32_t now_ms)
{
    static uint16_t tx_seq = 0;
    uint8_t bytes[FF_REPORT_LEN];
    snapshot.seq = tx_seq++;
    snapshot.time_ms = now_ms;
    snapshot.has_ref = used != NULL;
    if (used) {
        snapshot.echo_seq = used->seq;
        snapshot.echo_ms = used->time_ms;
    }
    size_t len = ff_feedback_binary(&snapshot, bytes, sizeof bytes);
    return len != 0 && uart_try_enqueue(bytes, len);
}
```

改用文本时同时换掉数组大小和编码函数，例如 `uint8_t bytes[FF_TEXT_CAPACITY]` 配合 `ff_feedback_text`。两种文本函数返回的长度含 `\r\n`，不含 NUL。编码失败返回 0。串口发送只取返回的有效字节数。若 BSP 采用 DMA 持有指针，须复制到在传输完成前一直有效的专用缓冲区。用板端计数器记录入队失败，避免在控制循环或中断中等待串口。

可以用这组固定值做简版编码自检。把 `&r` 传给 `ff_feedback_minimal`，输出应为前文的 `$D,12,240,...` 样例。

```c
ff_report_t r = {
    .seq = 12, .time_ms = 240, .index = 4,
    .kind = FF_KIND_GLIDE, .phase = FF_PHASE_TAKEOFF,
    .decision = FF_TAKEOFF, .reason = FF_REASON_READY_TO_LAUNCH,
    .speed_mm_s = 10200, .steer_cdeg = -350, .throttle_pm = 750
};
uint8_t line[FF_SIMPLE_CAPACITY];
size_t len = ff_feedback_minimal(&r, line, sizeof line);
```

### TC264 · iLLD ASCLIN 示例适配

下列片段扩展 [TC264 接收示例](protocol.md)，按 Infineon [TC26xB ASCLIN 接口](https://github.com/Infineon/illd_release_tc2x/blob/a37c851ac3e41eaf47df807dadd58acfb93d3bd6/src/TC26B/BaseSw/iLLD/TC26B/Tricore/Asclin/Asc/IfxAsclin_Asc.h) 编写。请核对实际开发板的电平、端口、引脚复用、中断配置和 iLLD 版本。接口示例尚未在 TC 工具链或目标板验证。

- 示例假设 ASCLIN0、CPU0、[TX P14.0 与 RXA P14.1](https://github.com/Infineon/illd_release_tc2x/blob/a37c851ac3e41eaf47df807dadd58acfb93d3bd6/src/TC26B/BaseSw/iLLD/TC26B/Tricore/_PinMap/IfxAsclin_PinMap.c)。有线联调使用兼容电平的串口适配器，板端 TX 接适配器 RX，共地。双向联调再接适配器 TX 到板端 RX。首次台架联调禁用执行器。
- 若 BSP 已有串口队列，直接复用。若从接收示例扩展，把原来的 `tx_mem` 替换成 `static uint8 tx_mem[256 + sizeof(Ifx_Fifo) + 8];`，将 `cfg.txBufferSize` 改为 256，并保留 `cfg.txBuffer = tx_mem`。
- 在 `pins` 初始化中增加 `.tx = &IfxAsclin0_TX_P14_0_OUT,` 和 `.txMode = IfxPort_OutputMode_pushPull,`。在 `IfxAsclin_Asc_initModule` 前设置 `cfg.interrupt.txPriority = BENCH_TX_PRIO;`。中断优先级需在项目内独占，宏应写在初始化函数之前。

```c
#define BENCH_TX_PRIO 18

IFX_INTERRUPT(bench_tx_isr, 0, BENCH_TX_PRIO)
{
    IfxAsclin_Asc_isrTransmit(&uart);
}

/* 仅一个任务写该 UART，使用默认字节 FIFO。 */
static bool uart_try_enqueue(const uint8_t *bytes, size_t len)
{
    if (!len || len > FF_TEXT_CAPACITY) {
        return false;
    }
    Ifx_SizeT n = (Ifx_SizeT)len;
    if (!IfxAsclin_Asc_canWriteCount(&uart, n, TIME_NULL)) {
        return false;
    }
    return IfxAsclin_Asc_write(&uart, bytes, &n, TIME_NULL) && n == (Ifx_SizeT)len;
}
```

[驱动实现](https://github.com/Infineon/illd_release_tc2x/blob/a37c851ac3e41eaf47df807dadd58acfb93d3bd6/src/TC26B/BaseSw/iLLD/TC26B/Tricore/Asclin/Asc/IfxAsclin_Asc.c) 通过 `n` 写回实际接受的字节数。入队成功只代表该缓冲区已交给驱动。多任务共用发送队列时应通过单独的发送任务串行处理，避免交错写入。

推荐先用 115200 bps、8N1、无流控、回传 50 Hz。58 × 50 × 10 = 29,000 bit/s，约占该方向的 25%。文本长度随数值变化，应按最长帧估算。数传模块还需考虑其实际可用带宽和双向调度。PC 的 TX 频率选项只控制仿真输入，板端上报频率由固件决定。

## 回传 v1 二进制

固定 58 字节，偏移从 0 开始，多字节小端，有符号整数采用补码。回传前导 `5A A5 01 3A` 与输入 `A5 5A 01 34` 不同。无效字段写 0，并按表设置有效位。固定二进制格式中没有单独有效位的量会按数值显示，缺少某些传感器时可以用自定义 ASCII 模板省略相应字段。

| 偏移 | 类型 | 字段 | 约定 |
| ---: | --- | --- | --- |
| 0 | u8 × 2 | 同步 | `5A A5` |
| 2 | u8 | 版本 | `01` |
| 3 | u8 | 长度 | `3A`，十六进制 |
| 4 | u16 | seq | 板端独立上报序号，65535 后从 0 继续 |
| 6 | u16 | echo_seq | 实际使用的仿真输入序号 |
| 8 | u32 | time_ms | 板端单调计时，毫秒，允许自然回绕 |
| 12 | u32 | echo_ms | 与 echo_seq 对应的输入帧内仿真毫秒数 |
| 16 | u16 | index | 板端节点下标 0–511，未知用 65535 |
| 18 | u8 | kind | 板端识别的赛道元素 |
| 19 | u8 | phase | 板端运动阶段 |
| 20 | u8 | decision | 决策码 |
| 21 | u8 | flags | bit0 有仿真引用，bit1 平面位置有效，bit2 GPS 有效，bit3 已触发保护。高 4 位为 0 |
| 22 | u16 | reason | 原因码 |
| 24 | i32 | x_mm | 局部东向坐标，mm |
| 28 | i32 | y_mm | 局部北向坐标，mm |
| 32 | i32 | z_mm | 相对高度，mm |
| 36 | i32 | speed_mm_s | 速度，mm/s，允许 −200000 至 200000 |
| 40 | i16 | yaw_cdeg | 航向，东为 0°，逆时针为正 |
| 42 | i16 | pitch_cdeg | 俯仰角 |
| 44 | i16 | roll_cdeg | 横滚角 |
| 46 | i16 | steer_cdeg | 转向角 |
| 48 | i16 | throttle_pm | 油门，−1000 至 1000，750 表示 75% |
| 50 | u16 | brake_pm | 制动，0 至 1000 |
| 52 | i16 | flap_cdeg | 襟翼角 |
| 54 | u16 | battery_mv | 电池电压，mV，0 表示未测量 |
| 56 | u16 | CRC16 | 校验偏移 0 至 55，低字节先发 |

所有 `_cdeg` 数值单位为 0.01°，范围 −18000 至 18000。转向和襟翼的正负方向沿用固件约定，PC 不反转。定位状态 `gps_valid` 与平面位置 `position_valid` 相互独立，例如 GPS 失锁后仍可上报里程计融合位置。若位置无效，地图不显示当前车辆，也不把前后两段轨迹连起来。请由固件把经纬度转换为与参考赛道同原点、同朝向的局部坐标。

校验采用 CRC-16/CCITT-FALSE，多项式 `0x1021`，初值 `0xFFFF`，输入输出不反射，末尾异或 `0x0000`。`123456789` 对应 `0x29B1`。以下测试向量回显输入序号 4660、仿真时间 123456 ms，板端正在滑翔，转向 −5.50°，油门 −21%，制动 4.2%，襟翼 8.40°，CRC 为 `0xB469`。

```text
5A A5 01 3A FF FF 34 12 FF FF FF FF 40 E2 01 00
06 00 06 03 06 07 09 00 1E FB FF FF A6 0E 00 00
7D 00 00 00 D4 30 00 00 D7 D8 5E 01 83 FF DA FD
2E FF 2A 00 48 03 44 2F 69 B4
```

### 元素、阶段和决策

- `kind` 沿用输入枚举，0 起点、1 航点或普通路段、2 锥桶、3 坡道、4 颠簸路、5 草坪、6 滑翔区、7 着陆区、8 绕行、9 终点。离开节点的作用范围后元素可回到普通路段，节点下标可保留到下一个节点。
- `phase` 为 0 就绪、1 地面行驶、2 起飞、3 滑翔、4 着陆、5 飞渡失败、6 已完赛。
- `decision` 与 `reason` 分别编码，允许自由组合。超出下表的合法整数值会保留原码并显示为自定义。

| 决策码 | 动作 | 原因码 | 触发条件 |
| ---: | --- | ---: | --- |
| 0 | 待命 | 0 | 常规控制 |
| 1 | 循迹 | 1 | 进入弯道 |
| 2 | 加速 | 2 | 地形限速 |
| 3 | 减速 | 3 | 满足起飞条件 |
| 4 | 避障 | 4 | 速度不足 |
| 5 | 起飞 | 5 | 检测到着陆 |
| 6 | 滑翔 | 6 | 定位失效 |
| 7 | 着陆 | 7 | 到达终点 |
| 8 | 绕行 | 8 | 外设故障 |
| 9 | 停车 | 9 | 进入滑翔区 |
| 10 | 故障保护 | | |

例如在滑翔区因速度不足选择绕行，可以上报 `kind=6, phase=1, decision=8, reason=4`。板端节点、运动阶段和动作可相互独立。

## 自定义 ASCII 接收模板

[完整模板](../templates/feedback.txt) 及上面二进制测试向量对应的文本如下。模板中的 `\r\n` 表示实际回车换行。校验覆盖同一行中 CRC 左侧的所有字节，包含 `$` 和 `*`，不含 CRC 本身和换行。

```text
$TC,{seq},{time_ms},{has_ref},{echo_seq},{echo_ms},{index},{kind},{phase},{decision},{reason},{position_valid},{x_mm},{y_mm},{z_mm},{speed_mm_s},{yaw_cdeg},{pitch_cdeg},{roll_cdeg},{steer_cdeg},{throttle_pm},{brake_pm},{flap_cdeg},{battery_mv},{gps_valid},{failsafe}*{crc16}\r\n
$TC,65535,4294967295,1,4660,123456,6,6,3,6,9,1,-1250,3750,125,12500,-10025,350,-125,-550,-210,42,840,12100,1,0*83A2
```

- 每个模板描述一行可打印 ASCII，支持 `\t`。按 LF 分帧，兼容 CRLF，建议连同行尾不超过 512 字节。字段间使用逗号、竖线或固定文本，顺序自定。前缀区分大小写。不要使用相邻占位符或重复字段。
- 必填 `{seq}`、`{time_ms}`、`{index}`、`{kind}`、`{phase}`、`{decision}`，按二进制表取值，使用十进制整数。可选 `{reason}`、`{gps_valid}`、`{failsafe}`、`{battery_mv}`。所有布尔字段只接受 0 或 1。
- `{echo_seq}` 和 `{echo_ms}` 成对出现，可加 `{has_ref}` 控制本行是否引用。`{x}` 和 `{y}` 也成对出现，可加 `{position_valid}` 标记是否有效。只提供一对数值而省略标志时，默认有效。无效行仍需为模板中的字段填入数值。
- `{x}`、`{y}`、`{z}` 用 m，`{speed}` 用 m/s，`{yaw}`、`{pitch}`、`{roll}`、`{steer}`、`{flap}` 用度，`{throttle}`、`{brake}` 用百分数，支持小数。也可使用表中的定点整数同名字段，例如 `{speed_mm_s}`、`{steer_cdeg}`、`{throttle_pm}`。同一量只能选一种单位。
- `{crc16}` 可省略，使用时必须放在最后，内容为 4 位十六进制。模板里未列出的可选字段显示为 `—`。接收模板使用字段名，发送模板的 `:.2` 等格式选项仅用于 TX。

只关心输入匹配与板端判断时，可使用这一行。实车若不提供关联，直接删除两个回显字段。

```text
ID={seq}|t={time_ms}|n={index}|k={kind}|p={phase}|a={decision}|why={reason}|ref={echo_seq}|ms={echo_ms}\n
ID=20|t=900|n=4|k=6|p=1|a=8|why=4|ref=75|ms=1500
```

## 记录与排查

- **记录范围** 两个模式分别保留最近 100,000 个有效帧，切换模式会断开串口。重新连接后从新段开始统计，历史可继续查看。按节点筛选和仅变化视图都不影响导出范围。左侧显示最近 100 个符合条件的变化，明细可浏览全部保留记录。
- **仅变化** 首帧、段切换、输入或上报的节点、元素、阶段、匹配状态、动作、原因、定位和保护标志变化都会留一条。只改变转向或油门时请切换到 **每一帧**。
- **记录文件** `.fflog.json` 版本 1 带当前参考赛道、板端数据、主机接收时间及可用的仿真输入快照。请在换赛道前保存，避免不同布局共用一张参考图。CSV 表头标明单位，节点下标从 0 开始，未上报的量留空。退出程序不会自动落盘。
- **导入** 在实机监看断开连接后打开记录。`.bin` 应是原始回传 v1 字节流，`.txt` 使用当前 RX 模板。原始文件没有主机接收时间，按板端时钟重建进度，无法还原未随文件提供的仿真输入。单文件上限 128 MiB、100,000 帧。
- **收不到帧** 检查端口占用、接线、波特率、回传方向和 RX 模板。文本需换行，二进制检查帧头和 CRC。串口页包含有效帧、坏帧、丢弃字节及最近一帧预览。最近错误会保留用于诊断。
- **丢帧和超时** 序号跳变用于估计丢帧，重复和乱序帧不更新显示。重启根据计时回退、序号及静默时间估计，不能代替硬件复位记录。连接后 1.5 s 没有有效更新会提示。回放或锁定快照时，显示的是所选历史时刻。
- **位置不对** 核对坐标系、单位和有效位。缺少匹配的地图时选 **仅轨迹 → 适配**。无定位数据时，优先根据 `index`、`kind`、`phase`、`decision` 和 `reason` 查看控制逻辑。

## 不接开发板时做端到端检查

在源码根目录使用 PowerShell、GCC 和 Rust 运行 `./scripts/check-tc.ps1`。脚本让 Rust 生成输入流，交给 C 解析，使用 [board_reply.c](../examples/board_reply.c) 生成联调和实机两种合成数据，再由 Rust 检验两种完整格式、每帧输入引用、状态与内置示例。`board_reply.c` 是主机测试程序，包含独立 `main`，不要将其加入单片机工程。

发布包中可运行下列命令，所有输出文件路径均应为新文件。第一行模拟台架上报，第二行模拟实车上报。首次打开 `.txt` 文件前在 RX 区选 **默认** 模板。

```powershell
.\board_reply.exe samples/replay-10.bin bench.bin bench.txt bench
.\board_reply.exe samples/replay-10.bin field.bin field.txt field
```
