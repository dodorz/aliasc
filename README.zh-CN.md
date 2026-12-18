# aliasc

[English](README.md) | [中文](README.zh-CN.md)

**一份别名源文件，为所有 shell 生成原生启动代码。**

`aliasc` 读取一份纯文本源文件（默认 `~/.config/alias`），其中用一套与 shell
无关的小型 DSL 描述别名，然后把它编译成各 shell 可以直接加载的原生定义：
bash、zsh、sh/dash、fish、nushell、PowerShell 和 cmd.exe。

关键在“编译”。若不做编译，同一个别名问题就得在每个 shell 里各解一遍：

- **语法分裂。** `alias x=…`、`function`、`def`、`Set-Alias`、`doskey`，同一
  意图要按 shell 各写一次，再靠手工保持同步。
- **可移植的意图需要运行期逻辑。** “装了 `bat` 就用 `bat`，否则用 `cat`”说起来
  简单，在五种方言里安全地写出来却很麻烦。
- **启动开销反复支付。** 每开一个终端就解析源文件、探测命令、拼装函数，而这些
  结果极少变化。

aliasc 把这三件事都收进一次编译：你只维护一份文件，编译器为每个目标生成普通的
shell 代码，启动时 shell 只负责加载。

```
~/.config/alias                     一份源文件，一种语言
        │
        │  aliasc init <shell>       检查新鲜度，必要时重新编译
        ▼
${XDG_CACHE_HOME:-~/.cache}/aliasc/
    alias.<shell>                   生成好的原生定义
    alias.<shell>.manifest.json     记录“用什么编译出了什么”
```

产物就是普通的 shell 代码，可以直接读、可以 diff、可以手动 source。manifest 是
编译器的记忆：它记录目标上下文、编译器版本、每个输入的 mtime/大小、每个输出的
内容哈希，`init` 因此能判断是否真的需要重新编译。

## 安装

### Homebrew（macOS、Linux x64）

本仓库同时是自己的 tap：

```sh
brew tap dodorz/aliasc https://github.com/dodorz/aliasc
brew install aliasc
```

编译器会被链接进 `PATH`；glue 脚本留在
`$(brew --prefix)/opt/aliasc/libexec`，所以重新编译永远不需要联网。

### Scoop（Windows）

```powershell
scoop install https://raw.githubusercontent.com/dodorz/aliasc/master/Scoop/aliasc.json
```

manifest 进入 bucket 后，`scoop install aliasc` 即可。

### 发布包（任何平台，无需包管理器）

每个版本都会为各平台发布 `.zip`，内含编译器与该平台所需的 glue 脚本。用包内
安装器安装：

```sh
unzip -d aliasc aliasc-x86_64-unknown-linux-musl.zip
cd aliasc
./alias-install.sh --shell bash --profile ~/.bashrc
```

```powershell
Expand-Archive aliasc-x86_64-pc-windows-msvc.zip -DestinationPath aliasc
cd aliasc
.\alias-install.ps1 -Shell pwsh -Profile $PROFILE
```

`--no-compiler` / `-NoCompiler` 只安装 glue，首次启动时再下载匹配的编译器。发布包
是自足的：fetcher 会在自己旁边找到编译器，不会联网下载。发布页同时附带裸二进制，
供引导安装与 Scoop manifest 使用。

### 最小手动安装

纯 POSIX 环境只需要一个目录里的三个文件：`aliasc`、`alias.sh`、`alias-fetch.sh`
（再加 `alias-fallback.sh` 获得无编译器时的兜底解析）。fish 和 nushell 各需自己的
dispatcher（`alias.fish` / `alias.nu`）；PowerShell 使用 `alias.ps1` 和
`alias-fallback.ps1`。

```sh
VER=0.4.0                      # 与发布 tag 一致
DIR="${XDG_DATA_HOME:-$HOME/.local/share}/aliasc"
mkdir -p "$DIR"
tmp=$(mktemp)
curl -fL --retry 3 -o "$tmp" \
  "https://github.com/dodorz/aliasc/releases/download/$VER/aliasc-x86_64-unknown-linux-musl.zip"
unzip -o -d "$DIR" "$tmp"       # 没有 unzip？python3 -m zipfile -e "$tmp" "$DIR"
rm -f "$tmp"
chmod +x "$DIR/aliasc" "$DIR/alias-fetch.sh"

mkdir -p ~/.config
printf '[Common]\nhi=echo hello @1\n' > ~/.config/alias
```

