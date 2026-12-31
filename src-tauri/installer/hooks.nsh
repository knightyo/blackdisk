; Removes what the app itself saved for the person who uses it
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "Software\Classes\Directory\shell\Blackdisk"
    DeleteRegKey HKCU "Software\Classes\Drive\shell\Blackdisk"
    DeleteRegKey HKCU "Software\Blackdisk\Settings"
    DeleteRegKey HKCU "Software\Blackdisk\Warned"
    DeleteRegKey /ifempty HKCU "Software\Blackdisk"
  ${EndIf}
!macroend
