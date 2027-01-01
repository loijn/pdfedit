/* Native, dependency-free setup wizard. Logical coordinates are scaled for DPI,
 * buttons retain native keyboard focus/activation, and work runs off the UI thread. */
#define UI_W 860
#define UI_H 528
#define RAIL 250
#define ID_NEXT 1010
#define ID_BACK 1011
#define ID_CANCEL 1012
#define ID_DESKTOP 1013
#define ID_LAUNCH 1014
#define ID_PATH 1015
#define TIMER_UI 1
#include "setup_motion.h"

typedef struct { COLORREF bg,card,edge,ink,muted,accent,onaccent,rail,railtext,railmute,railactive,railink; } Palette;
static Palette theme;
static HWND next_btn,back_btn,cancel_btn,desktop_btn,launch_btn,path_box;
static HICON brand_icon, display_icon;
static HANDLE embedded_font[2];
static HBRUSH surface,field;
static HFONT body,small,bold,title,brand,huge;
static int dark,high_contrast,scale=96,page=0,busy=0,result_code=0,updating=0;
static int shown_progress=0,target_progress=0;
static int reduce_motion=0;
static UiMotion hover[3], press[3], check_hover[2], check_level[2], step_motion, progress_motion;
static int hovering[3], pressing[3], check_hovering[2];
static int keyboard_focus=0, animating_page=0, previous_page=0, finish_pending=0;
static double page_start=0, finish_at=0, last_frame=0;
static float page_ease=1.0f;
static int timer_running=0, main_frame_valid=0;
typedef struct {HDC dc;HBITMAP bitmap;HGDIOBJ original;int width,height;} FrameBuffer;
static FrameBuffer main_frame, old_page_frame, next_page_frame, control_frames[5];
static int page_offset=0;
#define PAGE_MS 235
#define FINISH_MS 200
static const wchar_t *status_line=L"Preparing…";
static HINSTANCE setup_instance;

#ifdef PAPER_UNINSTALL
#define IS_REMOVAL 1
#else
#define IS_REMOVAL 0
#endif

static int px(int n) {return MulDiv(n,scale,96);}
static RECT rect(int x,int y,int w,int h){RECT r={px(x),px(y),px(x+w),px(y+h)};return r;}
static COLORREF rgb(unsigned int v){return RGB((v>>16)&255,(v>>8)&255,v&255);}
static COLORREF mix(COLORREF a,COLORREF b,float t){
    return RGB((int)(GetRValue(a)+(GetRValue(b)-GetRValue(a))*t),
               (int)(GetGValue(a)+(GetGValue(b)-GetGValue(a))*t),
               (int)(GetBValue(a)+(GetBValue(b)-GetBValue(a))*t));
}
static double motion_clock(void){
    static LARGE_INTEGER freq={0};LARGE_INTEGER count;
    if(!freq.QuadPart)QueryPerformanceFrequency(&freq);
    if(freq.QuadPart&&QueryPerformanceCounter(&count))return (double)count.QuadPart/(double)freq.QuadPart;
    return GetTickCount64()/1000.0;
}
static void wake_motion(void){
    if(!wizard||timer_running)return;
    last_frame=motion_clock();
    timer_running=SetTimer(wizard,TIMER_UI,10,NULL)!=0;
}
static void dispose_buffer(FrameBuffer *b){
    if(b->dc){if(b->original)SelectObject(b->dc,b->original);if(b->bitmap)DeleteObject(b->bitmap);DeleteDC(b->dc);}
    ZeroMemory(b,sizeof(*b));
}
/* Persistent offscreen surfaces: allocate only at creation or a DPI resize.
 * Each paint publishes a single BitBlt, never an erase followed by drawing. */
