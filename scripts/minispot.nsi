; NSIS installer for minispot (Windows x64). Used for cross-built local
; installers on Linux; CI on Windows uses scripts/minispot.iss (Inno Setup).
!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!ifndef SOURCEDIR
  !define SOURCEDIR "../dist/minispot-${VERSION}-windows-x64"
!endif

Unicode true
Name "minispot"
Caption "minispot ${VERSION}"
OutFile "../dist/minispot-${VERSION}-windows-x64-setup.exe"
InstallDir "$LOCALAPPDATA\minispot"
RequestExecutionLevel user
Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Section "minispot"
  SetOutPath "$INSTDIR"
  File /r "${SOURCEDIR}\*"
  CreateDirectory "$SMPROGRAMS\minispot"
  CreateShortCut "$SMPROGRAMS\minispot\minispot.lnk" "$INSTDIR\minispot-player.exe"
  CreateShortCut "$SMPROGRAMS\minispot\minispot sync.lnk" "$INSTDIR\minispot-sync.exe" "--config $\"$APPDATA\minispot\config.toml$\""
  CreateShortCut "$DESKTOP\minispot.lnk" "$INSTDIR\minispot-player.exe"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\minispot" "DisplayName" "minispot"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\minispot" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\minispot" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
SectionEnd

Section "Uninstall"
  Delete "$DESKTOP\minispot.lnk"
  Delete "$SMPROGRAMS\minispot\minispot.lnk"
  Delete "$SMPROGRAMS\minispot\minispot sync.lnk"
  RMDir "$SMPROGRAMS\minispot"
  RMDir /r "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\minispot"
SectionEnd
