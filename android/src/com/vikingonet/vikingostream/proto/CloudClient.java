package com.vikingonet.vikingostream.proto;
import java.io.*;
import java.net.*;
import java.util.*;
import java.nio.charset.StandardCharsets;
public final class CloudClient {
    public static final String DEFAULT_URL="https://stream.vikingonet.com";
    private final String base; public String token="";
    public CloudClient(String base){this.base=base;}
    public Map<String,Object> request(String method,String path,Map<String,Object> body)throws IOException{
        HttpURLConnection c=(HttpURLConnection)new URL(base+"/api/v1/"+path).openConnection();
        try{c.setRequestMethod(method);c.setConnectTimeout(5000);c.setReadTimeout(5000);if(!token.isEmpty())c.setRequestProperty("Authorization","Bearer "+token);
            if(body!=null){c.setDoOutput(true);c.setRequestProperty("Content-Type","application/json");try(OutputStream out=c.getOutputStream()){out.write(Wire.utf(Json.encode(body)));}}
            int status=c.getResponseCode();try(InputStream in=status<400?c.getInputStream():c.getErrorStream()){if(in==null)throw new IOException("HTTP "+status);ByteArrayOutputStream out=new ByteArrayOutputStream();byte[] chunk=new byte[4096];int n;while((n=in.read(chunk))!=-1){out.write(chunk,0,n);if(out.size()>1024*1024)throw new IOException("Respuesta demasiado grande");}Map<String,Object> result=Json.map(Json.parse(new String(out.toByteArray(),StandardCharsets.UTF_8)));if(status>=400)throw new IOException(Json.str(result,"error"));return result;}
        }finally{c.disconnect();}
    }
}
