package dev.agentrescue.mobile;

import java.util.Arrays;

/**
 * Host-testable, main-thread authority gate for one explicit credential entry.
 * Does not persist or retain a credential, authenticate an account, or make
 * requests. Use a separate native password input/byte callback, never the
 * generic String-valued action or review renderer. Only trusted code supplies
 * the non-secret scope label and synchronous sink.
 */
final class CredentialEntryPolicy {
    static final int MAX_BYTES=512;
    interface Sink {
        /** Consume synchronously, without logging, returning or retaining plaintext. */
        boolean accept(byte[] secret);
    }
    private long session,request,ownerSession,lastRequest;
    private String scope;

    boolean active(){return scope!=null;}

    boolean begin(long session,long request,String scope){
        if(active()||session<=0||request<=lastRequest||!validScope(scope)
                ||(ownerSession!=0&&ownerSession!=session))return false;
        ownerSession=session;lastRequest=request;
        this.session=session;this.request=request;this.scope=scope;
        return true;
    }
    private static boolean validScope(String value){
        if(value==null||value.isEmpty()||value.length()>256)return false;
        for(int i=0;i<value.length();i++){
            char c=value.charAt(i);
            if(c<0x21||c>0x7e)return false;
        }
        return true;
    }
    void discard(){session=0;request=0;scope=null;}

    /**
     * Invoke only when the user explicitly submits the masked field. Copies
     * bounded printable ASCII directly to a mutable byte buffer (never String).
     * Stale submissions cannot consume a newer gate. Matching submissions are
     * one-shot even on failure; re-entry requires another explicit request.
     * Caller must also clear the original editable input on every exit.
     */
    boolean submit(long session,long request,String scope,CharSequence entered,Sink sink){
        if(!active()||this.session!=session||this.request!=request||!this.scope.equals(scope))return false;
        discard();
        byte[] secret=null;
        try{
            if(entered==null||sink==null)return false;
            int length=entered.length();
            if(length<=0||length>MAX_BYTES)return false;
            secret=new byte[length];
            for(int i=0;i<length;i++){
                char c=entered.charAt(i);
                if(c<0x21||c>0x7e)return false;
                secret[i]=(byte)c;
            }
            return sink.accept(secret);
        }catch(RuntimeException failed){
            // Do not propagate potentially secret-bearing exception messages.
            return false;
        }finally{
            if(secret!=null)Arrays.fill(secret,(byte)0);
        }
    }
}
