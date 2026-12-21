@echo off
chcp 65001 >nul
title Virtual Office OS
cd /d "%~dp0"
rem G7.7: mo Virtual Office OS voi du lieu that trong office\ (cong 7878).
rem Tham so /an: khong mo trinh duyet (dung khi tu chay luc mo may).
if not exist bin\vo.exe (
  echo Chua co bin\vo.exe. Chay dong-goi.cmd truoc.
  pause
  exit /b 1
)
echo Virtual Office OS: http://127.0.0.1:7878
echo Luu y: Dispatcher tu dong dung quota Claude. Muon dung thi bam Tam dung tren sidebar.
echo Dong cua so nay (hoac Ctrl+C) la tat. Tat dot ngot cung khong mat du lieu: lan mo sau tu khoi phuc.
if /I not "%~1"=="/an" start "" cmd /c "timeout /t 2 >nul & start http://127.0.0.1:7878"
bin\vo.exe --office office serve --port 7878
pause
