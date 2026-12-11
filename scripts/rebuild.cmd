@echo off
rem Builds ClipboardJunkie from this source folder, installs it to %LOCALAPPDATA%\Programs\ClipboardJunkie and restarts it.
rem The tray app's Rebuild button runs this. "stop-first": the running copy is the build output itself, so stop it first.
setlocal
title ClipboardJunkie rebuild
set "ROOT=%~dp0.."
set "DEST=%LOCALAPPDATA%\Programs\ClipboardJunkie"
set "LOG=%ROOT%\rebuild.log"
set "CARGO=cargo"
where cargo >nul 2>&1 || set "CARGO=%USERPROFILE%\.cargo\bin\cargo.exe"
rem Use the VS 2022 toolset. Left alone, rustc picks the newest MSVC it finds, and a half-installed one has no CRT libs (LNK1104 libcmt.lib).
set "VCVARS=%ProgramFiles%\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat"
if not defined VCINSTALLDIR if exist "%VCVARS%" call "%VCVARS%" >nul

if /i "%~1"=="stop-first" taskkill /IM clipboardjunkie.exe /F >nul 2>&1

echo Building ClipboardJunkie. The first build takes a few minutes; later ones are quicker.
pushd "%ROOT%\src-tauri" || goto failed
"%CARGO%" build --release > "%LOG%" 2>&1 || goto failed

echo Installing to %DEST%
taskkill /IM clipboardjunkie.exe /F >nul 2>&1
rem give Windows a moment to let go of the old exe
ping -n 2 127.0.0.1 >nul
if not exist "%DEST%" mkdir "%DEST%"
copy /y "target\release\clipboardjunkie.exe" "%DEST%\clipboardjunkie.exe" >> "%LOG%" 2>&1 || goto failed
popd
rem Start menu entry (opening it while the app runs shows the chooser)
powershell -NoProfile -Command "$l = (New-Object -ComObject WScript.Shell).CreateShortcut([Environment]::GetFolderPath('Programs') + '\ClipboardJunkie.lnk'); $l.TargetPath = '%DEST%\clipboardjunkie.exe'; $l.WorkingDirectory = '%DEST%'; $l.Description = 'Clipboard history'; $l.Save()" >> "%LOG%" 2>&1
start "" "%DEST%\clipboardjunkie.exe"
exit /b 0

:failed
popd 2>nul
echo.
echo Rebuild failed. The end of %LOG%:
powershell -NoProfile -Command "Get-Content -LiteralPath '%LOG%' -Tail 30"
rem bring ClipboardJunkie back if this script stopped it
tasklist /FI "IMAGENAME eq clipboardjunkie.exe" | find /i "clipboardjunkie.exe" >nul || (
  if exist "%DEST%\clipboardjunkie.exe" (start "" "%DEST%\clipboardjunkie.exe") else if exist "%ROOT%\src-tauri\target\release\clipboardjunkie.exe" start "" "%ROOT%\src-tauri\target\release\clipboardjunkie.exe"
)
pause
exit /b 1
