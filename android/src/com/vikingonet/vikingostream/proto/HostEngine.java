package com.vikingonet.vikingostream.proto;

import java.io.*;
import java.net.*;
import java.nio.*;
import java.util.*;
import java.util.concurrent.*;

public final class HostEngine implements AutoCloseable {
    public interface InputListener {
        void onMouseAbs(int x,int y);
        void onMouseBtn(int button,boolean down);
        void onMouseWheel(int dx,int dy);
        void onKey(int scan,boolean extended,boolean down);
        void onClipboard(String text);
        void onAndroidAction(int action);
        default void onTextInput(String text){}
    }
    private final ConnectionProfile profile;
    private final InputListener input;
    private final Runnable sync;
    private final java.util.function.BooleanSupplier controlReady;
    private final java.util.function.IntConsumer onBitrateMbps;
    private final ServerSocket server;
    private final DatagramSocket lan,remote;
    private final List<Peer> peers=new CopyOnWriteArrayList<>();
    private volatile boolean running=true;
    private volatile byte[] config=new byte[0];
    private volatile long lastKey;
    private int frame,audioSeq;
    private static long now(){return System.nanoTime()/1000000;}
    private static InetSocketAddress address(String s){int i=s.lastIndexOf(':');return new InetSocketAddress(s.substring(0,i),Integer.parseInt(s.substring(i+1)));}
    public HostEngine(ConnectionProfile p,InputListener listener,Runnable keyframe)throws IOException{
        this(p,listener,keyframe,()->true,mbps->{});
    }
    public HostEngine(ConnectionProfile p,InputListener listener,Runnable keyframe,java.util.function.BooleanSupplier controlReady,java.util.function.IntConsumer onBitrateMbps)throws IOException{
        profile=p;input=listener;sync=keyframe;this.controlReady=controlReady;this.onBitrateMbps=onBitrateMbps;
        server=new ServerSocket(p.number("lan_port"));
        DatagramSocket local=null,rv=null;
        try{local=new DatagramSocket(p.number("lan_port"));local.setSendBufferSize(4*1024*1024);
            if(!p.str("vps").isEmpty()){rv=new DatagramSocket();rv.setSoTimeout(5);rv.setSendBufferSize(4*1024*1024);}
        }catch(IOException e){server.close();if(local!=null)local.close();if(rv!=null)rv.close();throw e;}
        lan=local;remote=rv;
    }
    public void start(){worker(this::accept);worker(this::lanLoop);if(remote!=null)worker(this::remoteLoop);}
    private void worker(Runnable r){Thread t=new Thread(r,"vikingo-host");t.setDaemon(true);t.start();}
    private final class Peer {
        Socket tcp; volatile InetSocketAddress endpoint; Long relay; Crypto.State cipher;
        final ReliableChannel reliable=new ReliableChannel();
        volatile boolean accepted,video,audio;volatile long seen=now(); byte[] hello,response;
        void send(byte[] bytes)throws Exception{
            if(endpoint==null)return;
            if(cipher!=null){bytes=cipher.seal(bytes);if(relay!=null)bytes=Crypto.wrap(relay,bytes);}
            DatagramSocket socket=cipher==null?lan:remote;socket.send(new DatagramPacket(bytes,bytes.length,endpoint));
        }
        void control(byte[] bytes)throws Exception{
            if(tcp!=null){tcp.getOutputStream().write(bytes);tcp.getOutputStream().flush();}
            else reliable.enqueue(bytes);
        }
    }
    private void accept(){while(running)try{Socket s=server.accept();s.setTcpNoDelay(true);s.setSoTimeout(5000);
        Peer p=new Peer();p.tcp=s;if(peers.size()>=4){s.close();continue;}peers.add(p);
        worker(()->{try{while(running){control(p,Wire.readControl(s.getInputStream()));if(p.accepted)s.setSoTimeout(0);else break;}}
            catch(Exception ignored){}finally{peers.remove(p);try{s.close();}catch(IOException ignored){}}});
    }catch(IOException e){if(running)e.printStackTrace();}}
    private static String readString(ByteBuffer b){byte[] bytes=new byte[b.getShort()&65535];b.get(bytes);return new String(bytes,java.nio.charset.StandardCharsets.UTF_8);}
    private void control(Peer p,byte[] c)throws Exception{
        ByteBuffer b=Wire.le(c);b.position(5);int tag=c[4]&255;
        if(tag==1){p.accepted=profile.str("token").equals(readString(b));p.control(Wire.control(2,Wire.cat(Wire.le(3).put((byte)(p.accepted?1:0)).putShort((short)lan.getLocalPort()).array(),Wire.string(p.accepted?(controlReady.getAsBoolean()?"ok:android":"ok:android:viewonly"):"Token inválido"))));return;}
        if(!p.accepted)return;
        switch(tag){
            case 5:case 16:if(b.remaining()>=6){int mbps=c[10]&255;onBitrateMbps.accept(Math.max(1,Math.min(16,mbps)));}p.control(Wire.control(17,new byte[]{0}));p.video=true;key();break;
            case 6:p.video=false;break;
            case 7:key();break;
            case 8:p.audio=true;break;
            case 9:p.audio=false;break;
            case 19:if(b.remaining()==1){int action=b.get()&255;if(action>=1&&action<=11)input.onAndroidAction(action);}break;
            case 20:if(c.length<=1029)input.onTextInput(new String(c,5,c.length-5,java.nio.charset.StandardCharsets.UTF_8));break;
            case 10:input.onKey(b.getShort()&65535,b.get()!=0,b.get()!=0);break;
            case 11:input.onClipboard(new String(c,5,c.length-5,java.nio.charset.StandardCharsets.UTF_8));break;
        }
    }
    private synchronized void key(){long t=now();if(t-lastKey>=120){lastKey=t;sync.run();}}
    private void packet(Peer p,byte[] bytes)throws Exception{
        Wire.Header h=new Wire.Header(bytes);p.seen=now();
        if(h.kind==Wire.PING)p.send(Wire.packet(Wire.PONG,0,0,1,h.seq,h.timestamp,new byte[0]));
        else if(h.kind==Wire.PROBE){if(h.flags==2)p.send(Wire.probe(3));else if(h.flags==4)peers.remove(p);else p.send(Wire.probe(0));}
        else if(h.kind==Wire.RELIABLE||h.kind==Wire.ACK){List<byte[]> msgs=new ArrayList<>();for(byte[] a:p.reliable.receive(bytes,msgs))p.send(a);for(byte[] c:msgs)control(p,c);}
        else if(p.accepted&&h.kind==Wire.INPUT&&bytes.length>=27){ByteBuffer b=Wire.le(bytes);b.position(24);int tag=b.get()&255;
            if(tag==3&&b.remaining()==2)input.onMouseBtn(b.get()&255,b.get()!=0);
            else if(tag==1&&b.remaining()==4)input.onMouseAbs(b.getShort()&65535,b.getShort()&65535);
            else if(tag==4&&b.remaining()==4)input.onMouseWheel(b.getShort(),b.getShort());}
    }
    private void lanLoop(){while(running)try{byte[] buf=new byte[2048];DatagramPacket d=new DatagramPacket(buf,buf.length);lan.receive(d);
        InetSocketAddress src=(InetSocketAddress)d.getSocketAddress();
        Peer found=null;for(Peer p:peers)if(p.tcp!=null&&p.accepted&&src.equals(p.endpoint)){found=p;break;}
        if(found==null)for(Peer p:peers)if(p.tcp!=null&&p.accepted&&p.endpoint==null&&src.getAddress().equals(p.tcp.getInetAddress())){p.endpoint=src;found=p;break;}
        if(found!=null)packet(found,Arrays.copyOf(buf,d.getLength()));
    }catch(Exception e){if(running&&!(e instanceof SocketException))e.printStackTrace();}}
    private void sendRaw(byte[] b,InetSocketAddress addr,Long relay)throws IOException{if(relay!=null)b=Crypto.wrap(relay,b);remote.send(new DatagramPacket(b,b.length,addr));}
    public static List<String> localIpv4(){
        List<String> preferred=new ArrayList<>(), other=new ArrayList<>();
        try{
            Enumeration<NetworkInterface> interfaces=NetworkInterface.getNetworkInterfaces();
            while(interfaces.hasMoreElements()){
                NetworkInterface ni=interfaces.nextElement();
                String name=ni.getName().toLowerCase(Locale.ROOT);
                if(!ni.isUp()||ni.isLoopback()||name.matches("^(rmnet|ccmni|tun|ppp|dummy).*"))continue;
                for(InetAddress ip:Collections.list(ni.getInetAddresses())){
                    if(!(ip instanceof Inet4Address)||ip.isLoopbackAddress()||ip.isLinkLocalAddress())continue;
                    List<String> group=name.matches("^(wlan|eth|ap).*")||ip.isSiteLocalAddress()?preferred:other;
                    group.add(ip.getHostAddress());
                }
            }
        }catch(SocketException ignored){}
        preferred.addAll(other);
        return new ArrayList<>(new LinkedHashSet<>(preferred));
    }
    private List<String> localLanAddrs(int port){
        List<String> addresses=localIpv4();
        String configured=profile.str("lan_ip");
        try{
            if(configured.matches("[0-9.]+")){
                InetAddress ip=InetAddress.getByName(configured);
                if(ip instanceof Inet4Address&&!ip.isLoopbackAddress()&&!ip.isAnyLocalAddress()&&!addresses.contains(configured)){
                    addresses.add(Math.min(7,addresses.size()),configured);
                }
            }
        }catch(UnknownHostException ignored){}
        List<String> result=new ArrayList<>();
        for(String ip:addresses){if(result.size()==8)break;result.add(ip+":"+port);}
        return result;
    }
    private void remoteLoop(){
        InetSocketAddress vps=address(profile.str("vps"));Map<Long,Long> matches=new HashMap<>();
        List<Peer> pending=new ArrayList<>();long last=0;int missed=0;boolean registered=false,waiting=false;
        byte[] reg=Wire.cat(Wire.utf("VKRD"),Wire.utf(Json.encode(Json.object("RegisterHost",Json.object("host_id",profile.str("host_id"),"vps_secret",profile.str("vps_secret"),"lan_addrs",localLanAddrs(remote.getLocalPort()))))));
        while(running)try{
            long t=now();if(t-last>=(registered?10000:3000)){if(waiting&&++missed==2)System.err.println("VPS no responde");sendRaw(reg,vps,null);waiting=true;last=t;}
            matches.values().removeIf(v->t-v>10000);pending.removeIf(p->t-p.seen>4000);
            for(Peer p:peers)if(p.cipher!=null){if(t-p.seen>4000){peers.remove(p);continue;}for(byte[] a:p.reliable.poll(t))p.send(a);}
            byte[] buffer=new byte[2048];DatagramPacket d=new DatagramPacket(buffer,buffer.length);remote.receive(d);
            byte[] b=Arrays.copyOf(buffer,d.getLength());InetSocketAddress src=(InetSocketAddress)d.getSocketAddress();
            if(src.equals(vps)&&Wire.magic(b,"VKRD")){
                Map<String,Object> msg=Json.map(Json.parse(new String(b,4,b.length-4,java.nio.charset.StandardCharsets.UTF_8)));
                if(msg.containsKey("RegisterAck")){waiting=false;missed=0;registered=Boolean.TRUE.equals(Json.map(msg.get("RegisterAck")).get("ok"));}
                if(msg.containsKey("MatchReady")){Map<String,Object> m=Json.map(msg.get("MatchReady"));matches.put(((Number)m.get("relay_token")).longValue(),t);List<Object> addresses=new ArrayList<>(Json.list(m.get("peer_lan_addrs")));addresses.add(m.get("peer_public_addr"));for(Object a:addresses)sendRaw(Wire.cat(Wire.utf("VKH1"),new byte[]{0}),address(a.toString()),null);}
                continue;
            }
            Long relay=null;if(Wire.magic(b,"VKR1")){if(!src.equals(vps)||b.length<16)continue;relay=Wire.le(b).getLong(4);b=Arrays.copyOfRange(b,12,b.length);}
            Peer route=null;for(Peer p:peers)if(p.cipher!=null&&src.equals(p.endpoint)&&Objects.equals(relay,p.relay)){route=p;break;}
            if(route!=null){packet(route,route.cipher.open(b));continue;}
            if(matches.isEmpty()||(relay!=null&&!matches.containsKey(relay)))continue;
            if(b.length>=54&&Wire.magic(b,"VKH1")&&b[4]==1){
                if((b[5]==3)!=(relay!=null)||peers.size()>=4)continue;
                for(Peer p:pending)if(src.equals(p.endpoint)&&Objects.equals(relay,p.relay)&&Arrays.equals(p.hello,b)){route=p;break;}
                if(route==null){route=new Peer();route.endpoint=src;route.relay=relay;route.hello=b;
                    Crypto.Keypair kp=new Crypto.Keypair();route.cipher=Crypto.derive(kp,Arrays.copyOfRange(b,6,38),profile.str("token"),kp.nonce,Arrays.copyOfRange(b,38,54),true);
                    route.response=Wire.cat(Wire.utf("VKH1"),new byte[]{2,b[5]},kp.pub,kp.nonce,route.cipher.seal(Wire.probe(1)));if(pending.size()<16)pending.add(route);
                }sendRaw(route.response,src,relay);continue;
            }
            for(Peer p:pending)if(src.equals(p.endpoint)&&Objects.equals(relay,p.relay)){route=p;break;}
            if(route!=null&&Arrays.equals(route.cipher.open(b),Wire.probe(2))){pending.remove(route);route.send(Wire.probe(3));peers.add(route);}
        }catch(SocketTimeoutException ignored){}catch(Exception e){if(running&&!(e instanceof java.security.GeneralSecurityException))e.printStackTrace();}
    }
    public void setCodecConfig(byte[] bytes){config=bytes.clone();}
    public synchronized void sendVideoFrame(byte[] annexB,boolean keyframe){
        if(peers.stream().noneMatch(p->p.video&&p.endpoint!=null))return;
        if(keyframe)annexB=Wire.cat(config,annexB);int count=(annexB.length+1139)/1140;if(count==0||count>65535)return;
        int id=frame++;long timestamp=System.nanoTime()/1000;
        for(Peer p:peers)if(p.video&&p.endpoint!=null)try{for(int i=0;i<count;i++){p.send(Wire.packet(Wire.VIDEO,keyframe?1:0,i,count,id,timestamp,Arrays.copyOfRange(annexB,i*1140,Math.min(annexB.length,(i+1)*1140))));if(count>12&&(i+1)%8==0&&i+1<count)java.util.concurrent.locks.LockSupport.parkNanos(150_000L);}}catch(Exception ignored){}
    }
    public void sendClipboard(String text){
        if(text==null)return;
        byte[] msg=Wire.control(11,Wire.utf(text));
        for(Peer p:peers)if(p.accepted)try{p.control(msg);}catch(Exception ignored){}
    }
    public void sendAudioPcm(byte[] pcm960){
        if(pcm960==null||pcm960.length!=960||peers.stream().noneMatch(p->p.audio&&p.endpoint!=null))return;
        int seq=audioSeq++;long ts=System.nanoTime()/1000;
        byte[] pkt=Wire.packet(Wire.AUDIO,0,0,1,seq,ts,pcm960);
        for(Peer p:peers)if(p.audio&&p.endpoint!=null)try{p.send(pkt);}catch(Exception ignored){}
    }
    @Override public void close(){running=false;try{server.close();}catch(IOException ignored){}lan.close();if(remote!=null)remote.close();for(Peer p:peers)if(p.tcp!=null)try{p.tcp.close();}catch(IOException ignored){}peers.clear();}
}
