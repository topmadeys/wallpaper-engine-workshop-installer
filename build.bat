@echo off
setlocal

cd /d "%~dp0"

echo ============================================
echo  Wallpaper Workshop -- Release Build
echo ============================================
echo.

cargo build --release --workspace
if %ERRORLEVEL% neq 0 (
    echo.
    echo [FAILED] cargo build exited with code %ERRORLEVEL%.
    pause
    exit /b %ERRORLEVEL%
)

copy /y "target\release\wallpaper-workshop-gui.exe" "wallpaper-workshop-gui.exe" >nul
copy /y "target\release\wallpaper-workshop-installer.exe" "wallpaper-workshop-installer.exe" >nul
copy /y "target\release\wallpaper-workshop-browser.exe" "wallpaper-workshop-browser.exe" >nul

echo.
echo ============================================
echo  Build complete.
echo.
echo   GUI : wallpaper-workshop-gui.exe
echo   CLI : wallpaper-workshop-installer.exe
echo   Browser : wallpaper-workshop-browser.exe
echo ============================================
echo.

set /p LAUNCH="Launch GUI now? [y/N] "
if /i "%LAUNCH%"=="y" (
    start "" "wallpaper-workshop-gui.exe"
)

endlocal
