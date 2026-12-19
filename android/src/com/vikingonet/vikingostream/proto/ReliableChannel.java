package com.vikingonet.vikingostream.proto;
import java.io.*;
import java.util.*;
public final class ReliableChannel {
    private int next,expected;
    private final Queue<byte[]> waiting=new ArrayDeque<>();
    private final Map<Integer,Pending> send=new LinkedHashMap<>();
    private final Map<Integer,byte[][]> receive=new HashMap<>();
    private static final class Pending { final List<byte[]> packets=new ArrayList<>();long last=-100; }
    public synchronized void enqueue(byte[] msg)throws IOException{if(waiting.size()>=256)throw new IOException("Control backlog");waiting.add(msg);}
    public synchronized List<byte[]> poll(long now){
        while(send.size()<16&&!waiting.isEmpty()){
            byte[] msg=waiting.remove();int count=(msg.length+1139)/1140;Pending p=new Pending();
            for(int i=0;i<count;i++)p.packets.add(Wire.packet(Wire.RELIABLE,0,i,count,next,0,Arrays.copyOfRange(msg,i*1140,Math.min(msg.length,(i+1)*1140))));
            send.put(next++,p);
        }
        List<byte[]> out=new ArrayList<>();for(Pending p:send.values())if(now-p.last>=40){p.last=now;out.addAll(p.packets);}return out;
    }
    public synchronized List<byte[]> receive(byte[] packet,List<byte[]> messages)throws IOException{
        Wire.Header h=new Wire.Header(packet);List<byte[]> acks=new ArrayList<>();
        if(h.kind==Wire.ACK){send.remove(h.seq);return acks;}
        if(h.kind!=Wire.RELIABLE||h.count<1||h.count>58||h.index>=h.count||packet.length>1164)throw new IOException("Invalid reliable fragment");
        int delta=h.seq-expected;if(delta<0){acks.add(Wire.packet(Wire.ACK,0,0,1,h.seq,0,new byte[0]));return acks;}if(delta>=16)return acks;
        byte[][] pieces=receive.get(h.seq);if(pieces==null){pieces=new byte[h.count][];receive.put(h.seq,pieces);}
        if(pieces.length!=h.count)throw new IOException("Invalid fragment count");pieces[h.index]=Arrays.copyOfRange(packet,24,packet.length);
        while((pieces=receive.get(expected))!=null&&!Arrays.asList(pieces).contains(null)){
            messages.add(Wire.readControl(new ByteArrayInputStream(Wire.cat(pieces))));receive.remove(expected);
            acks.add(Wire.packet(Wire.ACK,0,0,1,expected++,0,new byte[0]));
        }return acks;
    }
    public synchronized boolean idle(){return waiting.isEmpty()&&send.isEmpty();}
}
