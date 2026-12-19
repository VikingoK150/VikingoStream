package com.vikingonet.vikingostream.proto;
import java.util.*;
import java.nio.charset.StandardCharsets;
public final class ConnectionProfile {
    public final Map<String,Object> data=Json.object("name","Mi PC","lan_ip","192.168.0.150","lan_port",38800,"vps","","host_id","","vps_secret","","token","vikingo-lan","resolution","1080p","codec","h264","fps",60,"bitrate",35,"vsync",true,"audio",true,"input",true,"gamepad",true,"clipboard",true,"immersion",false,"adaptive",false,"min_bitrate",20,"mic",false,"mic_device","");
    public ConnectionProfile(){}
    public ConnectionProfile(Map<String,Object> input){for(String key:data.keySet())if(input.containsKey(key))data.put(key,input.get(key));validate();}
    public String str(String k){return Json.str(data,k);}
    public int number(String k){return ((Number)data.get(k)).intValue();}
    public boolean flag(String k){return Boolean.TRUE.equals(data.get(k));}
    public void validate(){
        for(String k:new String[]{"name","lan_ip","host_id","vps"})data.put(k,str(k).trim());
        if(str("name").isEmpty()||str("name").length()>128||str("token").isEmpty()||str("token").length()>512||str("vps_secret").length()>512||str("host_id").length()>128||number("lan_port")<1||number("lan_port")>65535||!(number("fps")==30||number("fps")==60||number("fps")==120)||number("bitrate")<1||number("bitrate")>255||!Arrays.asList("1080p","720p").contains(str("resolution"))||!Arrays.asList("h264","hevc").contains(str("codec")))throw new IllegalArgumentException("Perfil inválido");
        if(flag("adaptive")&&(number("min_bitrate")<1||number("min_bitrate")>number("bitrate")))throw new IllegalArgumentException("Bitrate mínimo inválido");
        if(str("vps").isEmpty()){
            validateIpv4(str("lan_ip"));
        }else{
            if(str("host_id").isEmpty())throw new IllegalArgumentException("ID de Host requerido");
            String target=str("vps").replaceFirst("(?i)^(udp|https?)://","").trim();
            String[] fields=target.split(":",-1);
            if(fields.length>2)throw new IllegalArgumentException("Dirección VPS inválida");
            String host=fields[0].trim();int port=fields.length==2?Integer.parseInt(fields[1].trim()):38810;
            if(host.isEmpty()||host.length()>253||port<1||port>65535)throw new IllegalArgumentException("Dirección VPS inválida");
            for(String label:host.split("\\.",-1))if(!label.matches("[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?"))throw new IllegalArgumentException("Dirección VPS inválida");
            if(host.matches("[0-9.]+"))validateIpv4(host);
            data.put("vps",host+":"+port);
        }
    }
    private static void validateIpv4(String ip){
        String[] parts=ip.split("\\.",-1);
        if(parts.length!=4)throw new IllegalArgumentException("IP LAN inválida");
        for(String part:parts)if(!part.matches("0|[1-9][0-9]{0,2}")||Integer.parseInt(part)>255)throw new IllegalArgumentException("IP LAN inválida");
    }
    public static ConnectionProfile parse(String text){text=text.trim();if(text.startsWith("vikingo://v1/"))text=new String(Base64.getUrlDecoder().decode(text.substring(13)),StandardCharsets.UTF_8);if(text.length()>32768)throw new IllegalArgumentException("Perfil demasiado grande");return new ConnectionProfile(Json.map(Json.parse(text)));}
    public String json(){validate();return Json.encode(data);}
    public String link(){return "vikingo://v1/"+Base64.getUrlEncoder().withoutPadding().encodeToString(Wire.utf(json()));}
}