然后在 profile 里加一行：

```sh
. "${XDG_DATA_HOME:-$HOME/.local/share}/aliasc/alias.sh"
```

默认数据目录是连 `dash` 也能自行找到的兜底位置——`dash` 无法报告自己被 source
的路径。glue 放在其他目录时 bash/zsh 仍能自定位；`dash` 则需要导出
`ALIASC_LIB_DIR`。启用时不要求 `aliasc` 在 `PATH` 上（glue 会用旁边的副本），但
`aliasc run` 需要。

发布产物：拿不准时选 **musl** 包。`-gnu` 构建要求较新的 glibc；fetcher 在旧 glibc
上会优先选 musl，gnu 二进制无法运行时也会改用 musl，发布包安装器不会做这个替换。

## 启用

每个 shell 一行，然后重开 shell（或重新 source profile）：

| Shell | profile 中的一行 | 产物 |
| --- | --- | --- |
| bash | `eval "$(aliasc init bash)"` | `alias.bash` |
| zsh | `eval "$(aliasc init zsh)"` | `alias.zsh` |
| sh、dash | `eval "$(aliasc init posix)"` | `alias.posix` |
| fish | `aliasc init fish \| source` | `alias.fish` |
| nushell | `source ~/.cache/aliasc/alias.nu`（先执行一次 `aliasc init nu`） | `~/.cache/aliasc/alias.nu` |
| PowerShell 5.1 / 7+ | `Invoke-Expression (& aliasc init pwsh)` | `alias.pwsh.ps1` 或 `alias.powershell.ps1` |
| cmd.exe + Clink | `aliasc init cmd > "%LOCALAPPDATA%\clink\aliasc.lua"`（一次） | `alias.cmd` + `aliasc-runtime.cmd` + `alias.lua` |

`aliasc init` 就是全部约定：先刷新产物，再只打印加载它的代码。是否需要刷新由
manifest 决定；stdout 必须干净，因为 profile 会直接 eval，编译提示和诊断一律走
stderr。`init` 失败时什么都不输出，截断的片段因此不可能被执行。

两个 shell 特有的注意点：

- **nushell** 在解析阶段就确定 `source` 的文件并缓存，不能 eval 动态生成的代码，
  且文件路径必须已经存在。先执行一次 `aliasc init nu`，然后在 `config.nu` 里保留
  字面量 `source ~/.cache/aliasc/alias.nu`。修改要等到下一个会话才生效；执行
  `aliasc init nu` 再 `source ~/.cache/aliasc/alias.nu` 可以刷新当前会话。（用了
  自定义 `--cache-dir` 时，改为保留 `init` 打印出的路径。）
- **PowerShell** 定义只面向 Windows 目标；Linux/macOS 上的 `pwsh` 会被拒绝。产物
  使用 `.ps1` 后缀，因为 PowerShell 只能 dot-source 可识别的脚本文件。

在已有会话里重新加载时，shell 能清理多少就清理多少：POSIX 启用代码会先
`unalias` 即将 source 的名字，PowerShell 会移除上一代函数，因此被删除的定义在
PowerShell 里不会残留。POSIX shell 中同名函数只是被覆盖；从源文件删掉的定义要等
新开一个 shell 才会消失。

## 别名源文件

默认路径 `~/.config/alias`（`ALIAS_FILE` 可覆盖）。最小示例：

```ini
[Common]
hi=echo hello @1
cat=?(bat, cat)
```

格式为 `name=body` 条目，按 `[Section]` 分组。分区标题和定义都按行解析；空行和
注释行会被忽略。

### 分区决定目标平台，而不是 shell

