@echo off
chcp 65001 >nul
rem G7.7 (tuy chon): tu mo Virtual Office OS (thu nho, khong mo trinh duyet) khi dang nhap Windows.
cd /d "%~dp0"
powershell -NoProfile -Command "$s=(New-Object -ComObject WScript.Shell).CreateShortcut([Environment]::GetFolderPath('Startup')+'\Virtual Office OS.lnk'); $s.TargetPath='%~dp0start.bat'; $s.Arguments='/an'; $s.WorkingDirectory='%~dp0'; $s.WindowStyle=7; $s.Save()"
if errorlevel 1 (
  echo Khong tao duoc loi tat.
) else (
  echo Da bat tu chay khi mo may. Go bo: chay go-tu-chay.cmd
)
pause
