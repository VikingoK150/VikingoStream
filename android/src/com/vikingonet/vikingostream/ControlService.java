package com.vikingonet.vikingostream;

import android.accessibilityservice.*;
import android.content.*;
import android.content.pm.ActivityInfo;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.media.AudioManager;
import android.os.*;
import android.util.DisplayMetrics;
import android.view.View;
import android.view.WindowManager;
import android.view.accessibility.*;
import com.vikingonet.vikingostream.proto.HostEngine;

public class ControlService extends AccessibilityService implements HostEngine.InputListener {
    public static volatile ControlService instance;
    public static volatile java.util.function.Consumer<String> onLocalClipboard;
    public static volatile Runnable onOrientationChanged;
    public static boolean isEnabled(){return instance!=null;}
    private final Handler ui=new Handler(Looper.getMainLooper());
    private float x,y,startX,startY,lastDragX,lastDragY;
    private Path drag;
    private boolean moved,shift,ctrl,dragging,gestureBusy;
    private long lastDragStepMs;
    private GestureDescription.StrokeDescription activeStroke;
    private View orientationView;
    private int forcedOrientation=ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED;

    @Override protected void onServiceConnected(){instance=this;}
    @Override public void onDestroy(){clearOrientation();instance=null;super.onDestroy();}
    @Override public void onAccessibilityEvent(AccessibilityEvent e){}
    @Override public void onInterrupt(){drag=null;dragging=false;activeStroke=null;gestureBusy=false;}

    private DisplayMetrics physicalMetrics(){
        WindowManager wm=getSystemService(WindowManager.class);
        DisplayMetrics metrics=new DisplayMetrics();
        if(Build.VERSION.SDK_INT>=30){
            Rect bounds=wm.getMaximumWindowMetrics().getBounds();
            metrics.setTo(getResources().getDisplayMetrics());
            metrics.widthPixels=bounds.width();metrics.heightPixels=bounds.height();
        }else wm.getDefaultDisplay().getRealMetrics(metrics);
        return metrics;
    }

    public void onAndroidAction(int action){ui.post(()->{
        switch(action){
            case 1:performGlobalAction(GLOBAL_ACTION_BACK);break;
            case 2:performGlobalAction(GLOBAL_ACTION_HOME);break;
            case 3:performGlobalAction(GLOBAL_ACTION_RECENTS);break;
            case 4:performGlobalAction(GLOBAL_ACTION_NOTIFICATIONS);break;
            case 5:case 6:getSystemService(AudioManager.class).adjustStreamVolume(AudioManager.STREAM_MUSIC,action==5?AudioManager.ADJUST_RAISE:AudioManager.ADJUST_LOWER,AudioManager.FLAG_SHOW_UI);break;
            case 7:performGlobalAction(GLOBAL_ACTION_LOCK_SCREEN);break;
            case 8:pasteFromClipboard();break;
            case 9:pinchZoom(true);break;
            case 10:pinchZoom(false);break;
            case 11:toggleOrientation();break;
        }
    });}

    private void toggleOrientation(){
        try{
            DisplayMetrics m=physicalMetrics();
            int target=m.heightPixels>=m.widthPixels?ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE:ActivityInfo.SCREEN_ORIENTATION_PORTRAIT;
            WindowManager wm=getSystemService(WindowManager.class);
            WindowManager.LayoutParams lp=new WindowManager.LayoutParams(
                0,0,
                WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
                WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE|WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE|WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL,
                PixelFormat.TRANSLUCENT
            );
            lp.screenOrientation=target;
            if(orientationView==null){
                orientationView=new View(this);
                wm.addView(orientationView,lp);
            }else{
                wm.updateViewLayout(orientationView,lp);
            }
            forcedOrientation=target;
            android.util.Log.i("VikingoHost","Orientacion forzada="+(target==ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE?"horizontal":"vertical"));
            Runnable cb=onOrientationChanged;
            if(cb!=null)ui.postDelayed(cb,250);
        }catch(Exception e){
            android.util.Log.w("VikingoHost","No se pudo cambiar orientacion",e);
        }
    }

    public void clearOrientation(){
        Runnable remove=()->{
            if(orientationView!=null){
                try{getSystemService(WindowManager.class).removeViewImmediate(orientationView);}catch(Exception ignored){}
                orientationView=null;
            }
            forcedOrientation=ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED;
        };
        if(Looper.myLooper()==Looper.getMainLooper())remove.run();
        else ui.post(remove);
    }

    private void pinchZoom(boolean zoomIn){
        DisplayMetrics m=physicalMetrics();
        float cx=Math.max(60f,Math.min(m.widthPixels-60f,x));
        float cy=Math.max(60f,Math.min(m.heightPixels-60f,y));
        float near=24f*m.density,far=110f*m.density;
        float d0=zoomIn?near:far,d1=zoomIn?far:near;
        Path p1=new Path();p1.moveTo(cx-d0,cy-d0);p1.lineTo(Math.max(1f,cx-d1),Math.max(1f,cy-d1));
        Path p2=new Path();p2.moveTo(cx+d0,cy+d0);p2.lineTo(Math.min(m.widthPixels-2f,cx+d1),Math.min(m.heightPixels-2f,cy+d1));
        dispatchGesture(new GestureDescription.Builder()
            .addStroke(new GestureDescription.StrokeDescription(p1,0,160))
            .addStroke(new GestureDescription.StrokeDescription(p2,0,160)).build(),null,null);
    }

