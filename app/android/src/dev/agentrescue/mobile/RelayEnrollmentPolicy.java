package dev.agentrescue.mobile;

import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.CharBuffer;
import java.nio.charset.CharsetDecoder;
import java.nio.charset.CoderResult;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/** Host-testable bounds and exact, main-thread-only ownership. No network, file writes
 * or credential persistence. Rust validates the complete strict enrollment schema. */
final class RelayEnrollmentPolicy {
    static final int MAX_METADATA_BYTES=36*1024;
    private static final int FIRST=11000,LAST=11999;
    static final class Ticket {
        final long owner,request;
        final int androidRequest;
        private boolean reading,discarded,pickerPaused;
        private Ticket(long owner,long request,int androidRequest){
            this.owner=owner;this.request=request;this.androidRequest=androidRequest;
        }
        boolean discarded(){return discarded;}
    }
    static final class FieldTicket {
        final long owner,request;
        final int size;
        private FieldTicket(long owner,long request,int size){this.owner=owner;this.request=request;this.size=size;}
    }
    private Ticket active;
    private FieldTicket field;
    private long latestRequest;
    private int next=FIRST;
    static boolean isPickerRequest(int request){return request>=FIRST&&request<=LAST;}
    boolean busy(){return active!=null;}
    boolean pending(){return active!=null&&!active.discarded;}
    FieldTicket mountField(long owner,long request,int size){
        if(owner<=0||request<=latestRequest||active!=null||field!=null||(size!=32&&size!=64))return null;
        latestRequest=request;field=new FieldTicket(owner,request,size);return field;
    }
    boolean consumeField(FieldTicket ticket,long owner){
        if(ticket==null||ticket!=field||ticket.owner!=owner||owner<=0)return false;
        field=null;return true;
    }
    void discardField(){field=null;}
    int nextRequest(){return next;}
    void restoreNextRequest(int restored){if(restored>=FIRST&&restored<=LAST+1)next=Math.max(next,restored);}
    Ticket begin(long owner,long request){
        if(owner<=0||request<=latestRequest||active!=null||field!=null||next>LAST)return null;
        latestRequest=request;
        active=new Ticket(owner,request,next++);
        return active;
    }
    boolean expectedPickerPause(){
        if(active==null||active.reading||active.discarded||active.pickerPaused)return false;
        active.pickerPaused=true;return true;
    }
    Ticket claim(long owner,int request){
        if(active==null||owner!=active.owner||request!=active.androidRequest||active.reading)return null;
        active.reading=true;return active;
    }
    boolean complete(Ticket ticket,long owner){
        if(ticket==null||ticket!=active)return false;
        active=null;
        return !ticket.discarded&&owner>0&&owner==ticket.owner;
    }
    boolean discard(){
        if(active==null||active.discarded)return false;
        active.discarded=true;return true;
    }
    /** A picker has no running worker on destruction; a reading ticket does. */
    Ticket destroy(){
        discard();discardField();
        Ticket releasable=active!=null&&!active.reading?active:null;
        active=null;return releasable;
    }

    static byte[] readMetadata(InputStream source) throws IOException {
        if(source==null)throw new IOException("Metadata unavailable");
        byte[] buffer=new byte[MAX_METADATA_BYTES+1];
        try{
            int length=0;
            while(length<buffer.length){
                int read=source.read(buffer,length,buffer.length-length);
                if(read==-1)break;
                if(read<=0||read>buffer.length-length)throw new IOException("Invalid metadata stream");
                length+=read;
            }
            if(length==0||length>MAX_METADATA_BYTES)throw new IOException("Invalid metadata size");
            int first=0;
            while(first<length&&(buffer[first]==' '||buffer[first]=='\r'||buffer[first]=='\n'||buffer[first]=='\t'))first++;
            if(first==length||buffer[first]!='{')throw new IOException("Invalid metadata encoding");
            for(int i=0;i<length;i++)if(buffer[i]==0)throw new IOException("Invalid metadata encoding");
            CharBuffer decoded=CharBuffer.allocate(length);
            try{
                CharsetDecoder decoder=StandardCharsets.UTF_8.newDecoder().onMalformedInput(CodingErrorAction.REPORT)
                        .onUnmappableCharacter(CodingErrorAction.REPORT);
                CoderResult result=decoder.decode(ByteBuffer.wrap(buffer,0,length),decoded,true);
                if(result.isError())result.throwException();
                if(!result.isUnderflow())throw new IOException("Invalid metadata encoding");
                result=decoder.flush(decoded);
                if(result.isError())result.throwException();
                if(!result.isUnderflow())throw new IOException("Invalid metadata encoding");
            }finally{Arrays.fill(decoded.array(),'\0');}
            return Arrays.copyOf(buffer,length);
        }finally{wipe(buffer);}
    }

    /** Copies directly from mutable editable chars, never CharSequence.toString(). */
    static byte[] exactHex(CharSequence source,int size){
        if((size!=32&&size!=64)||source==null||source.length()!=size)return null;
        byte[] bytes=new byte[size];
        boolean accepted=false;
        try{
            boolean nonzero=false;
            for(int i=0;i<size;i++){
                char ch=source.charAt(i);
                if(!((ch>='0'&&ch<='9')||(ch>='a'&&ch<='f')))return null;
                bytes[i]=(byte)ch;nonzero|=ch!='0';
            }
            if(!nonzero)return null;
            accepted=true;return bytes;
        }finally{if(!accepted)wipe(bytes);}
    }
    static void wipe(byte[] bytes){if(bytes!=null)Arrays.fill(bytes,(byte)0);}
}
