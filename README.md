# Fly Fight · 凌空飞渡仿真器

面向第 22 届大学生智能车竞赛凌空飞渡组的 Rust 桌面工具。用 2D 编辑赛道，在 3D 里观察车辆与车载画面，把状态发给 AURIX TC 单片机，按节点对照固件决策。实机监看模式可以记录上报数据并逐帧复盘。

[下载 Windows x64](https://github.com/SRLove-git/Fly_Fight/releases/latest) · [观看 v0.3 双视角演示](https://github.com/SRLove-git/Fly_Fight/releases/download/v0.3.0/Fly-Fight-v0.3.0-preview.mp4) · [比赛地图](docs/competition.md) · [3D、Blender 与车载视觉](docs/vision.md) · [TC264 输入](docs/protocol.md) · [板端回传](docs/feedback.md) · [运动模型](docs/simulation.md) · [工程规范](CONTRIBUTING.md)

![飞渡仿真，左上角同步显示车载镜头](docs/scene.png)

## 快速上手

解压 Windows x64 发布包，运行 `fly-fight.exe`。程序默认打开 2D 视图，不会自动连接串口。系统需有中文字体和可用的图形驱动。默认使用 wgpu，旧电脑可运行 `.\fly-fight.exe --opengl` 使用 2D 和串口功能。

1. 保持默认赛道和 10 m/s 目标速度，点 **3D → 开始仿真**，用空格暂停。串口未连接时，可直接点击左侧 **05 滑翔区** 到达入口，单步前进 10 ms。
2. 点击 **跟车、环视、全景、车载** 切换观察方式。拖动外部视角可旋转和平移。按 **2D** 返回编辑器，改完路线再切回 3D。
3. 在 **场景设置 → 车模与赛道** 调整 R_photo 车模，或导入自己的 `.glb`、`.blend`。内置车模和 GLB 无需安装 Blender。直接转换可信的 `.blend` 需本机 Blender。
4. 在 **场景设置 → 摄像头** 调整安装位和视场，切换彩色、灰度或二值化。点击车载图像取样，或导出 PNG、RAW 和 C 数组。可读取 [188×120 灰度预设](templates/camera-gray.json)。批量导出用 `capture.exe`。

![飞渡段的摄像头模拟与跟车小窗](docs/camera.png)

默认车模来自项目提供的 [R_photo.blend](models/R_photo.blend)。打开 **3D → 环视** 查看轮组、尾翼、悬架、线束和电控板。仿真器已内嵌 [R_photo.glb](models/R_photo.glb)，标称车长 375 mm，轴距 220 mm，轮距 178 mm，车载镜头高 218 mm。镜头下俯角和视场为可调初值，需按实车标定。旧版近似车模保留在 [r1.glb](models/r1.glb)。

![内置 R_photo 车模与电控组件](docs/r1.png)

## 不接开发板查看一次起飞决策

1. 点击 **实机监看 → 示例回放**。示例沿用原双向飞渡路线，1,237 帧数据由 [C 示例程序](examples/board_reply.c) 合成，包含两次飞渡和一段定位失效，未连接硬件也能试用。
2. 打开 **决策记录**，选择 **05 滑翔区** 和 **05 起飞**，点击对应记录。右侧显示当时的决策、原因、速度、姿态、油门、转向、制动和襟翼。切到 **每一帧** 可以查看连续控制量。
3. 选择全部节点与 **10 故障保护**，查看板端时间 17.10 s 附近的位置失效。轨迹在无效区间断开。左侧时间来自板端时钟，底部进度从第一帧开始计时。
4. 拖动进度条或以 0.25× 到 4× 播放。**退出回放** 后可以连接实车。切换模式会停止仿真并断开串口，两种模式各自保留历史记录。

在 **实机监看** 中切换到 3D，可用板端位置与姿态重建车辆。没有有效位置或航向时隐藏车模和镜头，其他上报字段仍可查看。实机下的车载视角是参考场景的合成图像。

![实机监看与决策回放，截图为内置合成数据](docs/field-3d.png)

![按节点和动作筛选决策记录](docs/decisions.png)

## 两种联调方式

| 模式 | 串口方向 | 用法 |
| --- | --- | --- |
| 仿真联调 | PC ↔ TC | 仿真器周期发送状态，固件上报使用了哪一帧输入、采取了什么动作和原因。暂停仿真后仍继续接收 |
| 实机监看 | TC → PC | 仅接收实车状态与决策，显示上报轨迹、控制量、最近 5 秒曲线和异常状态。程序不向车辆写入串口数据 |

在 **串口调试** 里选择实际端口和波特率，建议先用 115200 bps、8N1、无流控。联调时先禁用执行器，按开发板原理图核对接口。使用无线数传时，电脑端需要能打开对应的串口。连接期间格式锁定，断开后可调整。

### 台架上查看仿真输入和板端决策

1. 将 [ff_tc.c](firmware/tc/ff_tc.c)、[ff_tc.h](firmware/tc/ff_tc.h)、[ff_feedback.c](firmware/tc/ff_feedback.c)、[ff_feedback.h](firmware/tc/ff_feedback.h) 加入 TC 工程。板端使用 `ff_tc_push` 接收，决策完成后用 `ff_feedback_binary` 编码回传。详见 [TC264 接收示例](docs/protocol.md) 和 [回传示例](docs/feedback.md)。
2. 在 **仿真联调 → 串口调试** 选择 **TX 发送 → TC v1 二进制** 和 **RX 接收 → 回传 v1**，默认发送频率为 50 Hz。连接后先 **发送一帧** 检查，再 **开始仿真**。**单步** 前进 10 ms 并发送，完赛会补发终帧。
3. 在 **板端决策** 查看回传。在决策时保存实际使用的输入序号和仿真时间，填入 `echo_seq` 和 `echo_ms`。匹配成功后可以核对输入与板端判断，选中历史记录时地图用蓝圈标出对应输入的位置。缺少有效引用时只按板端上报的节点查看。
4. PC 到 TC 的 52 字节发送帧与 v0.1.0 兼容。未实现回传的旧固件仍可接收仿真数据，软件会提示未收到有效帧。

### 在赛道上监看实车

1. 固件周期性上报实际状态与决策，将 `has_ref` 置为 0。打开 **实机监看 → 连接设置**，选择与固件一致的接收格式，点击 **连接并接收**，切到 **板端决策**。
2. 可在连接前通过 **参考赛道** 载入相同原点和朝向的 JSON，或勾选 **仅轨迹**。坐标使用局部东、北方向的米制坐标。**跟车** 会让上报位置保持在画面中心。没有有效位置时仍可查看决策、速度等已上报字段。
3. 点击事件或拖动时间轴查看历史快照，串口继续采集。**回到最新** 恢复实时显示。**串口调试** 显示坏帧、序号跳变、重复、乱序、重启等统计。1.5 秒没有新的有效帧会提示等待或超时。
4. 在 **决策记录** 里选择 **保存回放** 或 **导出 CSV**。每种模式在内存中保留最近 100,000 帧，50 Hz 约为 33 分钟。导出包含全部保留帧，筛选只影响显示。退出或更换赛道前请保存，断开后可以清空记录。

**打开记录** 支持 `.fflog.json` 回放、原始回传 `.bin` 和按当前 RX 模板解析的 `.txt`。保存的回放包含当前参考赛道和已匹配的输入快照。原始回传文件只能看到板端提供的信息。CSV 用于外部分析。

## 接收模板

在 **串口调试 → ASCII 模板** 里选择 **简版**，展开 **粘贴一帧测试模板** 可现场验证。仿真联调时先选 **RX 接收**。下面分别是模板和一行回传样例，串口每行以 LF 或 CRLF 结束。

```text
$D,{seq},{time_ms},{index},{kind},{phase},{decision},{speed},{steer},{throttle}\r\n
$D,12,240,4,6,2,5,10.2,-3.5,75
```

示例是第 12 号回传帧，板端时间 240 ms，节点下标 4 对应界面 05。处于滑翔区、起飞阶段，决策为起飞，速度 10.2 m/s，转向 −3.5°，油门 75%。简版没有位置、校验或仿真引用。需要轨迹和精确关联时选回传 v1 或完整 ASCII 模板。

| 固件输出函数 | PC 端接收格式 |
| --- | --- |
| `ff_feedback_binary` | [回传 v1](docs/feedback.md)，58 字节小端帧，带 CRC16 |
| `ff_feedback_text` | [默认 ASCII 模板](templates/feedback.txt)，整数定点，带 CRC16 |
| `ff_feedback_minimal` | [简版 ASCII 模板](templates/feedback-minimal.txt)，适合初次接线测试 |

![实机监看中的轨迹和控制量](docs/field.png)

![实机接收模板与校验工具](docs/serial.png)

## 2D 编辑赛道和运行仿真

默认载入 [比赛训练场](tracks/competition.json)，全长约 203 m。经过颠簸路、坡道、草坪后，车辆飞过两道台阶，着陆后在地面绕锥掉头，返程再次飞渡，交替绕过六个锥桶抵达终点。场地布局和尺寸为训练示例。**赛道** 菜单保留双向飞渡、地面绕行和空白赛道。

- 选 **05 滑翔区** 或 **10 滑翔区**，在右侧切换 **双阶飞渡 / 地面绕行**。两处默认都飞渡，10 m/s 时成功两次，6 m/s 时失败两次。
- 勾选 **比赛场地** 后可成组放置 **连续绕桩、绕锥掉头、双阶飞渡、地面绕行**。移动鼠标预览方向，点击放置，Ctrl+Z 整组撤销。[查看地图与节点说明](docs/competition.md)

- 暂停后选中已有节点，点选左侧的航点、锥桶、坡道、颠簸路、草坪、滑翔区、着陆区或绕行，再点击地图。新节点插在所选节点之后，终点保持在最后。
- 拖动节点，或修改右侧的坐标、作用长度和顺序。调整几何会复位车辆。可切换 GPS 有效标志测试固件降级逻辑。
- 拖动空白处平移，滚轮缩放。**吸附** 将坐标取整到米，**适配** 恢复全图。点击赛道名称改名，**保存** 导出 JSON，**赛道 → 打开 JSON** 可重新载入。
- 空格控制仿真或回放，Esc 或右键取消放置，Delete 删除中间节点，Ctrl+Z / Ctrl+Y 撤销和重做，Ctrl+S 保存赛道。

![赛道编辑器与仿真参数](docs/editor.png)

## 离线工具与源码构建

发布包中的 `replay.exe` 生成 **PC → TC** 输入流，文件名必须是新路径。固定 50 Hz，含就绪帧和终帧。`samples/replay-*.bin` 供固件接收器测试。`samples/demo.bin` 则是 **TC → PC** 的示例回传，可以在实机监看中打开。

```powershell
.\replay.exe tracks/round_trip.json pass.bin 10
.\replay.exe tracks/round_trip.json fail.bin 6
.\replay.exe tracks/detour.json detour.csv 10 templates/telemetry.txt
.\board_reply.exe pass.bin replies.bin replies.txt field
```

用 `capture.exe` 获取同一次仿真在 8,320 ms 的灰度图，或生成按时间对齐的完整序列。参数和 C99 读图示例见[使用说明](docs/vision.md)。

```powershell
.\capture.exe tracks/round_trip.json gray --start-ms 8320 --profile templates/camera-gray.json --raw --header
.\capture.exe tracks/round_trip.json frames --step-ms 20 --frames 1300
```

源码构建需要 Rust stable 1.95 或更新版本、Cargo 和系统链接器。Windows 推荐 x64 MSVC 工具链。安装 GCC 后可用 PowerShell 运行 `./scripts/check-tc.ps1` 检查 Rust 与 C 逐帧互通。

```sh
cargo run --locked --release
cargo build --locked --release --bin fly-fight --example replay --example capture
cargo test --locked --all-targets
cargo test --locked --no-default-features --lib
```

## 适用范围

赛道元素参考卓晴发布的[第 22 届比赛规则第 7 组](https://blog.csdn.net/zhuoqingjoking97298/article/details/171017946)和[凌空飞渡分组答疑](https://blog.csdn.net/zhuoqingjoking97298/article/details/171081620)。内置路线、起飞阈值和滑翔参数用于开发测试，未按实车标定。两个方向的协议均由本项目定义，尚未在 TC 实物板卡上验证。

2D 和 3D 共用参考路线与简化高度模型。锥桶是路径参考点，绕行由路线几何决定。固件上报的控制量供监看与复盘，当前不改变仿真车运动。模拟图像供本地查看和算法测试，不通过现有状态串口传输。暂未实现实车视频接收、卫星原始报文、碰撞、气动求解及官方计分。