static HDC frame_target(FrameBuffer *b,HDC target,int w,int h){
    if(w<=0||h<=0)return NULL;
    if(b->dc&&b->width==w&&b->height==h)return b->dc;
    dispose_buffer(b);
    HDC dc=CreateCompatibleDC(target);
    if(!dc)return NULL;
    HBITMAP bitmap=CreateCompatibleBitmap(target,w,h);
    if(!bitmap){DeleteDC(dc);return NULL;}
    HGDIOBJ original=SelectObject(dc,bitmap);
    if(!original||original==HGDI_ERROR){DeleteObject(bitmap);DeleteDC(dc);return NULL;}
    *b=(FrameBuffer){dc,bitmap,original,w,h};return dc;
}
static void read_theme(void){
    DWORD light=1,n=sizeof(light);REGSAM access=KEY_QUERY_VALUE;HKEY k;
    if(RegOpenKeyExW(HKEY_CURRENT_USER,L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",0,access,&k)==ERROR_SUCCESS){
        RegQueryValueExW(k,L"AppsUseLightTheme",NULL,NULL,(BYTE*)&light,&n);RegCloseKey(k);
    }
    HIGHCONTRASTW hc={sizeof(hc),0,NULL};
    high_contrast=SystemParametersInfoW(SPI_GETHIGHCONTRAST,sizeof(hc),&hc,0) && (hc.dwFlags&HCF_HIGHCONTRASTON);
    dark=!light; BOOL animations=TRUE;SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,&animations,0);reduce_motion=!animations||high_contrast;
    theme=(Palette){rgb(0xF5F8F7),rgb(0xFFFFFF),rgb(0xD9E3E0),rgb(0x1A3034),rgb(0x52666A),rgb(0x0B7769),rgb(0xFFFFFF),
                   rgb(0x163239),rgb(0xE9F6F5),rgb(0xA4BEBD),rgb(0x23484C),rgb(0x86E8D0)};
    if(dark)theme=(Palette){rgb(0x141E24),rgb(0x1D2A31),rgb(0x374A51),rgb(0xE8F2F1),rgb(0xA9BBBE),rgb(0x77E5C8),rgb(0x102F30),
                   rgb(0x101C22),rgb(0xE9F6F5),rgb(0x9DAFB2),rgb(0x233C41),rgb(0x86E8D0)};
    if(high_contrast){
        COLORREF bg=GetSysColor(COLOR_WINDOW),fg=GetSysColor(COLOR_WINDOWTEXT),hot=GetSysColor(COLOR_HIGHLIGHT),hotfg=GetSysColor(COLOR_HIGHLIGHTTEXT);
        theme=(Palette){bg,bg,fg,fg,fg,hot,hotfg,bg,fg,fg,hot,hotfg};
    }
    if(surface)DeleteObject(surface);
    if(field)DeleteObject(field);
    surface=CreateSolidBrush(theme.bg);field=CreateSolidBrush(theme.card);
}
static void fonts(void){
    HFONT *fonts[]={&body,&small,&bold,&title,&brand,&huge};
    const int sizes[]={14,12,14,32,24,44},weights[]={FW_NORMAL,FW_NORMAL,FW_BOLD,FW_BOLD,FW_BOLD,FW_BOLD};
    const wchar_t *family=embedded_font[0]?L"Inter":L"Segoe UI";
    for(int i=0;i<6;i++){
        if(*fonts[i])DeleteObject(*fonts[i]);
        *fonts[i]=CreateFontW(-px(sizes[i]),0,0,0,weights[i],FALSE,FALSE,FALSE,DEFAULT_CHARSET,OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,CLEARTYPE_QUALITY,DEFAULT_PITCH,family);
    }
}
static void fill(HDC dc,RECT r,COLORREF col){HBRUSH b=CreateSolidBrush(col);FillRect(dc,&r,b);DeleteObject(b);}
static void roundbox_stroke(HDC dc,RECT r,int radius,COLORREF color,COLORREF border,int thickness){
    HBRUSH b=CreateSolidBrush(color);HPEN pen=CreatePen(PS_SOLID,px(thickness)>0?px(thickness):1,border);
    HGDIOBJ oldb=SelectObject(dc,b),oldp=SelectObject(dc,pen);
    RoundRect(dc,r.left,r.top,r.right,r.bottom,px(radius*2),px(radius*2));
    SelectObject(dc,oldp);SelectObject(dc,oldb);DeleteObject(pen);DeleteObject(b);
}
static void roundbox(HDC dc,RECT r,int radius,COLORREF color,COLORREF border){
    roundbox_stroke(dc,r,radius,color,border,1);
}
static void label(HDC dc,const wchar_t *s,int x,int y,int w,int h,HFONT font,COLORREF c,UINT format){
    RECT r=rect(x,y,w,h);HGDIOBJ prev=SelectObject(dc,font);
    SetBkMode(dc,TRANSPARENT);SetTextColor(dc,c);DrawTextW(dc,s,-1,&r,format|DT_NOPREFIX);
    SelectObject(dc,prev);
}
static void line(HDC dc,int x1,int y1,int x2,int y2,COLORREF col,int thickness){
    HPEN p=CreatePen(PS_SOLID,px(thickness)>0?px(thickness):1,col);HGDIOBJ old=SelectObject(dc,p);
    MoveToEx(dc,px(x1),px(y1),NULL);LineTo(dc,px(x2),px(y2));SelectObject(dc,old);DeleteObject(p);
}
static void checkmark(HDC dc,int x,int y,COLORREF col,int big){
    line(dc,x,y+big/2,x+big/3,y+big,col,2);
    line(dc,x+big/3,y+big,x+big,y,col,2);
}
static const wchar_t *step_name(int i){
    static const wchar_t *setup[]={L"Welcome",L"Installation options",L"Installing",L"Complete"};
    static const wchar_t *remove[]={L"Welcome",L"Review removal",L"Removing",L"Complete"};
    return IS_REMOVAL?remove[i]:setup[i];
}
static void sidebar(HDC dc){
    fill(dc,rect(0,0,RAIL,UI_H),theme.rail);
    DrawIconEx(dc,px(26),px(30),display_icon?display_icon:brand_icon,px(46),px(46),0,NULL,DI_NORMAL);
    label(dc,L"Paper",84,31,150,30,brand,theme.railtext,DT_SINGLELINE|DT_VCENTER);
    label(dc,IS_REMOVAL?L"Uninstall":L"Setup  ·  " VERSION,85,65,145,20,small,theme.railmute,DT_SINGLELINE);
    line(dc,47,149,47,331,theme.railactive,2);
    int active_y=139+(int)(189.0f*step_motion.value+0.5f);
    roundbox(dc,rect(18,active_y-11,214,48),12,theme.railactive,theme.railactive);
    for(int i=0;i<4;i++){
        int y=139+i*63;
        COLORREF c=i==page?theme.railink:(i<page?theme.railink:theme.railmute);
        COLORREF circle=i<=page?theme.railink:theme.railactive;
        if(high_contrast && i==page)c=theme.railink;
        roundbox(dc,rect(33,y,28,28),14,circle,circle);
        if(i<page)checkmark(dc,40,y+7,high_contrast?theme.bg:theme.rail,12);
        else{wchar_t n[3];StringCchPrintfW(n,3,L"%d",i+1);label(dc,n,33,y,28,28,bold,i<=page?(high_contrast?theme.bg:theme.rail):theme.railmute,DT_CENTER|DT_VCENTER|DT_SINGLELINE);}
        label(dc,step_name(i),76,y-1,145,30,i==page?bold:body,c,DT_SINGLELINE|DT_VCENTER);
    }
    line(dc,25,452,225,452,theme.railactive,1);
    label(dc,L"Local installation",26,470,200,20,bold,theme.railtext,DT_SINGLELINE);
    label(dc,L"Just for this Windows account",26,494,210,18,small,theme.railmute,DT_SINGLELINE);
}
static void card_row(HDC dc,int y,const wchar_t* heading,const wchar_t* detail,int last){
    label(dc,heading,307,y,480,20,bold,theme.ink,DT_SINGLELINE);
    label(dc,detail,307,y+24,480,24,body,theme.muted,DT_SINGLELINE|DT_END_ELLIPSIS);
    if(!last)line(dc,308,y+57,798,y+57,theme.edge,1);
}
static void paint_content(HDC dc){
    const int x=286,w=538;
    const wchar_t *head=L"",*sub=L"";
    if(page==0){
        head=IS_REMOVAL?L"Uninstall Paper":(updating?L"Update Paper":L"Welcome to Paper");
        sub=IS_REMOVAL?L"Remove the application from this Windows account.":(updating?L"Install the latest version without losing your preferences.":L"Your PDF, image and XML tools, ready to use offline.");
    }else if(page==1){
        head=IS_REMOVAL?L"Ready to remove":L"Installation options";
        sub=IS_REMOVAL?L"Review what will be removed before continuing.":L"Choose how Paper will be available on your computer.";
    }else if(page==2){
        head=IS_REMOVAL?L"Removing Paper…":L"Installing Paper…";
        sub=L"This should only take a moment. Keep this window open.";
    }else{
        head=failure_text?(IS_REMOVAL?L"Removal interrupted":L"Installation interrupted"):
             (IS_REMOVAL?L"Paper removed":(updating?L"Paper is updated":L"Paper is ready"));
        sub=failure_text?L"Check the information below and try again.":(IS_REMOVAL?L"Your documents and appearance preferences are still intact.":L"Open Paper and get back to your documents.");
    }
    label(dc,head,x,38,w,52,title,theme.ink,DT_SINGLELINE|DT_VCENTER);
    label(dc,sub,x,102,w,54,body,theme.muted,DT_WORDBREAK);
    if(page==0){
        roundbox(dc,rect(x,162,w,214),16,theme.card,theme.edge);
        if(IS_REMOVAL){
            card_row(dc,182,L"Application",L"Paper and its command-line client will be removed.",0);
            card_row(dc,247,L"Documents",L"Your original documents and outputs will stay in place.",0);
            card_row(dc,312,L"Preferences",L"Your language, theme and accent settings will be kept.",1);
        }else{
            card_row(dc,182,L"Paper " VERSION,L"Desktop app and command-line tools",0);
            card_row(dc,247,L"Offline by design",L"No account, internet connection or background service.",0);
            card_row(dc,312,L"Windows 10 / 11 · 64-bit",L"Installs for your account; no administrator access needed.",1);
        }
    }else if(page==1){
        if(IS_REMOVAL){
            roundbox(dc,rect(x,168,w,204),16,theme.card,theme.edge);
            card_row(dc,189,L"Remove",L"App files, Start menu and Paper desktop shortcuts.",0);
            card_row(dc,254,L"Keep",L"Documents and personal appearance settings.",1);
        }else{
            label(dc,L"Install location",x,158,w,24,bold,theme.ink,DT_SINGLELINE);
            roundbox(dc,rect(x,188,w,43),10,theme.card,theme.edge);
            label(dc,L"Managed per-user folder · approximately 20 MB required",x,239,w,22,small,theme.muted,DT_SINGLELINE);
            roundbox(dc,rect(x,280,w,124),16,theme.card,theme.edge);
            label(dc,L"Shortcuts",x+18,296,w-36,24,bold,theme.ink,DT_SINGLELINE);
            label(dc,L"Start menu shortcut is included.",x+18,370,w-36,22,small,theme.muted,DT_SINGLELINE);
        }
    }else if(page==2){
        roundbox(dc,rect(x,176,w,173),16,theme.card,theme.edge);
        label(dc,status_line,x+20,197,w-40,32,bold,theme.ink,DT_SINGLELINE|DT_END_ELLIPSIS);
        wchar_t pct[16];StringCchPrintfW(pct,16,L"%d%%",shown_progress);
        label(dc,pct,x+20,242,w-40,22,body,theme.muted,DT_RIGHT|DT_SINGLELINE);
        roundbox(dc,rect(x+20,273,w-40,12),6,theme.edge,theme.edge);
        int n=(int)((w-40)*progress_motion.value+0.5f);
        if(n>0)roundbox(dc,rect(x+20,273,n,12),n<12?n/2:6,theme.accent,theme.accent);
        label(dc,IS_REMOVAL?L"Removing only Paper's installation files.":L"All files are included in this installer.",x+20,305,w-40,25,small,theme.muted,DT_SINGLELINE);
    }else{
        COLORREF tint=mix(theme.card,theme.accent,0.13f);
        roundbox(dc,rect(x,170,w,180),16,theme.card,theme.edge);
        if(!failure_text){
            roundbox(dc,rect(x+20,191,54,54),27,tint,tint);
            float t=page_ease;
            if(t>=0.5f) {
                line(dc,x+35,219,x+43,231,theme.accent,2);
                float f=(t-0.5f)*2.0f;
                line(dc,x+43,231,x+43+(int)(16*f),231-(int)(24*f),theme.accent,2);
            }else line(dc,x+35,219,x+35+(int)(16*t),219+(int)(24*t),theme.accent,2);
            label(dc,IS_REMOVAL?L"Removal complete":L"Installation complete",x+90,192,w-110,30,bold,theme.ink,DT_VCENTER|DT_SINGLELINE);
            label(dc,IS_REMOVAL?L"Your files and settings have been preserved.":L"Paper is available from the Start menu.",x+90,222,w-110,47,body,theme.muted,DT_WORDBREAK);
            if(warning_text) label(dc,warning_text,x+20,275,w-40,65,small,theme.muted,DT_WORDBREAK);
            else label(dc,IS_REMOVAL?L"You can reinstall Paper at any time.":L"Version " VERSION L" · Windows x64",x+20,292,w-40,24,small,theme.muted,DT_SINGLELINE);
        }else{
            label(dc,L"Setup could not finish",x+20,191,w-40,29,bold,theme.ink,DT_SINGLELINE);
            label(dc,failure_text,x+20,230,w-40,105,body,theme.muted,DT_WORDBREAK);
        }
    }
}
static void draw_checkbox(HDC dc,RECT r,HWND hwnd,int checked,int enabled,float hover_amount,float level,int focus){
    COLORREF background=hwnd==desktop_btn?theme.card:theme.bg;
    fill(dc,r,background);
    int cy=r.top+(r.bottom-r.top-px(18))/2;
    RECT tick={r.left+px(1),cy,r.left+px(19),cy+px(18)};
    COLORREF edge=enabled?mix(theme.muted,theme.accent,level):theme.edge;
    COLORREF fillcolor=mix(background,theme.accent,level);
    if(enabled)fillcolor=mix(fillcolor,theme.accent,hover_amount*0.13f*(1.0f-level));
    if(focus && enabled){edge=theme.accent;InflateRect(&tick,-px(1),-px(1));}
    roundbox_stroke(dc,tick,5,fillcolor,edge,focus?2:1);
    if(level>0.01f){
        HPEN p=CreatePen(PS_SOLID,px(2),mix(fillcolor,theme.onaccent,level));
        HGDIOBJ old=SelectObject(dc,p);
        MoveToEx(dc,r.left+px(5),cy+px(9),NULL);
        LineTo(dc,r.left+px(9),cy+px(13));
        LineTo(dc,r.left+px(15),cy+px(5));
        SelectObject(dc,old);DeleteObject(p);
    }
    RECT text=r;text.left+=px(30);
    wchar_t value[128];GetWindowTextW(hwnd,value,128);
    HGDIOBJ old=SelectObject(dc,body);
    SetTextColor(dc,enabled?theme.ink:theme.muted);SetBkMode(dc,TRANSPARENT);
    DrawTextW(dc,value,-1,&text,DT_SINGLELINE|DT_VCENTER|DT_NOPREFIX);
    SelectObject(dc,old);
    (void)checked;
}
static void paint_transition_controls(HDC dc){
    if(IS_REMOVAL)return;
    if(page==1){
        label(dc,app,298,200,512,23,body,theme.ink,DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS);
        int checked=SendMessageW(desktop_btn,BM_GETCHECK,0,0)==BST_CHECKED;
        draw_checkbox(dc,rect(304,325,497,32),desktop_btn,checked,IsWindowEnabled(desktop_btn),0,(float)checked,0);
    }else if(page==3&&!failure_text){
        int checked=SendMessageW(launch_btn,BM_GETCHECK,0,0)==BST_CHECKED;
        draw_checkbox(dc,rect(286,370,538,34),launch_btn,checked,1,0,(float)checked,0);
    }
}
static void paint_main(HDC dc){
    fill(dc,rect(0,0,UI_W,UI_H),theme.bg);sidebar(dc);
    RECT pane=rect(RAIL,0,UI_W-RAIL,452);
    if(animating_page&&old_page_frame.dc){
        HDC layer=frame_target(&next_page_frame,dc,px(UI_W),px(452));
        if(layer){
            fill(layer,rect(0,0,UI_W,452),theme.bg);
            paint_content(layer);paint_transition_controls(layer);
            int saved=SaveDC(dc);
            IntersectClipRect(dc,pane.left,pane.top,pane.right,pane.bottom);
            /* Keep outgoing content on screen beneath the incoming page.
             * A short positional cue and crossfade avoid flashing blank white. */
            BitBlt(dc,pane.left,pane.top,pane.right-pane.left,pane.bottom-pane.top,
                   old_page_frame.dc,pane.left,pane.top,SRCCOPY);
            BLENDFUNCTION blendop={AC_SRC_OVER,0,(BYTE)(255.0f*page_ease+0.5f),0};
            int dx=px(page_offset);
            if(!AlphaBlend(dc,pane.left+dx,pane.top,pane.right-pane.left,pane.bottom-pane.top,
                           layer,pane.left,pane.top,pane.right-pane.left,pane.bottom-pane.top,blendop))
                BitBlt(dc,pane.left,pane.top,pane.right-pane.left,pane.bottom-pane.top,layer,pane.left,pane.top,SRCCOPY);
            RestoreDC(dc,saved);
        }else{paint_content(dc);paint_transition_controls(dc);}
    }else{
        paint_content(dc);
        // Replicas behind live controls let the next transition snapshot include them.
        paint_transition_controls(dc);
    }
    line(dc,RAIL,452,UI_W,452,theme.edge,1);
    if(page==1&&!IS_REMOVAL)label(dc,L"No admin access needed",286,476,145,32,small,theme.muted,DT_SINGLELINE|DT_VCENTER);
}
static int capture_current_page(void){
    if(!main_frame_valid||!main_frame.dc)return 0;
    HDC dst=frame_target(&old_page_frame,main_frame.dc,px(UI_W),px(452));
    if(!dst)return 0;
    if(!BitBlt(dst,0,0,px(UI_W),px(452),main_frame.dc,0,0,SRCCOPY))return 0;
    if(!animating_page&&(page==1||IsWindowVisible(launch_btn)))paint_transition_controls(dst);
    return 1;
}
static void draw_button(HDC dc,RECT rect,HWND hwnd,int i){
    int disabled=!IsWindowEnabled(hwnd),primary=i==0;
    COLORREF base=primary?theme.accent:theme.card,fg=primary?theme.onaccent:theme.ink;
    if(disabled){base=theme.edge;fg=theme.muted;}
    float down=reduce_motion?(float)pressing[i]:press[i].value;
    float over=reduce_motion?(float)hovering[i]:hover[i].value;
    float amt=disabled?0.0f:down*0.16f+0.085f*over*(1.0f-down);
    COLORREF color=mix(base,primary?fg:theme.accent,amt);
    fill(dc,rect,theme.bg);
    RECT r=rect;r.right--;r.bottom--;
    int ring=GetFocus()==hwnd&&(keyboard_focus||high_contrast)&&!disabled;
    COLORREF edge=ring?(primary?theme.onaccent:theme.accent):(primary?color:theme.edge);
    // Keep a fixed footprint even at peak pressure. Only the tone animates.
    if(ring)InflateRect(&r,-px(1),-px(1));
    roundbox_stroke(dc,r,11,color,edge,ring?2:1);
    wchar_t name[96];GetWindowTextW(hwnd,name,96);
    HGDIOBJ prev=SelectObject(dc,bold);SetBkMode(dc,TRANSPARENT);SetTextColor(dc,fg);
    DrawTextW(dc,name,-1,&r,DT_CENTER|DT_VCENTER|DT_SINGLELINE|DT_NOPREFIX);SelectObject(dc,prev);
}
static void paint_control(HWND hwnd,HDC target,int index){
    RECT r;GetClientRect(hwnd,&r);
    HDC dc=frame_target(&control_frames[index],target,r.right,r.bottom);
    if(!dc)dc=target;
    if(index<3)draw_button(dc,r,hwnd,index);
    else{
        int i=index-3,checked=SendMessageW(hwnd,BM_GETCHECK,0,0)==BST_CHECKED;
        draw_checkbox(dc,r,hwnd,checked,IsWindowEnabled(hwnd),reduce_motion?(float)check_hovering[i]:check_hover[i].value,
                      reduce_motion?(float)checked:check_level[i].value,GetFocus()==hwnd&&(keyboard_focus||high_contrast));
    }
    if(dc!=target)BitBlt(target,0,0,r.right,r.bottom,dc,0,0,SRCCOPY);
}
static LRESULT CALLBACK control_proc(HWND hwnd,UINT message,WPARAM wp,LPARAM lp,UINT_PTR id,DWORD_PTR data){
    (void)id;int index=(int)data,is_check=index>=3,i=is_check?index-3:index;
    int *hot=is_check?&check_hovering[i]:&hovering[i];
    if(message==WM_ERASEBKGND)return 1;
    if(message==WM_PAINT){
        PAINTSTRUCT ps;HDC dc=BeginPaint(hwnd,&ps);
        paint_control(hwnd,dc,index);EndPaint(hwnd,&ps);return 0;
    }
    if(message==WM_PRINTCLIENT){paint_control(hwnd,(HDC)wp,index);return 0;}
    if(message==WM_NCDESTROY){
        RemoveWindowSubclass(hwnd,control_proc,1);dispose_buffer(&control_frames[index]);
        return DefSubclassProc(hwnd,message,wp,lp);
    }
    int change=0;
    if(message==WM_MOUSEMOVE){
        RECT r;GetClientRect(hwnd,&r);
        POINT pointer={(short)LOWORD(lp),(short)HIWORD(lp)};
        int inside=PtInRect(&r,pointer);
        if(inside!=*hot){
            *hot=inside;change=1;
            if(inside){TRACKMOUSEEVENT t={sizeof(t),TME_LEAVE,hwnd,0};TrackMouseEvent(&t);}
        }
    }else if(message==WM_MOUSELEAVE){*hot=0;change=1;}
    else if(message==WM_SHOWWINDOW&&!wp){*hot=0;if(!is_check)pressing[i]=0;
        change=1;}
    else if(message==WM_LBUTTONDOWN||(message==WM_KEYDOWN&&(wp==VK_SPACE||wp==VK_RETURN))){
        if(!is_check)pressing[i]=1;
        change=1;
    }else if(message==WM_LBUTTONUP||message==WM_CAPTURECHANGED||message==WM_KEYUP||message==WM_KILLFOCUS){
        if(!is_check)pressing[i]=0;
        change=1;
    }else if(message==BM_SETSTATE){if(!is_check)pressing[i]=wp!=0;change=1;}
    else if(message==WM_SETFOCUS||message==WM_ENABLE||message==BM_SETCHECK||message==WM_SETTEXT)change=1;
    LRESULT result=DefSubclassProc(hwnd,message,wp,lp);
    if(change&&IsWindow(hwnd)){wake_motion();InvalidateRect(hwnd,NULL,FALSE);}
    return result;
}
static HWND control(DWORD style,const wchar_t *cls,const wchar_t *name,int id){
    return CreateWindowExW(0,cls,name,WS_CHILD|WS_TABSTOP|style,0,0,0,0,wizard,(HMENU)(INT_PTR)id,setup_instance,NULL);
}
static void locate(HWND c,int x,int y,int w,int h){MoveWindow(c,px(x),px(y),px(w),px(h),TRUE);}
static void arrange(void){
    locate(next_btn,685,470,139,40);
    locate(back_btn,435,470,102,40);
    locate(cancel_btn,549,470,124,40);
    locate(desktop_btn,304,325,497,32);
    locate(launch_btn,286,370,538,34);
    locate(path_box,298,200,512,23);
    HWND ctr[]={next_btn,back_btn,cancel_btn,desktop_btn,launch_btn,path_box};
    for(int i=0;i<6;i++){SendMessageW(ctr[i],WM_SETFONT,(WPARAM)body,TRUE);if(dark&&!high_contrast)SetWindowTheme(ctr[i],L"DarkMode_Explorer",NULL);else SetWindowTheme(ctr[i],NULL,NULL);}
}
static void show_content_controls(void){
    int show=!animating_page;
    ShowWindow(desktop_btn,show&&page==1&&!IS_REMOVAL?SW_SHOWNA:SW_HIDE);
    ShowWindow(path_box,show&&page==1&&!IS_REMOVAL?SW_SHOWNA:SW_HIDE);
    ShowWindow(launch_btn,show&&page==3&&!IS_REMOVAL&&!failure_text?SW_SHOWNA:SW_HIDE);
    HWND checks[]={desktop_btn,launch_btn};
    for(int i=0;i<2;i++)motion_snap(&check_level[i],SendMessageW(checks[i],BM_GETCHECK,0,0)==BST_CHECKED?1.0f:0.0f);
}
static void end_transition(void){
    if(!animating_page)return;
    animating_page=0;page_ease=1.0f;page_offset=0;previous_page=page;
    show_content_controls();InvalidateRect(wizard,NULL,FALSE);
}
static void show_page(int p){
    int captured=p!=page&&!reduce_motion&&capture_current_page();
    previous_page=page;page=p;int fail=failure_text!=NULL;
    animating_page=captured;page_start=motion_clock();page_ease=captured?0.0f:1.0f;
    page_offset=captured?(p<previous_page?-10:10):0;
    if(reduce_motion||!main_frame_valid)motion_snap(&step_motion,p/3.0f);
    ShowWindow(back_btn,p==1?SW_SHOW:SW_HIDE);
    ShowWindow(cancel_btn,p<=1?SW_SHOW:SW_HIDE);
    ShowWindow(next_btn,p==2?SW_HIDE:SW_SHOW);
    show_content_controls();
    SetWindowTextW(next_btn,p==0?L"Continue":p==1?(IS_REMOVAL?L"Uninstall":(updating?L"Update":L"Install")):fail?L"Try again":L"Finish");
    /* An interrupted operation can be closed even when retry is offered. */
    if(p==3&&fail){ShowWindow(cancel_btn,SW_SHOW);SetWindowTextW(cancel_btn,L"Close");}
    else SetWindowTextW(cancel_btn,L"Cancel");
    EnableWindow(desktop_btn,desktop_shortcut[0]!=0);
    if(p!=2)SetFocus(next_btn);else SetFocus(wizard);
    wake_motion();InvalidateRect(wizard,NULL,FALSE);
}
static DWORD WINAPI do_work(LPVOID ignored){
    (void)ignored;HRESULT com=CoInitializeEx(NULL,COINIT_APARTMENTTHREADED);
#ifdef PAPER_UNINSTALL
    int result=uninstall();
#else
    int result=install();
#endif
    if(SUCCEEDED(com))CoUninitialize();
    PostMessageW(wizard,WM_SETUP_DONE,(WPARAM)result,0);
    return 0;
}
static void begin_work(void){
    want_desktop=SendMessageW(desktop_btn,BM_GETCHECK,0,0)==BST_CHECKED;
    failure_text=NULL;warning_text=NULL;status_line=L"Preparing…";shown_progress=target_progress=0;motion_snap(&progress_motion,0.0f);finish_pending=0;busy=1;
    ShowWindow(next_btn,SW_HIDE);show_page(2);
    EnableMenuItem(GetSystemMenu(wizard,FALSE),SC_CLOSE,MF_BYCOMMAND|MF_GRAYED);
    HANDLE h=CreateThread(NULL,0,do_work,NULL,0,NULL);
    if(h)CloseHandle(h);
    else{
        failure_text=L"Windows could not start the installation task. Try again.";busy=0;result_code=1;
        EnableMenuItem(GetSystemMenu(wizard,FALSE),SC_CLOSE,MF_BYCOMMAND|MF_ENABLED);show_page(3);
    }
}
static void update_titlebar(void){
    BOOL darkmode=dark&&!high_contrast;
    if(FAILED(DwmSetWindowAttribute(wizard,20,&darkmode,sizeof(darkmode))))DwmSetWindowAttribute(wizard,19,&darkmode,sizeof(darkmode));
    DWORD roundcorner=2;DwmSetWindowAttribute(wizard,33,&roundcorner,sizeof(roundcorner));
}
static void fit_window(HWND hwnd,RECT work,int requested_dpi,const RECT *suggested){
    // Keep all controls on screen, including at high accessibility scaling.
    int ds=requested_dpi;int maxw=work.right-work.left-24,maxh=work.bottom-work.top-60;
    if(MulDiv(UI_W,ds,96)>maxw)ds=MulDiv(maxw,96,UI_W);
    if(MulDiv(UI_H,ds,96)>maxh)ds=MulDiv(maxh,96,UI_H);
    if(ds<48)ds=48;
    end_transition();main_frame_valid=0;dispose_buffer(&old_page_frame);dispose_buffer(&next_page_frame);
    scale=ds;RECT r={0,0,px(UI_W),px(UI_H)};
    typedef BOOL (WINAPI *AdjustDpi)(LPRECT,DWORD,BOOL,DWORD,UINT);
    AdjustDpi adjust=(AdjustDpi)GetProcAddress(GetModuleHandleW(L"user32.dll"),"AdjustWindowRectExForDpi");
    DWORD style=(DWORD)GetWindowLongPtrW(hwnd,GWL_STYLE);
    DWORD ex=(DWORD)GetWindowLongPtrW(hwnd,GWL_EXSTYLE);
    if(adjust)adjust(&r,style,FALSE,ex,(UINT)requested_dpi);else AdjustWindowRectEx(&r,style,FALSE,ex);
    int w=r.right-r.left,h=r.bottom-r.top;
    int x=suggested?suggested->left:work.left+(work.right-work.left-w)/2;
    int y=suggested?suggested->top:work.top+(work.bottom-work.top-h)/2;
    if(x<work.left)x=work.left;
    if(y<work.top)y=work.top;
    if(x+w>work.right)x=work.right-w;
    if(y+h>work.bottom)y=work.bottom-h;
    SetWindowPos(hwnd,NULL,x,y,w,h,SWP_NOZORDER|SWP_NOACTIVATE);
    if(display_icon)DestroyIcon(display_icon);
    display_icon=(HICON)LoadImageW(setup_instance,MAKEINTRESOURCEW(1),IMAGE_ICON,px(46),px(46),0);
    fonts();arrange();InvalidateRect(hwnd,NULL,FALSE);
}
static LRESULT CALLBACK wizard_proc(HWND hwnd,UINT message,WPARAM wp,LPARAM lp){
    switch(message){
    case WM_ERASEBKGND:return 1;
    case WM_PAINT:{
        PAINTSTRUCT ps;HDC dc=BeginPaint(hwnd,&ps);RECT r;GetClientRect(hwnd,&r);
        HDC mem=frame_target(&main_frame,dc,r.right,r.bottom);
        if(mem){
            fill(mem,r,theme.bg);paint_main(mem);main_frame_valid=1;
            BitBlt(dc,0,0,r.right,r.bottom,mem,0,0,SRCCOPY);
        }else{main_frame_valid=0;paint_main(dc);}
        EndPaint(hwnd,&ps);return 0;}
    case WM_DRAWITEM:{
        // The native BUTTON control may request synchronous owner drawing
        // during hover or focus changes. Coalesce it into a buffered WM_PAINT.
        DRAWITEMSTRUCT *d=(DRAWITEMSTRUCT*)lp;
        if(d&&d->CtlType==ODT_BUTTON){InvalidateRect(d->hwndItem,NULL,FALSE);return TRUE;}
        break;}
    case WM_LBUTTONDOWN:
        if(animating_page){
            end_transition();
            POINT p={(short)LOWORD(lp),(short)HIWORD(lp)};
            HWND child=ChildWindowFromPointEx(hwnd,p,CWP_SKIPINVISIBLE|CWP_SKIPDISABLED);
            if(child&&child!=hwnd){MapWindowPoints(hwnd,child,&p,1);SendMessageW(child,WM_LBUTTONDOWN,wp,MAKELPARAM(p.x,p.y));}
            return 0;
        }
        break;
    case WM_CTLCOLORSTATIC:
    case WM_CTLCOLOREDIT:
    case WM_CTLCOLORBTN:{
        HDC dc=(HDC)wp;SetTextColor(dc,theme.ink);
        int oncard=(HWND)lp==path_box||(HWND)lp==desktop_btn;
        SetBkColor(dc,oncard?theme.card:theme.bg);
        return (LRESULT)(oncard?field:surface);}
    case WM_SETUP_PROGRESS:
        target_progress=(int)wp;status_line=(const wchar_t*)lp;
        if(reduce_motion){shown_progress=target_progress;motion_snap(&progress_motion,target_progress/100.0f);}
        wake_motion();InvalidateRect(hwnd,NULL,FALSE);return 0;
    case WM_SETUP_DONE:
        result_code=(int)wp;
        if(!result_code&&!failure_text){
            target_progress=100;
            if(!reduce_motion&&page==2){
                finish_pending=1;finish_at=motion_clock()+FINISH_MS/1000.0;
                wake_motion();InvalidateRect(hwnd,NULL,FALSE);return 0;
            }
            shown_progress=100;motion_snap(&progress_motion,1.0f);
        }
        busy=0;EnableMenuItem(GetSystemMenu(hwnd,FALSE),SC_CLOSE,MF_BYCOMMAND|MF_ENABLED);DrawMenuBar(hwnd);
        show_page(3);return 0;
    case WM_TIMER:{
        if(wp!=TIMER_UI)return 0;
        double now=motion_clock();
        float dt=(float)(now-last_frame);last_frame=now;
        if(dt<0)dt=0;
        if(dt>0.1f)dt=0.1f;
        int active=0,redraw=0;
        HWND buttons[]={next_btn,back_btn,cancel_btn};
        for(int i=0;i<3;i++){
            float target=(float)(hovering[i]&&IsWindowVisible(buttons[i])&&IsWindowEnabled(buttons[i]));
            float held=(float)(pressing[i]&&IsWindowVisible(buttons[i])&&IsWindowEnabled(buttons[i]));
            int changed=motion_step(&hover[i],target,dt,34.0f,reduce_motion);
            changed|=motion_step(&press[i],held,dt,48.0f,reduce_motion);
            if(changed&&IsWindowVisible(buttons[i]))InvalidateRect(buttons[i],NULL,FALSE);
            active|=motion_active(hover[i],target)||motion_active(press[i],held);
        }
        HWND checks[]={desktop_btn,launch_btn};
        for(int i=0;i<2;i++){
            float target=(float)(check_hovering[i]&&IsWindowVisible(checks[i]));
            float checked=SendMessageW(checks[i],BM_GETCHECK,0,0)==BST_CHECKED?1.0f:0.0f;
            int changed=motion_step(&check_hover[i],target,dt,34.0f,reduce_motion);
            changed|=motion_step(&check_level[i],checked,dt,33.0f,reduce_motion);
            if(changed&&IsWindowVisible(checks[i]))InvalidateRect(checks[i],NULL,FALSE);
            active|=motion_active(check_hover[i],target)||motion_active(check_level[i],checked);
        }
        redraw|=motion_step(&step_motion,page/3.0f,dt,28.0f,reduce_motion);
        active|=motion_active(step_motion,page/3.0f);
        if(animating_page){
            float t=(float)((now-page_start)*1000.0/PAGE_MS);
            if(t>=1.0f||reduce_motion)end_transition();
            else{
                page_ease=page_curve(t);
                page_offset=(int)((page<previous_page?-10.0f:10.0f)*(1.0f-page_ease));
                redraw=1;active=1;
            }
        }
        if(page==2){
            redraw|=motion_step(&progress_motion,target_progress/100.0f,dt,31.0f,reduce_motion);
            shown_progress=(int)(progress_motion.value*100.0f+0.5f);
            active|=motion_active(progress_motion,target_progress/100.0f);
        }
        if(finish_pending&&(now>=finish_at||reduce_motion)){
            finish_pending=0;busy=0;shown_progress=100;motion_snap(&progress_motion,1.0f);
            EnableMenuItem(GetSystemMenu(hwnd,FALSE),SC_CLOSE,MF_BYCOMMAND|MF_ENABLED);DrawMenuBar(hwnd);
            show_page(3);active=1;
        }
        if(redraw)InvalidateRect(hwnd,NULL,FALSE);
        if(!active&&!finish_pending&&!animating_page){KillTimer(hwnd,TIMER_UI);timer_running=0;}
        return 0;}
    case WM_DPICHANGED:{
        RECT* suggested=(RECT*)lp;MONITORINFO mi={0};mi.cbSize=sizeof(mi);GetMonitorInfoW(MonitorFromRect(suggested,MONITOR_DEFAULTTONEAREST),&mi);
        fit_window(hwnd,mi.rcWork,HIWORD(wp),suggested);return 0;}
    case WM_SETTINGCHANGE:case WM_THEMECHANGED:case WM_SYSCOLORCHANGE:
        if(next_btn){end_transition();main_frame_valid=0;read_theme();update_titlebar();arrange();wake_motion();InvalidateRect(hwnd,NULL,FALSE);}return 0;
    case DM_GETDEFID:return MAKELRESULT(ID_NEXT,DC_HASDEFID);
    case WM_COMMAND:
        switch(LOWORD(wp)){
        case ID_BACK:if(page==1)show_page(0);return 0;
        case ID_CANCEL:case IDCANCEL:if(!busy)DestroyWindow(hwnd);return 0;
        case ID_NEXT:case IDOK:
            if(busy)return 0;
            if(page==0)show_page(1);
            else if(page==1)begin_work();
            else if(page==3){
                if(failure_text){failure_text=NULL;show_page(1);}
                else{
                    if(!IS_REMOVAL&&SendMessageW(launch_btn,BM_GETCHECK,0,0)==BST_CHECKED){
                        if((INT_PTR)ShellExecuteW(hwnd,L"open",executable,NULL,app,SW_SHOWNORMAL)<=32){msg(L"Paper installed, but Windows could not launch it. Open Paper from the Start menu.",MB_OK|MB_ICONWARNING);}
                    }
                    DestroyWindow(hwnd);
                }
            }
            return 0;
        }break;
    case WM_CLOSE:if(!busy)DestroyWindow(hwnd);return 0;
    case WM_DESTROY:KillTimer(hwnd,TIMER_UI);timer_running=0;PostQuitMessage(result_code);return 0;
    }
    return DefWindowProcW(hwnd,message,wp,lp);
}
static int run_wizard(HINSTANCE instance){
    setup_instance=instance;
    updating=owned(app);
    read_theme();
    for(int i=0;i<2;i++){
        HRSRC r=FindResourceW(instance,MAKEINTRESOURCEW(201+i),RT_RCDATA);
        if(r){HGLOBAL h=LoadResource(instance,r);DWORD count=0;if(h)embedded_font[i]=AddFontMemResourceEx(LockResource(h),SizeofResource(instance,r),NULL,&count);}
    }
    brand_icon=LoadIconW(instance,MAKEINTRESOURCEW(1));
    WNDCLASSEXW cls={0};cls.cbSize=sizeof(cls);cls.hInstance=instance;cls.lpfnWndProc=wizard_proc;cls.hCursor=LoadCursor(NULL,IDC_ARROW);cls.hIcon=brand_icon;cls.hIconSm=brand_icon;cls.lpszClassName=L"PaperSetupWizard";
    if(!RegisterClassExW(&cls))return 1;
    wizard=CreateWindowExW(WS_EX_DLGMODALFRAME|WS_EX_CONTROLPARENT,cls.lpszClassName,IS_REMOVAL?L"Uninstall Paper":L"Paper Setup",WS_OVERLAPPED|WS_CAPTION|WS_SYSMENU|WS_MINIMIZEBOX|WS_CLIPCHILDREN,0,0,UI_W,UI_H,NULL,NULL,instance,NULL);
    if(!wizard)return 1;
    path_box=control(ES_AUTOHSCROLL|ES_READONLY,L"EDIT",app,ID_PATH);
    desktop_btn=control(BS_AUTOCHECKBOX,L"BUTTON",L"Create a desktop shortcut",ID_DESKTOP);
    launch_btn=control(BS_AUTOCHECKBOX,L"BUTTON",L"Launch Paper when setup closes",ID_LAUNCH);
    back_btn=control(BS_OWNERDRAW,L"BUTTON",L"Back",ID_BACK);
    cancel_btn=control(BS_OWNERDRAW,L"BUTTON",L"Cancel",ID_CANCEL);
    next_btn=control(BS_OWNERDRAW,L"BUTTON",L"Continue",ID_NEXT);
    if(!next_btn||!back_btn||!cancel_btn||!path_box||!desktop_btn||!launch_btn){DestroyWindow(wizard);return 1;}
    HWND buttons[]={next_btn,back_btn,cancel_btn};
    for(int i=0;i<3;i++)SetWindowSubclass(buttons[i],control_proc,1,(DWORD_PTR)i);
    SetWindowSubclass(desktop_btn,control_proc,1,3);
    SetWindowSubclass(launch_btn,control_proc,1,4);
    SendMessageW(desktop_btn,BM_SETCHECK,desktop_shortcut[0]&&exists(desktop_shortcut)&&shell_link_matches(desktop_shortcut)?BST_CHECKED:BST_UNCHECKED,0);
    SendMessageW(launch_btn,BM_SETCHECK,BST_CHECKED,0);
    POINT cursor;GetCursorPos(&cursor);MONITORINFO mi={0};mi.cbSize=sizeof(mi);
    HMONITOR monitor=MonitorFromPoint(cursor,MONITOR_DEFAULTTONEAREST);GetMonitorInfoW(monitor,&mi);
    int dpi=96;
    HMODULE shcore=LoadLibraryW(L"shcore.dll");if(shcore){
        typedef HRESULT (WINAPI *MonitorDpi)(HMONITOR,int,UINT*,UINT*);
        MonitorDpi get=(MonitorDpi)GetProcAddress(shcore,"GetDpiForMonitor");
        UINT x=96,y=96;if(get&&SUCCEEDED(get(monitor,0,&x,&y)))dpi=(int)y;FreeLibrary(shcore);
    }
    fit_window(wizard,mi.rcWork,dpi,NULL);update_titlebar();show_page(0);
    ShowWindow(wizard,SW_SHOW);UpdateWindow(wizard);SetFocus(next_btn);
    MSG m;while(GetMessageW(&m,NULL,0,0)>0){
        int previous=keyboard_focus;
        if(m.message==WM_KEYDOWN && (m.wParam==VK_TAB||m.wParam==VK_UP||m.wParam==VK_DOWN||m.wParam==VK_LEFT||m.wParam==VK_RIGHT)){
            keyboard_focus=1;
            if(m.wParam==VK_TAB)end_transition();
        }else if(m.message==WM_LBUTTONDOWN||m.message==WM_RBUTTONDOWN||m.message==WM_NCLBUTTONDOWN)keyboard_focus=0;
        if(previous!=keyboard_focus){
            HWND controls[]={next_btn,back_btn,cancel_btn,desktop_btn,launch_btn};
            for(int i=0;i<5;i++)InvalidateRect(controls[i],NULL,FALSE);
        }
        if(!IsDialogMessageW(wizard,&m)){TranslateMessage(&m);DispatchMessageW(&m);}
    }
    dispose_buffer(&main_frame);dispose_buffer(&old_page_frame);dispose_buffer(&next_page_frame);
    for(int i=0;i<5;i++)dispose_buffer(&control_frames[i]);
    HFONT all[]={body,small,bold,title,brand,huge};for(int i=0;i<6;i++)if(all[i])DeleteObject(all[i]);
    if(display_icon)DestroyIcon(display_icon);
    DeleteObject(surface);DeleteObject(field);for(int i=0;i<2;i++)if(embedded_font[i])RemoveFontMemResourceEx(embedded_font[i]);
    return (int)m.wParam;
}
