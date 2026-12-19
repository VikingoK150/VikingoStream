package com.vikingonet.vikingostream;

import android.app.Activity;
import android.content.*;
import android.graphics.Typeface;
import android.os.*;
import android.text.InputType;
import android.text.TextUtils;
import android.view.*;
import android.widget.*;
import com.vikingonet.vikingostream.proto.*;
import java.io.*;
import java.util.*;
import static com.vikingonet.vikingostream.Graphite.*;

public class MainActivity extends Activity {
    private static final int PLAIN=InputType.TYPE_CLASS_TEXT, PASSWORD=PLAIN|InputType.TYPE_TEXT_VARIATION_PASSWORD;
    private static final String[] TITLES={"LAN Ultra","Wi-Fi Remoto","Datos 4G"};
    private static final String[] DETAILS={"1080p60 · 35 Mbps","1080p60 · 18 Mbps","720p60 · 8 Mbps"};
    private SharedPreferences prefs;
    private CloudClient cloud;
    private FrameLayout container;
    private LinearLayout header,actions,hosts;
    private final List<ConnectionProfile> local=new ArrayList<>();
    private volatile boolean disposed;
    private int quality, refreshGeneration;
    private boolean hevc, wide;
    private View snackbar;
    private String email=""; private boolean hostMode; private LinearLayout content,segments; private View title; private final Handler hostUi=new Handler(Looper.getMainLooper()); private final Set<String> shownRequests=new HashSet<>();

