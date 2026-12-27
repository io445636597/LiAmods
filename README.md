# LiAmods

面向 Windows 的多游戏 3DMigoto 模组管理器。把原件放在独立的模组库里，按游戏和角色浏览封面、切换启用状态。给同一角色试几套外观时，打开「同角色互斥」就能在卡片间切换，无需来回移动模组文件夹。

**[下载 Windows x64 便携版](https://github.com/io445636597/LiAmods/releases/latest)** · [首次配置](#首次配置) · [命令行启动](#命令行启动) · [反馈问题](https://github.com/io445636597/LiAmods/issues)

![LiAmods 主界面，左侧为角色列表，中间为模组卡片，右侧为选中模组的详情](docs/screenshots/mods.png)

*实际运行截图。示例库使用内置角色头像，右侧本地路径已遮挡。发行包不含游戏、模组或第三方启动器。*

## 从导入到切换

| 操作 | 在应用里怎么做 |
| --- | --- |
| 导入模组 | 把文件夹、ZIP、7z 或 RAR 拖到目标角色上，松开前确认提示中的角色名称。 |
| 整理封面 | 用「缺封面」找出未配图的项目，复制图片后在详情中选择「粘贴封面」。 |
| 定位模组 | 按角色、模组名称或编号搜索，用「已开启」「已关闭」「未分类」缩小范围。 |
| 切换搭配 | 点击卡片开关。开启「同角色互斥」后，每个角色最多启用一个模组，这项设置由所有游戏共用。 |
| 核对来源 | 在详情中查看角色、编号、来源与目录。手动调整文件后点击「刷新」。 |

## 首次配置

1. 下载发行页中的 Windows x64 ZIP，完整解压到可写目录，运行 `LiAmods.exe`。
2. 打开「配置」，选择游戏。填写 3DMigoto 根目录、游戏读取的 Mods 目录和单独的原件库。首次整理已有库前请先备份。
3. 先导入一个模组并启用，检查对应游戏和角色是否正确，再批量导入。每款游戏可以单独配置。

以一套常见的目录布局为例，管理器通过 Windows 目录联接把启用的模组连接到游戏读取的位置。

```text
游戏工具目录/
├── d3dx.ini
├── ModLibrary/          模组原件按角色存放
└── Mods/
    └── LiAmodsManager/  管理器维护的目录联接
```

**不要把原件库放进 Mods 目录。** 若创建联接失败，请检查目录写入权限和文件系统是否支持目录联接。关闭模组后原件仍留在库内。游戏内是否生效还取决于加载器、模组及游戏版本。

## 命令行启动

配置完成后，可以把以下参数加入 Windows 快捷方式。省略游戏 ID 时使用当前配置，指定 ID 时无需先在界面里切换。

```powershell
.\LiAmods.exe --launch-game
.\LiAmods.exe --launch-game ZZMI
.\LiAmods.exe --launch-game=EFMI
```

| 游戏 | ID | 游戏 | ID |
| --- | --- | --- | --- |
| 原神 | GIMI | 绝区零 | ZZMI |
| 崩坏：星穹铁道 | SRMI | 鸣潮 | WWMI |
| 明日方舟：终末地 | EFMI | 崩坏3 | HIMI |

原神默认从 3DMigoto 根目录查找 `GIML.exe`。如果安装在别处，启动应用前将 `GIML_PATH` 设为可执行文件的完整路径。其他游戏依次查找 XXMI Launcher、3DMigoto Loader 和 `d3dx.ini` 的启动目标。实际使用前请确认对应游戏允许使用相关工具。

## 本地数据与开发

配置、游戏档案和角色缓存位于 `%APPDATA%\com.modsmanager.demo`。迁移时请同时备份原件库，换盘后重新核对路径。角色更新可能访问第三方数据源，内置头像的来源记录在 [avatar-sources.json](mods-app/resources/avatar-sources.json)。

界面使用 Rust 与 GPUI，Windows 渲染使用 Direct3D 11。`mods-app` 负责窗口、交互与游戏配置，`mods-core` 负责扫描、压缩包导入、INI 解析和模组启停。

安装支持 Rust 2024 的稳定版工具链及 Windows C/C++ 编译工具。使用 GNU 工具链时请确保 MinGW-w64 可用。仓库已附预编译着色器，已有 Cargo 配置时请合并示例中的 `GPUI_SHADERS_DIR`。

```powershell
if (!(Test-Path .cargo/config.toml)) { Copy-Item .cargo/config.example.toml .cargo/config.toml }
cargo test --locked -p mods-core
cargo build --release --locked
.\target\release\LiAmods.exe
```
