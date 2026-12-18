; V1 Windows installer.
;
; Built by .github/workflows/release.yml:
;   makensis /DVERSION=x.y.z installer\V1.nsi
; Installs per user to %LOCALAPPDATA%\Programs\V1, so no administrator rights are needed.
; `V1-Setup-x.y.z.exe /S` installs silently; the in-app updater relies on that.

Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!ifndef VERSION
  !error "Pass the version with /DVERSION=x.y.z"
!endif

!define APP_NAME "V1"
!define APP_EXE "v1.exe"
!define PUBLISHER "Barusoup"
!define HOME_URL "https://github.com/barusoup/V1"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}"
!define ROOT "${__FILEDIR__}\.."

Name "${APP_NAME} ${VERSION}"
OutFile "${ROOT}\dist\V1-Setup-${VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\${APP_NAME}"
InstallDirRegKey HKCU "Software\${APP_NAME}" "InstallDir"
Icon "${ROOT}\crates\v1-app\assets\icon\app.ico"
UninstallIcon "${ROOT}\crates\v1-app\assets\icon\app.ico"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "FileDescription" "${APP_NAME} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Hunter Lehr (Barusoup)"

Section "Install"
  SetOutPath "$INSTDIR"
  File "/oname=${APP_EXE}" "${ROOT}\target\release\v1.exe"
  File "${ROOT}\LICENSE"
  File "${ROOT}\NOTICE"
  File "${ROOT}\THIRD-PARTY-LICENSES.md"

  ; FFmpeg and ffprobe, staged by the release workflow. The app finds them in this folder.
  ; The folder is replaced only when the pinned build changes, so the click-to-restart update does
  ; not rewrite a few hundred megabytes of media tools. A marker names the pin that is actually
  ; installed, so a stale or half-written copy from an older release is repaired rather than kept.
  !ifndef FFMPEG_TAG
    !define FFMPEG_TAG "unversioned"
  !endif
  IfFileExists "$INSTDIR\ffmpeg\bundle-${FFMPEG_TAG}.txt" 0 ffmpeg_install
  IfFileExists "$INSTDIR\ffmpeg\ffmpeg.exe" 0 ffmpeg_install
  IfFileExists "$INSTDIR\ffmpeg\ffprobe.exe" 0 ffmpeg_install
  Goto ffmpeg_ready
  ffmpeg_install:
    RMDir /r "$INSTDIR\ffmpeg"
    SetOutPath "$INSTDIR\ffmpeg"
    File "${ROOT}\build\ffmpeg\ffmpeg.exe"
    File "${ROOT}\build\ffmpeg\ffprobe.exe"
    File "/oname=LICENSE-FFmpeg.txt" "${ROOT}\build\ffmpeg\LICENSE.txt"
    FileOpen $0 "$INSTDIR\ffmpeg\bundle-${FFMPEG_TAG}.txt" w
    FileWrite $0 "${FFMPEG_TAG}$\r$\n"
    FileClose $0
  ffmpeg_ready:
    SetOutPath "$INSTDIR"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "Software\${APP_NAME}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "${HOME_URL}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1

  ; The `.v1p` playlist archive handler, per user like the install itself. This registers
  ; the ProgId and the app's capabilities; on its first run V1 also claims the extension as
  ; the default through the shell's association API (see `identity.rs` in the app), which an
  ; installer cannot do on Windows 10+.
  WriteRegStr HKCU "Software\Classes\.v1p" "" "V1.Playlist"
  WriteRegStr HKCU "Software\Classes\V1.Playlist" "" "V1 Playlist"
  WriteRegStr HKCU "Software\Classes\V1.Playlist\DefaultIcon" "" '"$INSTDIR\${APP_EXE}",0'
  WriteRegStr HKCU "Software\Classes\V1.Playlist\shell\open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'
  WriteRegStr HKCU "Software\Classes\Applications\${APP_EXE}\SupportedTypes" ".v1p" ""
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.v1p\OpenWithProgids" "V1.Playlist" ""
  WriteRegStr HKCU "Software\V1\Capabilities" "ApplicationName" "${APP_NAME}"
  WriteRegStr HKCU "Software\V1\Capabilities" "ApplicationDescription" "V1 music player"
  WriteRegStr HKCU "Software\V1\Capabilities\FileAssociations" ".v1p" "V1.Playlist"
  WriteRegStr HKCU "Software\RegisteredApplications" "V1" "Software\V1\Capabilities"

  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" "$INSTDIR\uninstall.exe"
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\NOTICE"
  Delete "$INSTDIR\THIRD-PARTY-LICENSES.md"
  RMDir /r "$INSTDIR\ffmpeg"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  DeleteRegValue HKCU "Software\RegisteredApplications" "V1"
  DeleteRegKey HKCU "Software\Classes\.v1p"
  DeleteRegKey HKCU "Software\Classes\V1.Playlist"
  DeleteRegKey HKCU "Software\Classes\Applications\${APP_EXE}"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.v1p\OpenWithProgids"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "Software\${APP_NAME}"
  ; The library, downloads and caches under %LOCALAPPDATA%\v1 are kept on purpose.
SectionEnd