    @Override public void onCreate(Bundle state){
        super.onCreate(state);
        prefs=getSharedPreferences("vikingo",MODE_PRIVATE);
        cloud=new CloudClient(CloudClient.DEFAULT_URL);cloud.token=prefs.getString("token","");
        email=prefs.getString("email","");quality=prefs.getInt("quality",0);hevc=prefs.getBoolean("hevc",false);
        try{for(Object p:Json.list(Json.parse(prefs.getString("profiles","[]"))))local.add(new ConnectionProfile(Json.map(p)));}catch(Exception ignored){}
        systemBars(this);wide=getResources().getConfiguration().screenWidthDp>=600;
        container=new FrameLayout(this);container.setBackgroundColor(BG);
        LinearLayout shell=column(this);
        header=row(this);pad(header,16,0);
        shell.addView(header,new LinearLayout.LayoutParams(-1,dp(this,56)));
        View separator=new View(this);separator.setBackgroundColor(BORDER);shell.addView(separator,new LinearLayout.LayoutParams(-1,dp(this,1)));
        ScrollView scroll=new ScrollView(this);scroll.setFillViewport(true);scroll.setClipToPadding(false);
        content=column(this);pad(content,16,20);scroll.addView(content,new ScrollView.LayoutParams(-1,-2));
        shell.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        segments=row(this);add(content,segments,0);actions=row(this);add(content,actions,16);
        title=text(this,"Tus equipos",22,TEXT,true);add(content,title,24);
        hosts=column(this);add(content,hosts,16);
        container.addView(shell,new FrameLayout.LayoutParams(-1,-1));setContentView(container);insets(container);
        renderHeader();hostMode=prefs.getBoolean("host_mode",true);renderMode();importIntent(getIntent());hostUi.postDelayed(hostTick,1000);
    }
    private void renderHeader(){
        header.removeAllViews();actions.removeAllViews();
        fixed(header,image(this,"logo",ACCENT),26,26,0);
        TextView brand=text(this,"VikingoStream",18,TEXT,true);brand.setSingleLine();brand.setEllipsize(TextUtils.TruncateAt.END);
        LinearLayout.LayoutParams brandParams=new LinearLayout.LayoutParams(0,-2,1);brandParams.leftMargin=dp(this,8);header.addView(brand,brandParams);
        ImageButton settings=iconButton(this,"settings","Ajustes de calidad",SURFACE,BORDER,TEXT,999);fixed(header,settings,40,40,8);settings.setOnClickListener(v->quality());
        if(cloud.token.isEmpty()){
            TextView account=button(this,"Iniciar sesión",null,false,999);account.setTextSize(13);fixed(header,account,106,40,8);account.setOnClickListener(v->account());
        }else{
            LinearLayout chip=row(this);chip.setBackground(states(this,SURFACE,999,BORDER));chip.setClickable(true);chip.setFocusable(true);pad(chip,6,4);
            TextView avatar=text(this,email.isEmpty()?"V":email.substring(0,1).toUpperCase(Locale.ROOT),13,0xffffffff,true);avatar.setGravity(Gravity.CENTER);avatar.setBackground(shape(this,ACCENT,999,0,0));fixed(chip,avatar,28,28,0);
            TextView address=text(this,email.isEmpty()?"Mi cuenta":email,12,TEXT,true);address.setSingleLine();address.setEllipsize(TextUtils.TruncateAt.END);LinearLayout.LayoutParams ap=new LinearLayout.LayoutParams(0,-2,1);ap.leftMargin=dp(this,6);chip.addView(address,ap);
            fixed(header,chip,112,40,8);chip.setContentDescription("Cuenta VikingoCloud");chip.setOnClickListener(v->account());
        }
        TextView join=button(this,"Unirse con código","key",false,999);weight(actions,join,44,0);join.setOnClickListener(v->join());
        TextView add=button(this,"Agregar","plus",false,999);fixed(actions,add,112,44,10);add.setOnClickListener(v->addMenu());
        if(!cloud.token.isEmpty()){ImageButton refresh=iconButton(this,"refresh","Actualizar equipos",SURFACE,BORDER,TEXT,999);fixed(actions,refresh,44,44,10);refresh.setOnClickListener(v->refresh());}
    }
    @Override protected void onNewIntent(Intent intent){super.onNewIntent(intent);importIntent(intent);}
    private void importIntent(Intent intent){
        if(intent==null||intent.getData()==null)return;
        try{String s=intent.getData().toString();
            if(!s.startsWith("vikingo:"))try(InputStream in=getContentResolver().openInputStream(intent.getData())){
                ByteArrayOutputStream out=new ByteArrayOutputStream();byte[] a=new byte[1024];int n;
                while((n=in.read(a))!=-1){out.write(a,0,n);if(out.size()>32768)throw new IOException("Perfil demasiado grande");}
                s=new String(out.toByteArray(),java.nio.charset.StandardCharsets.UTF_8);
            }save(ConnectionProfile.parse(s));
        }catch(Exception e){error(e);}
    }
    private void save(ConnectionProfile p){local.add(p);persist();refresh();notice("Perfil agregado",false);}
    private void persist(){List<Object> json=new ArrayList<>();for(ConnectionProfile p:local)json.add(p.data);prefs.edit().putString("profiles",Json.encode(json)).apply();}
    private void refresh(){ if(hostMode){renderHost();return;}
        int generation=++refreshGeneration;hosts.removeAllViews();List<View> cards=new ArrayList<>();
        for(ConnectionProfile p:local)cards.add(card(p,null,true));
        if(cloud.token.isEmpty()){renderCards(cards);return;}
        List<View> loading=new ArrayList<>(cards);loading.add(skeleton());loading.add(skeleton());renderCards(loading);
        new Thread(()->{
            try{List<Object> result=Json.list(cloud.request("GET","hosts",null).get("hosts"));
                runOnUiThread(()->{if(disposed||generation!=refreshGeneration)return;
                    for(Object item:result){Map<String,Object> h=Json.map(item);cards.add(card(new ConnectionProfile(Json.map(h.get("profile"))),Json.str(h,"host_id"),Boolean.TRUE.equals(h.get("online"))));}renderCards(cards);
                });
            }catch(Exception e){runOnUiThread(()->{if(!disposed&&generation==refreshGeneration){renderCards(cards);error(e);}});}
        },"cloud-hosts").start();
    }
    private void renderCards(List<View> cards){ if(hostMode)return;
        hosts.removeAllViews();
        for(View card:cards)if(card.getParent() instanceof ViewGroup)((ViewGroup)card.getParent()).removeView(card);
        if(cards.isEmpty()){add(hosts,empty(),0);return;}
        if(!wide){for(View card:cards)add(hosts,card,hosts.getChildCount()==0?0:12);return;}
        for(int i=0;i<cards.size();i+=2){
            LinearLayout row=row(this);row.setGravity(Gravity.TOP);
            LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(0,-2,1);row.addView(cards.get(i),lp);
            View right=i+1<cards.size()?cards.get(i+1):new View(this);LinearLayout.LayoutParams rp=new LinearLayout.LayoutParams(0,-2,1);rp.leftMargin=dp(this,12);row.addView(right,rp);
            add(hosts,row,i==0?0:12);
        }
    }
    private LinearLayout panel(){
        LinearLayout panel=column(this);pad(panel,18,18);panel.setBackground(states(this,SURFACE,16,BORDER));return panel;
    }
    private View skeleton(){
        LinearLayout card=panel();for(int i=0;i<3;i++){View bar=new View(this);bar.setBackground(shape(this,SURFACE2,10,0,0));LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(dp(this,i==0?90:i==1?180:145),dp(this,i==2?44:16));p.topMargin=dp(this,i==0?0:12);card.addView(bar,p);}return card;
    }
    private View empty(){
        LinearLayout card=panel();card.setGravity(Gravity.CENTER_HORIZONTAL);pad(card,20,32);
        ImageView pc=image(this,"pc",MUTED);LinearLayout.LayoutParams ip=new LinearLayout.LayoutParams(dp(this,40),dp(this,40));card.addView(pc,ip);
        TextView title=text(this,"Todavía no tienes equipos",18,TEXT,true);title.setGravity(Gravity.CENTER);add(card,title,20);
        TextView sub=text(this,"Inicia sesión para ver tus PCs o únete con un código corto.",14,MUTED,false);sub.setGravity(Gravity.CENTER);sub.setLineSpacing(dp(this,4),1);add(card,sub,12);
        TextView action=button(this,cloud.token.isEmpty()?"Iniciar sesión":"Unirse con código",null,true,10);
        LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(-1,dp(this,44));p.topMargin=dp(this,24);card.addView(action,p);action.setOnClickListener(v->{if(cloud.token.isEmpty())account();else join();});
        return card;
    }
    private TextView pill(String title,int fg,int bg){
        TextView t=text(this,title,12,fg,true);t.setBackground(shape(this,bg,999,0,0));pad(t,10,5);return t;
    }
    private View card(ConnectionProfile p,String id,boolean online){
        LinearLayout card=panel();card.setFocusable(true);
        LinearLayout status=row(this);
        TextView state=pill(id==null?"LAN":online?"En línea":"Desconectado",id==null?FOCUS:online?SUCCESS:MUTED,id==null?TINT:online?0x2634d399:SURFACE2);
        status.addView(state);status.addView(new View(this),new LinearLayout.LayoutParams(0,1,1));
        status.addView(pill(id==null?"Local":"Nube",MUTED,SURFACE2));add(card,status,0);
        TextView title=text(this,p.str("name"),18,TEXT,true);title.setSingleLine();title.setEllipsize(TextUtils.TruncateAt.END);add(card,title,16);
        String device=id==null?p.str("lan_ip"):p.str("host_id");
        TextView meta=text(this,device+" · "+p.str("resolution")+" · "+p.number("fps")+" FPS · "+p.number("bitrate")+" Mbps",13,MUTED,false);add(card,meta,8);
        LinearLayout buttons=row(this);TextView connect=button(this,"Conectar",null,true,10);connect.setEnabled(online);
        weight(buttons,connect,44,0);ImageButton remove=iconButton(this,"trash","Eliminar "+p.str("name"),SURFACE,0x66f87171,ERROR,10);fixed(buttons,remove,44,44,10);
        connect.setOnClickListener(v->connect(p));remove.setOnClickListener(v->remove(p,id));card.setOnClickListener(v->{if(online)connect(p);});card.setClickable(online);
        add(card,buttons,20);return card;
    }
    private void remove(ConnectionProfile p,String id){
        Sheet d=new Sheet(this,"Eliminar equipo","¿Eliminar "+p.str("name")+" de tus equipos?");
        d.action("Eliminar","trash",true,()->{d.dismiss();if(id==null){local.remove(p);persist();refresh();notice("Equipo eliminado",false);}else background(()->{cloud.request("DELETE","hosts/"+id,null);runOnUiThread(()->{refresh();notice("Equipo eliminado",false);});});});
        d.action("Cancelar",null,false,d::dismiss);d.show();
    }
    private void connect(ConnectionProfile source){
        ConnectionProfile p=new ConnectionProfile(source.data);p.data.put("resolution",quality==2?"720p":"1080p");p.data.put("bitrate",quality==0?35:quality==1?18:8);
        p.data.put("adaptive",quality==2);p.data.put("min_bitrate",quality==2?5:quality==1?18:35);p.data.put("fps",60);p.data.put("codec",hevc?"hevc":"h264");
        startActivity(new Intent(this,StreamActivity.class).putExtra("profile",p.json()));
    }
    private void quality(){
        Sheet d=new Sheet(this,"Ajustes de calidad","Elige el perfil de streaming según tu conexión.");
        List<LinearLayout> choices=new ArrayList<>();
        Runnable paint=()->{for(int i=0;i<choices.size();i++)choices.get(i).setBackground(states(this,i==quality?TINT:INPUT,10,i==quality?ACCENT:BORDER));};
        for(int i=0;i<TITLES.length;i++){
            final int choice=i;LinearLayout option=column(this);pad(option,14,14);option.setFocusable(true);option.setClickable(true);
            add(option,text(this,TITLES[i],16,TEXT,true),0);add(option,text(this,DETAILS[i],13,MUTED,false),6);
            choices.add(option);add(d.content,option,12);option.setOnClickListener(v->{quality=choice;prefs.edit().putInt("quality",choice).apply();paint.run();});
        }paint.run();
        Switch codec=new Switch(this);codec.setText("Códec HEVC (H.265) opcional");codec.setTextSize(14);codec.setTextColor(TEXT);codec.setChecked(hevc);codec.setFocusable(true);codec.setBackground(states(this,SURFACE,10,SURFACE));pad(codec,8,8);
        codec.setThumbTintList(android.content.res.ColorStateList.valueOf(TEXT));codec.setTrackTintList(new android.content.res.ColorStateList(new int[][]{new int[]{android.R.attr.state_checked},new int[]{}},new int[]{ACCENT,DISABLED}));
        codec.setOnCheckedChangeListener((v,checked)->{hevc=checked;prefs.edit().putBoolean("hevc",hevc).apply();});add(d.content,codec,16);
        add(d.content,text(this,"Control táctil",14,TEXT,true),16);
        LinearLayout touchChoices=row(this);
        TextView direct=button(this,"Táctil directo",null,false,10),mouse=button(this,"Ratón (Trackpad)",null,false,10);
        weight(touchChoices,direct,44,0);weight(touchChoices,mouse,44,8);add(d.content,touchChoices,8);
        Runnable paintTouch=()->{
            boolean trackpad=prefs.getInt("touch_mode",0)==1;
            direct.setBackground(states(this,trackpad?INPUT:TINT,10,trackpad?BORDER:ACCENT));
            mouse.setBackground(states(this,trackpad?TINT:INPUT,10,trackpad?ACCENT:BORDER));
        };
        direct.setOnClickListener(v->{prefs.edit().putInt("touch_mode",0).apply();paintTouch.run();});
        mouse.setOnClickListener(v->{prefs.edit().putInt("touch_mode",1).apply();paintTouch.run();});
        paintTouch.run();
        d.action("Listo",null,true,d::dismiss);d.show();
    }
    private void addMenu(){
        Sheet d=new Sheet(this,"Agregar equipo",null);
        d.action("Pegar enlace vikingo://","key",false,()->{d.dismiss();paste();});
        d.action("Agregar PC LAN","pc",false,()->{d.dismiss();lan();});
        d.action("Cancelar",null,false,d::dismiss);d.show();
    }
    private void paste(){
        Sheet d=new Sheet(this,"Pegar enlace","Importa el enlace de conexión de tu PC.");
        EditText input=d.field("Enlace","vikingo://v1/…",PLAIN|InputType.TYPE_TEXT_VARIATION_URI);
        d.action("Agregar",null,true,()->{try{save(ConnectionProfile.parse(input.getText().toString()));d.dismiss();}catch(Exception e){error(e);}});
        d.action("Cancelar",null,false,d::dismiss);d.show();
    }
    private void lan(){
        Sheet d=new Sheet(this,"Agregar PC LAN","Conecta directamente a un PC de tu red.");
        EditText name=d.field("Nombre","Mi PC Casa",PLAIN),ip=d.field("Dirección IP","192.168.0.150",PLAIN|InputType.TYPE_TEXT_VARIATION_URI);
        EditText port=d.field("Puerto","38800",InputType.TYPE_CLASS_NUMBER),token=d.field("Token","vikingo-lan",PASSWORD);port.setText("38800");token.setText("vikingo-lan");
        d.action("Guardar equipo",null,true,()->{try{
            save(new ConnectionProfile(Json.object("name",name.getText().toString().trim(),"lan_ip",ip.getText().toString().trim(),"lan_port",Integer.parseInt(port.getText().toString()),"token",token.getText().toString())));d.dismiss();
        }catch(Exception e){error(e);}});d.action("Cancelar",null,false,d::dismiss);d.show();
    }
    private void account(){
        if(!cloud.token.isEmpty()){
            Sheet d=new Sheet(this,"Cuenta VikingoCloud",email.isEmpty()?"Sesión activa":email);
            d.action("Actualizar equipos","refresh",true,()->{d.dismiss();refresh();});
            d.action("Cerrar sesión",null,false,()->background(()->{cloud.request("POST","auth/logout",Json.object());cloud.token="";prefs.edit().remove("token").remove("email").apply();runOnUiThread(()->{email="";d.dismiss();renderHeader();renderMode();notice("Sesión cerrada",false);});}));
            d.action("Cancelar",null,false,d::dismiss);d.show();return;
        }
        Sheet d=new Sheet(this,"Cuenta VikingoCloud","Conecta tus equipos desde cualquier lugar.");
        LinearLayout tab=row(this);TextView sign=button(this,"Iniciar sesión",null,false,10),create=button(this,"Crear cuenta",null,false,10);
        weight(tab,sign,40,0);weight(tab,create,40,8);add(d.content,tab,20);
        EditText mail=d.field("Correo electrónico","nombre@correo.com",PLAIN|InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS),pass=d.field("Contraseña","Tu contraseña",PASSWORD);
        LinearLayout nameBox=column(this);add(nameBox,text(this,"Nombre",13,MUTED,true),16);EditText name=field(this,"Tu nombre",PLAIN);add(nameBox,name,8);add(d.content,nameBox,0);
        final boolean[] reg={false};TextView status=text(this,"",13,ERROR,false);add(d.content,status,8);status.setVisibility(View.GONE);
        TextView submit=d.action("Iniciar sesión",null,true,()->{
            status.setVisibility(View.GONE);String address=mail.getText().toString().trim(),password=pass.getText().toString(),display=name.getText().toString();
            if(address.isEmpty()||password.isEmpty()||(reg[0]&&display.trim().isEmpty())){status.setText("Completa los campos requeridos.");status.setVisibility(View.VISIBLE);return;}
            boolean registering=reg[0];new Thread(()->{
                try{Map<String,Object> response=cloud.request("POST","auth/"+(registering?"register":"login"),Json.object("email",address,"password",password,"display_name",display,"device_name","Android"));
                    cloud.token=Json.str(response,"token");prefs.edit().putString("token",cloud.token).putString("email",address).apply();
                    runOnUiThread(()->{if(disposed)return;email=address;d.dismiss();renderHeader();renderMode();notice("Sesión iniciada",false);});
                }catch(Exception e){runOnUiThread(()->{status.setText(e.getMessage());status.setVisibility(View.VISIBLE);});}
            },"cloud-auth").start();
        });
        Runnable paint=()->{sign.setBackground(states(this,reg[0]?INPUT:TINT,10,reg[0]?BORDER:ACCENT));create.setBackground(states(this,reg[0]?TINT:INPUT,10,reg[0]?ACCENT:BORDER));nameBox.setVisibility(reg[0]?View.VISIBLE:View.GONE);submit.setText(reg[0]?"Crear cuenta":"Iniciar sesión");};
        sign.setOnClickListener(v->{reg[0]=false;paint.run();});create.setOnClickListener(v->{reg[0]=true;paint.run();});paint.run();
        d.action("Cancelar",null,false,d::dismiss);d.show();
    }
    private void join(){
        Sheet d=new Sheet(this,"Unirse con código","Introduce el código que aparece en el PC anfitrión.");
        EditText code=d.field("Código de conexión","A542",PLAIN|InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS);code.setGravity(Gravity.CENTER);code.setTextSize(26);code.setLetterSpacing(.20f);code.setTypeface(Typeface.MONOSPACE);code.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.AllCaps(),new android.text.InputFilter.LengthFilter(32)});
        EditText name=d.field("Tu nombre","Nombre del dispositivo",PLAIN);
        TextView status=text(this,"",13,FOCUS,false);add(d.content,status,12);status.setVisibility(View.GONE);
        final boolean[] waiting={false};TextView submit=d.action("Solicitar conexión",null,true,()->{
            if(waiting[0])return;String value=code.getText().toString().trim(),device=name.getText().toString().trim();
            if(value.isEmpty()||device.isEmpty()){status.setText("Introduce el código y tu nombre.");status.setTextColor(ERROR);status.setVisibility(View.VISIBLE);return;}
            waiting[0]=true;status.setText("Esperando aprobación en el Host...");status.setTextColor(FOCUS);status.setVisibility(View.VISIBLE);
            new Thread(()->{
                try{Map<String,Object> r=cloud.request("POST","codes/join",Json.object("code",value,"requester_name",device));long deadline=System.currentTimeMillis()+60000;
                    while(d.isShowing()&&!disposed&&System.currentTimeMillis()<deadline){
                        Map<String,Object> result=cloud.request("GET","requests/"+Json.str(r,"request_id")+"?poll_secret="+Json.str(r,"poll_secret"),null);String s=Json.str(result,"status");
                        if(s.equals("approved")){ConnectionProfile p=new ConnectionProfile(Json.map(result.get("profile")));runOnUiThread(()->{if(d.isShowing()){d.dismiss();connect(p);}});return;}
                        if(!s.equals("pending"))throw new IOException("Solicitud "+s);Thread.sleep(1000);
                    }if(d.isShowing())throw new IOException("La solicitud ha caducado.");
                }catch(Exception e){runOnUiThread(()->{if(d.isShowing()){waiting[0]=false;status.setTextColor(ERROR);status.setText(e.getMessage());}});}
            },"cloud-join").start();
        });
        d.action("Cancelar",null,false,d::dismiss);d.show();
    }
    private void notice(String message,boolean failure){
        if(disposed)return;if(snackbar!=null)container.removeView(snackbar);
        LinearLayout box=row(this);pad(box,16,12);box.setBackground(shape(this,SURFACE2,999,BORDER,1));
        View dot=new View(this);dot.setBackground(shape(this,failure?ERROR:SUCCESS,999,0,0));fixed(box,dot,8,8,0);
        TextView t=text(this,message==null?"Error desconocido":message,13,TEXT,false);LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-2,-2);lp.leftMargin=dp(this,10);box.addView(t,lp);
        FrameLayout.LayoutParams position=new FrameLayout.LayoutParams(-2,-2,Gravity.BOTTOM|Gravity.CENTER_HORIZONTAL);position.setMargins(dp(this,16),0,dp(this,16),dp(this,16));container.addView(box,position);snackbar=box;
        new Handler(Looper.getMainLooper()).postDelayed(()->{container.removeView(box);if(snackbar==box)snackbar=null;},3500);
    }
    private boolean wasRunning;
    private final Runnable hostTick=new Runnable(){public void run(){if(disposed)return;boolean running=HostService.running();if(hostMode&&running!=wasRunning)renderHost();wasRunning=running;
        if(hostMode&&running)for(Object item:HostService.requests){Map<String,Object> r=Json.map(item);String id=Json.str(r,"request_id");if(id.isEmpty())id=Json.str(r,"id");if(!id.isEmpty()&&shownRequests.add(id)){approval(id,Json.str(r,"requester_name"));break;}}
        hostUi.postDelayed(this,1000);}};
    private void approval(String id,String name){Sheet d=new Sheet(this,"Solicitud de conexión",name+" quiere conectarse a tu teléfono.");d.action("Permitir",null,true,()->{d.dismiss();decide(id,true);});d.action("Rechazar",null,false,()->{d.dismiss();decide(id,false);});d.show();}
    private void decide(String id,boolean approved){background(()->cloud.request("POST","requests/"+id+"/decision",Json.object("approved",approved)));}
    @Override protected void onResume(){super.onResume();if(hostMode&&hosts!=null)renderHost();}
    private void renderMode(){
        segments.removeAllViews();TextView host=button(this,"Host",null,hostMode,10),client=button(this,"Cliente",null,!hostMode,10);weight(segments,host,44,0);weight(segments,client,44,8);
        host.setOnClickListener(v->switchRole(true));client.setOnClickListener(v->switchRole(false));
        actions.setVisibility(hostMode?View.GONE:View.VISIBLE);title.setVisibility(hostMode?View.GONE:View.VISIBLE);refresh();
    }
    private void switchRole(boolean host){if(HostService.running()&&!host){notice("Detén la transmisión para cambiar de modo.",true);return;}hostMode=host;prefs.edit().putBoolean("host_mode",host).apply();renderMode();}
    private String localIp(){List<String> addresses=HostEngine.localIpv4();return addresses.isEmpty()?"127.0.0.1":addresses.get(0);}
    private ConnectionProfile hostProfile(){String id=prefs.getString("host_id","");if(id.isEmpty()){id="android-"+UUID.randomUUID().toString();prefs.edit().putString("host_id",id).apply();}String token=prefs.getString("host_token","");if(token.isEmpty()){token=UUID.randomUUID().toString();prefs.edit().putString("host_token",token).apply();}
        String name=prefs.getString("host_name",Build.MODEL.replaceAll("[\\p{Cntrl}]","").trim());if(name.isEmpty())name="Android";
        boolean audio=Build.VERSION.SDK_INT>=29&&prefs.getBoolean("host_audio",true);
        String res=prefs.getInt("host_edge",1280)==960?"540p":"720p";
        return new ConnectionProfile(Json.object("name",name,"lan_ip",localIp(),"host_id",id,"token",token,"vps",cloud.token.isEmpty()?"":prefs.getString("default_vps",""),"vps_secret",cloud.token.isEmpty()?"":prefs.getString("default_vps_secret",""),"bitrate",prefs.getInt("host_bitrate",4),"fps",prefs.getInt("host_fps",60),"resolution",res,"audio",audio,"gamepad",false));}
    private void renderHost(){hosts.removeAllViews();ConnectionProfile p=hostProfile();LinearLayout card=panel();add(card,pill(HostService.running()?"Transmitiendo · "+HostService.status:HostService.status.startsWith("MediaProjection")?HostService.status:"Listo para transmitir",SUCCESS,0x2634d399),0);
        add(card,text(this,p.str("name"),24,TEXT,true),20);add(card,text(this,"Transmitir este teléfono",14,MUTED,false),6);
        TextView ip=button(this,p.str("lan_ip")+" · Copiar",null,false,10);add(card,ip,16);ip.setOnClickListener(v->copyHost(p.str("lan_ip")));
        if(ControlService.isEnabled()){
            add(card,pill("Control remoto activo · Mouse y teclado listos",SUCCESS,0x2634d399),16);
        }else{
            LinearLayout warning=column(this);pad(warning,14,14);warning.setBackground(shape(this,SURFACE2,12,0x66ffbf69,1));
            add(warning,text(this,"Solo ver · Control remoto desactivado",16,0xffffbf69,true),0);
            add(warning,text(this,"Activa Accesibilidad para usar mouse, teclado y botones desde tu PC.",14,MUTED,false),8);
            TextView activate=button(this,"Activar control remoto ->",null,true,10);add(warning,activate,12);activate.setOnClickListener(v->accessibility());
            add(card,warning,16);
        }
        TextView start=button(this,HostService.running()?"Detener transmisión":"Iniciar transmisión",null,true,10);if(HostService.running())start.setBackground(shape(this,ERROR,10,0,0));add(card,start,24);start.setOnClickListener(v->{if(HostService.running()){stopService(new Intent(this,HostService.class));hostUi.postDelayed(this::renderHost,400);}else{if(Build.VERSION.SDK_INT>=29&&prefs.getBoolean("host_audio",true)&&checkSelfPermission(android.Manifest.permission.RECORD_AUDIO)!=android.content.pm.PackageManager.PERMISSION_GRANTED)requestPermissions(new String[]{android.Manifest.permission.RECORD_AUDIO},28);startActivityForResult(getSystemService(android.media.projection.MediaProjectionManager.class).createScreenCaptureIntent(),27);}});
        TextView share=button(this,"Compartir acceso",null,false,10);add(card,share,12);share.setOnClickListener(v->shareHost());
        TextView settings=button(this,"Ajustes del Host","settings",false,10);add(card,settings,12);settings.setOnClickListener(v->hostSettings(p));
        add(hosts,card,0);
    }
    private Spinner hostChoice(Sheet d,String title,String[] labels,int[] values,int current){
        add(d.content,text(this,title,13,MUTED,true),12);
        Spinner spinner=new Spinner(this);
        ArrayAdapter<String> adapter=new ArrayAdapter<>(this,android.R.layout.simple_spinner_dropdown_item,labels);
        spinner.setAdapter(adapter);
        for(int i=0;i<values.length;i++)if(values[i]==current)spinner.setSelection(i);
        add(d.content,spinner,4);return spinner;
    }
    private void hostSettings(ConnectionProfile p){
        Sheet d=new Sheet(this,"Ajustes del Host",null);
        EditText name=d.field("Nombre",p.str("name"),PLAIN);name.setText(p.str("name"));
        int[] rates={2,4,6,8,12},frames={30,60},edges={960,1280};
        Spinner bitrate=hostChoice(d,"Bitrate Host Android",new String[]{"2 Mbps","4 Mbps","6 Mbps","8 Mbps","12 Mbps"},rates,prefs.getInt("host_bitrate",4));
        Spinner fps=hostChoice(d,"FPS Host Android",new String[]{"30 FPS","60 FPS"},frames,prefs.getInt("host_fps",60));
        Spinner edge=hostChoice(d,"Resolución máxima",new String[]{"960p (rápido)","1280p (nítido)"},edges,prefs.getInt("host_edge",1280));
        Switch keepScreen=new Switch(this);keepScreen.setText("Mantener pantalla encendida (atenuada)");keepScreen.setTextColor(TEXT);keepScreen.setChecked(prefs.getBoolean("host_keep_screen_on",true));add(d.content,keepScreen,12);
        Switch hostAudio=new Switch(this);hostAudio.setText("Audio interno del teléfono (Android 10+)");hostAudio.setTextColor(TEXT);hostAudio.setChecked(prefs.getBoolean("host_audio",Build.VERSION.SDK_INT>=29));hostAudio.setEnabled(Build.VERSION.SDK_INT>=29);add(d.content,hostAudio,8);
        d.action("Guardar",null,true,()->{String n=name.getText().toString().trim();if(n.isEmpty())return;
            prefs.edit().putString("host_name",n).putInt("host_bitrate",rates[bitrate.getSelectedItemPosition()]).putInt("host_fps",frames[fps.getSelectedItemPosition()]).putInt("host_edge",edges[edge.getSelectedItemPosition()]).putBoolean("host_keep_screen_on",keepScreen.isChecked()).putBoolean("host_audio",hostAudio.isChecked()).apply();d.dismiss();renderHost();});
        d.show();
    }
    private void accessibility(){
        Sheet d=new Sheet(this,"Control remoto","1. En Android 13 o superior, abre Info de la app y, si aparece, selecciona Permitir ajustes restringidos en el menú.\n2. Abre Accesibilidad, selecciona VikingoStream y activa el servicio.");
        TextView info=d.action("1. Info de la app (Android 13+: ajustes restringidos)",null,false,()->{d.dismiss();startActivity(new Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS,android.net.Uri.fromParts("package",getPackageName(),null)));});
        info.setSingleLine(false);info.setMaxLines(2);info.setEllipsize(null);
        d.action("2. Abrir Accesibilidad",null,true,()->{d.dismiss();startActivity(new Intent(android.provider.Settings.ACTION_ACCESSIBILITY_SETTINGS));});
        d.action("Cerrar",null,false,d::dismiss);d.show();
    }
    private void copyHost(String s){getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("VikingoStream",s));notice("Copiado",false);}
    private void shareHost(){Sheet d=new Sheet(this,"Compartir acceso","Comparte el perfil de este teléfono con tu PC.");d.action("Código rápido (15 min)",null,true,()->code(d,"temp"));d.action("Código permanente",null,false,()->code(d,"permanent"));d.action("Copiar vikingo://",null,false,()->{copyHost(hostProfile().link());d.dismiss();});d.action("Cerrar",null,false,d::dismiss);d.show();}
    private void code(Sheet d,String kind){if(cloud.token.isEmpty()||!HostService.running()){notice("Inicia sesión y activa la transmisión para generar códigos.",true);return;}background(()->{Map<String,Object> r=cloud.request("POST","hosts/"+hostProfile().str("host_id")+"/codes",Json.object("kind",kind));runOnUiThread(()->{d.dismiss();Sheet code=new Sheet(this,"Código de acceso",Json.str(r,"code"));code.action("Copiar",null,true,()->{copyHost(Json.str(r,"code"));code.dismiss();});code.show();});});}
    @Override protected void onActivityResult(int request,int result,Intent data){super.onActivityResult(request,result,data);if(request!=27||result!=RESULT_OK||data==null)return;
        background(()->{if(!cloud.token.isEmpty()){Map<String,Object> r=cloud.request("GET","auth/me",null);prefs.edit().putString("default_vps",Json.str(r,"default_vps")).putString("default_vps_secret",Json.str(r,"default_vps_secret")).apply();}ConnectionProfile p=hostProfile();runOnUiThread(()->startForegroundService(new Intent(this,HostService.class).putExtra("profile",p.json()).putExtra("max_edge",prefs.getInt("host_edge",1280)).putExtra("keep_screen_on",prefs.getBoolean("host_keep_screen_on",true)).putExtra("audio",prefs.getBoolean("host_audio",Build.VERSION.SDK_INT>=29)).putExtra("cloud",cloud.token).putExtra("result",result).putExtra("data",data)));});
    }
    interface Task{void run()throws Exception;}
    private void background(Task task){new Thread(()->{try{task.run();}catch(Exception e){runOnUiThread(()->error(e));}}).start();}
    private void error(Exception e){notice(e.getMessage(),true);}
    @Override protected void onDestroy(){disposed=true;hostUi.removeCallbacks(hostTick);super.onDestroy();}
}

