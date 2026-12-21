@echo off
chcp 65001 >nul
rem Go bo tu chay khi mo may (do cai-tu-chay.cmd tao).
powershell -NoProfile -Command "Remove-Item -ErrorAction SilentlyContinue ([Environment]::GetFolderPath('Startup')+'\Virtual Office OS.lnk')"
echo Da tat tu chay khi mo may.
pause
