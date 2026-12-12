# AgentOS Mall 本地实验

脚本在独立的 `AgentOS-Mall-Lab` WSL2 发行版中运行 Compose 项目 `agentos-mall-lab`。默认 VHDX、源码副本、构建缓存和实验凭据位于 `%LOCALAPPDATA%\AgentOS-Discovery-Lab\mall-023`。Docker 使用单独的 Unix socket `/run/agentos-mall/docker.sock` 和数据目录 `/var/lib/agentos-mall/docker`。

## 准备与启动

1. 使用 Studio 环境与组件准备 JDK 17、Maven、Node、Git 与 WSL2。
2. 在本目录运行 `pwsh -File fetch-sources.ps1` 检查三个 Git 提交并核对源码归档。
3. 运行 `pwsh -File provision-wsl.ps1` 创建专用发行版。脚本遇到同名发行版或现存实验 VHDX 时结束，已部署环境可直接运行下一步。WSL 出站较慢时，可通过 Windows 下载 Debian 签名索引和计划内软件包，在专用发行版中以本地 APT 源完成同一套包的校验和安装。
4. 运行 `pwsh -File build.ps1` 构建两个 Spring Boot JAR 和两个静态前端。使用现有 Windows 代理时，传入 `-WindowsProxyPort`。
5. 运行 `pwsh -File prepare.ps1` 生成实验凭据并复制该提交的初始化 SQL。默认占用 Windows 回环端口 18837 和 18838。数据库初始化在 Compose 专用 MySQL 命名卷内完成，应用账号获得本 schema 的业务 DML 权限，验收账号获得 SELECT 权限。
6. 运行 `pwsh -File start.ps1 -Action Dependencies` 拉取锁定镜像并等待服务健康。专用 Docker daemon 首次启动时可通过 `-RegistryProxy` 指定 WSL 可访问的现有 HTTP 代理地址。
7. 运行 `pwsh -File start.ps1` 部署应用与前端，脚本会等待两个页面返回 HTTP 200 和两个后台的 Actuator 返回 UP。
8. 从上游部署文档读取随固定版本提供的初始管理员密码，临时写入当前进程的 `AGENTOS_MALL_SEED_PASSWORD`。运行 `pwsh -File prepare-browser-credentials.ps1` 后，实验账号保存在私有 `run/browser-credentials.json`。黑盒探索者接收两个前端 URL 和这一凭据文件。 [上游部署文档](https://www.macrozheng.com/mall/start/mall_deploy_windows.html)

管理员页面为 `http://127.0.0.1:18837/`，H5 为 `http://127.0.0.1:18838/`。如更改预备脚本的端口参数，请使用本机实际配置。两个前端的构建参数将常规 API 指向同源 `/api`。H5 的 `VITE_USE_ALIPAY` 为 `false`，本机反向代理拒绝支付宝入口。Nginx 访问记录包含请求 ID、路径和耗时。

该项目运行 MySQL、Redis、MongoDB 和 RabbitMQ，使用商城主流程的 SQL 商品搜索。本轮范围允许使用静态商品试验图与订单主流程，独立搜索服务、对象上传服务和日志聚合可按后续用途部署。

## 核验路径

使用 `pwsh -File start.ps1 -Action Status` 检查专用 Compose 项目。独立数据库读回应采用容器中的只读配置文件 `/run/mall-audit.cnf`，使用 `mysql --defaults-extra-file=/run/mall-audit.cnf --batch --raw` 通过标准输入执行 SELECT。该文件由 `prepare.ps1` 写入实验目录由 Compose 只读挂载。

三份上游源码的许可证均为 Apache-2.0。对应 Git 包、SHA-256 和镜像摘要记录见 Compose 文件与部署证据。 [Mall](https://github.com/macrozheng/mall/tree/dcaa93b3150352e5044708d7211b5bed0af4509f) · [Admin Web](https://github.com/macrozheng/mall-admin-web/tree/81fc17e5a19f452bd854b106a9d59fa1ed5c7eac) · [App Web](https://github.com/macrozheng/mall-app-web/tree/b1eb3cde1d74fbf62e72195bafd9322c8149f4c8)

## 0.2.4 可靠性实验

重复订单和故障测试在 `AgentOS-Mall-Reliability-024` 上执行，使用 `agentos-mall-reliability-024` Compose 项目和 `%LOCALAPPDATA%\AgentOS-Discovery-Lab\mall-024`。管理端为 `127.0.0.1:18847`，H5 为 `127.0.0.1:18848`。0.2.3 的源码 checkout 和构建产物可作为只读输入。

1. 新实例运行 `provision-wsl.ps1 -ReliabilityLab -LabDirectory <mall-024>`。已有校验通过的 Debian 根文件系统和签名仓库缓存时，可分别传入 `-DebianArchive`、`-DebianMirrorRoot`。
2. 运行 `prepare.ps1 -ReliabilityLab -LabDirectory <mall-024> -ArtifactSource <独立源码父目录> -AdminPort 18847 -PortalPort 18848`。该步骤核对三个 Git 提交，并为新库生成专用凭据和只读核验账户。
3. 常规从固定摘要拉取镜像时，运行 `start.ps1 -ReliabilityLab -LabDirectory <mall-024> -ArtifactSource <源码父目录> -Action Dependencies`。若需从 Windows 获取镜像，可以对 Compose 中的每个固定摘要执行 `crane manifest --platform linux/amd64` 和 `crane pull --platform linux/amd64`，将 Docker tar 与 `{source,config,sha256}` 收据保存在新实验目录的 `registry` 中。随后运行 `import-reliability-images.ps1`，对照固定摘要、tar SHA-256 及 Docker config ID，再生成实验专用 Compose 覆盖文件。
4. 运行同一 `start.ps1` 的 `-Action Start`，等待两个页面响应 200、两个后端返回 UP。由本机实验管理员创建新的合成账号。0.2.4 使用单独的 Gateway 端口 18766，运行方法见 [多轮和故障测试](../../../pilot/checks/mall-campaign.md)。

镜像导入收据中的 `config` 是原始固定摘要对应平台清单里的 image config 摘要。Docker 从 tar 加载后按该 ID 核验，实验 Compose 按 ID 启动。Windows 获取镜像的方法见 [Crane 文档](https://github.com/google/go-containerregistry/blob/main/cmd/crane/doc/crane_pull.md)。
