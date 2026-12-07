!define FIREWALL_RULE "Watchit"

!macro NSIS_HOOK_POSTINSTALL
  nsExec::ExecToStack 'netsh advfirewall firewall show rule name="${FIREWALL_RULE}"'
  Pop $0
  ${If} $0 != 0
    ExecShell "runas" "netsh.exe" 'advfirewall firewall add rule name="${FIREWALL_RULE}" dir=in action=allow protocol=TCP program="$INSTDIR\watchit.exe" profile=private enable=yes' SW_HIDE
  ${EndIf}

  WriteRegStr HKCU "Software\Classes\magnet" "" "URL:Magnet Protocol"
  WriteRegStr HKCU "Software\Classes\magnet" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\magnet\DefaultIcon" "" '"$INSTDIR\watchit.exe",0'
  WriteRegStr HKCU "Software\Classes\magnet\shell\open\command" "" '"$INSTDIR\watchit.exe" "%1"'

  WriteRegStr HKCU "Software\Classes\.torrent" "" "Watchit.Torrent"
  WriteRegStr HKCU "Software\Classes\Watchit.Torrent" "" "Torrent File"
  WriteRegStr HKCU "Software\Classes\Watchit.Torrent\DefaultIcon" "" '"$INSTDIR\watchit.exe",0'
  WriteRegStr HKCU "Software\Classes\Watchit.Torrent\shell\open\command" "" '"$INSTDIR\watchit.exe" "%1"'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode != 1
    ExecShell "runas" "netsh.exe" 'advfirewall firewall delete rule name="${FIREWALL_RULE}"' SW_HIDE
    DeleteRegKey HKCU "Software\Classes\magnet"
    DeleteRegKey HKCU "Software\Classes\.torrent"
    DeleteRegKey HKCU "Software\Classes\Watchit.Torrent"
  ${EndIf}
!macroend
