@echo off
rem Starts Deepwater's MCP bridge (`Deepwater.exe --mcp-stdio`), wherever Deepwater is installed (Windows).
rem Nothing but the bridge's own JSON-RPC lines may reach standard output: every message of this script goes to standard error.
setlocal
rem 1. a copy named by hand (a .zip unpacked anywhere): DEEPWATER_EXE = the full path of its Deepwater.exe
if defined DEEPWATER_EXE if exist "%DEEPWATER_EXE%" (
  "%DEEPWATER_EXE%" --mcp-stdio
  exit /b %ERRORLEVEL%
)
rem 2. the installer's folder (Program Files: the Qt installer and the Tauri one, for every user), then the per-user ones
rem    (a Tauri installer run for this user only puts it in %LOCALAPPDATA%\Deepwater; an older one in ...\Programs\Deepwater)
set "DW=%ProgramFiles%\Deepwater"
if exist "%DW%\Deepwater.exe" goto run
set "DW=%LOCALAPPDATA%\Deepwater"
if exist "%DW%\Deepwater.exe" goto run
set "DW=%LOCALAPPDATA%\Programs\Deepwater"
if exist "%DW%\Deepwater.exe" goto run
echo [deepwater plugin] Deepwater is not installed on this computer (no Deepwater.exe in "%ProgramFiles%\Deepwater" or "%LOCALAPPDATA%\Deepwater"); set DEEPWATER_EXE to the path of Deepwater.exe 1>&2
exit /b 1
:run
"%DW%\Deepwater.exe" --mcp-stdio
exit /b %ERRORLEVEL%
