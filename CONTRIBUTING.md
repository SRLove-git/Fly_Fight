# 工程规范

## 代码与模块

使用 Rust 2024 和 stable 工具链，桌面端与仿真库禁止 unsafe。固件编解码器使用 C99，不依赖动态内存、特定 BSP 或主机字节序。源文件使用 UTF-8、LF。对外数值注明单位、坐标轴和范围。

| 位置 | 职责 |
| --- | --- |
| `src/sim.rs` | 赛道校验、曲线、固定步长运动与状态机，不访问时钟或串口 |
| `src/protocol.rs` | 两种编码、量化与校验。预览、串口和离线文件共用同一入口 |
| `src/feedback/` | 二进制与 ASCII 回传流解码、单位换算与有效性检查 |
| `src/monitor.rs`、`src/recording.rs` | 关联实际发送的输入与板端回传、检测变化、限长存储和回放 |
| `src/runtime.rs` | 工作线程独占时钟与双向串口，后台收取上报，强制实机模式禁止发送 |
| `src/review.rs`、`src/decision_ui.rs` | 记录检索、锁定快照、历史播放与控制量展示 |
| `src/vision/` | 车身坐标与镜头、GLB 和 Blender 转换、道路网格、wgpu 场景和传感器着色器 |
| `src/scene_ui/` | 3D 观察、异步导入、参数配置、镜头取样和图像导出 |
| `models/` | 内置车模、可编辑工程和生成脚本 |
| `src/editor.rs`、`src/map.rs` | 有效赛道、历史记录、坐标变换和画布交互 |
| `src/main.rs`、`theme.rs`、`dashboard.rs`、`serial_ui.rs` | 原生界面、布局、曲线与连接控件 |
| `firmware/tc` | 可移植 C 接收器和三种回传编码器。参阅[输入协议](docs/protocol.md)和[上报协议](docs/feedback.md) |
| `tracks`、`templates`、`examples` | 可复现输入与离线回归工具 |

## 变更约定

- 按功能分支开发，提交写清改动对象和效果，例如 `fix(sim): 修复跨航向边界的角速度`。PR 写明复现步骤、验证结果、兼容性影响，界面变动附图。
- 赛道、串口两个方向和回放文件的版本分别管理。已有枚举编号、字节偏移、符号、比例、端序和校验范围保持稳定。破坏兼容时增加格式版本，更新文档、迁移说明、Rust/C 共享样本及测试。
- 仿真变化同时覆盖成功和失败路径。禁止依赖帧率、系统时间或随机波动改变固定步长计算。修改默认赛道时同步核对离线回放的预期结果。
- 设备断开、校验错误和发送超载需要可见提示或可读取计数。通信代码避免跨线程共享可变串口句柄，固件中断内避免阻塞。硬件调试记录注明板型、工具链、引脚和实测结果。
- 板端决策按实际回显序号和时间匹配，保留未匹配记录。实机监看必须保持串口零写入。缺失的遥测不可用仿真值代填。大文件读写和界面渲染期间避免持有记录锁。
- 界面与批量采集共用相同的渲染器、镜头配置和路面高度函数。新增车模时记录来源、单位、朝向、轮心和相机命名。改动成像流程要验证非 256 字节对齐的行宽、灰度、二值和 C 数组。离线定位只在未连接的仿真模式生效。
- 不提交设备标识、访问凭据、私有工程、构建目录及本地采集日志。个人回放文件可放在忽略的 `local/` 目录。

## 提交前验证

在项目根目录执行以下检查。TC 脚本使用 PowerShell 与 GCC，运行接收器损坏帧恢复测试，随后生成 10 m/s 和 6 m/s 的二进制回放，由同一 C 解析器检查帧序、时间戳、终点与飞渡结果。脚本还会构建 C 回传编码器与合成板端程序，交由 Rust 对照每一帧的输入、二进制与文本上报。`check_c_output` 依赖这些生成文件，在常规测试中跳过，由该脚本单独执行。

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo test --locked --no-default-features --lib
./scripts/check-tc.ps1
cargo build --locked --release --bin fly-fight --example replay --example capture
```

以下测试需要可用的 wgpu 后端和 Blender。前两条分别渲染实际画面、从 `.blend` 重新导入并核对镜头和几何。第三条在无桌面特性时验证采集模块。CI 使用 Linux Mesa 运行镜头测试，Windows 的 TC 脚本同时核对固定 RAW 样本和 C 头文件。

```powershell
cargo test --locked --release --test camera -- --include-ignored
cargo test --locked --release --lib blender_round_trip -- --ignored
cargo test --locked --no-default-features --features vision --test camera -- --include-ignored
```

Linux 下无界面库测试还会通过成对的伪终端检查实际串口读写路径。内置 `samples/demo.bin` 由 `board_reply` 在 `field` 模式下对 `tracks/round_trip.json` 双向飞渡路线的 10 m/s 输入生成。若有意修改示例，重新生成并核对校验结果、两次飞渡与定位失效段。

界面改动需检查常规尺寸和最小窗口，至少试跑插入、拖动、撤销、保存重载、切换模式、示例回放、筛选节点和动作、断开串口的流程。主机测试与上板验证在发布说明中分开记录。

## 发布

使用语义化版本 `MAJOR.MINOR.PATCH`，同步更新 `Cargo.toml`、锁文件与变更记录。通过检查后从干净提交创建 `vX.Y.Z` 标签。在 Windows 上执行 `./scripts/package.ps1` 生成压缩包。发布包包含桌面应用、离线回放、合成回传工具、样例赛道与双向模板、TC 编解码代码、参考数据及文档。核对公开附件的 SHA-256 与本地产物一致。
