package dev.agentrescue.mobile;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.CharBuffer;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.atomic.AtomicReference;

/** One explicitly approved document-create result, with a bound byte budget. */
final class MarkdownExportPolicy {
    private static final int FIRST=12000;
    private static final int LAST=17306;
    private static final int HISTORY_CAP=8192;
    private static final int NOTE_CAP=65536;
    private static final AtomicReference<Ticket> writer=new AtomicReference<>();

    static final class Ticket {
        final long owner;
        final int request,cap;
        private boolean claimed;
        private Ticket(long owner,int request,int cap){
            this.owner=owner;this.request=request;this.cap=cap;
        }
    }
    private int next=FIRST;
    private Ticket active;

    static int byteCap(String filename){
        if("agent-rescue-history.md".equals(filename))return HISTORY_CAP;
        if(filename==null||!filename.matches("note-[1-9][0-9]{0,19}\\.md"))return 0;
        try{
            Long.parseUnsignedLong(filename.substring(5,filename.length()-3));
            return NOTE_CAP;
        }catch(NumberFormatException invalid){return 0;}
    }

    /** No normalization, newline conversion, BOM injection or replacement. */
    static byte[] exactBytes(String text,int cap) throws IOException {
        if((cap!=HISTORY_CAP&&cap!=NOTE_CAP)||text==null||text.isEmpty()||text.length()>cap)
            throw new IOException("Invalid reviewed Markdown size");
        ByteBuffer data=StandardCharsets.UTF_8.newEncoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .encode(CharBuffer.wrap(text));
        if(data.remaining()==0||data.remaining()>cap)
            throw new IOException("Invalid reviewed Markdown size");
        byte[] bytes=new byte[data.remaining()];
        data.get(bytes);
        return bytes;
    }

    static boolean isExportRequest(int request){return request>=FIRST&&request<=LAST;}
    int nextRequest(){return next;}
    void restoreNextRequest(int value){
        if(value>=FIRST&&value<=LAST+1)next=Math.max(next,value);
    }
    boolean busy(){return active!=null;}
    boolean isCurrent(Ticket ticket){return ticket!=null&&ticket==active;}

    Ticket begin(long owner,String filename){
        int cap=byteCap(filename);
        if(owner==0||cap==0||busy()||next>LAST)return null;
        active=new Ticket(owner,next++,cap);
        return active;
    }

    Ticket claimPicker(long owner,int request){
        if(active==null||active.owner!=owner||active.request!=request||active.claimed)return null;
        active.claimed=true;
        return active;
    }

    boolean complete(Ticket ticket,long owner){
        if(!isCurrent(ticket))return false;
        active=null;
        return owner!=0&&owner==ticket.owner;
    }

    void destroy(){active=null;}

    // A provider write can continue after Activity destruction. A different
    // Activity cannot overlap it or release its process-wide reservation.
    static boolean writeBusy(){return writer.get()!=null;}
    static boolean reserveWrite(Ticket ticket){return ticket!=null&&writer.compareAndSet(null,ticket);}
    static boolean releaseWrite(Ticket ticket){return ticket!=null&&writer.compareAndSet(ticket,null);}
}
