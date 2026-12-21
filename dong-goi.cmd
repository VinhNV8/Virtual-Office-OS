@echo off
chcp 65001 >nul
rem G7.7: build ban release va chep vao bin\vo.exe
cd /d "%~dp0app"
echo Dang build ban release (lan dau mat vai phut)...
cargo build --release --bin vo
if errorlevel 1 (
  echo Build LOI. Xem thong bao o tren.
  pause
  exit /b 1
)
cd /d "%~dp0"
if not exist bin mkdir bin
copy /Y app\target\release\vo.exe bin\vo.exe >nul
echo Xong: bin\vo.exe
bin\vo.exe --version
echo Chay start.bat de mo Virtual Office OS.
pause
