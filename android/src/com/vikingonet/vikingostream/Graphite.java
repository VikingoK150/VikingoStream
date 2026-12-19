package com.vikingonet.vikingostream;

import android.app.*;
import android.content.*;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.*;
import android.os.*;
import android.text.TextUtils;
import android.view.*;
import android.widget.*;

final class Graphite {
    static final int BG=0xff0e1015, SURFACE=0xff161922, SURFACE2=0xff1f2430, INPUT=0xff11141b,
        BORDER=0xff2b3140, ACCENT=0xff2f81f7, FOCUS=0xff539bf5, TINT=0x262f81f7,
        TEXT=0xfff0f3f8, MUTED=0xff8b949e, DISABLED=0xff484f58, SUCCESS=0xff34d399,
        WARNING=0xfffbbf24, ERROR=0xfff87171;
    static int dp(Context c,int n){return Math.round(n*c.getResources().getDisplayMetrics().density);}
    static GradientDrawable shape(Context c,int color,int radius,int stroke,int width){
        GradientDrawable g=new GradientDrawable();g.setColor(color);g.setCornerRadius(dp(c,radius));
        if(width>0)g.setStroke(dp(c,width),stroke);return g;
    }
    static StateListDrawable states(Context c,int fill,int radius,int border){
        StateListDrawable d=new StateListDrawable();
        d.addState(new int[]{-android.R.attr.state_enabled},shape(c,SURFACE2,radius,BORDER,1));
        d.addState(new int[]{android.R.attr.state_focused},shape(c,fill,radius,FOCUS,2));
        d.addState(new int[]{android.R.attr.state_pressed},shape(c,fill,radius,FOCUS,2));
        d.addState(new int[]{},shape(c,fill,radius,border,1));return d;
    }
    static LinearLayout column(Context c){LinearLayout l=new LinearLayout(c);l.setOrientation(LinearLayout.VERTICAL);return l;}
    static LinearLayout row(Context c){LinearLayout l=new LinearLayout(c);l.setOrientation(LinearLayout.HORIZONTAL);l.setGravity(Gravity.CENTER_VERTICAL);return l;}
    static TextView text(Context c,String s,int size,int color,boolean bold){
        TextView t=new TextView(c);t.setText(s);t.setTextSize(size);t.setTextColor(color);
        t.setIncludeFontPadding(false);t.setTypeface(Typeface.create(bold?"sans-serif-medium":"sans-serif",Typeface.NORMAL));return t;
    }
    static void pad(View v,int h,int vert){Context c=v.getContext();v.setPadding(dp(c,h),dp(c,vert),dp(c,h),dp(c,vert));}
    static void add(LinearLayout l,View v,int top){LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(-1,-2);p.topMargin=dp(l.getContext(),top);l.addView(v,p);}
    static void fixed(LinearLayout r,View v,int w,int h,int left){LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(dp(r.getContext(),w),dp(r.getContext(),h));p.leftMargin=dp(r.getContext(),left);r.addView(v,p);}
    static void weight(LinearLayout r,View v,int h,int left){LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(0,dp(r.getContext(),h),1);p.leftMargin=dp(r.getContext(),left);r.addView(v,p);}
    static Drawable icon(Context c,String name,int size,int color){
        int id=c.getResources().getIdentifier("ic_"+name,"drawable",c.getPackageName());
        Drawable d=c.getDrawable(id).mutate();d.setTint(color);d.setBounds(0,0,dp(c,size),dp(c,size));return d;
    }
    static ImageView image(Context c,String name,int color){ImageView v=new ImageView(c);v.setImageDrawable(icon(c,name,40,color));v.setScaleType(ImageView.ScaleType.FIT_CENTER);return v;}
    static TextView button(Context c,String title,String symbol,boolean primary,int radius){
        TextView t=text(c,title,14,primary?Color.WHITE:TEXT,true);t.setGravity(Gravity.CENTER);
        t.setSingleLine(true);t.setEllipsize(TextUtils.TruncateAt.END);pad(t,12,0);
        t.setMinHeight(dp(c,44));t.setClickable(true);t.setFocusable(true);t.setBackground(states(c,primary?ACCENT:SURFACE,radius,primary?ACCENT:BORDER));
                if(symbol!=null){
            t.setCompoundDrawables(icon(c,symbol,18,primary?Color.WHITE:TEXT),null,null,null);
            t.setCompoundDrawablePadding(dp(c,6));
            t.addOnLayoutChangeListener((v,l,top,r,b,ol,ot,or,ob)->{
                int padding=Math.max(dp(c,8),(r-l-Math.round(t.getPaint().measureText(title))-dp(c,24))/2);
                if(t.getPaddingLeft()!=padding)t.setPadding(padding,0,padding,0);
            });
        }
        t.setTextColor(new ColorStateList(new int[][]{new int[]{-android.R.attr.state_enabled},new int[]{}},new int[]{DISABLED,primary?Color.WHITE:TEXT}));return t;
    }
    static ImageButton iconButton(Context c,String symbol,String description,int fill,int border,int color,int radius){
        ImageButton b=new ImageButton(c);b.setImageDrawable(icon(c,symbol,20,color));b.setContentDescription(description);b.setScaleType(ImageView.ScaleType.CENTER);
        b.setBackground(states(c,fill,radius,border));b.setFocusable(true);pad(b,0,0);return b;
    }
    static EditText field(Context c,String hint,int type){
        EditText e=new EditText(c);e.setTextSize(15);e.setTextColor(TEXT);e.setHintTextColor(MUTED);
        e.setSingleLine(true);e.setInputType(type);e.setTypeface(Typeface.create("sans-serif",Typeface.NORMAL));e.setHint(hint);e.setSelectAllOnFocus(false);e.setMinHeight(dp(c,50));pad(e,14,12);
        e.setBackground(states(c,INPUT,10,BORDER));return e;
    }
    static final class Sheet extends Dialog {
        final LinearLayout content;final Context context;
        Sheet(Activity a,String title,String subtitle){
            super(a,a.getResources().getIdentifier("GraphiteDialog","style",a.getPackageName()));context=a;
            requestWindowFeature(Window.FEATURE_NO_TITLE);
            ScrollView sc=new ScrollView(a);sc.setFillViewport(false);
            content=column(a);pad(content,20,20);content.setBackground(shape(a,SURFACE,18,BORDER,1));
            content.setFocusableInTouchMode(true);sc.addView(content);
            add(content,text(a,title,22,TEXT,true),0);
            if(subtitle!=null)add(content,text(a,subtitle,14,MUTED,false),8);
            setContentView(sc);
        }
        TextView action(String title,String symbol,boolean primary,Runnable run){
            TextView b=button(context,title,symbol,primary,10);add(content,b,12);b.setOnClickListener(v->run.run());return b;
        }
        EditText field(String title,String hint,int type){
            add(content,text(context,title,13,MUTED,true),16);EditText e=Graphite.field(context,hint,type);add(content,e,8);return e;
        }
        @Override public void show(){
            super.show();Window w=getWindow();w.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
            w.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
            w.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE|WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN);
            int screen=context.getResources().getDisplayMetrics().widthPixels;
            w.setLayout(Math.min(screen-dp(context,32),dp(context,460)),-2);w.setGravity(Gravity.CENTER);
            if(!context.getPackageManager().hasSystemFeature("android.software.leanback"))content.requestFocus();
        }
    }
    static void systemBars(Activity a){Window w=a.getWindow();w.setStatusBarColor(BG);w.setNavigationBarColor(BG);w.getDecorView().setSystemUiVisibility(0);if(Build.VERSION.SDK_INT>=29){w.setStatusBarContrastEnforced(false);w.setNavigationBarContrastEnforced(false);}}
    static void insets(View v){
        v.setOnApplyWindowInsetsListener((view,in)->{
            int left,top,right,bottom;
            if(Build.VERSION.SDK_INT>=30){android.graphics.Insets i=in.getInsets(WindowInsets.Type.systemBars()|WindowInsets.Type.displayCutout());left=i.left;top=i.top;right=i.right;bottom=i.bottom;}
            else {left=in.getSystemWindowInsetLeft();top=in.getSystemWindowInsetTop();right=in.getSystemWindowInsetRight();bottom=in.getSystemWindowInsetBottom();}
            view.setPadding(left,top,right,bottom);return WindowInsets.CONSUMED;
        });v.requestApplyInsets();
    }
}
