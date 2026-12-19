package com.vikingonet.vikingostream.proto;

import java.math.BigInteger;
import java.security.*;
import java.util.*;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

public final class Crypto {
    private static final BigInteger P=BigInteger.ONE.shiftLeft(255).subtract(BigInteger.valueOf(19));
    private static final BigInteger A24=BigInteger.valueOf(121665);
    private static BigInteger integer(byte[] bytes){byte[] rev=bytes.clone();for(int i=0;i<rev.length/2;i++){byte b=rev[i];rev[i]=rev[rev.length-1-i];rev[rev.length-1-i]=b;}return new BigInteger(1,rev);}
    private static byte[] little(BigInteger n,int size){byte[] a=n.toByteArray(),out=new byte[size];for(int i=0;i<size&&i<a.length;i++)out[i]=a[a.length-1-i];return out;}
    private static BigInteger mod(BigInteger x){return x.mod(P);}
    public static byte[] x25519(byte[] secret,byte[] peer){
        byte[] k=secret.clone(),u=peer.clone();k[0]&=248;k[31]&=127;k[31]|=64;u[31]&=127;
        BigInteger x1=integer(u),x2=BigInteger.ONE,z2=BigInteger.ZERO,x3=x1,z3=BigInteger.ONE;int swap=0;
        for(int t=254;t>=0;t--){int bit=(k[t/8]>>(t%8))&1;swap^=bit;if(swap!=0){BigInteger tmp=x2;x2=x3;x3=tmp;tmp=z2;z2=z3;z3=tmp;}swap=bit;
            BigInteger a=mod(x2.add(z2)),aa=mod(a.multiply(a)),b=mod(x2.subtract(z2)),bb=mod(b.multiply(b)),e=mod(aa.subtract(bb)),c=mod(x3.add(z3)),d=mod(x3.subtract(z3)),da=mod(d.multiply(a)),cb=mod(c.multiply(b));
            x3=mod(da.add(cb).pow(2));z3=mod(x1.multiply(da.subtract(cb).pow(2)));x2=mod(aa.multiply(bb));z2=mod(e.multiply(aa.add(A24.multiply(e))));
        }
        if(swap!=0){x2=x3;z2=z3;}return little(mod(x2.multiply(z2.modPow(P.subtract(BigInteger.valueOf(2)),P))),32);
    }
    public static final class Keypair {
        public final byte[] secret=new byte[32],pub,nonce=new byte[16];
        public Keypair(){SecureRandom r=new SecureRandom();r.nextBytes(secret);r.nextBytes(nonce);byte[] base=new byte[32];base[0]=9;pub=x25519(secret,base);}
        public byte[] hello(int mode){return Wire.cat(Wire.utf("VKH1"),new byte[]{1,(byte)mode},pub,nonce,Wire.utf("vikingo-client"));}
    }
    private static byte[] hmac(byte[] key,byte[] data)throws GeneralSecurityException{Mac m=Mac.getInstance("HmacSHA256");m.init(new SecretKeySpec(key,"HmacSHA256"));return m.doFinal(data);}
    public static State derive(Keypair key,byte[] peer,String token,byte[] hn,byte[] cn,boolean host)throws GeneralSecurityException{
        byte[] shared=x25519(key.secret,peer);if(MessageDigest.isEqual(shared,new byte[32]))throw new GeneralSecurityException("Invalid X25519 key");
        byte[] salt=MessageDigest.getInstance("SHA-256").digest(Wire.cat(Wire.utf("vikingo-e2e-v1"),Wire.utf(token),hn,cn)),prk=hmac(salt,shared);
        byte[] info=Wire.utf("vikingo-session-keys-v1"),a=hmac(prk,Wire.cat(info,new byte[]{1})),b=hmac(prk,Wire.cat(a,info,new byte[]{2})),c=hmac(prk,Wire.cat(b,info,new byte[]{3}));
        return new State(host?a:b,host?b:a,Arrays.copyOf(c,8),host?0:1);
    }
    private static void quarter(int[] x,int a,int b,int c,int d){x[a]+=x[b];x[d]=Integer.rotateLeft(x[d]^x[a],16);x[c]+=x[d];x[b]=Integer.rotateLeft(x[b]^x[c],12);x[a]+=x[b];x[d]=Integer.rotateLeft(x[d]^x[a],8);x[c]+=x[d];x[b]=Integer.rotateLeft(x[b]^x[c],7);}
    private static byte[] block(byte[] key,byte[] nonce,int counter){
        int[] initial=new int[16];Wire.le(Wire.utf("expand 32-byte k")).asIntBuffer().get(initial,0,4);Wire.le(key).asIntBuffer().get(initial,4,8);initial[12]=counter;Wire.le(nonce).asIntBuffer().get(initial,13,3);int[] x=initial.clone();
        for(int i=0;i<10;i++){quarter(x,0,4,8,12);quarter(x,1,5,9,13);quarter(x,2,6,10,14);quarter(x,3,7,11,15);quarter(x,0,5,10,15);quarter(x,1,6,11,12);quarter(x,2,7,8,13);quarter(x,3,4,9,14);}
        java.nio.ByteBuffer b=Wire.le(64);for(int i=0;i<16;i++)b.putInt(x[i]+initial[i]);return b.array();
    }
    private static byte[] xor(byte[] key,byte[] nonce,byte[] data){byte[] out=new byte[data.length];for(int i=0;i<data.length;i+=64){byte[] b=block(key,nonce,1+i/64);for(int j=0;j<64&&i+j<data.length;j++)out[i+j]=(byte)(data[i+j]^b[j]);}return out;}
    private static byte[] pad(byte[] data){return Arrays.copyOf(data,(data.length+15)&~15);}
    private static final BigInteger POLY=BigInteger.ONE.shiftLeft(130).subtract(BigInteger.valueOf(5));
    private static byte[] tag(byte[] key,byte[] nonce,byte[] aad,byte[] encrypted){
        byte[] one=block(key,nonce,0),r=Arrays.copyOf(one,16);r[3]&=15;r[7]&=15;r[11]&=15;r[15]&=15;r[4]&=252;r[8]&=252;r[12]&=252;
        byte[] data=Wire.cat(pad(aad),pad(encrypted),Wire.le(16).putLong(aad.length).putLong(encrypted.length).array());BigInteger multiplier=integer(r),acc=BigInteger.ZERO;
        for(int i=0;i<data.length;i+=16){byte[] n=Arrays.copyOfRange(data,i,i+16);acc=acc.add(integer(n).setBit(128)).multiply(multiplier).mod(POLY);}
        return little(acc.add(integer(Arrays.copyOfRange(one,16,32))),16);
    }
    public static final class State{
        private final byte[] tx,rx,id;private final int direction;private long next,highest,window;private boolean seen;
        State(byte[] tx,byte[] rx,byte[] id,int direction){this.tx=tx;this.rx=rx;this.id=id;this.direction=direction;}
        public synchronized byte[] seal(byte[] plain)throws GeneralSecurityException{
            if(next<0)throw new GeneralSecurityException("Counter exhausted");long n=next++|((long)direction<<63);byte[] aad=Wire.cat(Wire.utf("VKE1"),id,Wire.le(8).putLong(n).array()),nonce=Wire.le(12).putInt(direction).putLong(n).array(),encrypted=xor(tx,nonce,plain);
            return Wire.cat(aad,encrypted,tag(tx,nonce,aad,encrypted));
        }
        public synchronized byte[] open(byte[] packet)throws GeneralSecurityException{
            if(packet.length<36||!Wire.magic(packet,"VKE1")||!MessageDigest.isEqual(id,Arrays.copyOfRange(packet,4,12)))throw invalid();
            long n=Wire.le(packet).getLong(12);if((n>>>63)!=1-direction)throw invalid();long counter=n&Long.MAX_VALUE;
            if(seen&&counter<=highest&&(highest-counter>=64||(window&(1L<<(highest-counter)))!=0))throw invalid();
            byte[] aad=Arrays.copyOf(packet,20),encrypted=Arrays.copyOfRange(packet,20,packet.length-16),nonce=Wire.le(12).putInt(1-direction).putLong(n).array();
            if(!MessageDigest.isEqual(tag(rx,nonce,aad,encrypted),Arrays.copyOfRange(packet,packet.length-16,packet.length)))throw invalid();
            if(!seen){seen=true;highest=counter;window=1;}else if(counter>highest){window=counter-highest>=64?1:(window<<(counter-highest))|1;highest=counter;}else window|=1L<<(highest-counter);
            return xor(rx,nonce,encrypted);
        }
        private GeneralSecurityException invalid(){return new GeneralSecurityException("E2E authentication failed");}
    }
    public static byte[] wrap(long token,byte[] packet){return Wire.cat(Wire.utf("VKR1"),Wire.le(8).putLong(token).array(),packet);}
}
