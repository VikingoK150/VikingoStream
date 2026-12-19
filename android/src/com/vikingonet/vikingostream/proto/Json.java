package com.vikingonet.vikingostream.proto;
import java.util.*;
public final class Json {
    public static Map<String,Object> object(Object... values){Map<String,Object> m=new LinkedHashMap<>();for(int i=0;i<values.length;i+=2)m.put((String)values[i],values[i+1]);return m;}
    @SuppressWarnings("unchecked") public static Map<String,Object> map(Object v){return (Map<String,Object>)v;}
    @SuppressWarnings("unchecked") public static List<Object> list(Object v){return (List<Object>)v;}
    public static String str(Map<String,Object> m,String k){return String.valueOf(m.get(k));}
    public static String encode(Object v){
        if(v==null)return "null";if(v instanceof Boolean||v instanceof Number)return v.toString();
        if(v instanceof Map){StringJoiner j=new StringJoiner(",","{","}");for(Map.Entry<?,?> e:((Map<?,?>)v).entrySet())j.add(encode(e.getKey())+":"+encode(e.getValue()));return j.toString();}
        if(v instanceof Iterable){StringJoiner j=new StringJoiner(",","[","]");for(Object e:(Iterable<?>)v)j.add(encode(e));return j.toString();}
        StringBuilder b=new StringBuilder("\"");for(char c:v.toString().toCharArray()){if(c=='"'||c=='\\')b.append('\\').append(c);else if(c<32)b.append(String.format("\\u%04x",(int)c));else b.append(c);}return b.append('"').toString();
    }
    public static Object parse(String s){Parser p=new Parser(s);Object value=p.value();p.ws();if(p.i!=s.length())throw new IllegalArgumentException("Invalid JSON");return value;}
    private static final class Parser{
        final String s;int i;Parser(String s){this.s=s;}
        void ws(){while(i<s.length()&&Character.isWhitespace(s.charAt(i)))i++;}
        boolean take(char c){ws();if(i<s.length()&&s.charAt(i)==c){i++;return true;}return false;}
        void require(char c){if(!take(c))throw new IllegalArgumentException("Invalid JSON");}
        String string(){require('"');StringBuilder b=new StringBuilder();while(i<s.length()){char c=s.charAt(i++);if(c=='"')return b.toString();if(c=='\\'){c=s.charAt(i++);switch(c){case 'u':c=(char)Integer.parseInt(s.substring(i,i+4),16);i+=4;break;case 'n':c='\n';break;case 'r':c='\r';break;case 't':c='\t';break;case 'b':c='\b';break;case 'f':c='\f';break;}}b.append(c);}throw new IllegalArgumentException("Invalid JSON string");}
        Object value(){ws();char c=s.charAt(i);if(c=='"')return string();if(take('{')){Map<String,Object> m=object();if(!take('}')){do{String k=string();require(':');m.put(k,value());}while(take(','));require('}');}return m;}if(take('[')){List<Object> a=new ArrayList<>();if(!take(']')){do{a.add(value());}while(take(','));require(']');}return a;}
            for(String literal:new String[]{"true","false","null"})if(s.startsWith(literal,i)){i+=literal.length();return literal.equals("null")?null:Boolean.valueOf(literal);}
            int start=i;while(i<s.length()&&"-+0123456789.eE".indexOf(s.charAt(i))>=0)i++;return new java.math.BigDecimal(s.substring(start,i));
        }
    }
}
