!include "nsDialogs.nsh"

!macro NSIS_HOOK_POSTINSTALL
  IfSilent _packing_cam_video_done
  IfFileExists "$INSTDIR\video-dir.txt" _packing_cam_video_done

  StrCpy $R1 "$LOCALAPPDATA\PackingCam\videos"
  MessageBox MB_YESNO|MB_ICONQUESTION "ต้องการเลือกโฟลเดอร์สำหรับเก็บไฟล์วิดีโอตอนนี้หรือไม่?$\r$\n$\r$\nค่าเริ่มต้น: $LOCALAPPDATA\PackingCam\videos$\r$\n(สามารถเปลี่ยนโฟลเดอร์ได้ภายหลังในแท็บ ตั้งค่า)" IDNO _packing_cam_video_save
  nsDialogs::SelectFolderDialog "เลือกโฟลเดอร์เก็บไฟล์วิดีโอ (Packing Cam)" "$LOCALAPPDATA\PackingCam\videos"
  Pop $R0
  StrCmp $R0 "error" _packing_cam_video_save
  StrCmp $R0 "" _packing_cam_video_save
  StrCpy $R1 "$R0"

_packing_cam_video_save:
  CreateDirectory "$R1"
  ClearErrors
  FileOpen $R2 "$INSTDIR\video-dir.txt" w
  IfErrors _packing_cam_video_done
  FileWriteUTF16LE /BOM $R2 "$R1"
  FileClose $R2

_packing_cam_video_done:
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$INSTDIR\video-dir.txt"
!macroend
