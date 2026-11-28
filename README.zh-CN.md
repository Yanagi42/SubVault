# SubVault

[English](./README.md) · **简体中文**

**把你的订阅计划、优惠涨价节点、发票原件、硬件保修和软件密钥收进同一个本地加密金库。**

SubVault 将 SHA-256 原始文件存证与订阅管理合二为一，支持多阶段促销与试用定价、跨币种归一化统计，以及可选的多邮箱只读 IMAP 同步。所有解析、存储与计算都在本机完成，无需云端账号、银行密码或邮箱 OAuth 授权。

[![CI](https://github.com/Yanagi42/SubVault/actions/workflows/ci.yml/badge.svg)](https://github.com/Yanagi42/SubVault/actions/workflows/ci.yml)
[![Deploy Demo](https://github.com/Yanagi42/SubVault/actions/workflows/pages.yml/badge.svg)](https://github.com/Yanagi42/SubVault/actions/workflows/pages.yml)
![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange)
![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)
![Storage](https://img.shields.io/badge/storage-SQLite%20WAL%20%2B%20SHA--256%20%2B%20XChaCha20--Poly1305-047857)

**[在线静态演示](https://yanagi42.github.io/SubVault/)** · **[下载发布版](https://github.com/Yanagi42/SubVault/releases)** · **[发布说明](./RELEASE_NOTES.md)** · **[更新日志](./CHANGELOG.md)** · **[路线图](./docs/ROADMAP.md)** · **[格式 1–4 存证规范](./docs/SPEC-zh.md)** · **[安全策略](./SECURITY.md)**

> **界面语言说明：** `subvault-app` 图形工作台默认提供**简体中文**界面，原生解析**中英文**发票、收据、数电票以及支付宝/微信/银行对账单；`subvault` 命令行工具和纯静态 `web/` 演示站为英文界面。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./docs/screenshots/workbench-night.png">
    <source media="(prefers-color-scheme: light)" srcset="./docs/screenshots/workbench-gallery.png">
    <img alt="SubVault 本地工作台总览" src="./docs/screenshots/workbench-gallery.png" width="100%">
  </picture>
  <sub>本地加密工作台（<code>subvault-app</code>）：主币种月均开销、续费与优惠涨价主动预警、混合资产卡片 · 查看原图：<a href="./docs/screenshots/workbench-gallery.png">浅色主题</a> · <a href="./docs/screenshots/workbench-night.png">深色主题</a></sub>
</p>

## SubVault 能做什么

市面上的记账与订阅工具往往面临两难：要么要求绑定银行卡或邮箱 OAuth 并丢弃原始票据，要么只能自己维护电子表格，遇到多币种账单和限时低价订阅很快就会失真。SubVault 将原始凭证妥善封存，同时把真实的续费节奏和价格变化算清楚。

### 1. 原始凭证存证与订阅计划解耦
每一份导入的 PDF、邮件、对账单或截图都以内容寻址方式原样保存在 `objects/obj_<id>` 中，通过 SHA-256 校验完整性；在 Format 6 密码加密账本下，文件与敏感记录统一使用 `Argon2id` + `HKDF-SHA256` + `XChaCha20-Poly1305` 加密。即使把文件改名后重复导入，系统也会通过带密钥的 HMAC-SHA256 自动识别并复用已有对象，避免重复计费，也不会覆盖你的人工修改。

订阅计划独立存放在加密表（`subscriptions` 与 `subscription_price_phases`）中，并与关联账单保持追溯关系：
- **贴合实际的续费节奏：** 支持周付、月付、季付、半年付、年付、两年付以及自定义周期（每 N 天/周/月/年）；可区分自动续费与到期不续的预付卡，记录多人合租的个人分摊比例与合约锁定期，并支持一键暂停或标记取消续费。
- **多阶段促销与免费试用：** 直接填写前几期低价（如前 3 个月 ¥15/月、之后恢复 ¥45/月）或免费试用转正计划。系统会推算准确的未来 12 个月实际支出，在日历上标出涨价日期，跳过已知促销恢复原价的误报，同时继续捕捉计划外涨价和未声明的 $0 试用转付费扣款。
- **主动预警雷达：** 提前汇总 7 天内试用期到期、14 天内优惠涨价、7 天内即将扣费、异常涨价、硬件保修到期、待报销发票，以及真实的 SHA-256 原件完整性异常。

### 2. 跨币种归一化统计，同时保留原件真实币种
每个账本都可保存独立的主统计币种（默认 `CNY`）与 13 种货币的离线参考汇率（`CNY`、`USD`、`EUR`、`GBP`、`JPY`、`HKD`、`CAD`、`AUD`、`SGD`、`TWD`、`KRW`、`CHF`、`TRY`），并在加密账本中一并加密落盘。总览月均、日历月度汇总、默认聚焦周期订阅的统计视图（支持勾选「排除已报销」，避免一次性大额硬件拉扁订阅曲线）以及 12 个月取消模拟器都会折算为主币种展示，点开即可查看原始币种明细。证据抽屉中的原始凭证与所有导出文件始终保持原币种数值不变。

### 3. 纯 Rust 多格式本地解析与多邮箱只读 IMAP 同步
所有文件解析均由纯 Rust 静态引擎在内存上限内完成，不启动无头浏览器，也不执行脚本：
- **票据与邮件：** 支持中英文 PDF 发票（含 `/ObjStm`、PNG/TIFF 预测器、`/ToUnicode` 中文字符映射、Form XObjects、UTF-16BE）、中国数电票 `.xml`、容错 HTML5 静态邮件回执（`UTF-8` / `GB18030` / `UTF-16`），以及 `.eml` / `.mhtml` 归档文件。
- **交易流水：** 内置结构化 `.csv` / `.xlsx` 对账单解析器，兼容支付宝、微信支付、PayPal、Stripe 及常见国内外银行卡账单；可按行挑选记录加入账本，自动过滤退款与已关闭交易。
- **可选多邮箱只读 IMAP 同步：** 使用邮箱应用专用密码从本机直连拉取账单邮件。客户端在协议层严格只读（仅发送 `EXAMINE` 与 `BODY.PEEK[...]`，强制 `rustls` TLS 校验证书，支持 HTTP `CONNECT` 与 SOCKS5/SOCKS5h 本地代理，单封上限 8 MiB）。内置 10 个邮箱预设（Gmail、QQ 邮箱、163、126、iCloud、腾讯企业邮、阿里企业邮、Fastmail、自定义 IMAP，以及针对 Outlook/M365 的 OAuth2 说明），支持多邮箱顺序批量同步、PDF 附件自动拆解入库与 CLI 命令 `subvault sync-mail --all`。

### 4. 可验证离线退出、本地脱敏与原生 Windows 桌面版
既可以直接运行单文件 `subvault-app` 本地工作台（仅监听 `127.0.0.1`），也可以在 Windows 上构建单文件原生 WebView2 桌面应用（`desktop/`，`SubVault.exe`）。你可以随时导出防公式注入的 Excel `.csv` 台账，或生成包含 `records.json`、`facts.csv`、`manifest.json` 和 `originals/` 的离线退出包，并通过 `subvault verify-package` 脱离账本独立验真。遇到版式解析异常需要反馈样本时，`subvault redact` 可在本地一键脱敏个人敏感信息。

## 工作台界面一览

<table>
  <tr>
    <td width="50%">
      <a href="./docs/screenshots/workbench-calendar.png"><img src="./docs/screenshots/workbench-calendar.png" alt="带优惠恢复原价标记的续费日历" width="100%"></a>
      <br><strong>阶段定价与续费日历</strong> — 按月推演未来扣费，在涨价月份标注恢复原价节点（<code>↑ ¥45.00</code>）并汇总当月折合支出。
    </td>
    <td width="50%">
      <a href="./docs/screenshots/workbench-insights.png"><img src="./docs/screenshots/workbench-insights.png" alt="按周期订阅筛选的跨币种统计与取消模拟器" width="100%"></a>
      <br><strong>分域统计与取消模拟器</strong> — 默认聚焦周期订阅，不被一次性硬件消费拉偏趋势，并按真实阶段价格测算取消后 12 个月可省金额。
    </td>
  </tr>
  <tr>
    <td width="50%">
      <a href="./docs/screenshots/workbench-drawer.png"><img src="./docs/screenshots/workbench-drawer.png" alt="证据抽屉与原件 PDF SHA-256 校验" width="100%"></a>
      <br><strong>证据抽屉与原件核验</strong> — 内嵌预览原始 PDF、邮件与图片，展示 SHA-256 校验状态、可选单张发票覆盖期与可撤销修订历史。
    </td>
    <td width="50%">
      <a href="./docs/screenshots/workbench-mail.png"><img src="./docs/screenshots/workbench-mail.png" alt="多邮箱只读 IMAP 批量同步" width="100%"></a>
      <br><strong>多邮箱只读 IMAP 同步</strong> — 同时管理个人与工作邮箱，分别设置默认归属账号与筛选条件，一键批量预览并提取 PDF 附件。
    </td>
  </tr>
</table>

<details>
<summary>查看纯静态网页演示站截图（<code>web/</code>，内置 T0 合成测试语料）</summary>

<table>
  <tr>
    <td width="50%">
      <a href="./docs/screenshots/ledger-overview.png"><img src="./docs/screenshots/ledger-overview.png" alt="静态演示站总览与 PDF 哈希" width="100%"></a>
      <br><strong>浏览器端台账与 PDF 哈希解析</strong>
    </td>
    <td width="50%">
      <a href="./docs/screenshots/dedup-and-audit.png"><img src="./docs/screenshots/dedup-and-audit.png" alt="静态演示站 SHA-256 防重与冲突审计" width="100%"></a>
      <br><strong>SHA-256 防重与金额冲突审计</strong>
    </td>
  </tr>
</table>

</details>

## 系统架构

```mermaid
flowchart LR
    subgraph Inputs["本地数据来源"]
        I1["PDF 发票与数电票 XML"]
        I2["HTML、EML 与 MHTML 邮件回执"]
        I3["CSV 与 XLSX 交易对账单"]
        I4["只读 IMAP 同步 (EXAMINE / PEEK)"]
        I5["票据截图与手动订阅计划"]
    end

    subgraph Core["Rust 核心引擎 (src/)"]
        L["单写者文件锁<br/>flock / LockFileEx + 幂等日志"]
        C["Format 6 信封加密<br/>Argon2id + HKDF-SHA256 + XChaCha20-Poly1305"]
        O["内容寻址对象库<br/>objects/obj_* (SHA-256 / HMAC 防重)"]
        E["纯 Rust 静态解析器<br/>PDF / XML / HTML DOM / MIME / CSV / XLSX"]
        D["SQLite 3.46 WAL 台账<br/>sources · facts · decisions · subscriptions · prefs"]
    end

    subgraph Surfaces["本地界面与离线退出"]
        A["subvault-app 与 Windows 桌面版 (desktop/)<br/>127.0.0.1 + 256 位会话令牌 + 严格 CSP"]
        X["CLI 与离线验真<br/>export · verify-package · review · redact · sync-mail"]
        W["纯静态演示站 (web/)<br/>合成语料 · 浏览器 SHA-256 与 ZIP 导出"]
    end

    Inputs --> L --> C --> O
    C --> D
    O --> E --> D
    D --> A
    D --> X
    Inputs -. "合成语料镜像" .-> W
```

## 快速开始

### 1. 启动本地图形工作台（`subvault-app`）
前往 **[Releases](https://github.com/Yanagi42/SubVault/releases)** 下载便携压缩包，或从源码编译（`cargo build --release --locked`）后运行：
- **Windows：** 双击 `subvault-app.exe`（或在终端运行 `.\target\release\subvault-app.exe`）
- **Linux：** 运行 `./subvault-app`（或 `./target/release/subvault-app`）
- **通过命令行启动：** `subvault app`

打开工作台后，可以初始化密码加密的 Format 6 账本（自动生成离线 `SVRK-...` 恢复密钥）或系统盘免密账本；点击「载入示例数据」即可体验完整功能并随时一键清除，也可以直接拖入票据文件夹、配置只读 IMAP 邮箱或导出离线备份包。

### 2. 构建原生 Windows 桌面版（`desktop/`）
如需将工作台打包为单文件 Windows WebView2 桌面应用（`dist\SubVault.exe`）并自动执行无头自检：
```powershell
pwsh -File scripts/package-desktop-windows.ps1
# 如需同时复制到桌面，可追加 -InstallToDesktop 参数
```

### 3. 零安装体验静态网页演示
直接访问 **[https://yanagi42.github.io/SubVault/](https://yanagi42.github.io/SubVault/)**，在浏览器中测试 12 份合成样本的 SHA-256 重复文件识别、人工修正与撤销、原生导出目录验真（`Open Native Export`）以及离线 `.zip` 打包下载。

### 4. 从源码构建与测试

**环境依赖：** Rust `1.88+`、Python `3`、Node.js `20+`（用于网页演示与跨端互操作测试），Linux 环境还需安装 `sqlite3` 与 `gcc`。

**Linux：**
```bash
python3 synthetic/generate_corpus.py --check
SUBVAULT_GIT_SHA=$(git rev-parse HEAD) cargo build --release --locked
SUBVAULT_GIT_SHA=$(git rev-parse HEAD) cargo test --locked -- --test-threads=1
node --check app/app.js && node scripts/test-web.mjs
```

**Windows (`pwsh`)：**
```powershell
python synthetic/generate_corpus.py --check
$env:SUBVAULT_GIT_SHA = (git rev-parse HEAD)
cargo build --release --locked
cargo test --locked --lib --test windows_native --test format6_crypto --test mail_sync_e2e --test redact --test real_bills --test workbench_e2e --test pdf_bill --test verify_package --test review_sheet --test review_snapshot -- --test-threads=1
node --check app/app.js; node scripts/test-web.mjs
```

**打包便携发布包：**
```bash
# Linux x86_64
bash scripts/package-release.sh

# Windows x86_64 (pwsh)
pwsh -File scripts/package-release-windows.ps1
```

### 5. 命令行上手流程

```bash
# 1. 初始化加密 Format 6 账本（禁止命令行明文传密码，需通过文件/标准输入/环境变量传入）
./target/release/subvault init \
  --vault /tmp/my-vault --format 6 --protection passphrase \
  --passphrase-file ./passphrase.txt --recovery-key-out /tmp/recovery-key.txt

# 2. 导入票据或对账单（支持 `pdf`、`html`、`csv`、`xlsx` 或 `sync-mail --all`）
./target/release/subvault pdf \
  --vault /tmp/my-vault --command-id cmd-pdf-1 \
  --source ./synthetic/corpus/originals/v-2026-09-receipt.pdf \
  --passphrase-file ./passphrase.txt

# 3. 导出 SHA-256 可验证离线退出包，并脱离账本独立核验
./target/release/subvault export \
  --vault /tmp/my-vault --out /tmp/my-export-pack \
  --acknowledge-plaintext yes --passphrase-file ./passphrase.txt
./target/release/subvault verify-package --package /tmp/my-export-pack

# 4. 生成锁定一致的纯文本复核清单，或导出脱敏模板
./target/release/subvault review --vault /tmp/my-vault --out /tmp/review.txt \
  --package /tmp/my-export-pack --passphrase-file ./passphrase.txt
./target/release/subvault redact --vault /tmp/my-vault --source-id <src_id> \
  --out /tmp/redacted.txt --redact-term "MyName" --passphrase-file ./passphrase.txt
```

*（如果使用系统全盘加密免密模式，可将参数改为 `--format 6 --protection os-disk`。命令行还提供 `subvault mail-accounts` 与 `subvault sync-mail --all` 查看或同步已保存的只读 IMAP 邮箱。）*

## 仓库目录结构

| 路径 | 说明 |
| --- | --- |
| `src/` | Rust 核心引擎：SQLite WAL 存储、Format 6 AEAD 加密（`crypto.rs`）、订阅与阶段定价计算（`subscriptions.rs`）、PDF/HTML DOM/MIME/XML/CSV/XLSX 静态解析器、只读 IMAP4rev1 客户端（`mail_imap.rs`）、追加式人工决策链、离线退出/验真/复核/脱敏模块，以及本地回环 `subvault-app` 服务 |
| `app/` | 内嵌本地图形工作台前端（`index.html`、`styles.css`、`app.js`），由 `subvault-app` 仅在 `127.0.0.1` 提供服务 |
| `desktop/` | 原生 Windows WebView2 单文件桌面外壳（`tao` + `wry`，标题栏主题同步与 `--self-test` 自检） |
| `tests/` | 28 套集成与回归测试（Format 1–6 隔离、AEAD 加密与篡改验证、多邮箱 IMAP 同步、中英文真实账单、工作台 E2E、PII 脱敏、崩溃恢复钩子、Linux `renameat2` 与 Windows `LockFileEx`/`FileIdInfo`） |
| `web/` | 零依赖纯静态网页演示站（`index.html`、`app.js`、`engine.js`、`demo-data.js`、`pdf.js`、`zip.js`、`styles.css`） |
| `synthetic/` | 确定性 T0 合成测试语料生成器与校验夹具 |
| `scripts/` | 便携包与桌面版打包脚本（`package-release.sh`、`package-release-windows.ps1`、`package-desktop-windows.ps1`）、Web/CLI 互操作测试（`test-web.mjs`）及截图脚本 |
| `docs/` | 高清工作台与演示站截图（`docs/screenshots/`）、版本路线图（`docs/ROADMAP.md`）以及冻结的 Format 1–4 存证规范（`docs/SPEC-zh.md`） |

## 已验证保障与明确边界（`v0.1.0`）

- **加密与格式隔离：** 面向真实数据的 Format 6（`SUBVAULT_VAULT`）与合成测试用的 Format 1–5 严格隔离。密码模式下，`objects/`、`staging/`、`journal/` 与 SQLite 敏感列（含订阅计划、偏好汇率与邮箱授权码）全部通过 `Argon2id` + `HKDF-SHA256` + `XChaCha20-Poly1305` 加密，开启 `PRAGMA secure_delete = ON`，数据密钥驻留于 `Zeroizing` 内存，`.zip` 导出全程在内存中完成，不落明文临时文件。
- **本地回环安全：** `subvault-app` 仅绑定 `127.0.0.1`，强制校验 256 位 `X-SubVault-Token`、`Host`/`Origin`/`Sec-Fetch-Site` 与 CSP 策略；邮件 HTML 预览运行在沙箱内；Excel `.csv` 导出自动转义危险公式前缀。
- **双平台实测验证：** 在 **Windows 11 NTFS (`x86_64-pc-windows-msvc`)** 上原生通过 153 项单元与集成测试（覆盖 `LockFileEx`、128 位 `FileIdInfo`、原子 `FileRenameInfo` 发布及 UNC 共享路径拒收），在 **Linux (`x86_64-unknown-linux-gnu`)** CI 上运行全部 28 套集成测试（覆盖 `flock`、`renameat2(RENAME_NOREPLACE)` 与父目录 `fsync`）。
- **`v0.1.0` 明确边界：** 不接入银行卡 API；暂不支持强制 OAuth2 的邮箱直连（已停用应用密码的 Outlook/M365 账号目前需手动导入 `.eml` 或 PDF）；扫描件与截图不做 OCR（原件完整保存，可在待整理队列中快速补录）；不提供云端同步服务。

冻结的 Format 1–4 存证核心契约（退出码 `0–21`）见 [`docs/SPEC-zh.md`](./docs/SPEC-zh.md)；Format 5–6（`EXIT_AUTH = 22`）、Windows 适配与工作台演进记录见 [`docs/ROADMAP.md`](./docs/ROADMAP.md)。

## 开源协议

本项目采用 **MIT 协议**（[`LICENSE-MIT`](./LICENSE-MIT)）与 **Apache-2.0 协议**（[`LICENSE-APACHE`](./LICENSE-APACHE)）双重许可，你可以任选其一使用。向本项目提交的贡献同样按此双重协议授权。
