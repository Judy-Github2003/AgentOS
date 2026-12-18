@echo off
setlocal
chcp 65001 >nul
"%ProgramFiles%\nodejs\node.exe" "%~dp0query.cjs"
pause
