@echo off
setlocal
chcp 65001 >nul
set "LAB=%LOCALAPPDATA%\AgentOS-Discovery-Lab\integration-028"
if not exist "%LAB%\php\php.exe" goto :missing
if not exist "%LAB%\kanboard-1.2.58\data\db.sqlite" goto :missing
if not exist "%LAB%\lab.auth" goto :missing
if not exist "%~dp0router.php" goto :missing
set "DATABASE_URL="
echo Kanboard 1.2.58 / 127.0.0.1:18285
echo 仅限本机合成数据。保持窗口打开，按 Ctrl+C 结束本次实验。
cd /d "%LAB%\kanboard-1.2.58"
"%LAB%\php\php.exe" -c "%LAB%\php\php.ini" -S 127.0.0.1:18285 -t . "%~dp0router.php" 2>nul
if errorlevel 1 echo 请检查是否已有本地实验实例使用 18285 端口。
goto :eof
:missing
echo 未找到独立的本机测试环境。请参阅验收报告。
pause
exit /b 1