| 分区 | 生效条件 |
| --- | --- |
| `[Common]` | 始终 |
| `[UNIX]` | Linux 或 macOS |
| `[macOS]` | macOS |
| `[Ubuntu]` `[Debian]` `[Fedora]` `[Arch]` | 该发行版的 Linux |
| `[Windows]` | Windows（使用 legacy cmd 写法，见下文） |
| `[WSL]` `[GitBash]` `[MSYS2]` | Windows 目标，且环境匹配 |

平台来自 `--platform`（默认自动检测宿主）。Linux 上 `--distro auto` 读取
`/etc/os-release`（`ID` / `ID_LIKE`）；Windows 上 `--environment auto` 根据环境变量
识别 MSYS2 或 Git Bash。

一个值得记住的结果：只有平台也是 `auto` 时才会自动检测发行版/环境。交叉编译时请
显式传入（`--platform linux --distro ubuntu`、`--platform windows --environment
gitbash`）。在 WSL 里运行的 Linux 二进制报告的平台是 Linux，因此适用 `[UNIX]` 和
发行版分区；`[WSL]` 用于面向 Windows 的构建（环境可显式指定为 `wsl`）。

未知分区名会作为 warning 报告并保持不生效。以 shell 命名的分区（`[Bash]`、
`[Zsh]` 等）是保留名：只报 warning，永不生成——别名要么可移植，要么放进
`[Windows]` 的 legacy 写法。`Shell:<dialect>[...]` 模板形式则会被直接拒绝。

### 参数占位符

body 中可用：

| 占位符 | 含义 |
| --- | --- |
| `@1` … `@9` | 第 N 个参数 |
| `@*` | 全部参数（必须是不带引号的独立词） |
| `@@` | 字面量 `@` |

不含任何占位符的 body 会自动追加全部参数：`ll=ls -l` 等价于 `ll=ls -l @*`；一旦
body 里出现占位符，就严格按所写内容生成。

参数按各 shell 的方式转发（`"$@"`、`$argv`、`@AliasArgs`、`%1…%9`），引用与拆分
只在 shell 自己的规则里发生一次。

### 表达式

**`FirstAvailable(a, b, …)`**（简写 `?(a, b)`）选择第一个在 `PATH` 上确实存在的
*外部*可执行命令。每个会话只探测一次并缓存；全部候选都不存在时，别名以状态码
127 失败。候选可以是完整命令，允许带参数：

```ini
cat=FirstAvailable(
  bat --style=plain     # 首选
  cat                   # 兜底
)
```

**环境变量**用显式语句控制，而不是内联前缀（`FOO=bar cmd` 被视为不可移植并被
拒绝）：

```ini
work   = SetEnv(HTTPS_PROXY=http://127.0.0.1:7890)
nowork = UnsetEnv(HTTPS_PROXY HTTPS_PROXY)
proxied=WithEnv(HTTPS_PROXY=http://127.0.0.1:7890) curl @*
```

执行该别名时 `SetEnv`/`UnsetEnv` 改变当前会话；`WithEnv` 只对一条命令生效（POSIX
shell 中通过子 shell 实现）。不带 body 的 `WithEnv` 会把环境套在你传入的命令上：
`run=WithEnv(MODE=prod)` 使 `run cmd` 在 `MODE=prod` 下执行 `cmd`。

**`Seq(...)`** 把多条命令组合成一个定义，用逗号或换行分隔；命令前加 `&` 表示异步
执行：

```ini
init=Seq(
  mkdir -p ~/.cache/app
  &app --warmup
  app @*
)
```

**命令**支持管道（`|`）、输入重定向（`<`）、输出重定向（`>`、`>>`、以及 `2>` 这类
带编号的形式）和文件描述符复制（`2>&1`）。`${NAME}` 读取环境变量，`$(...)` 插入
命令替换，`'…'` 和 `"…"` 引用字面量，嵌套的别名会被递归解析。

可移植 body 中禁止：`;`、`&&`、`||`、反引号，以及不带花括号的 `$NAME`。需要顺序
执行时用 `Seq`，读取环境变量时用 `${NAME}`。

### 注释与多行

引号之外，`#` 开始注释；行首（忽略空白后）为 `;` 也是注释。括号尚未配平的定义可
跨多行书写，`FirstAvailable` 和 `Seq` 因此可以一行一个候选。续行会去掉首尾空白。

