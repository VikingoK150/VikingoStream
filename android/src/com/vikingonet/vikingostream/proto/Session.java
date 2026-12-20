package com.vikingonet.vikingostream.proto;
import java.io.*;
import java.net.*;
import java.util.*;
import java.util.concurrent.*;
import java.security.*;

public final class Session implements AutoCloseable {
    public interface Listener {
        void frame(FrameReassembler.Frame frame);
        void audio(byte[] pcm);
        void codec(int codec);
        void error(Exception e);
        void metrics(String text);
        default void onMonitorInfo(int current,int count) {}
    }
    private final ConnectionProfile profile;private final Listener listener;
    private final DatagramSocket socket;private Socket tcp;private InetSocketAddress endpoint,vps;
    private Long relay;private Crypto.State cipher;private final ReliableChannel reliable=new ReliableChannel();
    private final BlockingQueue<byte[]> controls=new LinkedBlockingQueue<>(256);
    private final FrameReassembler frames=new FrameReassembler();
    private volatile boolean running=true;private volatile byte[] gamepad;private int inputSeq;
    public volatile int monitorCurrent,monitorCount;
    public volatile String transport="LAN";public volatile long audioPackets,keyframes,receivedFrames,droppedFrames;private volatile long rtt;
    public Session(ConnectionProfile p,Listener l)throws SocketException{profile=p;listener=l;socket=new DatagramSocket();socket.setReceiveBufferSize(4*1024*1024);socket.setSendBufferSize(4*1024*1024);socket.setSoTimeout(10);}
    private static long now(){return System.nanoTime()/1000000;}
    private static InetSocketAddress addr(String a){int i=a.lastIndexOf(':');return new InetSocketAddress(a.substring(0,i),Integer.parseInt(a.substring(i+1)));}
    private void sendTo(byte[] p,InetSocketAddress target)throws IOException{socket.send(new DatagramPacket(p,p.length,target));}
    private void sendRoute(byte[] p,InetSocketAddress target,Long token)throws IOException{sendTo(token==null?p:Crypto.wrap(token,p),target);}
    private DatagramPacket receive()throws IOException{byte[] b=new byte[2048];DatagramPacket p=new DatagramPacket(b,b.length);socket.receive(p);return p;}
    private static byte[] body(DatagramPacket p){return Arrays.copyOf(p.getData(),p.getLength());}
    private byte[] unwrap(DatagramPacket packet,Long token){byte[] p=body(packet);if(token==null)return Wire.magic(p,"VKR1")?null:p;if(!packet.getSocketAddress().equals(vps)||p.length<16||!Wire.magic(p,"VKR1")||Wire.le(p).getLong(4)!=token)return null;return Arrays.copyOfRange(p,12,p.length);}
    private void remote(String mode)throws Exception{
        vps=addr(profile.str("vps"));List<String> lan=new ArrayList<>();Enumeration<NetworkInterface> interfaces=NetworkInterface.getNetworkInterfaces();while(interfaces.hasMoreElements()&&lan.size()<16){Enumeration<InetAddress> ips=interfaces.nextElement().getInetAddresses();while(ips.hasMoreElements()&&lan.size()<16){InetAddress ip=ips.nextElement();if(ip instanceof Inet4Address)lan.add(ip.getHostAddress()+":"+socket.getLocalPort());}}
        byte[] request=Wire.cat(Wire.utf("VKRD"),Wire.utf(Json.encode(Json.object("ConnectReq",Json.object("host_id",profile.str("host_id"),"vps_secret",profile.str("vps_secret"),"lan_addrs",lan)))));
        Map<String,Object> match=null;long deadline=now()+5000,last=-1000000;
        while(running&&now()<deadline){if(now()-last>=500){sendTo(request,vps);last=now();}try{DatagramPacket d=receive();byte[] p=body(d);if(!d.getSocketAddress().equals(vps)||!Wire.magic(p,"VKRD"))continue;Map<String,Object> msg=Json.map(Json.parse(new String(p,4,p.length-4,java.nio.charset.StandardCharsets.UTF_8)));if(msg.containsKey("ConnectErr"))throw new IOException(Json.str(Json.map(msg.get("ConnectErr")),"reason"));if(msg.containsKey("MatchReady")){match=Json.map(msg.get("MatchReady"));break;}}catch(SocketTimeoutException ignored){}}
        if(match==null)throw new IOException("VPS no responde");
        long token=((Number)match.get("relay_token")).longValue();List<InetSocketAddress> candidates=new ArrayList<>();for(Object a:Json.list(match.get("peer_lan_addrs")))candidates.add(addr(a.toString()));
        for(int m=1;m<=3&&running;m++){
            String label=m==1?"LAN":m==2?"P2P":"RELAY";if(!mode.equals("auto")&&!mode.equalsIgnoreCase(label))continue;
            List<InetSocketAddress> addresses=m==1?candidates:Collections.singletonList(m==2?addr(Json.str(match,"peer_public_addr")):vps);
            Long wrapped=m==3?token:null;Crypto.Keypair key=new Crypto.Keypair();byte[] hello=key.hello(m);Crypto.State selected=null;InetSocketAddress chosen=null;deadline=now()+(m==1?300:m==2?1200:3000);last=-1000000;
            while(running&&now()<deadline){if(now()-last>=45){if(selected==null){for(InetSocketAddress a:addresses)sendRoute(hello,a,wrapped);}else sendRoute(selected.seal(Wire.probe(2)),chosen,wrapped);last=now();}
                try{DatagramPacket d=receive();byte[] data=unwrap(d,wrapped);if(data==null)continue;
                    if(selected!=null){if(!d.getSocketAddress().equals(chosen))continue;try{if(Arrays.equals(selected.open(data),Wire.probe(3))){cipher=selected;endpoint=chosen;relay=wrapped;transport=label;return;}}catch(GeneralSecurityException ignored){}}
                    else if(data.length>=90&&Wire.magic(data,"VKH1")&&data[4]==2&&data[5]==m){try{Crypto.State candidate=Crypto.derive(key,Arrays.copyOfRange(data,6,38),profile.str("token"),Arrays.copyOfRange(data,38,54),key.nonce,false);if(Arrays.equals(candidate.open(Arrays.copyOfRange(data,54,data.length)),Wire.probe(1))){selected=candidate;chosen=(InetSocketAddress)d.getSocketAddress();sendRoute(selected.seal(Wire.probe(2)),chosen,wrapped);last=now();}}catch(GeneralSecurityException ignored){}}
                }catch(SocketTimeoutException ignored){}
            }
        }throw new IOException("Host no responde al handshake E2E");
    }
    private void send(byte[] p)throws Exception{if(cipher==null)sendTo(p,endpoint);else sendRoute(cipher.seal(p),endpoint,relay);}
    private void control(byte[] c)throws Exception{if(cipher!=null)reliable.enqueue(c);else{tcp.getOutputStream().write(c);tcp.getOutputStream().flush();}}
    public void queue(byte[] c){controls.offer(c);}
    public void input(byte[] data){if(profile.flag("input")){if(data[0]==5)gamepad=data;else inputQueue.offer(data);}}
    private final Queue<byte[]> inputQueue=new ConcurrentLinkedQueue<>();
    public void run(String mode,int codec)throws Exception{
        if(!profile.str("vps").isEmpty())remote(mode);else{
            tcp=new Socket();tcp.connect(new InetSocketAddress(profile.str("lan_ip"),profile.number("lan_port")),5000);tcp.setTcpNoDelay(true);tcp.setSoTimeout(5000);endpoint=new InetSocketAddress(profile.str("lan_ip"),profile.number("lan_port"));
        }
        control(Wire.handshake(profile.str("token"),"VikingoStream Android [monitor-v2.8]"));boolean accepted=false;long deadline=now()+5000;
        if(tcp!=null){byte[] c=Wire.readControl(tcp.getInputStream());accepted=c[4]==2&&c[5]!=0;if(accepted)endpoint=new InetSocketAddress(endpoint.getAddress(),Wire.le(c).getShort(6)&65535);}
        else while(running&&now()<deadline&&!accepted){for(byte[] p:reliable.poll(now()))send(p);for(byte[] c:receiveControls()){if(c[4]==2){if(c[5]==0)throw new IOException("Handshake rechazado");accepted=true;}}}
        if(!accepted)throw new IOException("Handshake rechazado o sin respuesta");
        if(tcp!=null){tcp.setSoTimeout(0);Thread reader=new Thread(()->{try{while(running)controlsFromTcp.offer(Wire.readControl(tcp.getInputStream()));}catch(IOException e){if(running)listener.error(e);}},"control-reader");reader.setDaemon(true);reader.start();}
        send(Wire.packet(Wire.PING,0,0,1,0,System.nanoTime()/1000,new byte[0]));
        int height=profile.str("resolution").equals("720p")?720:1080,width=height==720?1280:1920;
        control(Wire.video(width,height,profile.number("fps"),profile.number("bitrate"),codec));if(profile.flag("audio"))control(Wire.audio());
        long lastPing=0,lastProbe=0,lastInput=0,lastReport=now(),lastFrameCount=0,lastBytes=0,totalBytes=0,lastKey=0,lastSeen=now();int pingSeq=0;
        boolean resync=true;
        while(running){
            long t=now();byte[] command;while((command=controls.poll())!=null)control(command);
            while((command=inputQueue.poll())!=null)sendInput(command);
            if(gamepad!=null&&t-lastInput>=8){sendInput(gamepad);lastInput=t;}
            if(t-lastPing>=500){send(Wire.packet(Wire.PING,0,0,1,pingSeq++,System.nanoTime()/1000,new byte[0]));lastPing=t;}
            if(cipher!=null&&t-lastProbe>=500){send(Wire.probe(0));lastProbe=t;}
            for(byte[] pending:reliable.poll(t))send(pending);
            for(byte[] c:controlsFromTcp)if(controlsFromTcp.remove(c))handleControl(c);
            try{
                DatagramPacket d=receive();if(!d.getSocketAddress().equals(endpoint))continue;byte[] p=unwrap(d,relay);if(p==null)continue;
                if(cipher!=null){try{p=cipher.open(p);}catch(GeneralSecurityException e){continue;}}lastSeen=t;
                Wire.Header h=new Wire.Header(p);totalBytes+=p.length;
                if(h.kind==Wire.RELIABLE||h.kind==Wire.ACK){List<byte[]> msgs=new ArrayList<>();for(byte[] ack:reliable.receive(p,msgs))send(ack);for(byte[] c:msgs)handleControl(c);}
                else if(h.kind==Wire.VIDEO){long old=frames.dropped;List<FrameReassembler.Frame> ready=frames.push(p);droppedFrames=frames.dropped;if(frames.dropped>old){resync=true;if(t-lastKey>=120){control(Wire.control(7));lastKey=t;}}
                    for(FrameReassembler.Frame frame:ready){receivedFrames++;if(frame.key){keyframes++;resync=false;}if(!resync)listener.frame(frame);}
                }else if(h.kind==Wire.AUDIO&&h.count==1&&p.length==984){audioPackets++;listener.audio(Arrays.copyOfRange(p,24,p.length));}
                else if(h.kind==Wire.PONG)rtt=Math.max(0,(System.nanoTime()/1000-h.timestamp)/1000);
                else if(h.kind==Wire.PROBE&&h.flags==4)break;
            }catch(SocketTimeoutException ignored){}
            if(t-lastSeen>3500)throw new IOException("Host desconectado");
            if(t-lastReport>=1000){double loss=100.0*droppedFrames/Math.max(1,receivedFrames+droppedFrames);listener.metrics(String.format(Locale.US,"%s · %.1f FPS · %d ms · %.1f Mbps · %.2f%%",transport,(receivedFrames-lastFrameCount)*1000.0/(t-lastReport),rtt,(totalBytes-lastBytes)*.008/(t-lastReport),loss));lastFrameCount=receivedFrames;lastBytes=totalBytes;lastReport=t;}
        }
        try{sendInput(Wire.gamepad(0,0,0,0,0,0,0));control(Wire.control(6));control(Wire.control(9));if(cipher!=null){long until=now()+250;while(now()<until&&!reliable.idle()){for(byte[] p:reliable.poll(now()))send(p);receiveControls();}for(int i=0;i<3;i++)send(Wire.probe(4));}}finally{close();}
    }
    private final Queue<byte[]> controlsFromTcp=new ConcurrentLinkedQueue<>();
    private void handleControl(byte[] c)throws IOException{if(c[4]==17)listener.codec(c[5]);else if(c[4]==22&&c.length==7){monitorCurrent=c[5]&255;monitorCount=c[6]&255;listener.onMonitorInfo(monitorCurrent,monitorCount);}else if(c[4]==18)throw new IOException("El Host terminó la sesión");}
    private void sendInput(byte[] data)throws Exception{send(Wire.packet(Wire.INPUT,0,0,1,inputSeq++,System.nanoTime()/1000,data));}
    private List<byte[]> receiveControls()throws Exception{List<byte[]> msgs=new ArrayList<>();try{DatagramPacket d=receive();if(!d.getSocketAddress().equals(endpoint))return msgs;byte[] p=unwrap(d,relay);if(p==null)return msgs;try{p=cipher.open(p);}catch(GeneralSecurityException e){return msgs;}Wire.Header h=new Wire.Header(p);if(h.kind==Wire.RELIABLE||h.kind==Wire.ACK)for(byte[] ack:reliable.receive(p,msgs))send(ack);}catch(SocketTimeoutException ignored){}return msgs;}
    public void stop(){running=false;}
    @Override public void close(){running=false;socket.close();if(tcp!=null)try{tcp.close();}catch(IOException ignored){}}
}
