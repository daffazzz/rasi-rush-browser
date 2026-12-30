; Pemasang Rasi. Dijalankan: makensis /DISI=folder-berisi-Rasi.exe /DKELUAR=Rasi-Setup.exe rasi.nsi
Unicode true
!include "MUI2.nsh"
!ifndef VERSI
  !define VERSI "0.2.0"
!endif
!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rasi"

Name "Rasi"
OutFile "${KELUAR}"
; Dipasang hanya untuk pengguna ini, jadi tidak perlu izin administrator.
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Rasi"
SetCompressor /SOLID lzma
VIProductVersion "${VERSI}.0"
VIAddVersionKey "ProductName" "Rasi"
VIAddVersionKey "FileDescription" "Pemasang Rasi"
VIAddVersionKey "FileVersion" "${VERSI}"
VIAddVersionKey "LegalCopyright" "MIT"

!define MUI_ICON "${IKON}"
!define MUI_UNICON "${IKON}"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\Rasi.exe"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Indonesian"

; Rasi yang masih terbuka mengunci berkasnya, jadi minta ditutup dulu.
!macro TUNGGU_TUTUP
  ulang:
  ClearErrors
  Delete "$INSTDIR\Rasi.exe"
  IfErrors 0 lanjut
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Rasi masih terbuka. Tutup dulu, lalu klik Coba Lagi." /SD IDCANCEL IDRETRY ulang
    SetErrorLevel 2
    Abort
  lanjut:
!macroend

Section "Rasi" UTAMA
  SectionIn RO
  !insertmacro TUNGGU_TUTUP
  RMDir /r "$INSTDIR"
  SetOutPath "$INSTDIR"
  File /r "${ISI}\*.*"
  WriteUninstaller "$INSTDIR\Hapus Rasi.exe"
  CreateShortcut "$SMPROGRAMS\Rasi.lnk" "$INSTDIR\Rasi.exe"
  WriteRegStr HKCU "${UNINST}" "DisplayName" "Rasi"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSI}"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\Rasi.exe"
  WriteRegStr HKCU "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\Hapus Rasi.exe"'
  WriteRegStr HKCU "${UNINST}" "QuietUninstallString" '"$INSTDIR\Hapus Rasi.exe" /S'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1
SectionEnd

Section "Pintasan di desktop"
  CreateShortcut "$DESKTOP\Rasi.lnk" "$INSTDIR\Rasi.exe"
SectionEnd

; Folder pemasangan selalu tetap, juga bila dijalankan dengan /D=, supaya penghapusan folder aman.
Function .onInit
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Rasi"
FunctionEnd
Function un.onInit
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Rasi"
FunctionEnd

Section "Uninstall"
  !insertmacro TUNGGU_TUTUP
  RMDir /r "$INSTDIR"
  Delete "$SMPROGRAMS\Rasi.lnk"
  Delete "$DESKTOP\Rasi.lnk"
  DeleteRegKey HKCU "${UNINST}"
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Hapus juga bookmark, riwayat, login, dan ekstensi Rasi?" /SD IDNO IDNO selesai
    RMDir /r "$APPDATA\Rasi"
  selesai:
SectionEnd