```ini
[Common]
pkg=?(apt-get, brew) @*    # 单行，带注释

tools=FirstAvailable(
  fd
  find                    # 括号内也可以注释
)
```

### 命名

名字大小写不敏感。数据库对同名定义只保留最后一个生效者，因此后出现的分区、后
include 的文件、以及 `alias.local` 都会覆盖较早的条目。POSIX 类 shell、fish 和
nushell 会同时生成源文件中的拼写和全小写变体；PowerShell 与 cmd 本身按大小写
不敏感的方式解析名字。

可生成的名字必须以 ASCII 字母或 `_` 开头，之后只能包含字母、数字、`_` 和 `-`。
`raw`、`alias-show`、`alias-search` 保留给内置工具。POSIX 保留字（`if`、`time`、
`export` 等）在 POSIX 类目标上会被拒绝。这些检查都在
写文件之前完成，因此无法生成的名字会让编译失败，而不是产出坏掉的启动代码。

### include 与本地覆盖

```ini
include "shared.alias"     # 路径相对于包含它的文件
```

`include` 只允许出现在顶层（第一个分区之前），可以嵌套，并会被 manifest 记录为
输入。文件缺失只是 warning；循环包含是 error。

源文件旁的 `alias.local` 会自动追加。它可以在没有分区的情况下定义名字，是存放
机器本地覆盖的地方，不建议提交到仓库：

```ini
# ~/.config/alias.local
pkg=apt-get @*
```

优先级从低到高：ShortcutMap、主源文件及其 include、`alias.local`。
`--no-local` 会忽略 `alias.local`。

### `[Windows]` 兼容写法

`[Windows]` 下不以 `SetEnv(`/`UnsetEnv(`/`WithEnv(` 开头的定义不会按可移植 DSL
解析，而是作为 cmd.exe 命令文本原样传递。在 cmd 后端它们通过生成的 runtime 执行，
参数会被转发（`@*` 变成 `%1…%9`，body 完全没提参数时自动追加）；其他 shell 则把
字面 body 包装成 `cmd.exe /d /c "<body>"`。

这是为 cmd 专有定义准备的兼容通道，不是可移植写法。若希望各 shell 行为一致，
请写可移植版本。

## 绕过别名

每个产物都提供统一的逃生口：

```sh
raw ls -la                    # 直接运行外部命令，不走别名
```

各 shell 原生的写法也有效：`command ls`（POSIX shell、fish）、`^ls`（nushell）、
`ls.exe` 或 `& (Get-Command ls -CommandType Application).Path`（PowerShell）、
`cmd /c ls`（cmd）。在 POSIX shell 里 `\ls` *不是* 绕过——aliasc 生成的是函数，
反斜杠只影响 alias 展开。

如果定义的第一条命令词就是它自己的名字，编译器会自动把它标记为外部调用，因此
下面这种写法不会递归：

```ini
ls=ls --color=auto
```

每个 shell 还带两个检查工具：

```sh
alias-show                 # 列出已加载的别名
alias-search pkg           # 输出某个别名的 name:、section:、definition:
```

## ShortcutMap（可选）

一个 YAML 文件（默认 `~/.config/ShortcutMap.yaml`，不存在则找源文件旁的同名文件）
在编译期被展开成普通定义。它是数据，不是运行期机制。

```yaml
Config:
  Foo: ~/.foo                  # → EditFooConfig  （${EDITOR} 打开路径）

History:
  Bash: ~/.bash_history        # → EditBashHistory（${EDITOR} 打开路径）

Log:
  App: /var/log/app.log        # → ViewAppLog     （${LOGVIEWER} 打开路径）

aliases:                       # 自由 DSL 通道
  Custom: printf custom

Forward:                       # 读取 ~/.ssh/config 的 Host 条目
  host:
    whitelist: [mac, "*.lan"]  # 默认选中所有具体 Host，支持 * 和 ?
    blacklist: ["*.corp"]
    blacklist_users: [git]
  port:
    Jellyfin:
      remote_port: 8096
      local_port: 18096
    VNC: 5900                  # 直接写端口号是简写形式
```