    public void onMouseAbs(int nx,int ny){ui.post(()->{
        DisplayMetrics m=physicalMetrics();
        x=nx*(m.widthPixels-1)/65535f;y=ny*(m.heightPixels-1)/65535f;
        if(drag!=null){
            drag.lineTo(x,y);
            moved|=Math.hypot(x-startX,y-startY)>=12*m.density;
            if(dragging&&Build.VERSION.SDK_INT>=26&&activeStroke!=null&&!gestureBusy){
                long now=SystemClock.uptimeMillis();
                if(now-lastDragStepMs>=20&&(Math.abs(x-lastDragX)>=2||Math.abs(y-lastDragY)>=2)){
                    Path seg=new Path();seg.moveTo(lastDragX,lastDragY);seg.lineTo(x,y);
                    lastDragX=x;lastDragY=y;lastDragStepMs=now;
                    try{
                        activeStroke=activeStroke.continueStroke(seg,0,20,true);
                        gestureBusy=true;
                        if(!dispatchGesture(new GestureDescription.Builder().addStroke(activeStroke).build(),new GestureResultCallback(){
                            @Override public void onCompleted(GestureDescription g){gestureBusy=false;}
                            @Override public void onCancelled(GestureDescription g){gestureBusy=false;activeStroke=null;}
                        },ui)){gestureBusy=false;activeStroke=null;}
                    }catch(Exception e){gestureBusy=false;activeStroke=null;}
                }
            }
        }
    });}

    private void gesture(Path p,long duration){dispatchGesture(new GestureDescription.Builder().addStroke(new GestureDescription.StrokeDescription(p,0,duration)).build(),null,null);}

    public void onMouseBtn(int button,boolean down){ui.post(()->{
        if(button==1&&down)performGlobalAction(GLOBAL_ACTION_BACK);
        else if(button==2&&down)performGlobalAction(GLOBAL_ACTION_HOME);
        else if(button==0){
            if(down){
                drag=new Path();drag.moveTo(x,y);startX=x;startY=y;lastDragX=x;lastDragY=y;moved=false;dragging=true;lastDragStepMs=SystemClock.uptimeMillis();
                if(Build.VERSION.SDK_INT>=26){
                    Path p=new Path();p.moveTo(x,y);
                    activeStroke=new GestureDescription.StrokeDescription(p,0,20,true);
                    gestureBusy=true;
                    if(!dispatchGesture(new GestureDescription.Builder().addStroke(activeStroke).build(),new GestureResultCallback(){
                        @Override public void onCompleted(GestureDescription g){gestureBusy=false;}
                        @Override public void onCancelled(GestureDescription g){gestureBusy=false;activeStroke=null;}
                    },ui)){gestureBusy=false;activeStroke=null;}
                }
            }else if(dragging){
                dragging=false;Path p=drag;drag=null;
                if(Build.VERSION.SDK_INT>=26&&activeStroke!=null){
                    try{
                        Path seg=new Path();seg.moveTo(lastDragX,lastDragY);seg.lineTo(x,y);
                        GestureDescription.StrokeDescription end=activeStroke.continueStroke(seg,0,15,false);
                        activeStroke=null;
                        if(dispatchGesture(new GestureDescription.Builder().addStroke(end).build(),null,ui))return;
                    }catch(Exception ignored){activeStroke=null;}
                }
                activeStroke=null;
                if(!moved){p=new Path();p.moveTo(x,y);}
                gesture(p,moved?110:15);
            }
        }
    });}

    public void onMouseWheel(int dx,int dy){ui.post(()->{
        if(dy==0)return;
        DisplayMetrics m=physicalMetrics();
        Path p=new Path();p.moveTo(x,y);
        p.lineTo(x,Math.max(1,Math.min(m.heightPixels-2,y+Math.signum(dy)*m.heightPixels*.23f)));
        gesture(p,100);
    });}

