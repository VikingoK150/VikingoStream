import com.vikingonet.vikingostream.proto.*;
import java.nio.file.*;
import java.net.*;
import java.util.concurrent.*;
import java.util.*;
import java.util.concurrent.atomic.*;
public class ReverseInterop {
    public static void main(String[] args)throws Exception{
        byte[] stream=Files.readAllBytes(Path.of(args[0]));
        List<byte[]> frames=new ArrayList<>();List<Boolean> keys=new ArrayList<>();
        int start=-1;boolean key=false;
        for(int i=0;i+4<stream.length;i++){
            int n=stream[i]==0&&stream[i+1]==0&&stream[i+2]==1?3:stream[i]==0&&stream[i+1]==0&&stream[i+2]==0&&stream[i+3]==1?4:0;
            if(n==0)continue;int type=stream[i+n]&31;
            if(type==9){if(start>=0){frames.add(Arrays.copyOfRange(stream,start,i));keys.add(key);}start=i;key=false;}
            if(type==5)key=true;i+=n-1;
        }
        if(start>=0){frames.add(Arrays.copyOfRange(stream,start,stream.length));keys.add(key);}
        if(frames.size()<60)throw new AssertionError("Missing H264 frames");
        AtomicBoolean request=new AtomicBoolean(true);
        CountDownLatch inputs=new CountDownLatch(15);
        Set<Integer> actions=ConcurrentHashMap.newKeySet();
        ConnectionProfile p=new ConnectionProfile(Json.object("lan_ip","127.0.0.1","lan_port",39801,"token","android-test-token","host_id","android-reverse","vps","127.0.0.1:39810","vps_secret","android-test-secret"));
        try(HostEngine host=new HostEngine(p,new HostEngine.InputListener(){
            public void onMouseAbs(int x,int y){System.out.println("MouseAbs "+x+" "+y);if(x==12345&&y==23456)inputs.countDown();}
            public void onMouseBtn(int b,boolean d){System.out.println("MouseBtn "+b+" "+d);if(b==0&&d)inputs.countDown();}
            public void onMouseWheel(int x,int y){System.out.println("MouseWheel "+x+" "+y);}
            public void onKey(int s,boolean e,boolean d){System.out.println("KeyEvent "+s+" "+d);if(s==30&&d)inputs.countDown();}
            public void onAndroidAction(int action){System.out.println("AndroidAction "+action);if(actions.add(action))inputs.countDown();}
            public void onClipboard(String s){System.out.println("ClipboardText");}
            public void onTextInput(String text){System.out.println("TextInput "+text);if("hola ñáé @/:".equals(text))inputs.countDown();}
        },()->request.set(true))){
            host.start();
            try(Socket tcp=new Socket("127.0.0.1",39801); DatagramSocket udp=new DatagramSocket()){
                tcp.setSoTimeout(2000);tcp.getOutputStream().write(Wire.handshake("android-test-token","Input fixture"));
                byte[] ack=Wire.readControl(tcp.getInputStream());
                Interop.check(ack[5]==1&&new String(ack,10,ack.length-10,java.nio.charset.StandardCharsets.UTF_8).equals("ok:android"),"Host authentication and Android marker");
                for(int action=1;action<=11;action++)tcp.getOutputStream().write(Wire.androidAction(action));
                tcp.getOutputStream().write(Wire.control(20,Wire.utf("hola ñáé @/:")));
                tcp.getOutputStream().write(Wire.audio());
                InetSocketAddress dst=new InetSocketAddress("127.0.0.1",39801);
                byte[][] events={Wire.mouse(1,12345,23456),Wire.button(0,true)};
                for(byte[] event:events){byte[] packet=Wire.packet(Wire.INPUT,0,0,1,0,0,event);udp.send(new DatagramPacket(packet,packet.length,dst));}
                tcp.getOutputStream().write(Wire.key(30,false,true));
                Interop.check(inputs.await(2,TimeUnit.SECONDS),"Host input callbacks");
            }
            System.out.println("JAVA_HOST_READY");long next=System.nanoTime();int i=0;
            while(true){if(request.getAndSet(false)){i=0;while(!keys.get(i))i++;}
                host.sendVideoFrame(frames.get(i),keys.get(i));host.sendAudioPcm(new byte[960]);i=(i+1)%frames.size();next+=16666667;long wait=next-System.nanoTime();if(wait>0)java.util.concurrent.locks.LockSupport.parkNanos(wait);else next=System.nanoTime();}
        }
    }
}

