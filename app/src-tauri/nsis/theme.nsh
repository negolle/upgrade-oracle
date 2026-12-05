; Upgrade Oracle installer theme: the app's dark and gold look on the standard
; Modern UI pages. Included by nsis/installer.nsi before the pages are declared.
;
; MUI only colors the header, the welcome page and the finish page. Every other page
; (directory, progress, reinstall, uninstall) is colored by UoThemePage, which walks
; the page's controls; nsDialogs pages call UoThemeDialog right before nsDialogs::Show.
; Push buttons keep the Windows look; checkboxes, radio buttons and group boxes drop
; the visual style because Windows ignores their text color otherwise.

!define UO_BG "100e0c"
!define UO_FIELD "0b0908"
!define UO_TEXT "c9c0af"
!define UO_MUTED "9b9181"
!define UO_GOLD "d4bd8a"
; COLORREF (0x00BBGGRR) for the progress bar messages.
!define UO_GOLD_REF 0x008abdd4
!define UO_FIELD_REF 0x0008090b

!define MUI_BGCOLOR "${UO_BG}"
!define MUI_TEXTCOLOR "${UO_GOLD}"
!define MUI_HEADERIMAGE_RIGHT
!define MUI_FORCECLASSICCONTROLS
!define MUI_INSTFILESPAGE_COLORS "${UO_TEXT} ${UO_FIELD}"
!define MUI_INSTFILESPAGE_PROGRESSBAR "smooth"
!define MUI_DIRECTORYPAGE_TEXTCOLOR "${UO_TEXT}"
!define MUI_DIRECTORYPAGE_BGCOLOR "${UO_FIELD}"
!define MUI_CUSTOMFUNCTION_GUIINIT UoGuiInit
!define MUI_CUSTOMFUNCTION_UNGUIINIT un.UoGuiInit

!macro UO_NO_VISUAL_STYLE HWND
  System::Call 'uxtheme::SetWindowTheme(p ${HWND}, w " ", w " ")'
!macroend

!macro UO_THEME_FUNCTIONS UN
  ; Window around the pages: background and the branding line at the bottom.
  Function ${UN}UoGuiInit
    Push $0
    SetCtlColors $HWNDPARENT ${UO_TEXT} ${UO_BG}
    ; The branding text at the bottom is a disabled static, which Windows draws
    ; engraved (white shadow) whatever the colors: blank the one behind (1028) and
    ; enable MUI's copy (1256) so it takes the theme color.
    GetDlgItem $0 $HWNDPARENT 1028
    SetCtlColors $0 ${UO_BG} ${UO_BG}
    SendMessage $0 ${WM_SETTEXT} 0 "STR:"
    GetDlgItem $0 $HWNDPARENT 1256
    EnableWindow $0 1
    SetCtlColors $0 ${UO_MUTED} ${UO_BG}
    Pop $0
  FunctionEnd

  ; Colors every control of the page on screen. Call it from a page's show function.
  Function ${UN}UoThemePage
    Push $0
    FindWindow $0 "#32770" "" $HWNDPARENT
    Push $0
    Call ${UN}UoThemeDialog
    Pop $0
  FunctionEnd

  ; Colors the dialog on the stack and every control in it.
  Function ${UN}UoThemeDialog
    Exch $0
    Push $1
    Push $2
    Push $3
    SetCtlColors $0 ${UO_TEXT} ${UO_BG}
    StrCpy $1 0
    ${Do}
      FindWindow $1 "" "" $0 $1
      ${If} $1 == 0
        ${Break}
      ${EndIf}
      System::Call 'user32::GetClassNameW(p r1, w .r2, i 64)'
      ${If} $2 == "Static"
        SetCtlColors $1 ${UO_TEXT} ${UO_BG}
      ${ElseIf} $2 == "Edit"
        SetCtlColors $1 ${UO_TEXT} ${UO_FIELD}
      ${ElseIf} $2 == "Button"
        System::Call 'user32::GetWindowLongW(p r1, i -16) i .r3'
        IntOp $3 $3 & 0xF
        ; 0 and 1 are push buttons; the rest are checkboxes, radios and group boxes.
        ${If} $3 > 1
          !insertmacro UO_NO_VISUAL_STYLE $1
          SetCtlColors $1 ${UO_TEXT} ${UO_BG}
        ${EndIf}
      ${ElseIf} $2 == "msctls_progress32"
        !insertmacro UO_NO_VISUAL_STYLE $1
        SendMessage $1 0x0409 0 ${UO_GOLD_REF}  ; PBM_SETBARCOLOR
        SendMessage $1 0x2001 0 ${UO_FIELD_REF} ; PBM_SETBKCOLOR
      ${EndIf}
    ${Loop}
    Pop $3
    Pop $2
    Pop $1
    Pop $0
  FunctionEnd
!macroend

!insertmacro UO_THEME_FUNCTIONS ""
!insertmacro UO_THEME_FUNCTIONS "un."
