# Fly Fight · 凌空飞渡仿真器

用 Rust 编写的桌面赛道编辑器和 AURIX TC 系列固件联调工具。车模沿你布置的路线行驶，仿真器把位置、速度、姿态和飞渡状态发往单片机。没有开发板时，也可以生成完全相同格式的离线数据流。

[下载 Windows x64 版本](https://github.com/SRLove-git/Fly_Fight/releases/latest) · [串口协议与 TC264 接入](docs/protocol.md) · [仿真模型与赛道文件](docs/simulation.md) · [工程规范](CONTRIBUTING.md)

![赛道编辑与飞渡状态](docs/editor.png)

## 第一次试跑

解压发布包，运行 `fly-fight.exe`。使用系统中文字体，图形界面依赖 OpenGL。程序启动时不会自动打开串口。

1. 默认载入 228.35 m 的双向飞渡示例。点击 **开始仿真**，观察车模经过颠簸路、坡道、草坪，飞越滑翔区，掉头返回后再次飞渡。底部显示最近 5 秒的速度和高度，两条曲线各自缩放。
2. 保持 10 m/s 跑完全程，右侧应显示飞渡成功 2 次。点击 **复位**，改成 6 m/s 再跑，应看到失败 2 次。在 **切换赛道** 中可选择地面绕行或空白赛道。
3. 暂停后选择一个已有节点，在左侧点选元素，再单击画布。新元素会插入该节点后，终点始终排在最后。拖动节点或直接修改右侧坐标和作用长度。编辑几何会将车辆复位。
4. 拖动空白位置平移，滚轮缩放。**吸附** 将坐标取整到米，**适配** 恢复全图。点击赛道名称改名，再点 **保存** 导出 JSON。支持从 **打开** 重新载入。

| 操作 | 快捷键 |
| --- | --- |
| 开始、暂停、继续 | 空格 |
| 取消放置 | Esc 或鼠标右键 |
| 删除中间节点 | Delete |
| 撤销、重做节点修改 | Ctrl+Z、Ctrl+Y |
| 保存赛道 | Ctrl+S |

## 连接 TC 单片机

先阅读[接线注意事项、iLLD 示例和完整帧表](docs/protocol.md)。固件中加入 `firmware/tc/ff_tc.c` 与 `ff_tc.h`，把 UART 接收字节按顺序送入 `ff_tc_push`。上电联调时禁用执行器，先检查解析值。

- 在 **串口调试** 选择实际端口、115200 bps、50 Hz 和 **TC v1 二进制**。点击 **连接串口** 后可单发一帧。用 **开始仿真** 周期发送，**暂停** 停止周期发送，**单步** 前进 10 ms 并发送当前帧。完赛补发终帧。
- TC v1 是本项目定义的 52 字节小端二进制帧，带 CRC16。ASCII 模式可编辑、导入、导出模板，例如 `$FF,{seq},{time_ms},{speed:.2},{kind},{phase}\r\n`。使用 ASCII 时需配套自己的文本解析器。
- 连接期间发送参数锁定，需先断开再修改。序号按连接累计，复位只清零本轮仿真时间。模板无效、帧长超过串口带宽或写入失败时会提示错误。主机调度与 USB 缓冲会影响实际到达时间，请使用帧内时间戳。

![串口帧预览](docs/serial.png)

## 无硬件回放

发布包附带 `replay.exe`。在解压目录打开 PowerShell，用新的输出文件名执行以下命令。

```powershell
.\replay.exe tracks/round_trip.json pass.bin 10
.\replay.exe tracks/round_trip.json fail.bin 6
.\replay.exe tracks/detour.json detour.csv 10 templates/telemetry.txt
```

前两份文件可直接交给 C 接收器，或对照 `samples/` 下的参考输出。回放固定为 50 Hz，含就绪帧和终帧。工具不会覆盖已有文件。[赛道格式和模型参数](docs/simulation.md)提供了最小测试用例。

## 从源码构建

使用 Rust stable 1.95 或更新版本、Cargo 和系统 C/C++ 链接器。Windows 推荐 x64 MSVC 工具链。保留仓库内的 `Cargo.lock`。

```sh
cargo run --locked --release
cargo build --locked --release --bin fly-fight --example replay
cargo test --locked --all-targets
```

Windows 产物位于 `target/release/fly-fight.exe` 和 `target/release/examples/replay.exe`。安装 GCC 后还可在 PowerShell 运行 `./scripts/check-tc.ps1`，逐帧验证 Rust 与 C 的互通。

## 赛题依据与适用范围

赛道元素参考卓晴发布的[第 22 届比赛规则第 7 组](https://blog.csdn.net/zhuoqingjoking97298/article/details/171017946)和[凌空飞渡分组答疑](https://blog.csdn.net/zhuoqingjoking97298/article/details/171081620)。内置路线用于测试，场地尺寸、起飞速度阈值和滑翔参数均由本项目设定，未按实车标定。TC v1 是自定义调试协议，未在实物 TC 板上验证。

当前版本采用二维参考路线和简化高度模型。锥桶是路径参考点，绕行由路线几何决定。支持 GPS 有效标志切换，坐标为局部米制真值。暂未实现摄像头图像、真实卫星报文、实体碰撞、气动求解、官方计分，以及单片机回传转向、油门或襟翼控制的闭环仿真。
