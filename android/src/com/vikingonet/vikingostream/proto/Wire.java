package com.vikingonet.vikingostream.proto;
import java.io.*;
import java.nio.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

public final class Wire {
    public static final int PING=1,PONG=2,LOAD=3,VIDEO=4,AUDIO=5,INPUT=6,MIC=7,RUMBLE=8,RELIABLE=9,ACK=10,PROBE=11;
    public static ByteBuffer le(int size){return ByteBuffer.allocate(size).order(ByteOrder.LITTLE_ENDIAN);}
    public static ByteBuffer le(byte[] data){return ByteBuffer.wrap(data).order(ByteOrder.LITTLE_ENDIAN);}
    public static byte[] utf(String s){return s.getBytes(StandardCharsets.UTF_8);}
    public static byte[] cat(byte[]... arrays){ByteArrayOutputStream out=new ByteArrayOutputStream();for(byte[] a:arrays)out.write(a,0,a.length);return out.toByteArray();}
    public static boolean magic(byte[] p,String s){return p.length>=4 && Arrays.equals(Arrays.copyOf(p,4),utf(s));}
    public static byte[] packet(int kind,int flags,int index,int count,int seq,long time,byte[] payload){
        return le(24+payload.length).put(utf("VKU1")).put((byte)kind).put((byte)flags).putShort((short)index).putShort((short)count).putShort((short)0).putInt(seq).putLong(time).put(payload).array();
    }
    public static final class Header {
        public final int kind,flags,index,count,seq; public final long timestamp;
        public Header(byte[] data)throws IOException{
            if(data.length<24||!magic(data,"VKU1"))throw new IOException("Invalid UDP header");
            ByteBuffer b=le(data);b.position(4);kind=b.get()&255;flags=b.get()&255;index=b.getShort()&65535;count=b.getShort()&65535;b.getShort();seq=b.getInt();timestamp=b.getLong();
            if(kind<1||kind>11)throw new IOException("Invalid UDP kind");
        }
    }
    public static byte[] probe(int flags){return packet(PROBE,flags,0,1,0,0,new byte[0]);}
    public static byte[] control(int tag,byte[] payload){return le(payload.length+5).putInt(payload.length+1).put((byte)tag).put(payload).array();}
    public static byte[] androidAction(int action){return control(19,new byte[]{(byte)action});}
    public static byte[] control(int tag){return control(tag,new byte[0]);}
    public static byte[] string(String s){byte[] a=utf(s);if(a.length>65535)throw new IllegalArgumentException("String too long");return le(a.length+2).putShort((short)a.length).put(a).array();}
    public static byte[] handshake(String token,String name){return control(1,cat(string(token),string(name)));}
    public static byte[] startVideo(int width,int height,int fps,int bitrate){
        return control(5,le(6).putShort((short)width).putShort((short)height).put((byte)fps).put((byte)bitrate).array());
    }
    public static byte[] video(int width,int height,int fps,int bitrate,int codec){return control(16,le(7).putShort((short)width).putShort((short)height).put((byte)fps).put((byte)bitrate).put((byte)codec).array());}
    public static byte[] switchMonitor(int index){return control(21,new byte[]{(byte)index});}
    public static byte[] audio(){return control(8,le(8).putInt(48000).putShort((short)2).putShort((short)5).array());}
    public static byte[] key(int scancode,boolean ext,boolean down){return control(10,le(4).putShort((short)scancode).put((byte)(ext?1:0)).put((byte)(down?1:0)).array());}
    public static byte[] readControl(InputStream in)throws IOException{
        byte[] prefix=read(in,4);int size=le(prefix).getInt();if(size<1||size>65537)throw new IOException("Invalid control length");return cat(prefix,read(in,size));
    }
    static byte[] read(InputStream in,int n)throws IOException{byte[] a=new byte[n];new DataInputStream(in).readFully(a);return a;}
    public static byte[] gamepad(int buttons,int lt,int rt,int lx,int ly,int rx,int ry){return le(13).put((byte)5).putShort((short)buttons).put((byte)lt).put((byte)rt).putShort((short)lx).putShort((short)ly).putShort((short)rx).putShort((short)ry).array();}
    public static byte[] mouse(int tag,int x,int y){return le(5).put((byte)tag).putShort((short)x).putShort((short)y).array();}
    public static byte[] button(int button,boolean down){return new byte[]{3,(byte)button,(byte)(down?1:0)};}
}