    private void edit(String value,boolean erase){
        AccessibilityNodeInfo n=findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        if(n==null)return;
        try{
            if(!n.isEditable())return;
            String old=n.getText()==null?"":n.getText().toString();
            int a=n.getTextSelectionStart(),b=n.getTextSelectionEnd();
            if(a<0||b<0||a>old.length()||b>old.length())a=b=old.length();
            int from=Math.min(a,b),to=Math.max(a,b);
            if(erase&&from==to&&from>0)from=old.offsetByCodePoints(from,-1);
            Bundle args=new Bundle();
            args.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE,old.substring(0,from)+value+old.substring(to));
            if(n.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT,args)){
                Bundle selection=new Bundle();
                selection.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT,from+value.length());
                selection.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT,from+value.length());
                n.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION,selection);
            }
        }finally{n.recycle();}
    }

    private void deleteForward(){
        AccessibilityNodeInfo n=findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        if(n==null)return;
        try{
            if(!n.isEditable())return;
            String old=n.getText()==null?"":n.getText().toString();
            int a=n.getTextSelectionStart(),b=n.getTextSelectionEnd();
            if(a<0||b<0||a>old.length()||b>old.length())a=b=old.length();
            int from=Math.min(a,b),to=Math.max(a,b);
            if(from==to&&to<old.length())to=old.offsetByCodePoints(to,1);
            Bundle args=new Bundle();
            args.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE,old.substring(0,from)+old.substring(to));
            if(n.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT,args)){
                Bundle selection=new Bundle();
                selection.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT,from);
                selection.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT,from);
                n.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION,selection);
            }
        }finally{n.recycle();}
    }

    private void moveSelection(int mode){
        AccessibilityNodeInfo n=findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        if(n==null)return;
        try{
            String old=n.getText()==null?"":n.getText().toString();
            int len=old.length();
            int a=n.getTextSelectionStart(),b=n.getTextSelectionEnd();
            if(a<0||b<0||a>len||b>len)a=b=len;
            int target=b;
            if(mode==0&&b>0)target=old.offsetByCodePoints(b,-1);
            else if(mode==1&&b<len)target=old.offsetByCodePoints(b,1);
            else if(mode==2)target=0;
            else if(mode==3)target=len;
            Bundle sel=new Bundle();
            sel.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT,shift?a:target);
            sel.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT,target);
            n.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION,sel);
        }finally{n.recycle();}
    }

    private void selectAll(){
        AccessibilityNodeInfo n=findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        if(n==null)return;
        try{
            String old=n.getText()==null?"":n.getText().toString();
            Bundle sel=new Bundle();
            sel.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT,0);
            sel.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT,old.length());
            n.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION,sel);
        }finally{n.recycle();}
    }

    private String readClipboardText(){
        ClipboardManager cm=getSystemService(ClipboardManager.class);
        if(cm==null||!cm.hasPrimaryClip())return null;
        ClipData clip=cm.getPrimaryClip();
        if(clip==null||clip.getItemCount()==0)return null;
        CharSequence cs=clip.getItemAt(0).coerceToText(this);
        return cs==null?null:cs.toString();
    }

    private void pasteFromClipboard(){
        AccessibilityNodeInfo n=findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        if(n!=null){
            try{if(n.performAction(AccessibilityNodeInfo.ACTION_PASTE))return;}finally{n.recycle();}
        }
        String text=readClipboardText();
        if(text!=null&&!text.isEmpty())edit(text,false);
    }

    private void copyOrCut(boolean cut){
        AccessibilityNodeInfo n=findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        String selected=null;
        if(n!=null){
            try{
                String old=n.getText()==null?"":n.getText().toString();
                int a=n.getTextSelectionStart(),b=n.getTextSelectionEnd();
                if(a>=0&&b>=0&&a<=old.length()&&b<=old.length()&&a!=b)selected=old.substring(Math.min(a,b),Math.max(a,b));
                n.performAction(cut?AccessibilityNodeInfo.ACTION_CUT:AccessibilityNodeInfo.ACTION_COPY);
            }finally{n.recycle();}
        }
        String text=selected!=null?selected:readClipboardText();
        java.util.function.Consumer<String> cb=onLocalClipboard;
        if(text!=null&&!text.isEmpty()&&cb!=null)cb.accept(text);
    }

    private void sendEnter(){
        if(Build.VERSION.SDK_INT>=30){
            AccessibilityNodeInfo n=findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
            if(n!=null){
                boolean ok=false;
                try{ok=n.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.getId());}finally{n.recycle();}
                if(ok)return;
            }
        }
        edit("\n",false);
    }

    @Override public void onTextInput(String text){if(text!=null&&!text.isEmpty())ui.post(()->edit(text,false));}

    public void onClipboard(String text){
        if(text==null)return;
        ui.post(()->{
            ClipboardManager cm=getSystemService(ClipboardManager.class);
            if(cm!=null)cm.setPrimaryClip(ClipData.newPlainText("vikingo",text));
        });
    }

    public void onKey(int scan,boolean extended,boolean down){ui.post(()->{
        if(scan==29){ctrl=down;return;}
        if(scan==42||scan==54){shift=down;return;}
        if(!down)return;
        if(scan==1){performGlobalAction(GLOBAL_ACTION_BACK);return;}
        if(extended&&(scan==91||scan==92)){performGlobalAction(GLOBAL_ACTION_HOME);return;}
        if(ctrl){
            if(scan==30){selectAll();return;}
            if(scan==47){pasteFromClipboard();return;}
            if(scan==46){copyOrCut(false);return;}
            if(scan==45){copyOrCut(true);return;}
        }
        if(scan==28){sendEnter();return;}
        if(scan==14){edit("",true);return;}
        if(scan==83){deleteForward();return;}
        if(extended&&scan==75){moveSelection(0);return;}
        if(extended&&scan==77){moveSelection(1);return;}
        if(extended&&scan==71){moveSelection(2);return;}
        if(extended&&scan==79){moveSelection(3);return;}
        if(scan==57){edit(" ",false);}
    });}
}
