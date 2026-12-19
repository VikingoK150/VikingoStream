import com.vikingonet.vikingostream.proto.*;
import java.util.*;
import java.util.concurrent.*;
import java.security.*;
public class Interop {
    static void check(boolean b,String msg){if(!b)throw new AssertionError(msg);}
    static byte[] hex(String s){byte[] b=new byte[s.length()/2];for(int i=0;i<b.length;i++)b[i]=(byte)Integer.parseInt(s.substring(i*2,i*2+2),16);return b;}
    public static void main(String[] args)throws Exception{
        byte[] base=new byte[32];base[0]=9;
        check(Arrays.equals(Crypto.x25519(hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a"),base),hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a")),"RFC7748");
        Crypto.Keypair host=new Crypto.Keypair(),client=new Crypto.Keypair();Crypto.State h=Crypto.derive(host,client.pub,"test",host.nonce,client.nonce,true),c=Crypto.derive(client,host.pub,"test",host.nonce,client.nonce,false);byte[] sealed=c.seal(Wire.probe(2));check(Arrays.equals(h.open(sealed),Wire.probe(2)),"E2E");try{h.open(sealed);throw new AssertionError("Replay accepted");}catch(GeneralSecurityException expected){}
        Wire.Header header=new Wire.Header(Wire.packet(Wire.VIDEO,1,0,1,42,17,new byte[]{0,0,1,0x65}));check(header.seq==42&&header.timestamp==17,"UDP");
        FrameReassembler f=new FrameReassembler();check(f.push(Wire.packet(4,1,0,1,42,17,new byte[]{0,0,1,0x65})).get(0).key,"Frame");check(FrameReassembler.isKeyframe(new byte[]{0,0,1,0x26,1},1),"HEVC");
        ConnectionProfile p=new ConnectionProfile(Json.object("name","Prueba Java","host_id","android-test","vps","127.0.0.1:39810","vps_secret","android-test-secret","token","android-test-token","bitrate",18));check(ConnectionProfile.parse(p.link()).json().equals(p.json()),"Profile");
        ReliableChannel a=new ReliableChannel(),b=new ReliableChannel();byte[] control=Wire.control(11,new byte[65536]);a.enqueue(control);List<byte[]> packets=a.poll(0),messages=new ArrayList<>();for(int i=1;i<packets.size();i++)b.receive(packets.get(i),messages);for(byte[] packet:a.poll(41))for(byte[] ack:b.receive(packet,messages))a.receive(ack,new ArrayList<>());check(messages.size()==1&&Arrays.equals(messages.get(0),control)&&a.idle(),"Reliable");
        System.out.println("PROTO: RFC7748 X25519, HKDF/ChaCha authenticated + replay rejected, UDP, ControlReliable fragmentation/retry, H264/HEVC, Profile PASS");
        if (Arrays.asList(args).contains("--protocol-only")) return;
        CloudClient cloud=new CloudClient("http://127.0.0.1:39820");
        String email="android-"+System.currentTimeMillis()+"@example.org";
        cloud.token=Json.str(cloud.request("POST","auth/register",Json.object("email",email,"password","android-test-password","display_name","Android Test")),"token");
        cloud.request("PUT","hosts",p.data);String code=Json.str(cloud.request("POST","hosts/android-test/codes",Json.object("kind","permanent")),"code");CloudClient guest=new CloudClient("http://127.0.0.1:39820");Map<String,Object> join=guest.request("POST","codes/join",Json.object("code",code,"requester_name","Java Test"));String id=Json.str(join,"request_id"),poll="requests/"+id+"?poll_secret="+Json.str(join,"poll_secret");check(Json.str(guest.request("GET",poll,null),"status").equals("pending"),"Pending");cloud.request("POST","requests/"+id+"/decision",Json.object("approved",true));Map<String,Object> approved=guest.request("GET",poll,null);check(Json.str(approved,"status").equals("approved")&&new ConnectionProfile(Json.map(approved.get("profile"))).json().equals(p.json()),"Approved Profile");
        System.out.println("CLOUD: register -> PUT host -> generate code -> join -> pending -> approved -> profile PASS");
        java.util.concurrent.atomic.AtomicReference<Exception> failure=new java.util.concurrent.atomic.AtomicReference<>();
        Session session=new Session(p,new Session.Listener(){public void frame(FrameReassembler.Frame x){}public void audio(byte[] x){}public void codec(int x){System.out.println("codec="+x);}public void error(Exception e){failure.set(e);}public void metrics(String x){System.out.println(x);}});
        Thread worker=new Thread(()->{try{session.run("relay",0);}catch(Exception e){failure.set(e);session.close();}});worker.start();
        long deadline=System.currentTimeMillis()+10000;while(session.receivedFrames==0&&failure.get()==null&&System.currentTimeMillis()<deadline)Thread.sleep(20);
        check(session.receivedFrames>0,"Stream did not start: "+failure.get());long start=System.currentTimeMillis();while(System.currentTimeMillis()-start<4000){session.input(Wire.gamepad(0,0,0,0,0,0,0));Thread.sleep(8);}
        session.stop();worker.join(5000);session.close();if(failure.get()!=null)throw failure.get();
        double loss=100.0*session.droppedFrames/Math.max(1,session.receivedFrames+session.droppedFrames);
        System.out.printf(Locale.US,"RELAY E2E: transport=%s frames_received=%d keyframes=%d dropped=%d loss_pct=%.2f%% audio_packets=%d gamepad=sent closed=%s%n",session.transport,session.receivedFrames,session.keyframes,session.droppedFrames,loss,session.audioPackets,!worker.isAlive());
        check(session.receivedFrames>150&&session.keyframes>=1&&loss==0&&session.audioPackets>100&&!worker.isAlive(),"Streaming exit criteria");
    }
}