细节：

- `Config`/`History` 使用 `$EDITOR`，`Log` 使用 `$LOGVIEWER`。这些值按数据处理，
  进入 DSL 前会被引用，因此 Windows 路径中的反斜杠保持原样。
- `aliases` 的值是 DSL body，不是被引用的数据。
- `Forward` 为选中的每个 SSH 主机生成
  `ssh -N -o ExitOnForwardFailure=yes -L … <host>`。默认选中 `~/.ssh/config` 中
  所有具体 `Host`（含 `*`、`?`、`!` 的条目会跳过）。`host.whitelist` 用给定的
  名字或通配符（`*`、`?`）生成候选集；`host.blacklist` 再排除匹配的主机，
  `host.blacklist_users` 排除 SSH `User` 匹配的主机。白名单和主机黑名单都同时
  匹配 SSH 名和名字片段，最终结果是 `whitelist - blacklist`（省略 `whitelist`
  时就是 `所有主机 - blacklist`）。`whitelist`、`blacklist`、`blacklist_users`
  也接受不带方括号的单个模式；旧名 `exclude_hosts`/`exclude_users` 仍按
  `blacklist`/`blacklist_users` 读取。
- `host.whitelist` 还支持 `ssh 名: 名字片段` 映射。它只是针对精确 SSH 名的
  生成名前缀覆盖：`mac.lan: Mac` 会生成 `ForwardMacSyncthing`，而不是默认的
  `ForwardMacLanSyncthing`。映射的键必须是精确名字，不能是通配符。
- `port` 把每个软件名映射到端口号，或映射到带
  `port`/`remote_port`、`local_port`、`bind`、`remote_host` 的对象。直接写
  `Forward: {Syncthing: 8384}` 是对所有主机、不带过滤的简写。生成的名字是
  `Forward<HostFragment><App>`（`github.com` → `GithubCom`）。`Forward` 的值若
  两种形状都不匹配，报错会指向真正出错的字段，而不是笼统的 enum 不匹配。
- 同名定义若出现在源文件或 `alias.local` 中，以它们为准。
- 该文件及它读取的 SSH 配置都会成为被跟踪输入，变化会触发重新编译。
  `--shortcut-map PATH` 覆盖查找路径，`--no-shortcut-map` 完全关闭。

## 命令行

```
aliasc init     <shell> [--source] [--cache-dir] [--platform] [--distro] [--environment] [--force] [--print-artifact-path]
aliasc compile  --shell S --source FILE --output FILE [上下文选项]
aliasc validate --shell S --source FILE [上下文选项]
aliasc list     --shell S --source FILE [--format name|tsv] [上下文选项]
aliasc search   --shell S --source FILE PATTERN... [上下文选项]
aliasc explain  --shell S --source FILE NAME [上下文选项]
aliasc run      [--source FILE] [上下文选项] NAME [ARGS...]
```

上下文选项包括 `--platform`、`--distro`、`--environment`、`--no-local`、
`--shortcut-map PATH` 和 `--no-shortcut-map`。`--source` 在检查类命令中必填，在
`init`/`run` 中可选，默认依次取 `$ALIAS_FILE`、`~/.config/alias`。

| 命令 | 作用 |
| --- | --- |
| `init` | 刷新 `<shell>` 的产物，并打印加载它的代码。`--print-artifact-path` 只打印路径；`--force` 无条件重编译。 |
| `compile` | 把产物写到 `--output`，并在旁边写 `<output>.manifest.json`。cmd 还会同时写入 `aliasc-runtime.cmd` 和 `alias.lua`。 |
| `validate` | 解析源文件并打印诊断，不写任何文件。 |
| `list` | 列出目标上下文中生效的名字；`--format tsv` 输出 `名字<TAB>定义`（定义已展平、控制字符已转义）。 |
| `search` | 名字同时包含所有 PATTERN（大小写不敏感）时，输出 `名字<TAB>来源位置`。 |
| `explain` | 输出一个别名的 `name`、`source` 和 `mode`（`portable` 或 `legacy-cmd`）。 |
| `run` | 在 shell 之外执行一个定义（见下文）。 |

