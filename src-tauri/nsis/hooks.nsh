!include "nsDialogs.nsh"

!macro NSIS_HOOK_POSTINSTALL
  IfFileExists "$INSTDIR\uninstall.exe" 0 _packing_cam_shortcut_done
  CreateDirectory "$SMPROGRAMS\Packing Cam"
  CreateShortCut "$SMPROGRAMS\Packing Cam\Uninstall Packing Cam.lnk" "$INSTDIR\uninstall.exe" "" "$INSTDIR\uninstall.exe" 0
_packing_cam_shortcut_done:

  IfSilent _packing_cam_video_done
  ${If} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    Goto _packing_cam_video_done
  ${EndIf}
  IfFileExists "$INSTDIR\video-dir.txt" _packing_cam_video_done
  IfFileExists "$APPDATA\PackingCam\PackingCam\config\config.json" _packing_cam_video_done

  MessageBox MB_YESNO|MB_ICONQUESTION "ต้องการเลือกโฟลเดอร์สำหรับเก็บไฟล์วิดีโอตอนนี้หรือไม่?$\r$\n$\r$\nค่าเริ่มต้น: %LOCALAPPDATA%\PackingCam\PackingCam\data\videos (แยกตามผู้ใช้ Windows)$\r$\n(สามารถเปลี่ยนโฟลเดอร์ได้ภายหลังในหน้า ตั้งค่า)" IDNO _packing_cam_video_done
  nsDialogs::SelectFolderDialog "เลือกโฟลเดอร์เก็บไฟล์วิดีโอ (Packing Cam)" "$LOCALAPPDATA\PackingCam\PackingCam\data\videos"
  Pop $R0
  StrCmp $R0 "error" _packing_cam_video_done
  StrCmp $R0 "" _packing_cam_video_done
  StrCpy $R1 "$R0"

  CreateDirectory "$R1"
  ClearErrors
  FileOpen $R2 "$INSTDIR\video-dir.txt" w
  IfErrors _packing_cam_video_done
  FileWriteUTF16LE /BOM $R2 "$R1"
  FileClose $R2

_packing_cam_video_done:
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$SMPROGRAMS\Packing Cam\Uninstall Packing Cam.lnk"
  RMDir "$SMPROGRAMS\Packing Cam"

  IfSilent _packing_cam_uninst_done
  ${If} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    Goto _packing_cam_uninst_done
  ${EndIf}

  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 \
    "ต้องการลบไฟล์ตั้งค่าและแคชของโปรแกรม Packing Cam ด้วยหรือไม่?$\r$\n$\r$\nหมายเหตุ: ไฟล์วิดีโอ (.mp4) และฐานข้อมูลประวัติคลิป (packing-cam.db) จะไม่ถูกลบ เพื่อความปลอดภัยของข้อมูลหลักฐาน$\r$\n(หากกำลังอัปเกรดเป็นเวอร์ชันใหม่ กรุณากด 'ไม่' / No)" \
    IDNO _packing_cam_uninst_done

  Delete "$INSTDIR\video-dir.txt"
  RMDir "$INSTDIR"

  SetShellVarContext current
  RMDir /r "$APPDATA\PackingCam\PackingCam\config"
  RMDir "$APPDATA\PackingCam\PackingCam"
  RMDir "$APPDATA\PackingCam"
  RMDir /r "$LOCALAPPDATA\com.packingcam.app"
  ; R38: Remove update token & cached update installers while preserving SQLite DB, videos, and record keys
  Delete "$LOCALAPPDATA\PackingCam\PackingCam\data\update-token.bin"
  RMDir /r "$LOCALAPPDATA\PackingCam\PackingCam\data\updates"
  ; Problem reports: GitHub Issues token, pending incidents, saved reports, session marker
  Delete "$LOCALAPPDATA\PackingCam\PackingCam\data\issue-token.bin"
  Delete "$LOCALAPPDATA\PackingCam\PackingCam\data\session.json"
  RMDir /r "$LOCALAPPDATA\PackingCam\PackingCam\data\incidents"
  RMDir /r "$LOCALAPPDATA\PackingCam\PackingCam\data\reports"

_packing_cam_uninst_done:
!macroend
