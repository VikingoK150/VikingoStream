package com.vikingonet.vikingostream.proto;
import java.util.*;
import java.io.*;
public final class FrameReassembler {
    public static final class Frame {public final int id;public final byte[] data;public final boolean key;Frame(int id,byte[] data,boolean key){this.id=id;this.data=data;this.key=key;}}
    private static final class Pending{final Wire.Header h;final byte[][] chunks;int received;Pending(Wire.Header h){this.h=h;chunks=new byte[h.count][];}}
    private final Map<Integer,Pending> pending=new HashMap<>();private Integer next;
    public long completed,dropped,chunksLost;
    private void emit(Pending p,List<Frame> out){completed++;out.add(new Frame(p.h.seq,Wire.cat(p.chunks),(p.h.flags&1)!=0));}
    public List<Frame> push(byte[] packet){
        List<Frame> out=new ArrayList<>();Wire.Header h;try{h=new Wire.Header(packet);}catch(IOException e){return out;}
        if(h.kind!=Wire.VIDEO||h.count==0||h.index>=h.count||packet.length>1164)return out;
        if(next==null)next=h.seq;int distance=h.seq-next;if(distance<0)return out;
        if(distance>=2){int retire=distance-1,known=0;List<Pending> old=new ArrayList<>(pending.values());old.sort(Comparator.comparingInt(p->p.h.seq-next));
            for(Pending p:old)if(p.h.seq-next<retire){known++;pending.remove(p.h.seq);if(p.received==p.chunks.length)emit(p,out);else{dropped++;chunksLost+=p.chunks.length-p.received;}}
            dropped+=retire-known;next+=retire;
        }
        Pending p=pending.get(h.seq);if(p==null){p=new Pending(h);pending.put(h.seq,p);}
        if(p.h.count==h.count&&p.h.flags==h.flags&&p.h.timestamp==h.timestamp&&p.chunks[h.index]==null){p.chunks[h.index]=Arrays.copyOfRange(packet,24,packet.length);p.received++;}
        while((p=pending.get(next))!=null&&p.received==p.chunks.length){pending.remove(next);emit(p,out);next++;}return out;
    }
    public static boolean isKeyframe(byte[] data,int codec){for(int i=0;i+3<data.length;i++)if(data[i]==0&&data[i+1]==0&&data[i+2]==1){int type=codec==1?(data[i+3]>>1)&63:data[i+3]&31;if(codec==1?(type==19||type==20||type==21||type==32||type==33||type==34):(type==5||type==7))return true;}return false;}
}
