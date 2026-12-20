package com.vikingonet.vikingostream;
import android.app.*;
import android.os.*;
import android.content.*;
import android.content.pm.ActivityInfo;
import android.media.*;
import android.view.*;
import android.view.inputmethod.InputMethodManager;
import android.widget.*;
import android.graphics.Color;
import com.vikingonet.vikingostream.proto.*;
import java.nio.*;
import java.util.*;
import java.util.concurrent.*;
import static com.vikingonet.vikingostream.Graphite.*;

public class StreamActivity extends Activity implements SurfaceHolder.Callback,Session.Listener{
    private ConnectionProfile profile;private Session session;private SurfaceView surface;private TextView hud;private LinearLayout hudPill;private View signal;private MediaCodec decoder;private AudioTrack audio;private volatile boolean active;private int codec,buttons,lt,rt,lx,ly,rx,ry,hat;private FrameLayout videoContainer;
    private volatile int videoWidth=1920,videoHeight=1080;
    private int touchMode;
    private int orientationMode;
    private ImageView cursorView;
    private float cursorX=0.5f,cursorY=0.5f;
    private boolean fillScreen,hudVisible=true;
    private final Handler touchHandler=new Handler(Looper.getMainLooper());
    private float startX,startY,lastX,lastY,twoX,twoY,twoStartY,wheelRemainder;
    private boolean touching,dragged,multi,scrolling,heldLeft,longPressed;
    private float touchSlop;
    private long hudNoticeUntil;
    private String latestMetrics="Conectando…";
    private final Runnable longPress=()->{
        if(!touching||dragged||multi||longPressed)return;
        longPressed=true;
        if(touchMode==0){
            absolute(startX,startY);
            click(1);
        }else{
            sendCursorPosition();
            input(Wire.button(0,true));
            heldLeft=true;
        }
    };
    private final ArrayBlockingQueue<FrameReassembler.Frame> videoQueue=new ArrayBlockingQueue<>(16);private final ArrayBlockingQueue<byte[]> audioQueue=new ArrayBlockingQueue<>(7);private volatile boolean resetDecoder;private Thread network;
    @Override public void onCreate(Bundle b){
        super.onCreate(b);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON|WindowManager.LayoutParams.FLAG_FULLSCREEN);
        immersive();
        profile=ConnectionProfile.parse(getIntent().getStringExtra("profile"));
        codec=profile.str("codec").equals("hevc")&&supportsHevc()?1:0;
        SharedPreferences prefs=getSharedPreferences("vikingo",MODE_PRIVATE);
        touchMode=prefs.getInt("touch_mode",0)==1?1:0;
        orientationMode=Math.max(0,Math.min(2,prefs.getInt("stream_orientation",0)));
        applyOrientation();
        fillScreen=prefs.getBoolean("fill_screen",false);
        touchSlop=ViewConfiguration.get(this).getScaledTouchSlop();
        if(profile.str("resolution").equals("720p")){videoWidth=1280;videoHeight=720;}
        FrameLayout layout=new FrameLayout(this);videoContainer=layout;layout.setBackgroundColor(Color.BLACK);layout.setClipChildren(true);
                surface=new SurfaceView(this);layout.addView(surface,new FrameLayout.LayoutParams(1,1,Gravity.CENTER));surface.getHolder().addCallback(this);
        layout.addOnLayoutChangeListener((v,l,t,r,bottom,ol,ot,or,ob)->{
            if(r-l!=or-ol||bottom-t!=ob-ot)fitSurface();
        });
        cursorView=new ImageView(this);
        cursorView.setImageResource(getResources().getIdentifier("ic_cursor","drawable",getPackageName()));
        cursorView.setScaleType(ImageView.ScaleType.FIT_XY);
        cursorView.setClickable(false);cursorView.setFocusable(false);
        cursorView.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        layout.addView(cursorView,new FrameLayout.LayoutParams(dp(this,24),dp(this,24)));
        surface.addOnLayoutChangeListener((v,l,t,r,bottom,ol,ot,or,ob)->updateCursorView());
        updateCursorView();
        hudPill=row(this);pad(hudPill,14,8);hudPill.setBackground(shape(this,0xcc161922,999,0x663b424e,1));
        signal=new View(this);signal.setBackground(shape(this,WARNING,999,0,0));fixed(hudPill,signal,8,8,0);
        hud=text(this,"Conectando…",12,TEXT,false);hud.setTypeface(android.graphics.Typeface.MONOSPACE);
        LinearLayout.LayoutParams hl=new LinearLayout.LayoutParams(-2,-2);hl.leftMargin=dp(this,8);hudPill.addView(hud,hl);
        FrameLayout.LayoutParams hp=new FrameLayout.LayoutParams(-2,-2,Gravity.TOP|Gravity.LEFT);hp.setMargins(dp(this,16),dp(this,16),dp(this,16),0);
        layout.addView(hudPill,hp);
        ImageButton menu=iconButton(this,"more","Menú de sesión",0xcc161922,0x663b424e,TEXT,999);
        FrameLayout.LayoutParams mp=new FrameLayout.LayoutParams(dp(this,40),dp(this,40),Gravity.TOP|Gravity.RIGHT);mp.setMargins(0,dp(this,12),dp(this,16),0);
        layout.addView(menu,mp);menu.setOnClickListener(v->menu());
        surface.setOnTouchListener((v,e)->touch(e));setContentView(layout);layout.post(this::fitSurface);
        layout.setOnApplyWindowInsetsListener((view,in)->{
            if(Build.VERSION.SDK_INT>=28&&in.getDisplayCutout()!=null){android.view.DisplayCutout cut=in.getDisplayCutout();hp.leftMargin=dp(this,16)+Math.max(0,cut.getSafeInsetLeft());hp.topMargin=dp(this,16)+Math.max(0,cut.getSafeInsetTop());mp.rightMargin=dp(this,16)+Math.max(0,cut.getSafeInsetRight());mp.topMargin=dp(this,12)+Math.max(0,cut.getSafeInsetTop());hudPill.setLayoutParams(hp);menu.setLayoutParams(mp);}
            return in;
        });
    }
    private void fitSurface(){
        int cw=videoContainer.getWidth(),ch=videoContainer.getHeight();
        if(cw<=0||ch<=0||videoWidth<=0||videoHeight<=0)return;
        double sx=(double)cw/videoWidth,sy=(double)ch/videoHeight;
        double scale=fillScreen?Math.max(sx,sy):Math.min(sx,sy);
        int w=(int)Math.round(videoWidth*scale),h=(int)Math.round(videoHeight*scale);
        // Preserve an exact integer pixel ratio for standard video sizes.
        int divisor=gcd(videoWidth,videoHeight),unitW=videoWidth/divisor,unitH=videoHeight/divisor;
        if(unitW<=32&&unitH<=32&&unitW<=cw&&unitH<=ch){
            double units=scale*divisor;
            int count=fillScreen?(int)Math.ceil(units):(int)Math.floor(units);
            if(count>0){w=count*unitW;h=count*unitH;}
        }
        FrameLayout.LayoutParams lp=(FrameLayout.LayoutParams)surface.getLayoutParams();
        if(lp.width==w&&lp.height==h){updateCursorView();return;}
        lp.width=w;lp.height=h;lp.gravity=Gravity.CENTER;surface.setLayoutParams(lp);
        updateCursorView();
        android.util.Log.i("VikingoStream","Video layout: "+videoWidth+"x"+videoHeight+" surface="+w+"x"+h+" container="+cw+"x"+ch+" fill="+fillScreen);
    }
    private static int gcd(int a,int b){while(b!=0){int r=a%b;a=b;b=r;}return a;}
    private void decoderFormat(MediaFormat format){
        int w=format.containsKey(MediaFormat.KEY_WIDTH)?format.getInteger(MediaFormat.KEY_WIDTH):videoWidth;
        int h=format.containsKey(MediaFormat.KEY_HEIGHT)?format.getInteger(MediaFormat.KEY_HEIGHT):videoHeight;
        if(format.containsKey("crop-left")&&format.containsKey("crop-right"))
            w=format.getInteger("crop-right")-format.getInteger("crop-left")+1;
        if(format.containsKey("crop-top")&&format.containsKey("crop-bottom"))
            h=format.getInteger("crop-bottom")-format.getInteger("crop-top")+1;
        if(w>0&&h>0){final int width=w,height=h;runOnUiThread(()->{videoWidth=width;videoHeight=height;fitSurface();});}
    }
    private boolean supportsHevc(){try{for(MediaCodecInfo info:new MediaCodecList(MediaCodecList.REGULAR_CODECS).getCodecInfos())if(!info.isEncoder())for(String type:info.getSupportedTypes())if(type.equalsIgnoreCase("video/hevc"))return true;}catch(Exception ignored){}return false;}
    private void immersive(){getWindow().getDecorView().setSystemUiVisibility(5894);}
    @Override public void onWindowFocusChanged(boolean focus){super.onWindowFocusChanged(focus);if(focus)immersive();}
    @Override public void surfaceCreated(SurfaceHolder holder){if(active)return;active=true;try{session=new Session(profile,this);}catch(Exception e){error(e);return;}if(touchMode==1){updateCursorView();sendCursorPosition();}new Thread(()->decode(holder.getSurface()),"decoder").start();if(profile.flag("audio"))new Thread(this::playAudio,"pcm").start();network=new Thread(()->{try{session.run("auto",codec);}catch(Exception e){if(active)error(e);}finally{session.close();active=false;}},"network");network.start();}
    @Override public void surfaceChanged(SurfaceHolder h,int format,int w,int height){}
    @Override public void surfaceDestroyed(SurfaceHolder h){stop();}
    private void configure(Surface target,int c)throws Exception{if(decoder!=null){decoder.release();decoder=null;}String mime=c==1?"video/hevc":"video/avc";int h=profile.str("resolution").equals("720p")?720:1080;MediaFormat f=MediaFormat.createVideoFormat(mime,h==720?1280:1920,h);f.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE,4*1024*1024);if(Build.VERSION.SDK_INT>=30)f.setInteger(MediaFormat.KEY_LOW_LATENCY,1);decoder=MediaCodec.createDecoderByType(mime);decoder.configure(f,target,null,0);decoder.start();android.util.Log.i("VikingoStream","MediaCodec started: "+mime+" "+decoder.getName());}
    private void decode(Surface target){try{configure(target,codec);boolean needKey=true;long lastKey=0;MediaCodec.BufferInfo info=new MediaCodec.BufferInfo();while(active){if(resetDecoder){resetDecoder=false;configure(target,codec);needKey=true;}FrameReassembler.Frame f=videoQueue.poll(6,TimeUnit.MILLISECONDS);if(f!=null){if(f.key||FrameReassembler.isKeyframe(f.data,codec))needKey=false;if(!needKey){int i=decoder.dequeueInputBuffer(5000);if(i>=0){ByteBuffer data=decoder.getInputBuffer(i);if(data!=null&&data.capacity()>=f.data.length){data.clear();data.put(f.data);decoder.queueInputBuffer(i,0,f.data.length,System.nanoTime()/1000,0);}else{decoder.queueInputBuffer(i,0,0,0,0);needKey=true;}}else needKey=true;}if(needKey&&SystemClock.elapsedRealtime()-lastKey>=120){session.queue(Wire.control(7));lastKey=SystemClock.elapsedRealtime();}}
                                int index;
                while((index=decoder.dequeueOutputBuffer(info,0))!=MediaCodec.INFO_TRY_AGAIN_LATER){
                    if(index>=0)decoder.releaseOutputBuffer(index,true);
                    else if(index==MediaCodec.INFO_OUTPUT_FORMAT_CHANGED)decoderFormat(decoder.getOutputFormat());
                    else if(index!=MediaCodec.INFO_OUTPUT_BUFFERS_CHANGED)break;
                }
            }}catch(Exception e){if(active){if(codec==1){codec=0;session.queue(Wire.video(profile.str("resolution").equals("720p")?1280:1920,profile.str("resolution").equals("720p")?720:1080,profile.number("fps"),profile.number("bitrate"),0));decode(target);}else error(e);}}finally{if(decoder!=null){decoder.release();decoder=null;}}}
    private void playAudio(){try{int minimum=AudioTrack.getMinBufferSize(48000,AudioFormat.CHANNEL_OUT_STEREO,AudioFormat.ENCODING_PCM_16BIT);audio=new AudioTrack.Builder().setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_GAME).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()).setAudioFormat(new AudioFormat.Builder().setSampleRate(48000).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).setEncoding(AudioFormat.ENCODING_PCM_16BIT).build()).setBufferSizeInBytes(Math.max(minimum,5760)).setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY).setTransferMode(AudioTrack.MODE_STREAM).build();audio.play();android.util.Log.i("VikingoStream","AudioTrack started: "+audio.getPlayState());while(active){byte[] pcm=audioQueue.poll(20,TimeUnit.MILLISECONDS);if(pcm!=null)audio.write(pcm,0,pcm.length,AudioTrack.WRITE_BLOCKING);}}catch(Exception e){if(active)error(e);}finally{if(audio!=null){audio.release();audio=null;}}}
    @Override public void frame(FrameReassembler.Frame frame){if(!videoQueue.offer(frame)){videoQueue.clear();resetDecoder=true;session.queue(Wire.control(7));}}
    @Override public void audio(byte[] pcm){if(!audioQueue.offer(pcm)){audioQueue.poll();audioQueue.offer(pcm);}}
    @Override public void codec(int c){if(codec!=c){codec=c;videoQueue.clear();resetDecoder=true;}}
    @Override public void metrics(String value){
        runOnUiThread(()->{latestMetrics=value;if(SystemClock.uptimeMillis()>=hudNoticeUntil)hud.setText(value);int color=WARNING;
            java.util.regex.Matcher loss=java.util.regex.Pattern.compile("([0-9.]+)%").matcher(value);
            if(loss.find()){double percent=Double.parseDouble(loss.group(1));color=percent<0.5?SUCCESS:percent<2?WARNING:ERROR;}
            signal.setBackground(shape(this,color,999,0,0));
        });
    }
    @Override public void error(Exception e){
        android.util.Log.e("VikingoStream","Session failure",e);
        runOnUiThread(()->{if(!isFinishing()){
            Sheet d=new Sheet(this,"Sesión interrumpida",e.getMessage());d.action("Cerrar",null,true,()->{d.dismiss();disconnect();});d.setOnCancelListener(x->disconnect());d.show();
        }});
    }
    private void input(byte[] data){if(session!=null)session.input(data);}
    private static float clamp01(float value){return Math.max(0f,Math.min(1f,value));}
    private void updateCursorView(){
        if(cursorView==null||surface==null)return;
        cursorView.setVisibility(touchMode==1?View.VISIBLE:View.GONE);
        cursorView.setX(surface.getX()+cursorX*Math.max(1,surface.getWidth()-1));
        cursorView.setY(surface.getY()+cursorY*Math.max(1,surface.getHeight()-1));
    }
    private void sendCursorPosition(){
        input(Wire.mouse(1,Math.round(cursorX*65535f),Math.round(cursorY*65535f)));
    }
    private void absolute(float x,float y){
        int w=surface.getWidth(),h=surface.getHeight();
        if(w<=0||h<=0)return;
        cursorX=clamp01(x/Math.max(1,w-1));
        cursorY=clamp01(y/Math.max(1,h-1));
        updateCursorView();
        sendCursorPosition();
    }
    private void moveCursor(float x,float y){
        cursorX=clamp01(cursorX+(x-lastX)*1.35f/Math.max(1,surface.getWidth()));
        cursorY=clamp01(cursorY+(y-lastY)*1.35f/Math.max(1,surface.getHeight()));
        updateCursorView();
        sendCursorPosition();
    }
    private void click(int button){input(Wire.button(button,true));input(Wire.button(button,false));}
    private void releaseLeft(){if(heldLeft){input(Wire.button(0,false));heldLeft=false;}}
    private void cancelTouch(){
        touchHandler.removeCallbacks(longPress);releaseLeft();touching=false;
        dragged=false;multi=false;scrolling=false;longPressed=false;wheelRemainder=0;
    }
    private void scroll(float delta){
        wheelRemainder+=delta;int step=dp(this,32);
        int ticks=(int)(wheelRemainder/Math.max(1,step));
        if(ticks!=0){int amount=Math.max(-272,Math.min(272,ticks));input(Wire.mouse(4,0,amount*120));wheelRemainder-=amount*step;}
    }
    private boolean touch(MotionEvent e){
        switch(e.getActionMasked()){
            case MotionEvent.ACTION_DOWN:
                cancelTouch();touching=true;startX=lastX=e.getX();startY=lastY=e.getY();
                touchHandler.postDelayed(longPress,touchMode==0?400:350);
                return true;
            case MotionEvent.ACTION_POINTER_DOWN:
                touchHandler.removeCallbacks(longPress);
                if(!touching)return true;
                if(!multi&&e.getPointerCount()==2){
                    // A second finger ends any left drag; it cannot also become a right tap.
                    if(heldLeft||dragged||longPressed)scrolling=true;
                    releaseLeft();
                    multi=true;twoX=(e.getX(0)+e.getX(1))/2;twoY=twoStartY=(e.getY(0)+e.getY(1))/2;
                }else if(e.getPointerCount()>2){multi=true;scrolling=true;releaseLeft();}
                return true;
            case MotionEvent.ACTION_MOVE:
                if(!touching||(longPressed&&touchMode==0))return true;
                if(multi){
                    if(e.getPointerCount()==2){
                        float x=(e.getX(0)+e.getX(1))/2,y=(e.getY(0)+e.getY(1))/2;
                        if(!scrolling&&Math.abs(y-twoStartY)>touchSlop){scrolling=true;scroll(y-twoStartY);}
                        else if(scrolling)scroll(y-twoY);
                        else if(Math.abs(x-twoX)>touchSlop){scrolling=true;}
                        twoY=y;
                    }
                    return true;
                }
                float x=e.getX(),y=e.getY();
                if(!dragged&&Math.hypot(x-startX,y-startY)>touchSlop){
                    dragged=true;touchHandler.removeCallbacks(longPress);
                    if(touchMode==0){absolute(startX,startY);input(Wire.button(0,true));heldLeft=true;}
                }
                if(dragged){
                    if(touchMode==0)absolute(x,y);else moveCursor(x,y);
                    lastX=x;lastY=y;
                }
                return true;
            case MotionEvent.ACTION_POINTER_UP:
                // Keep the original two-finger gesture until the last finger leaves.
                if(e.getPointerCount()>2)scrolling=true;
                return true;
            case MotionEvent.ACTION_UP:
                touchHandler.removeCallbacks(longPress);
                if(touching){
                    if(multi&&!scrolling&&!longPressed){
                        if(touchMode==0)absolute(twoX,twoStartY);else sendCursorPosition();
                        click(1);
                    }else if(!multi){
                        if(heldLeft){
                            if(touchMode==0)absolute(e.getX(),e.getY());
                            else if(dragged)moveCursor(e.getX(),e.getY());
                            releaseLeft();
                        }else if(!longPressed&&!dragged){
                            if(touchMode==0)absolute(e.getX(),e.getY());else sendCursorPosition();
                            click(0);
                        }else if(touchMode==1&&dragged){
                            moveCursor(e.getX(),e.getY());
                        }
                    }
                }
                cancelTouch();return true;
            case MotionEvent.ACTION_CANCEL:
                cancelTouch();return true;
            default:return true;
        }
    }
    private void hudNotice(String message){
        hudNoticeUntil=SystemClock.uptimeMillis()+1800;hud.setText(message);
        
        hudPill.setVisibility(View.VISIBLE);
        touchHandler.postDelayed(()->{
            if(SystemClock.uptimeMillis()>=hudNoticeUntil){hud.setText(latestMetrics);hudPill.setVisibility(hudVisible?View.VISIBLE:View.GONE);}
        },1800);
    }
    private void toggleTouchMode(){
        cancelTouch();touchMode=touchMode==0?1:0;
        getSharedPreferences("vikingo",MODE_PRIVATE).edit().putInt("touch_mode",touchMode).apply();
        updateCursorView();
        if(touchMode==1)sendCursorPosition();
        hudNotice(touchMode==0?"Modo Táctil":"Modo Ratón");
        android.util.Log.i("VikingoStream","Touch mode="+touchMode);
    }
    private String orientationLabel(){
        return orientationMode==0?"Horizontal":orientationMode==1?"Automático":"Vertical";
    }
    private void applyOrientation(){
        int mode=orientationMode==0?ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
            :orientationMode==1?ActivityInfo.SCREEN_ORIENTATION_FULL_SENSOR
            :ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT;
        setRequestedOrientation(mode);
    }
    private void toggleOrientation(){
        cancelTouch();
        orientationMode=(orientationMode+1)%3;
        getSharedPreferences("vikingo",MODE_PRIVATE).edit().putInt("stream_orientation",orientationMode).apply();
        applyOrientation();
        fitSurface();
        hudNotice("Orientación: "+orientationLabel());
    }
    private void toggleFit(){
        cancelTouch();fillScreen=!fillScreen;
        getSharedPreferences("vikingo",MODE_PRIVATE).edit().putBoolean("fill_screen",fillScreen).apply();
        fitSurface();hudNotice(fillScreen?"Llenar pantalla":"Proporcional (16:9)");
    }
    @Override public void onMonitorInfo(int current,int count){runOnUiThread(()->hudNotice("Monitor "+(current+1)+"/"+count));}
    private void menu(){
        Sheet d=new Sheet(this,"Sesión",profile.str("name"));
        d.action(hudVisible?"Ocultar HUD":"Mostrar HUD",null,false,()->{hudVisible=!hudVisible;hudPill.setVisibility(hudVisible?View.VISIBLE:View.GONE);d.dismiss();});
        d.action(touchMode==0?"Control: Modo Táctil":"Control: Modo Ratón",null,false,()->{d.dismiss();toggleTouchMode();});
        d.action("Orientación: "+orientationLabel(),null,false,()->{d.dismiss();toggleOrientation();});
        d.action(fillScreen?"Ajuste: Llenar pantalla":"Ajuste: Proporcional (16:9)",null,false,()->{d.dismiss();toggleFit();});
        if(session!=null&&session.monitorCount>1&&profile.flag("input"))d.action("Cambiar monitor ("+(session.monitorCurrent+1)+"/"+session.monitorCount+")",null,false,()->{d.dismiss();session.queue(Wire.switchMonitor(255));});
        d.action("Teclado",null,false,()->{d.dismiss();keyboard();});
        d.action("Desconectar",null,true,()->{d.dismiss();disconnect();});
        d.action("Cancelar",null,false,d::dismiss);
        pad(d.content,20,12);
        for(int i=2;i<d.content.getChildCount();i++){
            View action=d.content.getChildAt(i);
            LinearLayout.LayoutParams lp=(LinearLayout.LayoutParams)action.getLayoutParams();
            lp.topMargin=dp(this,8);action.setLayoutParams(lp);
        }
        d.show();
    }
    private void keyboard(){
        Sheet d=new Sheet(this,"Teclado","Envía texto al PC conectado.");
        EditText edit=d.field("Texto","Escribe aquí",android.text.InputType.TYPE_CLASS_TEXT);
        d.action("Enviar",null,true,()->{if(session!=null)sendText(edit.getText().toString());d.dismiss();});
        d.action("Cancelar",null,false,d::dismiss);d.show();
        edit.requestFocus();d.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
    }
    private void sendText(String text){
        if(session==null||!profile.flag("input"))return;
        KeyCharacterMap map=KeyCharacterMap.load(KeyCharacterMap.VIRTUAL_KEYBOARD);
        KeyEvent[] events=map.getEvents(text.toCharArray());
        if(events==null){session.queue(Wire.control(11,Wire.utf(text)));return;}
        for(KeyEvent e:events)sendKeyboard(e,e.getAction()==KeyEvent.ACTION_DOWN);
    }
    private boolean sendKeyboard(KeyEvent event,boolean down){
        if(session==null||!profile.flag("input"))return false;
        int key=event.getKeyCode(),scan=0;boolean extended=false;
        if(key>=KeyEvent.KEYCODE_A&&key<=KeyEvent.KEYCODE_Z){
            int[] codes={30,48,46,32,18,33,34,35,23,36,37,38,50,49,24,25,16,19,31,20,22,47,17,45,21,44};scan=codes[key-KeyEvent.KEYCODE_A];
        }else if(key>=KeyEvent.KEYCODE_0&&key<=KeyEvent.KEYCODE_9){
            scan=key==KeyEvent.KEYCODE_0?11:key-KeyEvent.KEYCODE_0+1;
        }else switch(key){
            case KeyEvent.KEYCODE_SPACE:scan=57;break;
            case KeyEvent.KEYCODE_ENTER:scan=28;break;
            case KeyEvent.KEYCODE_TAB:scan=15;break;
            case KeyEvent.KEYCODE_DEL:scan=14;break;
            case KeyEvent.KEYCODE_FORWARD_DEL:scan=83;extended=true;break;
            case KeyEvent.KEYCODE_ESCAPE:scan=1;break;
            case KeyEvent.KEYCODE_SHIFT_LEFT:scan=42;break;
            case KeyEvent.KEYCODE_SHIFT_RIGHT:scan=54;break;
            case KeyEvent.KEYCODE_CTRL_LEFT:scan=29;break;
            case KeyEvent.KEYCODE_CTRL_RIGHT:scan=29;extended=true;break;
            case KeyEvent.KEYCODE_ALT_LEFT:scan=56;break;
            case KeyEvent.KEYCODE_ALT_RIGHT:scan=56;extended=true;break;
            case KeyEvent.KEYCODE_MINUS:scan=12;break;
            case KeyEvent.KEYCODE_EQUALS:scan=13;break;
            case KeyEvent.KEYCODE_LEFT_BRACKET:scan=26;break;
            case KeyEvent.KEYCODE_RIGHT_BRACKET:scan=27;break;
            case KeyEvent.KEYCODE_BACKSLASH:scan=43;break;
            case KeyEvent.KEYCODE_SEMICOLON:scan=39;break;
            case KeyEvent.KEYCODE_APOSTROPHE:scan=40;break;
            case KeyEvent.KEYCODE_GRAVE:scan=41;break;
            case KeyEvent.KEYCODE_COMMA:scan=51;break;
            case KeyEvent.KEYCODE_PERIOD:scan=52;break;
            case KeyEvent.KEYCODE_SLASH:scan=53;break;
        }
        if(scan==0)return false;
        session.queue(Wire.key(scan,extended,down));return true;
    }
    private void gamepad(){if(profile.flag("gamepad"))input(Wire.gamepad(buttons|hat,lt,rt,lx,ly,rx,ry));}
    private static int stick(float v){return Math.max(-32768,Math.min(32767,Math.round(v*32767)));}
    private static int trigger(float v){return Math.max(0,Math.min(255,Math.round(v*255)));}
    @Override public boolean onGenericMotionEvent(MotionEvent e){if((e.getSource()&InputDevice.SOURCE_JOYSTICK)==InputDevice.SOURCE_JOYSTICK&&e.getAction()==MotionEvent.ACTION_MOVE){lx=stick(e.getAxisValue(MotionEvent.AXIS_X));ly=stick(-e.getAxisValue(MotionEvent.AXIS_Y));rx=stick(e.getAxisValue(MotionEvent.AXIS_Z));ry=stick(-e.getAxisValue(MotionEvent.AXIS_RZ));lt=trigger(Math.max(e.getAxisValue(MotionEvent.AXIS_LTRIGGER),e.getAxisValue(MotionEvent.AXIS_BRAKE)));rt=trigger(Math.max(e.getAxisValue(MotionEvent.AXIS_RTRIGGER),e.getAxisValue(MotionEvent.AXIS_GAS)));float hx=e.getAxisValue(MotionEvent.AXIS_HAT_X),hy=e.getAxisValue(MotionEvent.AXIS_HAT_Y);hat=(hx<-.5?4:hx>.5?8:0)|(hy<-.5?1:hy>.5?2:0);gamepad();return true;}return super.onGenericMotionEvent(e);}
    private int mask(int k){switch(k){case KeyEvent.KEYCODE_DPAD_UP:return 1;case KeyEvent.KEYCODE_DPAD_DOWN:return 2;case KeyEvent.KEYCODE_DPAD_LEFT:return 4;case KeyEvent.KEYCODE_DPAD_RIGHT:return 8;case KeyEvent.KEYCODE_BUTTON_START:return 16;case KeyEvent.KEYCODE_BUTTON_SELECT:return 32;case KeyEvent.KEYCODE_BUTTON_THUMBL:return 64;case KeyEvent.KEYCODE_BUTTON_THUMBR:return 128;case KeyEvent.KEYCODE_BUTTON_L1:return 256;case KeyEvent.KEYCODE_BUTTON_R1:return 512;case KeyEvent.KEYCODE_BUTTON_MODE:return 1024;case KeyEvent.KEYCODE_BUTTON_A:return 4096;case KeyEvent.KEYCODE_BUTTON_B:return 8192;case KeyEvent.KEYCODE_BUTTON_X:return 16384;case KeyEvent.KEYCODE_BUTTON_Y:return 32768;default:return 0;}}
    @Override public boolean onKeyDown(int key,KeyEvent e){if(key==KeyEvent.KEYCODE_BACK){if(e.getRepeatCount()==0)menu();return true;}int bit=mask(key);if(bit!=0){buttons|=bit;gamepad();return true;}if(key==KeyEvent.KEYCODE_BUTTON_L2||key==KeyEvent.KEYCODE_BUTTON_R2){if(key==KeyEvent.KEYCODE_BUTTON_L2)lt=255;else rt=255;gamepad();return true;}return sendKeyboard(e,true)||super.onKeyDown(key,e);}
    @Override public boolean onKeyUp(int key,KeyEvent e){if(key==KeyEvent.KEYCODE_BACK)return true;int bit=mask(key);if(bit!=0){buttons&=~bit;gamepad();return true;}if(key==KeyEvent.KEYCODE_BUTTON_L2||key==KeyEvent.KEYCODE_BUTTON_R2){if(key==KeyEvent.KEYCODE_BUTTON_L2)lt=0;else rt=0;gamepad();return true;}return sendKeyboard(e,false)||super.onKeyUp(key,e);}
    private void stop(){cancelTouch();active=false;if(session!=null)session.stop();}
    private void disconnect(){stop();finish();}
    @Override public void onDestroy(){stop();super.onDestroy();}
}