诊断格式为 `文件:行:列: error|warning: 消息`，随后给出出错行和插入符；跨 include
时还会打印包含栈。解析失败的定义会被报告并跳过，源文件其余部分仍继续编译——对
`init` 来说这是有用的行为，否则一个笔误就会连累所有正常别名。

产物名：`alias.posix`、`alias.bash`、`alias.zsh`、`alias.fish`、`alias.nu`、
`alias.pwsh.ps1`、`alias.powershell.ps1`；cmd 使用 `alias.cmd`、
`aliasc-runtime.cmd`、`alias.lua` 三个文件。缓存目录为 `$ALIASC_CACHE_DIR`，否则
是 `${XDG_CACHE_HOME:-~/.cache}/aliasc`。

## 在 shell 之外运行别名

shell 函数无法跨进程边界，直接 exec 程序的父进程看不到它们：`sudo`、`env`、
`xargs`、cron、`ssh host cmd`。`aliasc run` 填补这条缝：按当前目标上下文解析定义
（包含分区、`FirstAvailable` 探测、`WithEnv`），然后在一个全新的 `sh` 中执行。

```sh
sudo aliasc run update-system
sudo aliasc run pip -- install -U rich
sudo "$(command -v aliasc)" run backup   # brew 的 bin 不在 sudo secure_path 时
```

名字之后的参数会转发给别名；`--` 可以写，但不是必须。子进程的退出状态就是 aliasc
的退出状态。`SetEnv`/`UnsetEnv` 定义没有可执行的命令，会被拒绝并给出说明。此功能
要求 `PATH` 上有 POSIX `sh`（Windows 上由 Git for Windows 提供）。远程主机属于
部署问题：它们需要自己的 aliasc 或一个 shim。

## Glue 与降级路径

包管理器把 `aliasc` 放进 `PATH`，这些文件都用不到。glue 是给发布包和手动安装准备
的。每个 dispatcher 都接受 `ALIASC_BINARY`；否则会在自身旁边、`PATH` 上、或通过
fetcher 查找编译器。

| 文件 | 作用 |
| --- | --- |
| `alias.sh` / `alias.fish` / `alias.nu` / `alias.ps1` | 各 shell 的启用脚本：运行 `aliasc init <shell>` 并加载其 stdout；失败时复用最后一份可用产物，再不行则（仅 POSIX/PowerShell）使用降级解析器。 |
| `alias-fetch.sh` | 引导下载器：`--print-binary-path` 打印路径；按平台下载编译器（curl → wget，glibc/musl 判断）到二进制缓存。 |
| `alias-fallback.sh` | 降级 POSIX 解析器，仅在没有编译器也没有产物时使用。 |
| `alias-fallback.ps1` | 面向 5.1/7+ 的 PowerShell 等价物：分区、`include`、多行 body、`FirstAvailable`、`SetEnv`/`UnsetEnv`/`WithEnv`、管道、`${ENV}`、`@N`/`@*`、`\cmd`。 |
| `alias-install.sh` / `alias-install.ps1` | 发布包安装器：把 glue（及编译器）复制到一个目录，写入启用行；`--uninstall` 反向执行。 |

各种情况下的行为：

| 情况 | POSIX | fish / nushell / PowerShell |
| --- | --- | --- |
| 有编译器，manifest 新鲜 | 加载产物 | 加载产物 |
| 有编译器，manifest 过期 | 重新编译后加载 | 重新编译后加载 |
| 无编译器，产物存在 | 复用最后一份可用产物 | 复用最后一份可用产物 |
| 无编译器，无产物 | 用 `alias-fallback.sh` 解析 | PowerShell 用 `alias-fallback.ps1`；fish/nushell 不加载别名并给出提示 |

`cmd.exe` 没有 `eval`，因此 `aliasc init cmd` 打印一个 Clink Lua stub，由它加载
生成的 `alias.lua`。stub 会在 Clink 执行命令行前把别名名改写成
`call "<runtime>" NAME …`。只用普通 cmd.exe 的话，也可以使用
`doskey /macrofile="<--print-artifact-path 给出的路径>"`。别名表在编译时固化进
Lua，所以修改源文件后要重新执行重定向
（`aliasc init cmd > "%LOCALAPPDATA%\clink\aliasc.lua"`）。

