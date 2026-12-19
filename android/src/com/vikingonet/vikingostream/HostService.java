package com.vikingonet.vikingostream;

import android.app.*;
import android.content.*;
import android.content.pm.ServiceInfo;
import android.hardware.display.*;
import android.media.*;
import android.media.projection.*;
import android.os.*;
import android.util.*;
import android.view.*;
import com.vikingonet.vikingostream.proto.*;
import java.nio.*;
import java.util.*;

public class HostService extends Service {
    public static volatile HostService instance;
    public static volatile String status="";
    private volatile boolean active;
    private MediaProjection projection;
    private MediaCodec codec;
    private Surface surface;
    private VirtualDisplay display;
    private HostEngine engine;
    private Thread drain,cloudThread,audioThread;
    private PowerManager.WakeLock cpuLock,screenLock;
    private android.net.wifi.WifiManager.WifiLock wifiLock;
    private int curW,curH,curDensity,maxEdge,requestedFps;
    private volatile int bitrateMbps;
    private final java.util.concurrent.atomic.AtomicBoolean requestSync=new java.util.concurrent.atomic.AtomicBoolean();
    private final java.util.concurrent.atomic.AtomicReference<DisplayMetrics> pendingMetrics=new java.util.concurrent.atomic.AtomicReference<>();
    private final java.util.concurrent.atomic.AtomicInteger pendingBitrate=new java.util.concurrent.atomic.AtomicInteger();