## 环境变量

| 变量 | 使用方 | 含义 |
| --- | --- | --- |
| `ALIAS_FILE` | 编译器、glue | 别名源文件路径（默认 `~/.config/alias`） |
| `ALIASC_CACHE_DIR` | 编译器、glue | 产物缓存（默认 `${XDG_CACHE_HOME:-~/.cache}/aliasc`） |
| `ALIASC_LIB_DIR` | glue | glue 所在目录；通常自动定位 |
| `ALIASC_BINARY` | glue | 指定编译器，跳过 PATH/同目录/fetcher 搜索 |
| `ALIASC_FETCHER`、`ALIASC_FALLBACK` | glue | 引导下载器与降级解析器的显式路径 |
| `ALIASC_BINARY_CACHE_DIR` | fetcher | 编译器下载缓存（默认 `…/aliasc/bin`） |
| `ALIASC_REPOSITORY`、`ALIASC_RELEASE` | fetcher | 下载来源（默认 `dodorz/aliasc`、`latest`） |
| `ALIASC_PLATFORM` | PowerShell 启用脚本 | 编译目标平台（PowerShell 必须为 `windows`） |
| `ALIASC_SSH_CONFIG` | 编译器 | ShortcutMap `Forward` 读取的 SSH 配置 |
| `ALIASDSL_NOLOAD=1` | glue | 不加载任何别名（便于临时测试） |
| `XDG_CACHE_HOME` | 编译器、glue | 产物缓存的基础目录 |
| `XDG_DATA_HOME` | glue | 默认安装/数据目录的基础目录 |

## 故障排查

- **什么都没加载，也没有报错。** 手动运行 `aliasc init <shell>`。最常见的原因是
  源文件不存在；`init` 会把错误写到 stderr 并以非零状态退出。
- **修改不生效。** manifest 比较 mtime 和大小；同大小、同时间戳的重写可能被漏掉，
  用 `init --force`。nushell 的修改要到下一个会话；cmd 需要重新执行 Clink 重定向。
- **提示 `cannot be emitted` 或保留字。** 目标 shell 无法表达该定义（非法字符或
  POSIX 保留字）。改名，或把它放进合适的目标分区。
- **PowerShell 拒绝编译。** `powershell`/`pwsh` 产物要求 Windows 目标；交叉编译时
  用 `--platform windows`。
- **引导下载失败。** `alias-fetch.sh` 需要 `curl` 或 `wget` 以及网络；发布包自带
  编译器，可以完全离线。
- **`dash` 找不到 glue。** 它无法报告自身路径；把 glue 放在数据目录，或导出
  `ALIASC_LIB_DIR`。
- **产物在哪里？** `aliasc init <shell> --print-artifact-path`。
- **`aliasc run` 失败。** 它通过 `sh` 执行；Windows 上意味着 `PATH` 中要有 Git for
  Windows（或其他 POSIX sh）。

## 构建与发布

```sh
cargo build --release        # target/release/aliasc
cargo test                   # 单元测试 + 基于 fixture 的集成测试
```

使用稳定版 Rust。需要 bash、zsh、fish、nushell 或 pwsh 的集成测试会在对应 shell
缺失时自动跳过。

版本只有一个事实源：`Cargo.toml`（`Cargo.lock` 必须一致）。`build.rs` 把它嵌入为
`ALIASC_VERSION`，并拒绝任何非 `MAJOR.MINOR.PATCH` 的版本。每次 push 都会构建全部
目标；匹配的 `MAJOR.MINOR.PATCH`（可带 `v` 前缀）tag 会发布裸二进制、各平台
`.zip` 和 `checksums.txt`。目标平台：Linux x64（gnu + musl）、macOS Intel/Apple
Silicon、Windows x64/x86/ARM64、Android ARM64（Termux）。

由于 Homebrew formula 指向发布产物，顺序是先发布 release，再提交 formula 的
版本/校验和更新。Scoop manifest 同理。

## 许可

MIT