    private final Handler handler=new Handler(Looper.getMainLooper());
    public static volatile List<Object> requests=Collections.emptyList();
    public static boolean running(){return instance!=null;}
    @Override public IBinder onBind(Intent i){return null;}
    @Override public int onStartCommand(Intent intent,int flags,int id){
        if(intent==null||"stop".equals(intent.getAction())){stopSelf();return START_NOT_STICKY;}
        if(active)return START_NOT_STICKY;
        try{
            NotificationManager nm=getSystemService(NotificationManager.class);nm.createNotificationChannel(new NotificationChannel("host","Transmisión",NotificationManager.IMPORTANCE_LOW));
            PendingIntent stop=PendingIntent.getService(this,1,new Intent(this,HostService.class).setAction("stop"),PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
            Notification notification=new Notification.Builder(this,"host").setSmallIcon(android.R.drawable.ic_menu_camera).setContentTitle("VikingoStream · Transmitiendo pantalla").setOngoing(true).addAction(new Notification.Action.Builder(null,"Detener",stop).build()).build();
            if(Build.VERSION.SDK_INT>=29)startForeground(27,notification,ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION);else startForeground(27,notification);
            ConnectionProfile p=ConnectionProfile.parse(intent.getStringExtra("profile"));
            MediaProjectionManager m=getSystemService(MediaProjectionManager.class);
            projection=m.getMediaProjection(intent.getIntExtra("result",0),intent.getParcelableExtra("data"));
            if(projection==null)throw new IllegalStateException("Permiso de captura no concedido");
            projection.registerCallback(new MediaProjection.Callback(){@Override public void onStop(){
                status="MediaProjection detenida por el sistema";Log.i("VikingoHost",status);stopSelf();
            }},handler);
            acquireLocks(intent.getBooleanExtra("keep_screen_on",true));
            maxEdge=intent.getIntExtra("max_edge",1280)==960?960:1280;
            requestedFps=p.number("fps")==30?30:60;
            bitrateMbps=Math.max(1,Math.min(16,p.number("bitrate")));
            DisplayMetrics metrics=physicalMetrics();
            int[] size=scaledSize(metrics);
            curW=size[0];curH=size[1];curDensity=metrics.densityDpi;
            configure(curW,curH);
            engine=new HostEngine(p,new HostEngine.InputListener(){
                public void onMouseAbs(int x,int y){ControlService s=ControlService.instance;if(s!=null)s.onMouseAbs(x,y);}
                public void onMouseBtn(int b,boolean down){if(down)wakeScreen();ControlService s=ControlService.instance;if(s!=null)s.onMouseBtn(b,down);}
                public void onMouseWheel(int x,int y){ControlService s=ControlService.instance;if(s!=null)s.onMouseWheel(x,y);}
                public void onKey(int k,boolean e,boolean d){ControlService s=ControlService.instance;if(s!=null)s.onKey(k,e,d);}
                public void onAndroidAction(int action){
                    PowerManager pm=getSystemService(PowerManager.class);
                    if(action==7&&!pm.isInteractive()){wakeScreen();return;}
                    if((action>=1&&action<=4)||action==11)wakeScreen();
                    ControlService s=ControlService.instance;
                    if(s!=null)s.onAndroidAction(action);
                    else if(action==5||action==6){getSystemService(AudioManager.class).adjustStreamVolume(AudioManager.STREAM_MUSIC,action==5?AudioManager.ADJUST_RAISE:AudioManager.ADJUST_LOWER,AudioManager.FLAG_SHOW_UI);Log.i("VikingoHost","Volumen remoto sin Accesibilidad: "+action);}
                }
                public void onClipboard(String t){ControlService s=ControlService.instance;if(s!=null)s.onClipboard(t);}
                public void onTextInput(String t){ControlService s=ControlService.instance;if(s!=null)s.onTextInput(t);}
            },()->requestSync.set(true),ControlService::isEnabled,pendingBitrate::set);
            ControlService.onLocalClipboard=text->{if(engine!=null)engine.sendClipboard(text);};
            ControlService.onOrientationChanged=this::refreshMetrics;
            display=projection.createVirtualDisplay("VikingoHost",curW,curH,curDensity,DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,surface,null,null);
            active=true;instance=this;status=p.str("vps").isEmpty()?"LAN":"VPS";engine.start();drain=new Thread(this::encode,"host-encoder");drain.start();
            if(Build.VERSION.SDK_INT>=29&&intent.getBooleanExtra("audio",true)&&checkSelfPermission(android.Manifest.permission.RECORD_AUDIO)==android.content.pm.PackageManager.PERMISSION_GRANTED){
                audioThread=new Thread(this::captureAudio,"host-audio");audioThread.start();
            }
            String token=intent.getStringExtra("cloud");if(token!=null&&!token.isEmpty()){cloudThread=new Thread(()->cloud(p,token),"host-cloud");cloudThread.start();}
        }catch(Exception e){Log.e("VikingoHost","Inicio de Host",e);status=e.getMessage();stopSelf();}
        return START_NOT_STICKY;
    }
    @SuppressWarnings("deprecation")
    private void acquireLocks(boolean keepScreenOn){
        PowerManager pm=getSystemService(PowerManager.class);
        cpuLock=pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK,"VikingoStream:HostCpu");cpuLock.acquire();
        if(keepScreenOn){
            screenLock=pm.newWakeLock(PowerManager.SCREEN_DIM_WAKE_LOCK|PowerManager.ON_AFTER_RELEASE,"VikingoStream:HostScreen");
            screenLock.acquire();
        }
        android.net.wifi.WifiManager wifi=getApplicationContext().getSystemService(android.net.wifi.WifiManager.class);
        if(wifi!=null){
            wifiLock=wifi.createWifiLock(Build.VERSION.SDK_INT>=29?android.net.wifi.WifiManager.WIFI_MODE_FULL_LOW_LATENCY:android.net.wifi.WifiManager.WIFI_MODE_FULL_HIGH_PERF,"VikingoStream:HostWifi");wifiLock.acquire();
        }
    }
    @SuppressWarnings("deprecation")
    private void wakeScreen(){
        try{
            PowerManager pm=getSystemService(PowerManager.class);
            if(!pm.isInteractive())pm.newWakeLock(PowerManager.SCREEN_BRIGHT_WAKE_LOCK|PowerManager.ACQUIRE_CAUSES_WAKEUP,"VikingoStream:WakeScreen").acquire(3000);
        }catch(Exception e){Log.w("VikingoHost","Despertar pantalla",e);}
    }
    private DisplayMetrics physicalMetrics(){
        DisplayMetrics m=new DisplayMetrics();
        WindowManager wm=getSystemService(WindowManager.class);
        if(Build.VERSION.SDK_INT>=30){
            android.graphics.Rect bounds=wm.getMaximumWindowMetrics().getBounds();
            m.setTo(getResources().getDisplayMetrics());m.widthPixels=bounds.width();m.heightPixels=bounds.height();
        }else wm.getDefaultDisplay().getRealMetrics(m);
        return m;
    }
    private int[] scaledSize(DisplayMetrics m){
        float scale=Math.min(1f,(float)maxEdge/Math.max(m.widthPixels,m.heightPixels));
        return new int[]{Math.max(16,Math.round(m.widthPixels*scale/16)*16),Math.max(16,Math.round(m.heightPixels*scale/16)*16)};
    }
    public void refreshMetrics(){if(active)pendingMetrics.set(physicalMetrics());}
    @Override public void onConfigurationChanged(android.content.res.Configuration configuration){
        super.onConfigurationChanged(configuration);if(active)pendingMetrics.set(physicalMetrics());
    }
    private void configure(int w,int h)throws Exception{
        Exception failure=null;
        for(int fps=requestedFps;fps>=30;fps-=30){
            for(int level=0;level<3;level++){
                try{
                    codec=MediaCodec.createEncoderByType("video/avc");
                    MediaFormat f=MediaFormat.createVideoFormat("video/avc",w,h);
                    f.setInteger(MediaFormat.KEY_COLOR_FORMAT,MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface);
                    f.setInteger(MediaFormat.KEY_BIT_RATE,bitrateMbps*1_000_000);
                    f.setInteger(MediaFormat.KEY_FRAME_RATE,fps);
                    f.setInteger(MediaFormat.KEY_I_FRAME_INTERVAL,5);
                    f.setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER,33_000);
                    if(level<2){
                        f.setInteger(MediaFormat.KEY_PRIORITY,0);f.setInteger(MediaFormat.KEY_OPERATING_RATE,fps);
                        if(Build.VERSION.SDK_INT>=26)f.setInteger(MediaFormat.KEY_LATENCY,1);
                        if(Build.VERSION.SDK_INT>=29)f.setInteger(MediaFormat.KEY_MAX_B_FRAMES,0);
                    }
                    if(level==0){
                        if(Build.VERSION.SDK_INT>=30)f.setInteger(MediaFormat.KEY_LOW_LATENCY,1);
                        f.setInteger(MediaFormat.KEY_BITRATE_MODE,MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_CBR);
                        f.setInteger(MediaFormat.KEY_PROFILE,MediaCodecInfo.CodecProfileLevel.AVCProfileBaseline);
                        f.setInteger(MediaFormat.KEY_LEVEL,w*h>=720*1280&&fps>=60?MediaCodecInfo.CodecProfileLevel.AVCLevel4:MediaCodecInfo.CodecProfileLevel.AVCLevel31);
                    }
                    codec.configure(f,null,null,MediaCodec.CONFIGURE_FLAG_ENCODE);surface=codec.createInputSurface();codec.start();
                    Log.i("VikingoHost","Encoder perfil="+(level==0?"baja latencia":level==1?"intermedio":"mínimo")+" "+w+"x"+h+" "+fps+" FPS "+bitrateMbps+" Mbps");
                    return;
                }catch(Exception e){failure=e;releaseEncoder();}
            }
        }
        throw failure;
    }
    private void encode(){
        MediaCodec.BufferInfo info=new MediaCodec.BufferInfo();
        try{
            while(active){
                DisplayMetrics metrics=pendingMetrics.getAndSet(null);
                if(metrics!=null){
                    int[] size=scaledSize(metrics);
                    if(size[0]!=curW||size[1]!=curH){
                        display.setSurface(null);releaseEncoder();
                        configure(size[0],size[1]);
                        engine.setCodecConfig(new byte[0]);
                        display.resize(size[0],size[1],metrics.densityDpi);display.setSurface(surface);
                        curW=size[0];curH=size[1];curDensity=metrics.densityDpi;requestSync.set(true);
                    }
                }
                int next=pendingBitrate.getAndSet(0);
                if(next!=0){
                    try{Bundle b=new Bundle();b.putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE,next*1_000_000);codec.setParameters(b);bitrateMbps=next;}
                    catch(Exception e){Log.w("VikingoHost","Ajuste de bitrate",e);}
                }
                if(requestSync.getAndSet(false)){try{Bundle b=new Bundle();b.putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME,0);codec.setParameters(b);}catch(Exception e){Log.w("VikingoHost","Keyframe",e);}}
                int i=codec.dequeueOutputBuffer(info,10000);
                if(i<0)continue;
                try{
                    ByteBuffer b=codec.getOutputBuffer(i);
                    if(b!=null&&info.size>0){
                        b.position(info.offset);b.limit(info.offset+info.size);byte[] bytes=new byte[info.size];b.get(bytes);
                        if((info.flags&MediaCodec.BUFFER_FLAG_CODEC_CONFIG)!=0)engine.setCodecConfig(bytes);
                        else engine.sendVideoFrame(bytes,(info.flags&MediaCodec.BUFFER_FLAG_KEY_FRAME)!=0);
                    }
                }finally{codec.releaseOutputBuffer(i,false);}
            }
        }catch(Exception e){if(active){Log.e("VikingoHost","Encoder",e);handler.post(this::stopSelf);}}
    }
    private void cloud(ConnectionProfile p,String token){CloudClient c=new CloudClient(CloudClient.DEFAULT_URL);c.token=token;long last=0;try{while(active){try{if(System.currentTimeMillis()-last>=10000){if(last==0)c.request("PUT","hosts",Json.object("profile",p.data,"host_id",p.str("host_id"),"online",true));else c.request("POST","hosts/"+p.str("host_id")+"/heartbeat",Json.object());last=System.currentTimeMillis();}requests=Json.list(c.request("GET","hosts/"+p.str("host_id")+"/requests",null).get("requests"));}catch(Exception e){Log.w("VikingoHost","Cloud",e);}Thread.sleep(1500);}}catch(InterruptedException ignored){}finally{try{c.request("PUT","hosts",Json.object("profile",p.data,"host_id",p.str("host_id"),"online",false));}catch(Exception ignored){}requests=Collections.emptyList();}}
    private void captureAudio(){
        if(Build.VERSION.SDK_INT<29||projection==null)return;
        android.media.AudioRecord rec=null;
        try{
            android.media.AudioPlaybackCaptureConfiguration cfg=new android.media.AudioPlaybackCaptureConfiguration.Builder(projection)
                .addMatchingUsage(android.media.AudioAttributes.USAGE_MEDIA)
                .addMatchingUsage(android.media.AudioAttributes.USAGE_GAME)
                .addMatchingUsage(android.media.AudioAttributes.USAGE_UNKNOWN)
                .build();
            android.media.AudioFormat fmt=new android.media.AudioFormat.Builder()
                .setEncoding(android.media.AudioFormat.ENCODING_PCM_16BIT)
                .setSampleRate(48000)
                .setChannelMask(android.media.AudioFormat.CHANNEL_IN_STEREO)
                .build();
            int minBuf=android.media.AudioRecord.getMinBufferSize(48000,android.media.AudioFormat.CHANNEL_IN_STEREO,android.media.AudioFormat.ENCODING_PCM_16BIT);
            rec=new android.media.AudioRecord.Builder()
                .setAudioFormat(fmt)
                .setBufferSizeInBytes(Math.max(minBuf,960*8))
                .setAudioPlaybackCaptureConfig(cfg)
                .build();
            if(rec.getState()!=android.media.AudioRecord.STATE_INITIALIZED)return;
            rec.startRecording();
            byte[] buf=new byte[960];
            while(active){
                int off=0;
                while(off<960&&active){
                    int n=rec.read(buf,off,960-off);
                    if(n<=0)break;
                    off+=n;
                }
                if(off==960&&engine!=null)engine.sendAudioPcm(buf);
            }
        }catch(Exception e){
            Log.w("VikingoHost","AudioPlaybackCapture",e);
        }finally{
            if(rec!=null){try{rec.stop();}catch(Exception ignored){}rec.release();}
        }
    }
    private void releaseEncoder(){if(codec!=null){try{codec.stop();}catch(Exception ignored){}codec.release();codec=null;}if(surface!=null){surface.release();surface=null;}}
    @Override public void onDestroy(){active=false;instance=null;ControlService.onLocalClipboard=null;ControlService.onOrientationChanged=null;ControlService s=ControlService.instance;if(s!=null)s.clearOrientation();if(cloudThread!=null)cloudThread.interrupt();if(drain!=null)try{drain.join(2000);}catch(InterruptedException ignored){}if(audioThread!=null)try{audioThread.join(1000);}catch(InterruptedException ignored){}if(display!=null)display.release();if(engine!=null)engine.close();releaseEncoder();if(projection!=null)projection.stop();if(screenLock!=null&&screenLock.isHeld())screenLock.release();if(cpuLock!=null&&cpuLock.isHeld())cpuLock.release();if(wifiLock!=null&&wifiLock.isHeld())wifiLock.release();stopForeground(true);super.onDestroy();}
}


